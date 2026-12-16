//! Region subscriptions never fall back to a full desktop read.
use crate::{
    Frame, Lease, Rect, Screen, Source, Virtual,
    control::{number, word},
};
use std::{
    io,
    time::{Duration, Instant},
};
use windows::core::{Error, HRESULT};

pub struct RegionReader {
    stream: Virtual,
    region: Rect,
    size: (usize, usize),
    skipped: u64,
}
impl Lease {
    /// Subscribe to a physical rectangle for this lease. Returned frames
    /// are local to the crop and have no pixels outside it.
    pub fn region(self, area: Rect) -> io::Result<RegionReader> {
        let screen = self
            .screen()?
            .ok_or_else(|| io::Error::other("NO_EXTENSION"))?;
        if screen.primary || screen.mirrored || screen.rotation != 0 || !area.valid(screen.size()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(RegionReader {
            stream: self.source(),
            region: area,
            size: screen.size(),
            skipped: 0,
        })
    }
}
impl RegionReader {
    pub fn region(&self) -> Rect {
        self.region
    }
    pub fn stream(&self) -> &Virtual {
        &self.stream
    }
    pub fn into_lease(self) -> Lease {
        self.stream.lease
    }
    pub fn skipped(&self) -> u64 {
        self.skipped
    }
    pub fn screen(&self) -> io::Result<Option<Screen>> {
        self.stream.lease.screen()
    }
    fn sample(&mut self) -> io::Result<Option<Frame>> {
        let s = &mut self.stream;
        let r = self.region;
        let mut args = [0; 24];
        args[..8].copy_from_slice(&s.sequence.to_le_bytes());
        for (slot, v) in
            args[8..]
                .chunks_exact_mut(4)
                .zip([r.x, r.y, r.x + r.width, r.y + r.height])
        {
            slot.copy_from_slice(&(v as u32).to_le_bytes());
        }
        let mut h = [0u8; 192];
        let length = s.lease.ioctl(0x22a024, &args, &mut h)?;
        if length != 192
            || self.size != (word(&h, 16) as usize, word(&h, 20) as usize)
            || args[8..] != h[168..184]
        {
            return Err(io::Error::other("REGION_LAYOUT_CHANGED"));
        }
        let seq = number(&h, 0);
        if seq == s.sequence {
            return Ok(None);
        }
        let epoch = Some(number(&h, 184));
        if word(&h, 40) == 0 {
            if s.sequence == 0 || s.sequence.checked_add(1) != Some(seq) || s.epoch != epoch {
                return Err(io::ErrorKind::InvalidData.into());
            }
            s.accept(&h, 0);
            self.skipped += 1;
            return Ok(None);
        }
        let pixels =
            crate::desktop::with_shared(&mut s.cache, number(&h, 32), &h[40..168], |c, t| {
                let mut d = Default::default();
                unsafe { t.GetDesc(&mut d) };
                if (d.Width as usize, d.Height as usize) != (r.width, r.height) {
                    return Err(windows::Win32::Foundation::E_INVALIDARG.into());
                }
                crate::desktop::read(&c.dev, &c.ctx, &mut c.stage, t)
            })
            .map_err(io::Error::other)?;
        if pixels.size() != (r.width, r.height) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        s.accept(&h, pixels.bgra().len());
        s.epoch = epoch;
        s.backend = "region";
        Ok(Some(pixels))
    }
    fn wait(&mut self, ms: u32) -> io::Result<Option<Frame>> {
        let deadline = Instant::now() + Duration::from_millis(ms as u64);
        loop {
            match self.sample() {
                Ok(None) => (),
                Err(e)
                    if e.raw_os_error() == Some(21)
                        && self.stream.sequence == 0
                        && Instant::now() < deadline => {}
                other => return other,
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.stream.wait_for_event(left)?
        }
    }
}
impl Source for RegionReader {
    fn next(&mut self, ms: u32) -> windows::core::Result<Option<Frame>> {
        self.wait(ms).map_err(|e| {
            self.invalidate();
            Error::new(
                HRESULT::from_win32(e.raw_os_error().unwrap_or(13) as u32),
                e.to_string(),
            )
        })
    }
    fn invalidate(&mut self) {
        self.stream.invalidate();
        self.stream.cache = None
    }
    fn generation(&self) -> Option<u64> {
        self.stream.epoch
    }
}
