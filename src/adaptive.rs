//! Consumption pacing is independent from optional physical refresh switching.
use crate::{Mode, WorkScreen};
use std::{
    io,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    Idle,
    Interactive,
    Motion,
    Hidden,
}
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Pace {
    pub activity: Activity,
    pub max_preview_fps: u32,
    pub refresh_hz: Option<u32>,
}
/// Per-screen policy. It never spawns a thread or writes a global setting.
pub struct Adaptive {
    allow_refresh: bool,
    visible: bool,
    last_action: Option<Instant>,
    last_change: Instant,
    last_delivery: Option<Instant>,
    last_mode: Instant,
    motion: u8,
    serial: u64,
}
impl Adaptive {
    pub fn new(allow_refresh: bool) -> Self {
        Self::at(Instant::now(), allow_refresh)
    }
    fn at(now: Instant, allow_refresh: bool) -> Self {
        Self {
            allow_refresh,
            visible: true,
            last_action: None,
            last_change: now,
            last_delivery: None,
            last_mode: now,
            motion: 0,
            serial: 0,
        }
    }
    /// An explicit user or agent action can raise the budget before pixels arrive.
    pub fn activity(&mut self) {
        self.last_action = Some(Instant::now());
        self.last_delivery = None
    }
    pub fn visible(&mut self, value: bool) {
        self.visible = value;
        if value {
            self.activity()
        }
    }
    pub fn current(&self) -> Pace {
        self.policy(Instant::now())
    }
    fn policy(&self, now: Instant) -> Pace {
        let active = self
            .last_action
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(2));
        let quiet = now.saturating_duration_since(self.last_change);
        let (activity, fps) = if !self.visible {
            (Activity::Hidden, 0)
        } else if self.motion >= 3 && quiet < Duration::from_millis(500) {
            (Activity::Motion, 30)
        } else if active || quiet < Duration::from_secs(2) {
            (Activity::Interactive, 15)
        } else {
            (Activity::Idle, 2)
        };
        let refresh_hz = if !self.allow_refresh
            || now.saturating_duration_since(self.last_mode) < Duration::from_secs(5)
        {
            None
        } else if active || activity == Activity::Motion {
            Some(60)
        } else if quiet >= Duration::from_secs(8) {
            Some(30)
        } else {
            None
        };
        Pace {
            activity,
            max_preview_fps: fps,
            refresh_hz,
        }
    }
    fn update(&mut self, now: Instant, revision: u64) {
        if revision != self.serial {
            self.motion =
                if now.saturating_duration_since(self.last_change) < Duration::from_millis(180) {
                    self.motion.saturating_add(1)
                } else {
                    1
                };
            self.last_change = now;
            self.serial = revision;
        }
    }
    /// Only acts when called. A successful switch invalidates prior revisions.
    /// For unsupported modes and a disabled policy this does nothing.
    pub fn apply_refresh(&mut self, work: &mut WorkScreen, limit: Duration) -> io::Result<bool> {
        let Some(hz) = self.current().refresh_hz else {
            return Ok(false);
        };
        let s = work.screen();
        if (s.hz - hz as f64).abs() < 1.0 {
            return Ok(false);
        }
        let target = Mode::new(s.width, s.height, hz);
        if target.index().is_err() {
            return Ok(false);
        }
        self.last_mode = Instant::now();
        work.resize(target, limit)?;
        self.serial = work.reader().revision();
        self.last_delivery = None;
        self.motion = 0;
        Ok(true)
    }
    /// Wait for a useful preview, coalescing updates. Return false if hidden,
    /// rate-limited or unchanged. Borrow pixels from work.reader() on true.
    pub fn next(&mut self, work: &mut WorkScreen, budget: Duration) -> io::Result<bool> {
        let start = Instant::now();
        let p = self.current();
        if p.activity == Activity::Hidden {
            return Ok(false);
        }
        if let Some(t) = self.last_delivery {
            let interval = Duration::from_secs_f64(1. / f64::from(p.max_preview_fps));
            let delay = interval.saturating_sub(t.elapsed());
            if delay > budget {
                std::thread::sleep(budget);
                return Ok(false);
            }
            if !delay.is_zero() {
                std::thread::sleep(delay)
            }
        }
        let fresh = self.serial != work.reader().revision() || self.last_delivery.is_none();
        work.refresh(if fresh {
            Duration::ZERO
        } else {
            budget.saturating_sub(start.elapsed())
        })?;
        let revision = work.reader().revision();
        if !fresh && revision == self.serial {
            return Ok(false);
        }
        let now = Instant::now();
        self.update(now, revision);
        self.last_delivery = Some(now);
        Ok(true)
    }
}
impl Default for Adaptive {
    fn default() -> Self {
        Self::new(false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_and_hysteresis() {
        let t = Instant::now();
        let mut a = Adaptive::at(t, true);
        assert_eq!(a.policy(t).refresh_hz, None);
        assert_eq!(a.policy(t + Duration::from_secs(9)).refresh_hz, Some(30));
        for i in 1..=3 {
            a.update(
                t + Duration::from_secs(10) + Duration::from_millis(i * 40),
                i,
            )
        }
        let p = a.policy(t + Duration::from_millis(10150));
        assert_eq!(p.activity, Activity::Motion);
        assert_eq!(p.refresh_hz, Some(60));
        a.last_mode = t + Duration::from_secs(10);
        assert!(
            a.policy(t + Duration::from_millis(10200))
                .refresh_hz
                .is_none()
        );
        a.visible(false);
        assert_eq!(a.policy(t + Duration::from_secs(11)).max_preview_fps, 0);
        assert!(
            Adaptive::at(t, false)
                .policy(t + Duration::from_secs(100))
                .refresh_hz
                .is_none()
        )
    }
}
