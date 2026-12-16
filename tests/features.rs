use litedisplay::*;
use std::collections::VecDeque;
use std::time::{Duration, Instant};
fn square(w: usize, h: usize, v: u8) -> Frame {
    Frame::new(w, h, vec![v; w * h * 4]).unwrap()
}
fn point(x: usize, y: usize, c: u8) -> (Rect, Frame) {
    (
        Rect {
            x,
            y,
            width: 1,
            height: 1,
        },
        square(1, 1, c),
    )
}
struct Script(VecDeque<Update>);
impl Source for Script {
    fn next(&mut self, _: u32) -> windows::core::Result<Option<Frame>> {
        unreachable!()
    }
    fn update(&mut self, _: u32, _: bool) -> windows::core::Result<Option<Update>> {
        Ok(self.0.pop_front())
    }
}
#[test]
fn sparse_delivery_covers_only_the_edits() {
    let mut r = Reader::new(Script(VecDeque::from([
        Update::Full(square(1024, 500, 0)),
        Update::Tiles(vec![point(3, 9, 255), point(1000, 487, 192)]),
    ])));
    let full = r.poll(0).unwrap().unwrap();
    let baseline = r.token().unwrap();
    r.poll(0).unwrap();
    let plan = r.tiles(full, Some(&baseline), 2, 12).unwrap();
    assert_eq!(plan.delivery, Delivery::Patch);
    assert_eq!(plan.parts.len(), 2);
    assert_eq!(
        plan.parts.iter().map(|r| r.width * r.height).sum::<usize>(),
        50
    );
    assert_eq!(
        r.tiles(full, Some(&baseline), 2, 1).unwrap().delivery,
        Delivery::Baseline
    );
    assert_eq!(
        r.since(
            &baseline,
            Rect {
                x: 300,
                y: 50,
                width: 400,
                height: 350
            }
        ),
        Difference::Same
    );
    assert_eq!(
        r.tiles(full, Some(&plan.token), 0, 12).unwrap().delivery,
        Delivery::Unchanged
    )
}
#[test]
fn invalid_atlas_rejects_whole_batch() {
    let mut r = Reader::new(Script(VecDeque::from([
        Update::Full(square(16, 16, 0)),
        Update::Tiles(vec![point(1, 1, 255), point(16, 0, 12)]),
    ])));
    r.poll(0).unwrap();
    assert!(r.poll(0).is_err());
    assert!(r.latest().is_none())
}
#[test]
fn every_pixel_roundtrip_with_skipped_consumers() {
    let (w, h) = (263, 159);
    let mut truth = vec![0; w * h * 4];
    let mut a = truth.clone();
    let mut b = truth.clone();
    let mut frames = VecDeque::from([Update::Full(square(w, h, 0))]);
    let mut histories = Vec::new();
    for step in 0..130 {
        for n in 1..=3 {
            let x = (step * 7919 + n * 123) % w;
            let y = (step * 6547 + n * 231) % h;
            let i = (w * y + x) * 4;
            truth[i..i + 4].fill((step + n) as u8);
        }
        histories.push(truth.clone());
        frames.push_back(Update::Full(Frame::new(w, h, truth.clone()).unwrap()))
    }
    let mut r = Reader::new(Script(frames));
    let region = r.poll(0).unwrap().unwrap();
    let mut fast = r.token();
    let mut slow = fast.clone();
    for (i, expected) in histories.iter().enumerate() {
        r.poll(0).unwrap();
        for (cursor, image, frequency) in [(&mut fast, &mut a, 2), (&mut slow, &mut b, 65)] {
            if (i + 1) % frequency != 0 {
                continue;
            }
            let plan = r.tiles(region, cursor.as_ref(), 0, 32).unwrap();
            if frequency == 65 {
                assert_eq!(plan.delivery, Delivery::Baseline)
            }
            for v in plan.parts {
                let mut tile = vec![];
                r.latest().unwrap().preview_into(v, &mut tile).unwrap();
                for (y, row) in tile.chunks_exact(4 * v.width).enumerate() {
                    let j = ((v.region.y + y) * w + v.region.x) * 4;
                    image[j..j + row.len()].copy_from_slice(row)
                }
            }
            assert_eq!(image, expected);
            *cursor = Some(plan.token);
        }
    }
}
#[test]
fn change_threshold_resists_slow_drift() {
    let t = Instant::now();
    let f = square(10, 10, 0);
    let cfg = Watch {
        max_changed_bp: 200,
        tolerance: 2,
        quiet_ms: 80,
        require_change: true,
        ..Default::default()
    };
    let mut watch = Stability::new(&f, f.full(), cfg, t).unwrap();
    let mut bytes = vec![0; 400];
    for i in 0..3 {
        bytes[i * 4] = 42;
        watch
            .sample(
                &Frame::new(10, 10, bytes.clone()).unwrap(),
                t + Duration::from_millis((i * 20) as u64),
            )
            .unwrap();
        assert_eq!(watch.report(t + Duration::from_millis(60)).changed, i == 2);
    }
    let r = watch.report(t + Duration::from_millis(130));
    assert_eq!(r.peak_changed, 3);
    assert_eq!(r.outcome, WatchOutcome::Quiet)
}
#[test]
fn learned_animation_does_not_hide_a_new_state() {
    let frame = square(160, 160, 0);
    let t = Instant::now();
    let mut watch = Stability::new(
        &frame,
        frame.full(),
        Watch {
            quiet_ms: 200,
            learn_animation: true,
            ..Default::default()
        },
        t,
    )
    .unwrap();
    let draw = |v| {
        let mut bytes = vec![0; 160 * 160 * 4];
        bytes[0] = v;
        Frame::new(160, 160, bytes).unwrap()
    };
    for i in 1..=11 {
        watch
            .sample(&draw((i % 2) as u8), t + Duration::from_millis(i * 100))
            .unwrap()
    }
    let r = watch.report(t + Duration::from_millis(1100));
    assert_eq!(r.animated_tiles, 1);
    assert_eq!(r.outcome, WatchOutcome::Quiet);
    watch
        .sample(&draw(77), t + Duration::from_millis(1200))
        .unwrap();
    let r = watch.report(t + Duration::from_millis(1200));
    assert_eq!(r.animated_tiles, 0);
    assert_eq!(r.outcome, WatchOutcome::Timeout)
}
#[test]
fn monitor_identity_and_sample_validation() {
    let mut s = Screen {
        id: "lab".into(),
        device: "test".into(),
        name: "".into(),
        x: 1200,
        y: 0,
        width: 1280,
        height: 720,
        dpi: 96,
        hz: 60.,
        rotation: 0,
        primary: false,
        mirrored: false,
        adapter: 42,
        target: 3,
        working_area: None,
    };
    let a = Trial {
        path: Transport::Shared,
        samples: 60,
        verified: 60,
        p50_us: 200,
        p95_us: 300,
        poll_us: 11,
        failures: 0,
    };
    let b = Trial {
        path: Transport::Dxgi,
        p50_us: 100,
        p95_us: 130,
        ..a.clone()
    };
    let mut profile = Profile::measured(&s, vec![a, b]);
    assert_eq!(profile.choose(&s), Transport::Dxgi);
    profile.trials[1].verified = 59;
    assert_eq!(profile.choose(&s), Transport::Auto);
    profile.trials[1].verified = 60;
    s.adapter = 99;
    assert_eq!(profile.choose(&s), Transport::Auto);
}
#[test]
fn unobservable_policies_are_rejected() {
    let f = square(80, 80, 0);
    for cfg in [
        Watch {
            ignore: vec![f.full()],
            ..Default::default()
        },
        Watch {
            max_changed_bp: 10000,
            ..Default::default()
        },
        Watch {
            tolerance: 255,
            ..Default::default()
        },
    ] {
        assert!(Stability::new(&f, f.full(), cfg, Instant::now()).is_err())
    }
}
