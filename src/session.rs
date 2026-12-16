//! Explicit recovery policy for a long-lived local workstation.
use crate::{Mode, Rect, Revision, WorkScreen};
use std::{
    io,
    time::{Duration, Instant},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    Current,
    /// The same monitor has a newly validated baseline. Discard any planned input.
    Rebound,
    /// A fresh lease, never a reused claim on someone else's screen.
    Recreated,
}

/// A controller for applications that can re-check and restore window placement.
/// An explicit opt-in is required to allocate a replacement after device loss.
pub struct Workspace {
    work: Option<WorkScreen>,
    requested: Mode,
    recreate: bool,
    reconnects: u64,
}
impl Workspace {
    pub fn open(mode: Mode, limit: Duration, allow_replacement: bool) -> io::Result<Self> {
        Ok(Self {
            work: Some(WorkScreen::open(mode, limit)?),
            requested: mode,
            recreate: allow_replacement,
            reconnects: 0,
        })
    }
    pub fn current(&self) -> Option<&WorkScreen> {
        self.work.as_ref()
    }
    pub fn reconnects(&self) -> u64 {
        self.reconnects
    }
    pub fn validate(&mut self, rev: &Revision, roi: Rect) -> io::Result<()> {
        self.work
            .as_mut()
            .ok_or_else(|| io::Error::other("OFFLINE"))?
            .validate(rev, roi)
    }
    /// If the device is absent, use a bounded backoff. Do not reconnect on an
    /// access policy failure, lock, mirror, unrelated target or a busy slot.
    fn reopen(&mut self, limit: Duration) -> io::Result<Refresh> {
        if !self.recreate {
            return Err(io::Error::other("REOPEN_REQUIRED"));
        }
        let start = Instant::now();
        let mut delay = Duration::from_millis(80);
        loop {
            match WorkScreen::open(self.requested, limit.saturating_sub(start.elapsed())) {
                Ok(w) => {
                    self.work = Some(w);
                    self.reconnects += 1;
                    return Ok(Refresh::Recreated);
                }
                Err(e)
                    if (e.kind() == io::ErrorKind::NotFound
                        || matches!(e.raw_os_error(), Some(21 | 1167)))
                        && start.elapsed() < limit =>
                {
                    std::thread::sleep(delay.min(limit.saturating_sub(start.elapsed())));
                    delay = (delay * 2).min(Duration::from_millis(800));
                }
                Err(e) => return Err(e),
            }
        }
    }
    pub fn poll(&mut self, wait: Duration, recovery: Duration) -> io::Result<Refresh> {
        let Some(w) = self.work.as_mut() else {
            return self.reopen(recovery);
        };
        let before = w.recoveries();
        let prior = w.reader().token();
        let area = w.reader().latest().map(|f| f.full());
        match w.refresh(wait) {
            Ok(_) => {
                let reset = before != w.recoveries()
                    || match (prior, area) {
                        (Some(key), Some(rect)) => {
                            w.reader().since(&key, rect) == crate::Difference::Resync
                        }
                        _ => true,
                    };
                if reset {
                    self.reconnects += 1;
                    return Ok(Refresh::Rebound);
                }
                Ok(Refresh::Current)
            }
            Err(e) if matches!(e.raw_os_error(), Some(6 | 1167)) => {
                self.work = None;
                self.reopen(recovery)
            }
            Err(e) if matches!(e.to_string().as_str(), "MODE_CHANGED" | "FRAME_UNAVAILABLE") => {
                w.rebind(recovery)?;
                self.requested = Mode::new(
                    w.screen().width,
                    w.screen().height,
                    w.screen().hz.round() as u32,
                );
                self.reconnects += 1;
                Ok(Refresh::Rebound)
            }
            Err(e) => Err(e),
        }
    }
    /// A cooperative maintenance pause. No stale image remains in the controller.
    pub fn suspend(&mut self) -> io::Result<()> {
        if let Some(w) = self.work.take() {
            w.close()?
        }
        Ok(())
    }
    pub fn close(mut self) -> io::Result<()> {
        self.suspend()
    }
}
