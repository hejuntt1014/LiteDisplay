use crate::{Mode, Screen, Source, Virtual, WorkScreen};
use std::{io, time::Duration};

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    #[default]
    Auto,
    Shared,
    Staging,
    Dxgi,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Trial {
    pub path: Transport,
    pub samples: usize,
    pub verified: usize,
    pub p50_us: u64,
    pub p95_us: u64,
    pub poll_us: u64,
    pub failures: usize,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Profile {
    pub version: u32,
    pub display_adapter: u64,
    pub dimensions: [u32; 3],
    pub dpi: u32,
    pub trials: Vec<Trial>,
}
impl Profile {
    pub fn measured(screen: &Screen, trials: Vec<Trial>) -> Self {
        Self {
            version: 1,
            display_adapter: screen.adapter,
            dimensions: [screen.width, screen.height, screen.hz.round() as u32],
            dpi: screen.dpi,
            trials,
        }
    }
    /// Profile selection is opt-in and scoped to this adapter and current display mode.
    /// Tail latency carries twice the weight of the median. Ignore inconclusive wins.
    pub fn choose(&self, s: &Screen) -> Transport {
        if self.version != 1
            || self.display_adapter != s.adapter
            || self.dpi != s.dpi
            || self.dimensions != [s.width, s.height, s.hz.round() as u32]
        {
            return Transport::Auto;
        }
        let valid = |t: &&Trial| {
            t.path != Transport::Auto
                && t.samples >= 30
                && t.samples == t.verified
                && t.failures == 0
                && t.p50_us > 0
                && t.p95_us >= t.p50_us
        };
        let score = |t: &Trial| t.p50_us as u128 + 2 * t.p95_us as u128 + t.poll_us as u128;
        let Some(best) = self.trials.iter().filter(valid).min_by_key(|t| score(t)) else {
            return Transport::Auto;
        };
        if let Some(native) = self
            .trials
            .iter()
            .filter(valid)
            .find(|t| t.path == Transport::Shared)
            && score(best) * 100 >= score(native) * 90
        {
            return Transport::Auto;
        }
        best.path
    }
}
impl Virtual {
    pub fn transport(&self) -> Transport {
        self.transport
    }
    pub fn select(&mut self, path: Transport) -> io::Result<()> {
        let dup = if path == Transport::Dxgi {
            let screen = self
                .lease
                .screen()?
                .ok_or_else(|| io::Error::other("NO_EXTENSION"))?;
            if screen.primary || screen.mirrored || screen.id.is_empty() {
                return Err(io::Error::other("UNSAFE_TARGET"));
            }
            let mut matched = crate::displays()
                .map_err(io::Error::other)?
                .into_iter()
                .filter(|d| d.id.eq_ignore_ascii_case(&screen.id) && d.device == screen.device);
            let d = matched.next().ok_or_else(|| io::Error::other("NO_DXGI"))?;
            if matched.next().is_some() {
                return Err(io::Error::other("AMBIGUOUS_DISPLAY"));
            }
            Some(d.open().map_err(io::Error::other)?)
        } else {
            None
        };
        self.dup = dup;
        self.transport = path;
        self.gpu = path != Transport::Staging;
        self.backend = "pending";
        self.gpu_error = None;
        self.cache = None;
        self.invalidate();
        Ok(())
    }
}
impl WorkScreen {
    pub fn select(&mut self, path: Transport) -> io::Result<()> {
        self.reader.source.select(path)?;
        self.reader.invalidate();
        Ok(())
    }
    pub fn open_tuned(mode: Mode, limit: Duration, profile: &Profile) -> io::Result<Self> {
        let t = std::time::Instant::now();
        let mut work = Self::open(mode, limit)?;
        let path = profile.choose(work.screen());
        if path != Transport::Auto {
            let attempt = work.select(path).and_then(|_| {
                work.refresh(
                    limit
                        .saturating_sub(t.elapsed())
                        .min(Duration::from_secs(1)),
                )
                .map(|_| ())
            });
            if attempt.is_err() {
                work.select(Transport::Auto)?;
                work.refresh(limit.saturating_sub(t.elapsed()))?;
            }
        }
        Ok(work)
    }
}
