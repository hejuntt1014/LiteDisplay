//! Visual stability is evidence about pixels, never a transaction result.
use crate::{Frame, Reader, Rect, Source, View};
use std::time::{Duration, Instant};
use windows::{Win32::Foundation::E_INVALIDARG, core::Result};
const SIDE: usize = 16;

#[derive(serde::Deserialize, serde::Serialize, Debug, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Watch {
    /// Monitor-local rectangles. Pixels here do not influence readiness.
    pub ignore: Vec<Rect>,
    /// Ignore per-channel noise up to and including this value.
    pub tolerance: u8,
    pub max_changed_pixels: usize,
    /// Permitted fraction in basis points of unmasked pixels (1 = 0.01%).
    pub max_changed_bp: u32,
    pub quiet_ms: u64,
    pub require_change: bool,
    /// Opt in to learning small, repeating animations. A new state always counts.
    pub learn_animation: bool,
    pub animation_budget_bp: u32,
}
impl Default for Watch {
    fn default() -> Self {
        Self {
            ignore: vec![],
            tolerance: 0,
            max_changed_pixels: 0,
            max_changed_bp: 0,
            quiet_ms: 300,
            require_change: false,
            learn_animation: false,
            animation_budget_bp: 150,
        }
    }
}

#[derive(Clone, Copy, Debug, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WatchOutcome {
    Quiet,
    NoChange,
    Timeout,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct WatchReport {
    pub outcome: WatchOutcome,
    pub samples: usize,
    pub considered: usize,
    pub changed: bool,
    pub peak_changed: usize,
    pub last_changed: usize,
    pub animated_tiles: usize,
    pub ignored_dynamic: usize,
    pub elapsed_ms: u64,
    pub quiet_ms: u64,
}

#[derive(Default)]
struct Motion {
    known: [u64; 8],
    states: u8,
    returns: u8,
    at_ms: u64,
    previous: u64,
    active: bool,
}
impl Motion {
    fn learn(&mut self, key: u64, ms: u64) -> bool {
        if self.previous == key && self.states != 0 {
            return self.active;
        }
        let diff = ms.saturating_sub(self.at_ms);
        if diff > 1800 {
            *self = Self::default()
        }
        self.at_ms = ms;
        self.previous = key;
        if self.known[..self.states as usize].contains(&key) {
            if self.states >= 2 && diff >= 15 {
                self.returns = self.returns.saturating_add(1);
                self.active = self.returns >= 4;
            }
        } else {
            if self.states >= 8 {
                *self = Self {
                    at_ms: ms,
                    previous: key,
                    ..Default::default()
                }
            }
            self.known[self.states as usize] = key;
            self.states += 1;
            self.returns = 0;
            self.active = false
        }
        self.active
    }
}
/// Tracks a fixed baseline until the change budget is exceeded, so many small
/// edits cannot accumulate unnoticed. Alpha is excluded from visible color.
pub struct Stability {
    config: Watch,
    area: Rect,
    size: (usize, usize),
    reference: Vec<u8>,
    mask: Vec<u8>,
    motion: Vec<Motion>,
    threshold: usize,
    started: Instant,
    last: Instant,
    report: WatchReport,
}
impl Stability {
    pub fn new(frame: &Frame, area: Rect, cfg: Watch, now: Instant) -> Result<Self> {
        if !area.valid(frame.size())
            || cfg.ignore.len() > 128
            || cfg.max_changed_bp >= 10_000
            || cfg.animation_budget_bp > 2500
            || cfg.tolerance == 255
            || cfg.quiet_ms > 30000
        {
            return Err(E_INVALIDARG.into());
        }
        let count = area.width * area.height;
        let mut mask = vec![0; count];
        for rect in &cfg.ignore {
            if !rect.valid(frame.size()) {
                return Err(E_INVALIDARG.into());
            }
            if let Some(r) = area.intersect(*rect) {
                for y in r.y..r.y + r.height {
                    let p = (y - area.y) * area.width + r.x - area.x;
                    mask[p..p + r.width].fill(1)
                }
            }
        }
        let considered = mask.iter().filter(|v| **v == 0).count();
        let threshold = cfg
            .max_changed_pixels
            .max(considered * cfg.max_changed_bp as usize / 10_000);
        if considered == 0 || threshold >= considered {
            return Err(E_INVALIDARG.into());
        }
        let mut reference = Vec::new();
        frame
            .preview_into(
                View {
                    region: area,
                    width: area.width,
                    height: area.height,
                },
                &mut reference,
            )
            .map_err(|_| windows::core::Error::from(E_INVALIDARG))?;
        let motion = if cfg.learn_animation {
            (0..area.width.div_ceil(SIDE) * area.height.div_ceil(SIDE))
                .map(|_| Motion::default())
                .collect()
        } else {
            Vec::new()
        };
        Ok(Self {
            config: cfg,
            area,
            size: frame.size(),
            reference,
            mask,
            motion,
            threshold,
            started: now,
            last: now,
            report: WatchReport {
                outcome: WatchOutcome::NoChange,
                samples: 1,
                considered,
                changed: false,
                peak_changed: 0,
                last_changed: 0,
                animated_tiles: 0,
                ignored_dynamic: 0,
                elapsed_ms: 0,
                quiet_ms: 0,
            },
        })
    }
    pub fn sample(&mut self, frame: &Frame, now: Instant) -> Result<()> {
        if frame.size() != self.size || now < self.last {
            return Err(E_INVALIDARG.into());
        }
        let ms = now.duration_since(self.started).as_millis() as u64;
        let a = self.area;
        let mut changed = 0usize;
        let mut dynamic = 0usize;
        let mut active = 0usize;
        let budget = self.report.considered * self.config.animation_budget_bp as usize / 10000;
        let mut k = 0;
        for top in (0..a.height).step_by(SIDE) {
            for left in (0..a.width).step_by(SIDE) {
                let mut diff = 0;
                let mut hash = 0xcbf29ce484222325u64;
                let right = (left + SIDE).min(a.width);
                let bottom = (top + SIDE).min(a.height);
                for y in top..bottom {
                    let i = y * a.width + left;
                    let j = (a.y + y) * self.size.0 + a.x + left;
                    let width = (right - left) * 4;
                    let old = &self.reference[i * 4..i * 4 + width];
                    let row = &frame.bgra()[j * 4..j * 4 + width];
                    if row == old && !self.config.learn_animation {
                        continue;
                    }
                    for (dx, (p, q)) in row.chunks_exact(4).zip(old.chunks_exact(4)).enumerate() {
                        if self.mask[i + dx] != 0 {
                            continue;
                        }
                        if self.config.learn_animation {
                            hash = (hash ^ u32::from_le_bytes([p[0], p[1], p[2], 0]) as u64)
                                .wrapping_mul(0x100000001b3)
                        }
                        if (0..3).any(|c| p[c].abs_diff(q[c]) > self.config.tolerance) {
                            diff += 1
                        }
                    }
                }
                if self.config.learn_animation
                    && self.motion[k].learn(hash, ms)
                    && dynamic + (right - left) * (bottom - top) <= budget
                {
                    dynamic += (right - left) * (bottom - top);
                    active += 1;
                } else {
                    changed += diff
                }
                k += 1;
            }
        }
        if changed > self.threshold {
            frame
                .preview_into(
                    View {
                        region: a,
                        width: a.width,
                        height: a.height,
                    },
                    &mut self.reference,
                )
                .map_err(|_| windows::core::Error::from(E_INVALIDARG))?;
            self.last = now;
            self.report.changed = true;
        }
        self.report.samples += 1;
        self.report.animated_tiles = active;
        self.report.ignored_dynamic = dynamic;
        self.report.last_changed = changed;
        self.report.peak_changed = self.report.peak_changed.max(changed);
        Ok(())
    }
    pub fn report(&self, now: Instant) -> WatchReport {
        let mut r = self.report.clone();
        r.elapsed_ms = now.saturating_duration_since(self.started).as_millis() as u64;
        r.quiet_ms = now.saturating_duration_since(self.last).as_millis() as u64;
        r.outcome = if self.config.require_change && !r.changed {
            WatchOutcome::NoChange
        } else if r.quiet_ms >= self.config.quiet_ms {
            WatchOutcome::Quiet
        } else {
            WatchOutcome::Timeout
        };
        r
    }
}
impl<S: Source> Reader<S> {
    /// Wait on frame notifications. Filters affect only this report, never
    /// the frame cache, stale-coordinate protection or the revision history.
    pub fn watch(&mut self, area: Rect, settings: Watch, limit: Duration) -> Result<WatchReport> {
        let start = Instant::now();
        if self.latest().is_none() {
            self.poll(limit.as_millis().min(30_000) as u32)?;
        }
        let mut watcher = Stability::new(
            self.latest()
                .ok_or(windows::core::HRESULT::from_win32(21))?,
            area,
            settings,
            Instant::now(),
        )?;
        let epoch = self.generation;
        loop {
            let tick = Instant::now();
            let result = watcher.report(tick);
            if result.outcome == WatchOutcome::Quiet || start.elapsed() >= limit {
                return Ok(result);
            }
            let next = if result.outcome == WatchOutcome::NoChange {
                250
            } else {
                watcher
                    .config
                    .quiet_ms
                    .saturating_sub(result.quiet_ms)
                    .clamp(1, 250)
            };
            let step = Duration::from_millis(next).min(limit.saturating_sub(start.elapsed()));
            let dirty = self.poll(step.as_millis().max(1) as u32)?;
            if self.generation != epoch {
                return Err(windows::Win32::Foundation::E_CHANGED_STATE.into());
            }
            if dirty.and_then(|d| area.intersect(d)).is_some() {
                watcher.sample(self.latest().unwrap(), Instant::now())?
            }
            std::thread::sleep(
                Duration::from_millis(8)
                    .min(step)
                    .saturating_sub(tick.elapsed()),
            );
        }
    }
}
