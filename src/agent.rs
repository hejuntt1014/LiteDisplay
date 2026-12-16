//! Optional task-level lifecycle, admission limits and in-memory diagnostics.
use crate::{Frame, Mode, Revision, View, WorkScreen};
use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub slots: usize,
    pub total_pixels: u64,
    pub history_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            slots: 4,
            total_pixels: 4 * 1920 * 1080,
            history_bytes: 0,
        }
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Usage {
    pub slots: usize,
    pub pixels: u64,
    pub reserved_history: usize,
}
#[derive(Clone)]
pub struct Budget {
    limits: Limits,
    usage: Arc<Mutex<Usage>>,
}
struct Permit {
    pool: Budget,
    pixels: u64,
    history: usize,
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut u = self.pool.usage.lock().unwrap_or_else(|e| e.into_inner());
        u.slots -= 1;
        u.pixels -= self.pixels;
        u.reserved_history -= self.history;
    }
}
impl Budget {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            usage: Arc::default(),
        }
    }
    pub fn usage(&self) -> Usage {
        *self.usage.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn reserve(&self, mode: Mode, history: usize) -> io::Result<Permit> {
        mode.validate()?;
        let pixels = u64::from(mode.width) * u64::from(mode.height);
        let mut u = self.usage.lock().unwrap_or_else(|e| e.into_inner());
        if u.slots >= self.limits.slots.min(4)
            || pixels > self.limits.total_pixels - u.pixels
            || history > self.limits.history_bytes - u.reserved_history
        {
            return Err(io::Error::other("BUDGET_EXCEEDED"));
        }
        u.slots += 1;
        u.pixels += pixels;
        u.reserved_history += history;
        Ok(Permit {
            pool: self.clone(),
            pixels,
            history,
        })
    }
    /// Call during task preparation. This really activates a display. No background capture.
    pub fn prewarm(&self, mode: Mode, history: usize, timeout: Duration) -> io::Result<Warm> {
        let permit = self.reserve(mode, history)?;
        let work = WorkScreen::open(mode, timeout)?;
        Ok(Warm {
            work,
            permit,
            born: Instant::now(),
        })
    }
}
pub struct Warm {
    work: WorkScreen,
    permit: Permit,
    born: Instant,
}
impl Warm {
    pub fn screen(&self) -> &crate::Screen {
        self.work.screen()
    }
    /// One-shot claim, never reuse a screen from a prior task.
    pub fn claim(mut self, max_age: Duration) -> io::Result<TaskScreen> {
        if self.born.elapsed() > max_age {
            return Err(io::Error::other("WARM_EXPIRED"));
        }
        self.work.refresh(Duration::ZERO)?;
        Ok(TaskScreen {
            work: self.work,
            permit: self.permit,
            history: VecDeque::new(),
            used: 0,
            health: Health::default(),
        })
    }
}
pub struct Snapshot {
    pub revision: Revision,
    pub time_us: u128,
    pub view: View,
    png: Vec<u8>,
}
impl Snapshot {
    pub fn png(&self) -> &[u8] {
        &self.png
    }
}
impl Drop for Snapshot {
    fn drop(&mut self) {
        self.png.fill(0)
    }
}
pub struct TaskScreen {
    work: WorkScreen,
    permit: Permit,
    history: VecDeque<Snapshot>,
    used: usize,
    health: Health,
}
impl TaskScreen {
    pub fn work(&self) -> &WorkScreen {
        &self.work
    }
    pub fn history(&self) -> &VecDeque<Snapshot> {
        &self.history
    }
    pub fn history_bytes(&self) -> usize {
        self.used
    }
    pub fn clear(&mut self) {
        self.history.clear();
        self.used = 0;
    }
    pub fn refresh(&mut self, wait: Duration) -> io::Result<HealthReport> {
        let old = self.work.reader().token();
        if let Err(e) = self.work.refresh(wait) {
            self.clear();
            self.health = Health::default();
            return Err(e);
        }
        let r = self.work.reader();
        let f = r.latest().unwrap();
        if old.is_some_and(|t| r.since(&t, f.full()) == crate::Difference::Resync) {
            self.history.clear();
            self.used = 0;
            self.health = Health::default()
        }
        Ok(self
            .health
            .observe(f, r.sequence(), r.revision(), Instant::now()))
    }
    /// Explicit snapshot only. The caller chooses the region and downscale.
    pub fn remember(&mut self, view: View) -> io::Result<bool> {
        if self.permit.history == 0 {
            return Ok(false);
        }
        self.refresh(Duration::ZERO)?;
        let r = self.work.reader();
        let revision = r.token().unwrap();
        if self
            .history
            .back()
            .is_some_and(|s| s.revision == revision && s.view == view)
        {
            return Ok(false);
        }
        let item = Snapshot {
            revision,
            time_us: r.timestamp_us().unwrap(),
            view,
            png: r.latest().unwrap().encode_png(view)?,
        };
        if item.png.len() > self.permit.history {
            return Err(io::Error::other("SNAPSHOT_TOO_LARGE"));
        }
        while self.history.len() >= 32 || item.png.len() > self.permit.history - self.used {
            self.used -= self.history.pop_front().unwrap().png.len()
        }
        self.used += item.png.len();
        self.history.push_back(item);
        Ok(true)
    }
    pub fn close(self) -> io::Result<()> {
        self.work.close()
    }
}
#[derive(Default)]
pub struct Health {
    last: Option<(u64, u64, Instant, Instant)>,
    dark: bool,
}
#[derive(Debug, serde::Serialize)]
pub struct HealthReport {
    pub publication_idle_ms: u64,
    pub pixels_idle_ms: u64,
    pub near_black: bool,
}
impl HealthReport {
    /// Only meaningful when the caller knows a visible change was expected.
    pub fn suspect_stall(&self, expected: bool, timeout: Duration) -> bool {
        expected
            && self.publication_idle_ms as u128 >= timeout.as_millis()
            && self.pixels_idle_ms as u128 >= timeout.as_millis()
    }
}
impl Health {
    pub fn observe(&mut self, f: &Frame, seq: u64, rev: u64, now: Instant) -> HealthReport {
        let (a, b, mut t, mut p) = self.last.unwrap_or((seq, rev, now, now));
        if seq != a {
            t = now
        }
        if rev != b || self.last.is_none() {
            p = now;
            let (w, h) = f.size();
            let mut dark = 0;
            let mut total = 0;
            for y in (0..h).step_by(h.div_ceil(64)) {
                for x in (0..w).step_by(w.div_ceil(64)) {
                    let i = (y * w + x) * 4;
                    total += 1;
                    if f.bgra()[i..i + 3].iter().all(|v| *v <= 8) {
                        dark += 1
                    }
                }
            }
            self.dark = dark * 1000 >= total * 995;
        }
        self.last = Some((seq, rev, t, p));
        HealthReport {
            publication_idle_ms: now.saturating_duration_since(t).as_millis() as u64,
            pixels_idle_ms: now.saturating_duration_since(p).as_millis() as u64,
            near_black: self.dark,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission() {
        let b = Budget::new(Limits {
            slots: 2,
            total_pixels: 1920 * 1080,
            history_bytes: 1024,
        });
        let m = Mode::new(1280, 720, 60);
        let p = b.reserve(m, 700).unwrap();
        assert!(b.reserve(m, 325).is_err());
        assert!(b.reserve(Mode::default(), 0).is_err());
        let q = b.clone().reserve(m, 324).unwrap();
        assert!(b.reserve(m, 0).is_err());
        drop((p, q));
        assert_eq!(b.usage(), Usage::default())
    }
    #[test]
    fn static_not_failure() {
        let mut h = Health::default();
        let t = Instant::now();
        let f = Frame::new(4, 4, vec![0; 64]).unwrap();
        assert!(h.observe(&f, 1, 1, t).near_black);
        let r = h.observe(&f, 1, 1, t + Duration::from_secs(5));
        assert!(!r.suspect_stall(false, Duration::from_secs(1)));
        assert!(r.suspect_stall(true, Duration::from_secs(1)));
        let next = h.observe(&f, 2, 1, t + Duration::from_secs(6));
        assert_eq!(next.publication_idle_ms, 0);
        assert_eq!(next.pixels_idle_ms, 6000)
    }
}
