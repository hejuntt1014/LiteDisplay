//! Focused release checks, no input automation or capture of primary outputs.
mod support;
use litedisplay::*;
use std::time::{Duration, Instant};
use support::*;
use windows::Win32::{
    Foundation::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() != Some("--lab") {
        return Err("requires --lab in an isolated VM".into());
    }
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _active = DisplayActivity::begin()?;
    let before = screens()?;
    let timeout = Duration::from_secs(7);
    let caps = Lease::capabilities()?;
    assert_eq!((caps.major, caps.slots, caps.custom), (1, 4, 8));
    let pool = Budget::new(Limits {
        slots: 1,
        total_pixels: 1920 * 1080,
        history_bytes: 256 * 1024,
    });
    let t = Instant::now();
    let warm = pool.prewarm("1728x972".parse()?, 256 * 1024, timeout)?;
    let warm_ms = t.elapsed().as_millis();
    if pool.prewarm(Mode::default(), 0, timeout).is_ok() {
        return Err("budget failure".into());
    }
    let window = Window::new(warm.screen())?;
    let t = Instant::now();
    let mut task = warm.claim(Duration::from_secs(20))?;
    let claim_ms = t.elapsed().as_millis();
    let fill = RECT {
        left: 0,
        top: 0,
        right: 1728,
        bottom: 972,
    };
    for color in [0u32, 0x004400, 0x0044ee] {
        let t = Instant::now();
        loop {
            window.draw(color, fill);
            let h = task.refresh(Duration::from_millis(100))?;
            let f = task.work().reader().latest().unwrap();
            let pix = &f.bgra()[((450 * 1728 + 512) * 4)..][..3];
            if pix == [(color >> 16) as u8, (color >> 8) as u8, color as u8]
                && (color != 0 || h.near_black)
            {
                break;
            }
            if t.elapsed() > timeout {
                return Err("unmatched color or black-frame check".into());
            }
        }
        let view = View::fit(task.work().reader().latest().unwrap().full(), 160, 100).unwrap();
        task.remember(view)?;
    }
    assert_eq!(task.history().len(), 3);
    println!(
        "warm_ms={warm_ms} claim_ms={claim_ms} snapshots={} used={} black=true",
        task.history().len(),
        task.history_bytes()
    );
    task.clear();
    assert!(task.history().is_empty());
    drop(window);
    task.close()?;
    assert_eq!(pool.usage(), Usage::default());
    let extras = [Mode::new(1536, 864, 60), Mode::new(1440, 960, 75)];
    let mut w = WorkScreen::with_modes(Mode::new(1728, 972, 60), &extras, timeout)?;
    let slot = w.reader().source().lease.target()?;
    for mode in extras {
        w.resize(mode, timeout)?;
        assert_eq!(slot, w.reader().source().lease.target()?);
        assert_eq!(
            w.reader().latest().unwrap().size(),
            (mode.width as usize, mode.height as usize)
        );
    }
    if w.resize(Mode::new(1776, 996, 60), timeout).is_ok() {
        return Err("unadvertised mode accepted".into());
    }
    let win = Window::new(w.screen())?;
    let hwnd = win.0.0 as usize;
    let tracked = ClientWindow::bind(hwnd, std::process::id())?;
    assert!(ClientWindow::bind(hwnd, 0).is_err());
    let mut previous = None;
    for x in [90, 330] {
        unsafe {
            SetWindowPos(
                win.0,
                None,
                w.screen().x + x,
                w.screen().y + 130,
                550,
                320,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )?
        }
        if let Some(old) = &previous {
            assert!(tracked.validate(&mut w, old).is_err());
        }
        let start = Instant::now();
        loop {
            win.draw(0x117799, fill);
            let img = tracked.snapshot(&mut w, 275)?;
            let mut dec = png::Decoder::new(&img.png[..]).read_info()?;
            let mut rgb = vec![0; dec.output_buffer_size()];
            dec.next_frame(&mut rgb)?;
            if img.area.x == x as usize
                && img.area.width == 550
                && rgb.chunks_exact(3).all(|p| p == [153, 119, 17])
            {
                previous = Some(img);
                break;
            }
            if start.elapsed() > timeout {
                return Err("window crop mismatch".into());
            }
            std::thread::sleep(Duration::from_millis(40))
        }
    }
    drop(win);
    assert!(tracked.area(w.screen()).is_err());
    w.close()?;
    std::thread::sleep(Duration::from_millis(700));
    let after = screens()?;
    if !before.iter().all(|s| {
        after
            .iter()
            .any(|x| x.same_surface(s) && x.x == s.x && x.y == s.y)
    }) || after.len() != before.len()
    {
        return Err("topology changed".into());
    }
    println!(
        "PASS capabilities, custom modes, admission, history, health, client tracking, stale guards and topology"
    );
    Ok(())
}
