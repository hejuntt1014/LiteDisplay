//! Disjoint damage history for independent preview and automation consumers.
use crate::{Delivery, Frame, Reader, Rect, Revision, Source, View};
use windows::{Win32::Foundation::E_INVALIDARG, core::Result};

const LIMIT: usize = 128;
#[derive(Debug, Clone, serde::Serialize)]
pub struct TilePlan {
    pub token: Revision,
    pub delivery: Delivery,
    pub area: Rect,
    pub parts: Vec<View>,
    pub seq: u64,
    pub us: u128,
}
fn pixels(r: Rect) -> usize {
    r.width * r.height
}

/// Coalesce nearby edits but never turn two distant small edits into one
/// screen-size patch. All parts are from the same snapshot.
pub(crate) fn combine(rects: &mut Vec<Rect>, mut r: Rect) {
    let mut i = 0;
    while i < rects.len() {
        let a = rects[i];
        let union = r.union(a);
        if pixels(union) <= pixels(a) + pixels(r) + (pixels(a) + pixels(r)) / 8 {
            r = union;
            rects.swap_remove(i);
            i = 0
        } else {
            i += 1
        }
    }
    rects.push(r)
}
impl Frame {
    pub(crate) fn split_damage(
        &self,
        frame: &Frame,
        position: Rect,
        dirty: Rect,
        parts: &mut Vec<Rect>,
    ) {
        // Compare only the candidate region supplied by the transport.
        // Stop on dense damage and keep the original conservative bound.
        if pixels(dirty) <= 4096 || parts.len() >= LIMIT {
            parts.push(dirty);
            return;
        }
        let mut sparse = Vec::new();
        for y in (dirty.y..dirty.y + dirty.height).step_by(64) {
            let bottom = (y + 64).min(dirty.y + dirty.height);
            for x in (dirty.x..dirty.x + dirty.width).step_by(64) {
                let right = (x + 64).min(dirty.x + dirty.width);
                let mut left = right;
                let mut top = bottom;
                let mut end = 0;
                let mut last = 0;
                for row in y..bottom {
                    let i = (row * self.width + x) * 4;
                    let j = ((row - position.y) * frame.width + x - position.x) * 4;
                    let a = &self.data[i..i + (right - x) * 4];
                    let b = &frame.data[j..j + (right - x) * 4];
                    if a == b {
                        continue;
                    }
                    top = top.min(row);
                    last = row + 1;
                    if left > x {
                        left = left.min(
                            x + a
                                .chunks_exact(4)
                                .zip(b.chunks_exact(4))
                                .position(|(p, q)| p != q)
                                .unwrap(),
                        )
                    }
                    if end < right {
                        end = end.max(
                            right
                                - a.chunks_exact(4)
                                    .zip(b.chunks_exact(4))
                                    .rev()
                                    .position(|(p, q)| p != q)
                                    .unwrap(),
                        )
                    }
                }
                if last > 0 {
                    sparse.push(Rect {
                        x: left,
                        y: top,
                        width: end - left,
                        height: last - top,
                    });
                    if sparse.len() + parts.len() > LIMIT {
                        parts.push(dirty);
                        return;
                    }
                }
            }
        }
        if sparse.iter().copied().map(pixels).sum::<usize>() * 4 >= pixels(dirty) * 3 {
            parts.push(dirty);
        } else {
            parts.extend(sparse)
        }
    }
}
impl<S: Source> Reader<S> {
    /// Consumer supplies its last successfully applied revision. Reuse only
    /// with the same crop. A missing/expired revision always returns a baseline.
    pub fn tiles(
        &self,
        area: Rect,
        since: Option<&Revision>,
        padding: usize,
        max_parts: usize,
    ) -> Result<TilePlan> {
        let f = self.latest().ok_or(E_INVALIDARG)?;
        if !area.valid(f.size()) || !(1..=64).contains(&max_parts) {
            return Err(E_INVALIDARG.into());
        }
        let mut out = Vec::new();
        let mut full = true;
        if let Some(history) = since.and_then(|t| self.journal.recent(self.revision(), t)) {
            full = false;
            for r in history.filter_map(|r| r.intersect(area)) {
                let r = r
                    .padded(padding, f.size())
                    .and_then(|r| r.intersect(area))
                    .unwrap();
                combine(&mut out, r);
                if out.len() > LIMIT {
                    full = true;
                    break;
                }
            }
        }
        if out.len() > max_parts {
            let bounds = out.iter().copied().reduce(Rect::union).unwrap();
            out = vec![bounds];
        }
        let delivery =
            if full || out.iter().copied().map(pixels).sum::<usize>() * 4 >= pixels(area) * 3 {
                out = vec![area];
                Delivery::Baseline
            } else if out.is_empty() {
                Delivery::Unchanged
            } else {
                Delivery::Patch
            };
        out.sort_by_key(|r| (r.y, r.x));
        Ok(TilePlan {
            token: self.token().unwrap(),
            delivery,
            area,
            seq: self.sequence(),
            us: self.timestamp_us().unwrap(),
            parts: out
                .into_iter()
                .map(|r| View {
                    region: r,
                    width: r.width,
                    height: r.height,
                })
                .collect(),
        })
    }
}
