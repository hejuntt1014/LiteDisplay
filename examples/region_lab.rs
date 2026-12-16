mod support;
use litedisplay::*;
use std::{
    thread::sleep,
    time::{Duration, Instant},
};
use support::*;
use windows::Win32::{Foundation::RECT, UI::HiDpi::*};
fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() != Some("--lab") {
        return Err("--lab required".into());
    }
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let (lease, screen) = Lease::extended(Mode::default(), Duration::from_secs(7))?;
    let window = Window::new(&screen)?;
    let rect = Rect {
        x: 109,
        y: 95,
        width: 131,
        height: 57,
    };
    let area = RECT {
        left: 109,
        top: 95,
        right: 240,
        bottom: 152,
    };
    let other = RECT {
        left: 700,
        top: 500,
        right: 920,
        bottom: 620,
    };
    let mut reader = Reader::new(lease.region(rect)?);
    sleep(Duration::from_millis(2700));
    for n in 0..100u32 {
        let color = n * 110871 + 0x112233;
        let now = Instant::now();
        loop {
            window.draw(color, area);
            reader.poll(100)?;
            if let Some(f) = reader.latest() {
                assert_eq!(f.size(), (131, 57));
                let bgr = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
                if f.bgra().chunks_exact(4).all(|p| p[..3] == bgr) {
                    break;
                }
            }
            if now.elapsed() > Duration::from_secs(5) {
                return Err("ROI mismatch".into());
            }
        }
        let rev = reader.token().unwrap();
        window.draw(color ^ 0xffffff, other);
        reader.poll(75)?;
        assert_eq!(reader.token().unwrap(), rev)
    }
    let stream = reader.source().stream();
    assert_eq!(stream.transferred, reader.sequence() * 131 * 57 * 4);
    println!(
        "PASS roi=131x57 actions=100 received={} skipped={} bytes={} device={:?}",
        reader.sequence(),
        reader.source().skipped(),
        stream.transferred,
        stream.adapter()
    );
    drop(window);
    reader.into_source().into_lease().detach()?;
    Ok(())
}
