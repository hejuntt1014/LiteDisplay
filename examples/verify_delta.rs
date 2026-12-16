//! Verify a live synthetic canvas after sparse edits and deliberately missed frames.
mod support;
use litedisplay::*;
use std::{
    thread::sleep,
    time::{Duration, Instant},
};
use support::*;
use windows::Win32::{Foundation::RECT, UI::HiDpi::*};
fn paint(win: &Window, expected: &mut [u8], w: usize, h: usize, seed: usize) {
    let x = (seed * 31337 + 53) % (w - 89);
    let y = (seed * 7919 + 61) % (h - 55);
    let width = 3 + (seed * 269 % 85);
    let height = 1 + (seed * 23 % 53);
    let color = ((seed * 433123 + 0x534218) & 0xffffff) as u32;
    win.draw(
        color,
        RECT {
            left: 64 + x as i32,
            top: 64 + y as i32,
            right: 64 + (x + width) as i32,
            bottom: 64 + (y + height) as i32,
        },
    );
    let rgb = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
    for yy in y..y + height {
        for p in expected[(yy * w + x) * 3..(yy * w + x + width) * 3].chunks_exact_mut(3) {
            p.copy_from_slice(&rgb)
        }
    }
}
fn verify(f: &Frame, expected: &[u8], w: usize, h: usize) -> bool {
    let stride = f.size().0;
    if stride < w + 64 || f.size().1 < h + 64 {
        return false;
    }
    for y in 0..h {
        let off = ((y + 64) * stride + 64) * 4;
        if !f.bgra()[off..off + w * 4]
            .chunks_exact(4)
            .zip(expected[y * w * 3..(y + 1) * w * 3].chunks_exact(3))
            .all(|(a, b)| a[..3] == *b)
        {
            return false;
        }
    }
    true
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--lab") {
        return Err("--lab [mode] [rounds]".into());
    }
    let mode = args.next().unwrap_or("0".into()).parse()?;
    let count: usize = args.next().unwrap_or("300".into()).parse()?;
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let start = Instant::now();
    let (lease, s) = Lease::extended(Mode::at(mode)?, Duration::from_secs(6))?;
    println!(
        "actual={}x{}@{} dpi={} mode={mode}",
        s.width, s.height, s.hz, s.dpi
    );
    let win = Window::new(&s)?;
    let w = (s.width as usize - 128).min(1024);
    let h = (s.height as usize - 160).min(512);
    let mut expected = vec![0; w * h * 3];
    let mut reader = Reader::new(lease.source());
    sleep(Duration::from_millis(800));
    let mut seed = 0;
    for round in 0..=count {
        if round == 0 || round % 100 == 0 {
            expected.fill(0);
            win.draw(
                0,
                RECT {
                    left: 0,
                    top: 0,
                    right: s.width as i32,
                    bottom: s.height as i32,
                },
            );
        }
        for _ in 0..if round % 11 == 0 { 5 } else { 1 } {
            seed += 1;
            paint(&win, &mut expected, w, h, seed);
            if round % 11 == 0 {
                sleep(Duration::from_millis(37))
            }
        }
        let tick = Instant::now();
        loop {
            reader.poll(120)?;
            if let Some(f) = reader.latest()
                && verify(f, &expected, w, h)
            {
                break;
            }
            if tick.elapsed() > Duration::from_secs(5) {
                return Err(format!(
                    "mismatch round={round} seq={} driver_seq={} missed={}",
                    reader.sequence(),
                    reader.source().sequence,
                    reader.source().missed
                )
                .into());
            }
        }
        if round % 200 == 0 || round == count {
            let v = reader.source();
            println!(
                "mode={mode} round={round} size={}x{} area={w}x{h} elapsed_ms={} seq={} direct={} patches={} missed={} bytes={} backend={}",
                s.width,
                s.height,
                start.elapsed().as_millis(),
                reader.sequence(),
                v.sequence,
                v.partial,
                v.missed,
                v.transferred,
                v.backend
            );
        }
    }
    drop(win);
    reader.into_source().lease.detach()?;
    Ok(())
}
