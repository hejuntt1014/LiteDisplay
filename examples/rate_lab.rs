mod support;
use litedisplay::*;
use std::time::{Duration, Instant};
use support::*;
use windows::Win32::{Foundation::RECT, UI::HiDpi::*};
fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() != Some("--lab") {
        return Err("--lab required".into());
    }
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let timeout = Duration::from_secs(6);
    let mut w = WorkScreen::open(Mode::default(), timeout)?;
    let uid = w.screen().id.clone();
    let win = Window::new(w.screen())?;
    let fill = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    win.draw(0x554433, fill);
    let mut pacer = Adaptive::new(true);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        win.draw(
            if w.reader().sequence().is_multiple_of(2) {
                0x654822
            } else {
                0x143619
            },
            RECT {
                left: 120,
                top: 120,
                right: 350,
                bottom: 250,
            },
        );
        if pacer.next(&mut w, Duration::from_millis(130))?
            && pacer.current().activity == Activity::Motion
        {
            break;
        }
    }
    println!("moving={:?}", pacer.current());
    if pacer.current().activity != Activity::Motion {
        return Err("no motion".into());
    }
    pacer.visible(false);
    if pacer.next(&mut w, Duration::ZERO)? {
        return Err("hidden preview polled".into());
    }
    std::thread::sleep(Duration::from_millis(8500));
    println!("hidden={:?}", pacer.current());
    if !pacer.apply_refresh(&mut w, timeout)? || w.screen().hz != 30. {
        return Err("not 30 Hz".into());
    }
    println!(
        "idle_hz={} id_unchanged={}",
        w.screen().hz,
        w.screen().id == uid
    );
    std::thread::sleep(Duration::from_millis(5100));
    pacer.visible(true);
    if !pacer.apply_refresh(&mut w, timeout)? || w.screen().hz != 60. || w.screen().id != uid {
        return Err("refresh restore failed".into());
    }
    println!("active_hz={} id_unchanged=true", w.screen().hz);
    drop(win);
    w.close()?;
    Ok(())
}
