mod support;
use litedisplay::*;
use std::time::{Duration, Instant};
use support::*;
use windows::Win32::{Foundation::RECT, UI::HiDpi::*};
fn test<S: Source>(s: S, screen: &Screen, window: Window, start: Instant) -> Result<S> {
    let mut r = Reader::new(s);
    let mut times = vec![];
    let roi = Rect {
        x: 80,
        y: 80,
        width: 96,
        height: 64,
    };
    let mut first = false;
    for i in 0..11 {
        let color = if i % 2 == 0 { 0x3921d3 } else { 0x7bb023 };
        if i == 1 && std::env::args().any(|a| a == "--warm") {
            std::thread::sleep(Duration::from_millis(900));
            r.poll(100)?;
        }
        let tick = Instant::now();
        let mut dirty = None;
        loop {
            if tick.elapsed() > Duration::from_secs(3) {
                return Err(format!("pixel timeout {i}").into());
            }
            window.draw(
                color,
                if i == 0 {
                    RECT {
                        left: 0,
                        top: 0,
                        right: screen.width as i32,
                        bottom: screen.height as i32,
                    }
                } else {
                    RECT {
                        left: 80,
                        top: 80,
                        right: 176,
                        bottom: 144,
                    }
                },
            );
            match r.poll(50) {
                Ok(x) => {
                    if x.is_some() {
                        dirty = x
                    }
                }
                Err(e) if e.code().0 as u32 == 0x80070015 => {
                    std::thread::sleep(Duration::from_millis(30));
                    continue;
                }
                Err(e) => return Err(e.into()),
            }
            if let Some(f) = r.latest() {
                if !first {
                    println!(
                        "first_ms={} size={:?}",
                        start.elapsed().as_millis(),
                        f.size()
                    );
                    first = true
                }
                if f.size() != (screen.width as usize, screen.height as usize) {
                    return Err("size mismatch".into());
                }
                let rgb = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
                if (80..144).all(|y| {
                    (80..176).all(|x| {
                        let j = (y * f.size().0 + x) * 4;
                        f.bgra()[j..j + 3] == rgb
                    })
                }) {
                    if i == 0 {
                        println!("matched_ms={}", start.elapsed().as_millis());
                    }
                    if i == 1 {
                        println!("dirty={dirty:?}");
                        let buf = f.png(roi, 96)?;
                        let mut reader = png::Decoder::new(&buf[..]).read_info()?;
                        let mut decoded = vec![0; reader.output_buffer_size()];
                        reader.next_frame(&mut decoded)?;
                        assert!(decoded.chunks_exact(3).all(|p| p == [0x23, 0xb0, 0x7b]));
                    }
                    if i > 0 {
                        times.push(tick.elapsed().as_millis())
                    }
                    break;
                }
            }
        }
    }
    println!(
        "changes_ms={times:?} stable={} seq={}",
        r.wait_stable(Duration::from_millis(300), Duration::from_secs(3))?,
        r.sequence()
    );
    if std::env::args().any(|a| a == "--bench") {
        for width in [0, 320, 1280] {
            let clock = Instant::now();
            let mut n = 0;
            println!("phase={} elapsed_ms={}", width, start.elapsed().as_millis());
            while clock.elapsed() < Duration::from_secs(5) {
                if width > 0 {
                    let color = if n % 2 == 0 { 0x114488 } else { 0xeecc99 };
                    window.draw(
                        color,
                        RECT {
                            left: 80,
                            top: 80,
                            right: 176,
                            bottom: 144,
                        },
                    );
                    r.poll(100)?;
                    let f = r.latest().ok_or("no frame")?;
                    std::hint::black_box(f.png(f.full(), width)?);
                    n += 1;
                }
                std::thread::sleep(Duration::from_millis(150))
            }
            println!("phase={width} requests={n} seq={}", r.sequence())
        }
    }
    Ok(r.into_source())
}
fn main() -> Result<()> {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let cmd = std::env::args().nth(1).ok_or("gpu | cpu | vdd")?;
    if !matches!(cmd.as_str(), "gpu" | "cpu" | "vdd") {
        return Err("unknown transport".into());
    }
    let start = Instant::now();
    if cmd == "vdd" {
        let screen = screens()?
            .into_iter()
            .find(|s| s.name == "VDD by MTT" && !s.primary && !s.mirrored)
            .ok_or("no VDD")?;
        let w = Window::new(&screen)?;
        let d = displays()?
            .into_iter()
            .find(|d| d.id.eq_ignore_ascii_case(&screen.id))
            .ok_or("not in DXGI")?;
        test(d.open()?, &screen, w, start)?;
    } else {
        let (l, screen) = Lease::extended(Mode::at(1)?, Duration::from_secs(6))?;
        let mut src = l.source();
        src.gpu = cmd == "gpu";
        println!("arrival_ms={} {:?}", start.elapsed().as_millis(), screen);
        let w = Window::new(&screen)?;
        let src = test(src, &screen, w, start)?;
        println!(
            "transport={} error={:?} frame={} qpc={}",
            src.backend, src.gpu_error, src.sequence, src.qpc
        );
        println!("render={:?}", src.adapter());
        src.lease.detach()?;
    }
    Ok(())
}
