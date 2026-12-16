//! A real GDI caret blinking independently of the observation thread.
mod support;
use litedisplay::*;
use std::{
    sync::mpsc,
    thread::{self, sleep},
    time::Duration,
};
use support::*;
use windows::Win32::{Foundation::RECT, UI::HiDpi::*};
fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() != Some("--lab") {
        return Err("--lab required".into());
    }
    let _activity = DisplayActivity::begin()?;
    let (lease, s) = Lease::extended(Mode::default(), Duration::from_secs(7))?;
    let mut r = Reader::new(lease.source());
    let (tx, rx) = mpsc::channel::<u8>();
    let (first, ready) = mpsc::channel::<()>();
    let worker = thread::spawn(move || {
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let w = Window::new(&s).unwrap();
        let mut i = 0;
        loop {
            if i < 30 {
                w.draw(
                    0x302010,
                    RECT {
                        left: 0,
                        top: 0,
                        right: s.width as i32,
                        bottom: s.height as i32,
                    },
                )
            }
            w.draw(
                if i % 2 == 0 { 0xa0c0ff } else { 0x302010 },
                RECT {
                    left: 100,
                    top: 100,
                    right: 102,
                    bottom: 112,
                },
            );
            i += 1;
            if i == 36 {
                first.send(()).unwrap()
            }
            match rx.recv_timeout(Duration::from_millis(95)) {
                Ok(1) => {
                    sleep(Duration::from_millis(120));
                    w.draw(
                        0x319944,
                        RECT {
                            left: 196,
                            top: 196,
                            right: 228,
                            bottom: 228,
                        },
                    )
                }
                Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => (),
            }
        }
    });
    ready.recv_timeout(Duration::from_secs(10))?;
    r.poll(1000)?;
    let roi = Rect {
        x: 80,
        y: 80,
        width: 320,
        height: 240,
    };
    let t = r.token().ok_or("no baseline")?;
    let exact = r.watch(
        roi,
        Watch {
            quiet_ms: 350,
            ..Default::default()
        },
        Duration::from_millis(1100),
    )?;
    println!("strict {exact:?}");
    if exact.outcome != WatchOutcome::Timeout {
        return Err("blinking region incorrectly quiet".into());
    }
    let excluded = Rect {
        x: 99,
        y: 99,
        width: 5,
        height: 15,
    };
    let cfg = Watch {
        ignore: vec![excluded],
        quiet_ms: 320,
        ..Default::default()
    };
    let masked = r.watch(roi, cfg.clone(), Duration::from_secs(2))?;
    println!("masked {masked:?}");
    assert_eq!(masked.outcome, WatchOutcome::Quiet);
    let learned = r.watch(
        roi,
        Watch {
            learn_animation: true,
            quiet_ms: 350,
            ..Default::default()
        },
        Duration::from_secs(4),
    )?;
    println!("learned {learned:?}");
    assert_eq!(learned.outcome, WatchOutcome::Quiet);
    assert!(learned.animated_tiles > 0);
    assert_ne!(r.since(&t, roi), Difference::Same);
    tx.send(1)?;
    let app = r.watch(
        roi,
        Watch {
            require_change: true,
            ..cfg
        },
        Duration::from_secs(2),
    )?;
    println!("application {app:?}");
    assert_eq!(app.outcome, WatchOutcome::Quiet);
    assert!(app.peak_changed >= 1024);
    tx.send(0)?;
    worker.join().unwrap();
    r.into_source().lease.detach()?;
    Ok(())
}
