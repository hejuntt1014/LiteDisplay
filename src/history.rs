use crate::{Reader, Rect, Source};
use std::{
    collections::{VecDeque, hash_map::RandomState},
    hash::BuildHasher,
};

const RETAIN: usize = 64;
/// Opaque image revision scoped to one stream. It does not grant access.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Revision(String);
impl Revision {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difference {
    Same,
    Changed(Rect),
    Resync,
}
impl Rect {
    pub fn intersect(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let end = (
            self.x
                .checked_add(self.width)?
                .min(other.x.checked_add(other.width)?),
            self.y
                .checked_add(self.height)?
                .min(other.y.checked_add(other.height)?),
        );
        if x >= end.0 || y >= end.1 {
            return None;
        }
        Some(Self {
            x,
            y,
            width: end.0 - x,
            height: end.1 - y,
        })
    }
    pub(crate) fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }
    pub fn padded(self, padding: usize, size: (usize, usize)) -> Option<Self> {
        if !self.valid(size) {
            return None;
        }
        let x = self.x.saturating_sub(padding);
        let y = self.y.saturating_sub(padding);
        Some(Self {
            x,
            y,
            width: (self.x + self.width).saturating_add(padding).min(size.0) - x,
            height: (self.y + self.height).saturating_add(padding).min(size.1) - y,
        })
    }
}
/// Keep only bounding boxes. Independent consumers can advance at different rates.
pub(crate) struct Journal {
    stream: u64,
    deltas: VecDeque<Vec<Rect>>,
}
impl Journal {
    pub fn new() -> Self {
        Self {
            stream: RandomState::new().hash_one(std::process::id()),
            deltas: VecDeque::new(),
        }
    }
    #[cfg(test)]
    pub fn record(&mut self, area: Rect) {
        self.record_parts(vec![area])
    }
    pub fn record_parts(&mut self, area: Vec<Rect>) {
        if self.deltas.len() >= RETAIN {
            self.deltas.pop_front();
        }
        self.deltas.push_back(area)
    }
    fn token(&self, n: u64) -> Revision {
        Revision(format!("{:016x}-{n:016x}", self.stream))
    }
    pub(crate) fn recent(
        &self,
        current: u64,
        token: &Revision,
    ) -> Option<impl Iterator<Item = Rect> + '_> {
        if token.0.len() != 33 {
            return None;
        }
        let (s, n) = token.0.split_once('-')?;
        if s.len() != 16 || u64::from_str_radix(s, 16).ok()? != self.stream {
            return None;
        }
        let distance = current.checked_sub(u64::from_str_radix(n, 16).ok()?)?;
        if distance > self.deltas.len() as u64 {
            return None;
        }
        Some(
            self.deltas
                .iter()
                .rev()
                .take(distance as usize)
                .flatten()
                .copied(),
        )
    }
    fn since(&self, current: u64, token: &Revision, roi: Rect) -> Option<Difference> {
        Some(
            self.recent(current, token)?
                .filter_map(|r| r.intersect(roi))
                .reduce(Rect::union)
                .map_or(Difference::Same, Difference::Changed),
        )
    }
}
impl<S: Source> Reader<S> {
    pub fn token(&self) -> Option<Revision> {
        self.latest().map(|_| self.journal.token(self.revision()))
    }
    /// Compares with the cached pixels. Poll or refresh the work screen first.
    pub fn since(&self, token: &Revision, area: Rect) -> Difference {
        if self.latest().is_none_or(|f| !area.valid(f.size())) {
            return Difference::Resync;
        }
        self.journal
            .since(self.revision(), token, area)
            .unwrap_or(Difference::Resync)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lifecycle() {
        let mut j = Journal::new();
        let region = Rect {
            x: 10,
            y: 10,
            width: 20,
            height: 20,
        };
        let start = j.token(1);
        let a = Rect {
            x: 15,
            y: 9,
            width: 3,
            height: 6,
        };
        j.record(a);
        assert_eq!(
            j.since(2, &start, region),
            Some(Difference::Changed(Rect {
                x: 15,
                y: 10,
                width: 3,
                height: 5
            }))
        );
        assert_eq!(
            j.since(
                2,
                &start,
                Rect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 15
                }
            ),
            Some(Difference::Same)
        );
        assert_eq!(Journal::new().since(1, &start, region), None);
        assert_eq!(j.since(2, &j.token(3), region), None);
        for _ in 0..64 {
            j.record(a)
        }
        assert_eq!(j.since(66, &start, region), None);
        assert_eq!(j.deltas.len(), 64);
        assert_eq!(
            a.padded(usize::MAX, (40, 50)),
            Some(Rect {
                x: 0,
                y: 0,
                width: 40,
                height: 50
            })
        );
    }
}
