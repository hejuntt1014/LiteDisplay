use crate::{Frame, Rect};
use windows::core::Result;

/// A patch can only be applied to the immediately preceding, validated frame.
pub enum Update {
    Full(Frame),
    Tiles(Vec<(Rect, Frame)>),
    Patch { area: Rect, pixels: Frame },
}

impl Frame {
    /// Compare a complete frame or an offset patch against existing pixels.
    pub(crate) fn diff_at(&self, area: Rect, pixels: &Frame) -> Option<Rect> {
        debug_assert!(area.valid(self.size()));
        debug_assert_eq!(pixels.size(), (area.width, area.height));
        let (mut left, mut top, mut right, mut bottom) = (area.width, area.height, 0, 0);
        for (y, row) in pixels.data.chunks_exact(4 * area.width).enumerate() {
            let i = ((area.y + y) * self.width + area.x) * 4;
            let old = &self.data[i..i + row.len()];
            if row == old {
                continue;
            }
            top = top.min(y);
            bottom = y + 1;
            let pairs = || row.chunks_exact(4).zip(old.chunks_exact(4));
            if left > 0
                && let Some(x) = pairs().take(left).position(|(a, b)| a != b)
            {
                left = x
            }
            if right < area.width
                && let Some(x) = pairs()
                    .rev()
                    .take(area.width - right)
                    .position(|(a, b)| a != b)
            {
                right = area.width - x
            }
        }
        if bottom == 0 {
            return None;
        }
        Some(Rect {
            x: area.x + left,
            y: area.y + top,
            width: right - left,
            height: bottom - top,
        })
    }
}
impl Update {
    #[cfg(test)]
    pub(crate) fn apply(self, last: &mut Option<Frame>) -> Result<Option<Rect>> {
        self.apply_parts(last, &mut Vec::new())
    }
    pub(crate) fn apply_parts(
        self,
        last: &mut Option<Frame>,
        regions: &mut Vec<Rect>,
    ) -> Result<Option<Rect>> {
        match self {
            Self::Tiles(parts) => {
                let valid = last.as_ref().is_some_and(|f| {
                    !parts.is_empty()
                        && parts.len() <= 64
                        && parts
                            .iter()
                            .all(|(r, p)| r.valid(f.size()) && p.size() == (r.width, r.height))
                });
                if !valid {
                    *last = None;
                    return Err(windows::Win32::Foundation::E_INVALIDARG.into());
                }
                let mut areas = Vec::new();
                for (area, pixels) in parts {
                    if let Some(r) = (Self::Patch { area, pixels }).apply_parts(last, regions)? {
                        areas.push(r)
                    }
                }
                Ok(areas.into_iter().reduce(Rect::union))
            }
            Self::Full(f) => {
                let dirty = last
                    .as_ref()
                    .map_or_else(|| Some(f.full()), |old| f.changes(old));
                if let Some(d) = dirty {
                    if let Some(old) = last.as_ref()
                        && f.size() == old.size()
                    {
                        old.split_damage(&f, f.full(), d, regions)
                    } else {
                        regions.push(d)
                    }
                }
                *last = Some(f);
                Ok(dirty)
            }
            Self::Patch { area, pixels } => {
                let Some(frame) = last.as_mut() else {
                    return Err(windows::Win32::Foundation::E_INVALIDARG.into());
                };
                if !area.valid(frame.size()) || pixels.size() != (area.width, area.height) {
                    *last = None;
                    return Err(windows::Win32::Foundation::E_INVALIDARG.into());
                }
                let dirty = frame.diff_at(area, &pixels);
                if let Some(d) = dirty {
                    frame.split_damage(&pixels, area, d, regions);
                    for (y, row) in pixels.data.chunks_exact(area.width * 4).enumerate() {
                        let off = ((y + area.y) * frame.width + area.x) * 4;
                        frame.data[off..off + row.len()].copy_from_slice(row);
                    }
                }
                Ok(dirty)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_sparse_bounds() {
        let mut last = Frame::new(31, 19, vec![0; 31 * 19 * 4]);
        let area = Rect {
            x: 10,
            y: 3,
            width: 15,
            height: 7,
        };
        let mut bytes = vec![0; 15 * 7 * 4];
        bytes[(15 + 11) * 4] = 11;
        bytes[(75 + 2) * 4 + 1] = 9;
        let patch = || Update::Patch {
            area,
            pixels: Frame::new(15, 7, bytes.clone()).unwrap(),
        };
        assert_eq!(
            patch().apply(&mut last).unwrap(),
            Some(Rect {
                x: 12,
                y: 4,
                width: 10,
                height: 5
            })
        );
        assert_eq!(patch().apply(&mut last).unwrap(), None);
        assert_eq!(last.as_ref().unwrap().bgra()[(4 * 31 + 21) * 4], 11);
        assert!(patch().apply(&mut None).is_err());
    }
    #[test]
    fn exhaustive_small_frames() {
        for mask in 0..4096 {
            let black = Frame::new(4, 3, vec![0; 48]).unwrap();
            let mut bytes = vec![0; 48];
            let mut expected: Option<Rect> = None;
            for i in 0..12 {
                if (mask >> i) & 1 == 1 {
                    bytes[i * 4] = 1;
                    let (x, y) = (i % 4, i / 4);
                    expected = Some(if let Some(r) = expected {
                        let l = x.min(r.x);
                        Rect {
                            x: l,
                            y: r.y,
                            width: (x + 1).max(r.x + r.width) - l,
                            height: y + 1 - r.y,
                        }
                    } else {
                        Rect {
                            x,
                            y,
                            width: 1,
                            height: 1,
                        }
                    });
                }
            }
            assert_eq!(Frame::new(4, 3, bytes).unwrap().changes(&black), expected);
        }
    }
}
