//! Pull-based desktop frames. Coordinates are native surface pixels.
mod history;
pub use history::{Difference, Revision};
mod mode;
pub use mode::{MODES, Mode};
mod desktop;
pub use desktop::*;
use std::{
    io::{self, Write},
    time::{Duration, Instant},
};
#[derive(Debug, PartialEq, Eq, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}
pub struct Frame {
    width: usize,
    height: usize,
    data: Vec<u8>,
}
impl Frame {
    pub fn new(width: usize, height: usize, data: Vec<u8>) -> Option<Self> {
        (width > 0 && height > 0 && width.checked_mul(height)?.checked_mul(4)? == data.len())
            .then_some(Self {
                width,
                height,
                data,
            })
    }
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }
    pub fn bgra(&self) -> &[u8] {
        &self.data
    }
    pub fn write_ppm(&self, mut w: impl Write) -> io::Result<()> {
        write!(w, "P6\n{} {}\n255\n", self.width, self.height)?;
        for p in self.data.chunks_exact(4) {
            w.write_all(&[p[2], p[1], p[0]])?
        }
        w.flush()
    }
    /// Bounding rectangle of all changed pixels, in the new frame.
    pub fn changes(&self, old: &Self) -> Option<Rect> {
        let (w, h) = self.size();
        if old.size() != self.size() {
            return Some(Rect {
                x: 0,
                y: 0,
                width: w,
                height: h,
            });
        }
        self.diff_at(self.full(), old)
    }
}
mod update;
pub use update::Update;
pub trait Source {
    /// None means no update in the supplied interval.
    fn next(&mut self, timeout_ms: u32) -> windows::core::Result<Option<Frame>>;
    fn invalidate(&mut self) {}
    /// A generation change invalidates all previously issued coordinates.
    fn generation(&self) -> Option<u64> {
        None
    }
    /// Sources with incremental transport can override this method.
    fn update(&mut self, ms: u32, _has_base: bool) -> windows::core::Result<Option<Update>> {
        Ok(self.next(ms)?.map(Update::Full))
    }
}
pub struct Reader<S> {
    source: S,
    latest: Option<Frame>,
    sequence: u64,
    revision: u64,
    journal: history::Journal,
    generation: Option<u64>,
    stamp: u128,
}
impl<S: Source> Reader<S> {
    pub fn new(source: S) -> Self {
        Self {
            source,
            latest: None,
            sequence: 0,
            revision: 0,
            journal: history::Journal::new(),
            generation: None,
            stamp: 0,
        }
    }
    /// Forget the baseline on a geometry change, including desktop reflow.
    pub fn invalidate(&mut self) {
        self.latest = None;
        self.journal = history::Journal::new();
        self.source.invalidate();
    }
    /// Invalidate every cached pixel and token before changing the source.
    pub fn reconfigure<T>(&mut self, f: impl FnOnce(&mut S) -> T) -> T {
        self.invalidate();
        f(&mut self.source)
    }
    pub fn latest(&self) -> Option<&Frame> {
        self.latest.as_ref()
    }
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    /// Changes only when the pixels change, unlike the received-frame counter.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn poll(&mut self, ms: u32) -> windows::core::Result<Option<Rect>> {
        let Some(update) = self
            .source
            .update(ms, self.latest.is_some())
            .inspect_err(|_| self.latest = None)?
        else {
            return Ok(None);
        };
        let old_size = self.latest().map(Frame::size);
        let mut regions = Vec::new();
        let mut dirty = update.apply_parts(&mut self.latest, &mut regions)?;
        let generation = self.source.generation();
        if old_size != self.latest().map(Frame::size) || self.generation != generation {
            self.journal = history::Journal::new();
            self.generation = generation;
            dirty = self.latest().map(Frame::full);
            regions.clear();
        }
        if let Some(area) = dirty {
            if regions.is_empty() || regions.len() > 128 {
                regions = vec![area]
            }
            self.journal.record_parts(regions);
            self.revision += 1;
        }
        self.sequence += 1;
        self.stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros();
        Ok(dirty)
    }
    pub fn timestamp_us(&self) -> Option<u128> {
        self.latest.as_ref().map(|_| self.stamp)
    }
    pub fn source(&self) -> &S {
        &self.source
    }
    pub fn into_source(self) -> S {
        self.source
    }
    pub fn wait_change(
        &mut self,
        area: Rect,
        limit: Duration,
    ) -> windows::core::Result<Option<Rect>> {
        let start = Instant::now();
        if self.latest.is_none() {
            self.poll(limit.as_millis().min(30000) as u32)?;
        }
        let Some(base) = self.latest() else {
            return Ok(None);
        };
        if !area.valid(base.size()) {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let size = base.size();
        let full = base.full() == area;
        let mut pixels = Vec::new();
        if !full {
            base.preview_into(
                View {
                    region: area,
                    width: area.width,
                    height: area.height,
                },
                &mut pixels,
            )
            .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG))?;
        }
        while start.elapsed() < limit {
            let tick = Instant::now();
            let step = Duration::from_millis(250).min(limit.saturating_sub(start.elapsed()));
            if let Some(d) = self.poll(step.as_millis().max(1) as u32)? {
                let now = self.latest().unwrap();
                if now.size() != size {
                    return Ok(Some(now.full()));
                }
                if full {
                    return Ok(Some(d));
                }
                if let Some(intersection) = d.intersect(area) {
                    let n = intersection.width * 4;
                    for y in intersection.y..intersection.y + intersection.height {
                        let a = (y * size.0 + intersection.x) * 4;
                        let b = ((y - area.y) * area.width + intersection.x - area.x) * 4;
                        if now.data[a..a + n] != pixels[b..b + n] {
                            return Ok(Some(d));
                        }
                    }
                }
            }
            std::thread::sleep(
                step.min(Duration::from_millis(8))
                    .saturating_sub(tick.elapsed()),
            );
        }
        Ok(None)
    }
    pub fn wait_stable(&mut self, quiet: Duration, limit: Duration) -> windows::core::Result<bool> {
        let start = Instant::now();
        if self.latest().is_none() {
            self.poll(limit.as_millis().min(30000) as u32)?;
        }
        let Some(frame) = self.latest() else {
            return Ok(false);
        };
        self.wait_quiet(frame.full(), quiet, limit.saturating_sub(start.elapsed()))
    }
}
#[derive(Default)]
pub struct Demo(bool);
impl Source for Demo {
    fn next(&mut self, _: u32) -> windows::core::Result<Option<Frame>> {
        let mut buf = vec![0; 320 * 180 * 4];
        if self.0 {
            for y in 40..90 {
                for x in 60..160 {
                    buf[(320 * y + x) * 4 + 2] = 255
                }
            }
        }
        self.0 = true;
        Ok(Frame::new(320, 180, buf))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds() {
        let mut r = Reader::new(Demo::default());
        r.poll(0).unwrap();
        assert_eq!(
            r.poll(0).unwrap(),
            Some(Rect {
                x: 60,
                y: 40,
                width: 100,
                height: 50
            })
        );
        assert_eq!(r.poll(0).unwrap(), None);
        assert_eq!(r.sequence(), 3)
    }
    #[test]
    fn invalid() {
        assert!(Frame::new(usize::MAX, 2, vec![]).is_none());
        assert!(Frame::new(2, 1, vec![0; 4]).is_none())
    }
    #[test]
    fn ppm() {
        let mut b = vec![];
        Frame::new(1, 1, vec![1, 2, 3, 4])
            .unwrap()
            .write_ppm(&mut b)
            .unwrap();
        assert_eq!(b, b"P6\n1 1\n255\n\x03\x02\x01")
    }
    #[test]
    fn settles() {
        assert!(
            Reader::new(Demo::default())
                .wait_stable(Duration::from_millis(20), Duration::from_secs(2))
                .unwrap()
        )
    }
}
mod control;
pub use control::{Lease, Virtual};
#[cfg(test)]
mod idle_tests {
    use super::*;
    struct Once(Option<Frame>);
    impl Source for Once {
        fn next(&mut self, _: u32) -> windows::core::Result<Option<Frame>> {
            Ok(self.0.take())
        }
    }
    #[test]
    fn cached_after_timeout() {
        let mut reader = Reader::new(Once(Frame::new(1, 1, vec![42; 4])));
        reader.poll(0).unwrap();
        assert_eq!(reader.poll(0).unwrap(), None);
        assert_eq!(reader.latest().unwrap().bgra(), [42; 4]);
        assert_eq!(reader.sequence(), 1)
    }
    #[test]
    fn missing_initial_frame() {
        assert!(
            !Reader::new(Once(None))
                .wait_stable(Duration::ZERO, Duration::from_millis(10))
                .unwrap()
        )
    }
    #[test]
    fn resized() {
        let f = Frame::new(2, 3, vec![0; 24]).unwrap();
        assert_eq!(
            f.changes(&Frame::new(1, 1, vec![0; 4]).unwrap()),
            Some(Rect {
                x: 0,
                y: 0,
                width: 2,
                height: 3
            })
        )
    }
}
mod screen;
pub use screen::*;
mod work;
pub use work::WorkScreen;

mod pixels;

mod view;
pub use view::View;
mod observe;
pub use observe::{Delivery, Observation};

mod texture;
pub use texture::{TextureFrame, TextureReader};

mod tiles;
pub use tiles::TilePlan;
mod region;
pub use region::RegionReader;
mod watch;
pub use watch::{Stability, Watch, WatchOutcome, WatchReport};

mod adaptive;
mod project;
pub use adaptive::{Activity, Adaptive, Pace};
mod activity;
pub use activity::DisplayActivity;

mod tuning;
pub use tuning::{Profile, Transport, Trial};
mod session;
pub use session::{Refresh, Workspace};

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Capabilities {
    pub major: u32,
    pub minor: u32,
    pub features: u32,
    pub slots: u32,
    pub presets: u32,
    pub custom: u32,
}
mod agent;
pub use agent::{Budget, Health, HealthReport, Limits, Snapshot, TaskScreen, Usage, Warm};
mod window;
pub use window::{ClientWindow, WindowImage};
