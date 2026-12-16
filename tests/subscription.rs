//! Test transport invariants independently of driver availability.
use litedisplay::*;
use std::collections::VecDeque;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::core::{Error, Result};

struct Script {
    epoch: u64,
    steps: VecDeque<Result<Option<(u64, Update)>>>,
}
impl Source for Script {
    fn next(&mut self, _: u32) -> Result<Option<Frame>> {
        unreachable!("incremental reader only")
    }
    fn generation(&self) -> Option<u64> {
        Some(self.epoch)
    }
    fn update(&mut self, _: u32, _: bool) -> Result<Option<Update>> {
        let Some((epoch, u)) = self.steps.pop_front().unwrap()? else {
            return Ok(None);
        };
        self.epoch = epoch;
        Ok(Some(u))
    }
}
fn full(epoch: u64) -> Result<Option<(u64, Update)>> {
    Ok(Some((
        epoch,
        Update::Full(Frame::new(32, 16, vec![0; 32 * 16 * 4]).unwrap()),
    )))
}
fn patch(x: usize, y: usize, value: u8) -> Result<Option<(u64, Update)>> {
    Ok(Some((
        1,
        Update::Patch {
            area: Rect {
                x,
                y,
                width: 1,
                height: 1,
            },
            pixels: Frame::new(1, 1, vec![value; 4]).unwrap(),
        },
    )))
}
fn reader(steps: Vec<Result<Option<(u64, Update)>>>) -> Reader<Script> {
    Reader::new(Script {
        epoch: 1,
        steps: steps.into(),
    })
}
#[test]
fn reflow_or_recovery_invalidates_even_identical_pixels() {
    let mut r = reader(vec![full(1), Ok(None), full(2), full(2), full(2)]);
    r.poll(0).unwrap();
    let area = r.latest().unwrap().full();
    let first = r.token().unwrap();
    assert_eq!(r.poll(0).unwrap(), None);
    assert_eq!(r.since(&first, area), Difference::Same);
    assert_eq!(r.poll(0).unwrap(), Some(area));
    assert_eq!(r.since(&first, area), Difference::Resync);
    let second = r.token().unwrap();
    r.poll(0).unwrap();
    assert_eq!(r.token(), Some(second.clone()));
    r.invalidate();
    assert!(r.latest().is_none());
    r.poll(0).unwrap();
    assert_eq!(r.since(&second, area), Difference::Resync);
}
#[test]
fn failure_never_replays_an_old_image() {
    let mut r = reader(vec![
        full(1),
        Err(Error::from(E_ACCESSDENIED)),
        Ok(None),
        full(1),
    ]);
    r.poll(0).unwrap();
    let t = r.token().unwrap();
    assert_eq!(r.poll(0).unwrap_err().code(), E_ACCESSDENIED);
    assert!(r.timestamp_us().is_none());
    assert!(r.token().is_none());
    r.poll(0).unwrap();
    assert!(r.latest().is_none());
    let area = r.poll(0).unwrap().unwrap();
    assert_eq!(r.since(&t, area), Difference::Resync)
}
#[test]
fn independent_consumers_preserve_changes_even_when_pixels_revert() {
    let mut r = reader(vec![
        full(1),
        patch(2, 4, 41),
        patch(25, 11, 121),
        patch(2, 4, 0),
    ]);
    r.poll(0).unwrap();
    let full = r.latest().unwrap().full();
    let slow = r.token().unwrap();
    r.poll(0).unwrap();
    let fast = r.token().unwrap();
    r.poll(0).unwrap();
    r.poll(0).unwrap();
    let a = Rect {
        x: 2,
        y: 4,
        width: 1,
        height: 1,
    };
    assert_eq!(r.since(&slow, a), Difference::Changed(a));
    assert_eq!(
        r.since(&fast, full),
        Difference::Changed(Rect {
            x: 2,
            y: 4,
            width: 24,
            height: 8
        })
    );
    assert_eq!(
        r.since(
            &fast,
            Rect {
                x: 10,
                y: 4,
                width: 3,
                height: 4
            }
        ),
        Difference::Same
    );
    let slow_plan = r.observe(full, Some(&slow), 0, 0).unwrap();
    assert_eq!(slow_plan.delivery, Delivery::Patch);
    assert_eq!(slow_plan.view.unwrap().region.width, 24)
}
#[test]
fn malformed_patch_clears_cache_instead_of_panicking() {
    let mut r = reader(vec![full(1), patch(usize::MAX, 0, 13)]);
    r.poll(0).unwrap();
    assert!(r.poll(0).is_err());
    assert!(r.latest().is_none());
}
#[test]
fn expired_baseline_demands_full_refresh() {
    let mut scripted = vec![full(1)];
    scripted.extend((1..=65).map(|i| patch(5, 6, i)));
    let mut r = reader(scripted);
    let area = r.poll(0).unwrap().unwrap();
    let old = r.token().unwrap();
    for _ in 0..65 {
        r.poll(0).unwrap();
    }
    let plan = r.observe(area, Some(&old), 1, 0).unwrap();
    assert_eq!(plan.delivery, Delivery::Baseline);
    assert_eq!(plan.view.unwrap().region, area)
}
