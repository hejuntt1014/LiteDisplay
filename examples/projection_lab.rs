//! Compare full readback plus CPU crop with a D3D11 compute crop, on one snapshot.
mod support;
use litedisplay::*;
use std::time::{Duration, Instant};
use support::*;
use windows::Win32::{Foundation::RECT, UI::HiDpi::*};
fn p95(v: &[u64]) -> u64 {
    v[(v.len() * 95).div_ceil(100) - 1]
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--lab") {
        return Err("--lab MODE [samples]".into());
    }
    let _visible = DisplayActivity::begin()?;
    let mode: Mode = args.next().unwrap_or("0".into()).parse()?;
    let count: usize = args.next().unwrap_or("100".into()).parse()?;
    if !(10..=1000).contains(&count) {
        return Err("10..1000 samples".into());
    }
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let (lease, screen) = Lease::extended(mode, Duration::from_secs(8))?;
    let win = Window::new(&screen)?;
    let (w, h) = screen.size();
    let mut gpu = lease.textures();
    let mut scaled = Vec::with_capacity(count);
    let mut full = Vec::with_capacity(count);
    let mut preview = Vec::new();
    let rect = Rect {
        x: 16,
        y: 12,
        width: w - 32,
        height: h - 24,
    };
    let view = View::fit(rect, 480, 270).ok_or("invalid dimensions")?;
    std::thread::sleep(Duration::from_millis(2500));
    for i in 0..=count {
        let c = 0x134520 + i as u32 * 3491;
        let area = RECT {
            left: 0,
            top: 0,
            right: w as i32,
            bottom: h as i32,
        };
        win.draw(c, area);
        if !gpu.poll(Duration::from_secs(2))? {
            return Err("no publication".into());
        }
        let mut projected = None;
        for stage in 0..2 {
            let time = Instant::now();
            if (i + stage) % 2 == 0 {
                let pixels = gpu.readback()?.ok_or("missing surface")?;
                pixels.preview_into(view, &mut preview)?;
                if i != 0 {
                    full.push(time.elapsed().as_micros() as u64)
                }
            } else {
                projected = Some(gpu.project_readback(view)?);
                if i != 0 {
                    scaled.push(time.elapsed().as_micros() as u64)
                }
            }
        }
        if preview != projected.unwrap().bgra() {
            return Err("crop pixel mismatch".into());
        }
    }
    scaled.sort_unstable();
    full.sort_unstable();
    println!(
        "PASS source={}x{} target={}x{} samples={} shader_p50_us={} shader_p95_us={} cpu_p50_us={} cpu_p95_us={} readback_bytes={} projected_bytes={} device={:?}",
        w,
        h,
        view.width,
        view.height,
        count,
        scaled[count / 2],
        p95(&scaled),
        full[count / 2],
        p95(&full),
        w * h * 4,
        view.width * view.height * 4,
        gpu.adapter()
    );
    drop(win);
    gpu.into_lease().detach()?;
    Ok(())
}
