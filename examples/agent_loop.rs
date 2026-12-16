//! Small in-process example. Only a synthetic window in a disposable guest.
mod support;
use litedisplay::*;
use std::time::Duration;
use support::*;
use windows::Win32::{Foundation::RECT, UI::HiDpi::*};
const ROI: Rect = Rect {
    x: 96,
    y: 96,
    width: 128,
    height: 64,
};
fn matches(f: &Frame, rgb: [u8; 3]) -> bool {
    (ROI.y..ROI.y + ROI.height).all(|y| {
        let i = (y * f.size().0 + ROI.x) * 4;
        f.bgra()[i..i + ROI.width * 4]
            .chunks_exact(4)
            .all(|b| b[..3] == [rgb[2], rgb[1], rgb[0]])
    })
}
fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() != Some("--lab") {
        return Err("requires --lab in an isolated VM".into());
    }
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let limit = Duration::from_secs(7);
    let mut work = WorkScreen::open(Mode::default(), limit)?;
    let window = Window::new(work.screen())?;
    let area = RECT {
        left: 96,
        top: 96,
        right: 224,
        bottom: 160,
    };
    window.draw(0x254568, area);
    let before = work.wait_for(limit, |f| matches(f, [0x68, 0x45, 0x25]))?;
    let view = View::fit(ROI, 64, 32).unwrap();
    let position = view.desktop(work.screen(), 32, 16).ok_or("invalid point")?;
    work.validate(&before, ROI)?;
    // An application would verify its window and perform the intended action here.
    window.draw(0x915213, area);
    work.after_change(&before, ROI, Duration::from_millis(150), limit)?;
    work.wait_for(limit, |f| matches(f, [0x13, 0x52, 0x91]))?;
    let r = work.reader();
    let frame = r.latest().unwrap();
    let plan = r.observe(frame.full(), Some(&before), 20, 0)?;
    let changed = plan.view.ok_or("missing changed region")?;
    let bytes = frame.encode_png(changed)?;
    println!(
        "desktop_point={position:?} delivery={:?} region={:?} bytes={}",
        plan.delivery,
        changed.region,
        bytes.len()
    );
    if work.validate(&before, ROI).is_ok() {
        return Err("stale coordinates accepted".into());
    }
    drop(window);
    work.close()?;
    Ok(())
}
