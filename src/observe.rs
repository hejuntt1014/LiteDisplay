use crate::{Difference, Reader, Rect, Revision, Source, View};
use std::time::{Duration, Instant};
use windows::{
    Win32::Foundation::E_INVALIDARG,
    core::{Error, Result},
};

/// A response can safely be applied only to its stated base.
/// A baseline contains the complete requested region. Never paste a scaled
/// patch into a scaled image, since the two sample grids may be different.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Baseline,
    Patch,
    Unchanged,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct Observation {
    pub token: Revision,
    pub delivery: Delivery,
    pub view: Option<View>,
    pub area: Rect,
    pub seq: u64,
    pub us: u128,
}
impl<S: Source> Reader<S> {
    /// Plan a PNG or raw preview from the current cached frame. Each consumer
    /// has its own previous token. Call refresh/poll before planning.
    pub fn observe(
        &self,
        area: Rect,
        base: Option<&Revision>,
        padding: usize,
        max_side: usize,
    ) -> Result<Observation> {
        let invalid = || Error::from(E_INVALIDARG);
        let frame = self.latest().ok_or_else(invalid)?;
        if !area.valid(frame.size()) {
            return Err(invalid());
        }
        let limit = if max_side == 0 { usize::MAX } else { max_side };
        let full = View::fit(area, limit, limit).ok_or_else(invalid)?;
        let (delivery, view) = match base.map(|t| self.since(t, area)) {
            Some(Difference::Same) => (Delivery::Unchanged, None),
            Some(Difference::Changed(rect))
                if full.width == area.width && full.height == area.height =>
            {
                let r = rect
                    .padded(padding, frame.size())
                    .and_then(|r| r.intersect(area))
                    .ok_or_else(invalid)?;
                if r == area {
                    (Delivery::Baseline, Some(full))
                } else {
                    (Delivery::Patch, View::fit(r, r.width, r.height))
                }
            }
            _ => (Delivery::Baseline, Some(full)),
        };
        Ok(Observation {
            token: self.token().ok_or_else(invalid)?,
            delivery,
            view,
            area,
            seq: self.sequence(),
            us: self.timestamp_us().ok_or_else(invalid)?,
        })
    }
    /// A quiet region may be only a part of the frame (e.g. excluding the taskbar).
    /// Returns false on timeout or if no baseline is received.
    pub fn wait_quiet(&mut self, area: Rect, quiet: Duration, limit: Duration) -> Result<bool> {
        let start = Instant::now();
        if self.latest().is_none() {
            self.poll(limit.as_millis().min(30000) as u32)?;
        }
        let Some(base) = self.latest() else {
            return Ok(false);
        };
        if !area.valid(base.size()) {
            return Err(E_INVALIDARG.into());
        }
        let dimensions = base.size();
        let mut changed = Instant::now();
        let mut reference = Vec::new();
        let view = View::fit(area, area.width, area.height).unwrap();
        let full = base.full() == area;
        if !full {
            base.preview_into(view, &mut reference)
                .map_err(|_| Error::from(E_INVALIDARG))?;
        }
        loop {
            let now = Instant::now();
            if now.duration_since(changed) >= quiet {
                return Ok(changed.duration_since(start).saturating_add(quiet) <= limit);
            }
            if now.duration_since(start) >= limit {
                return Ok(false);
            }
            let step = limit
                .saturating_sub(start.elapsed())
                .min(quiet.saturating_sub(changed.elapsed()))
                .min(Duration::from_millis(200));
            let dirty = self.poll(step.as_millis().max(1) as u32)?;
            if let Some(rect) = dirty
                && rect.intersect(area).is_some()
            {
                let frame = self.latest().unwrap();
                if frame.size() != dimensions {
                    return Err(E_INVALIDARG.into());
                }
                if full {
                    changed = Instant::now()
                } else {
                    for row in 0..area.height {
                        let i = 4 * ((row + area.y) * dimensions.0 + area.x);
                        let previous =
                            &mut reference[row * area.width * 4..(row + 1) * area.width * 4];
                        let current = &frame.bgra()[i..i + area.width * 4];
                        if previous != current {
                            previous.copy_from_slice(current);
                            changed = Instant::now()
                        }
                    }
                }
            }
            // Synchronous sources may return immediately even when nothing changed.
            std::thread::sleep(
                step.min(Duration::from_millis(8))
                    .saturating_sub(now.elapsed()),
            )
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Demo;
    #[test]
    fn two_consumers() {
        let mut r = Reader::new(Demo::default());
        r.poll(0).unwrap();
        let area = r.latest().unwrap().full();
        let a = r.observe(area, None, 20, 0).unwrap();
        assert_eq!(a.delivery, Delivery::Baseline);
        r.poll(0).unwrap();
        let b = r.observe(area, Some(&a.token), 20, 0).unwrap();
        assert_eq!(
            b.view.unwrap().region,
            Rect {
                x: 40,
                y: 20,
                width: 140,
                height: 90
            }
        );
        assert_eq!(b.delivery, Delivery::Patch);
        let small = r.observe(area, Some(&a.token), 20, 100).unwrap();
        assert_eq!(small.delivery, Delivery::Baseline);
        assert_eq!(small.view.unwrap().height, 56);
        assert_eq!(
            r.observe(area, Some(&b.token), 20, 100).unwrap().delivery,
            Delivery::Unchanged
        );
        assert_eq!(
            r.observe(
                Rect {
                    x: 0,
                    y: 0,
                    width: 10,
                    height: 10
                },
                Some(&a.token),
                0,
                0
            )
            .unwrap()
            .delivery,
            Delivery::Unchanged
        )
    }
    #[test]
    fn unrelated_draw_does_not_reset_quiet_interval() {
        struct Blink(bool);
        impl crate::Source for Blink {
            fn next(&mut self, _: u32) -> Result<Option<crate::Frame>> {
                self.0 = !self.0;
                let mut bytes = vec![0; 12];
                bytes[0] = self.0 as u8;
                bytes[8] = bytes[0];
                Ok(crate::Frame::new(3, 1, bytes))
            }
        }
        let mut r = Reader::new(Blink(false));
        assert!(
            r.wait_quiet(
                Rect {
                    x: 1,
                    y: 0,
                    width: 1,
                    height: 1
                },
                Duration::from_millis(35),
                Duration::from_millis(300)
            )
            .unwrap()
        );
        assert!(
            !r.wait_quiet(
                Rect {
                    x: 2,
                    y: 0,
                    width: 1,
                    height: 1
                },
                Duration::from_millis(50),
                Duration::from_millis(80)
            )
            .unwrap()
        )
    }
}
