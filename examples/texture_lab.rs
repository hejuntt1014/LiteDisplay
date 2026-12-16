//! Verify the GPU-only path separately from the normal CPU reader.
mod support;
use litedisplay::*;
use std::time::{Duration, Instant};
use support::*;
use windows::Win32::{Foundation::RECT, Graphics::Direct3D11::*, UI::HiDpi::*};
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--lab") {
        return Err("--lab MODE [rounds]".into());
    }
    let mode = args.next().unwrap_or("0".into()).parse()?;
    let count: usize = args.next().unwrap_or("240".into()).parse()?;
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let (lease, screen) = Lease::extended(mode, Duration::from_secs(7))?;
    let win = Window::new(&screen)?;
    let mut gpu = lease.textures();
    let mut rectangles = 0;
    let mut checks = 0;
    let mut last = 0;
    let mut bound = None;
    let mut total = 0;
    let start = Instant::now();
    for n in 0..=count {
        let color = 0x113345 + ((n as u32 * 7127) % 0xba0000);
        let block = if n == 0 {
            RECT {
                left: 0,
                top: 0,
                right: screen.width as i32,
                bottom: screen.height as i32,
            }
        } else {
            RECT {
                left: 110,
                top: 90,
                right: 200,
                bottom: 161,
            }
        };
        let check = n % 10 == 0 || n == count;
        let t = Instant::now();
        loop {
            if t.elapsed() > Duration::from_secs(8) {
                return Err(format!("timeout at {n}").into());
            }
            win.draw(color, block);
            if !gpu.poll(Duration::from_millis(100))? {
                continue;
            }
            let f = gpu.latest().ok_or("missing texture")?;
            if f.size != screen.size() || f.sequence <= last {
                return Err("invalid metadata".into());
            }
            last = f.sequence;
            total += 1;
            if f.transferred_region.width < screen.width as usize {
                rectangles += 1
            }
            if bound.is_none() {
                let mut srv: Option<ID3D11ShaderResourceView> = None;
                unsafe {
                    f.device
                        .CreateShaderResourceView(f.texture, None, Some(&mut srv))?;
                }
                bound = srv;
            }
            if !check {
                break;
            }
            let pixels = gpu.readback()?.ok_or("missing readback")?;
            let sub = Rect {
                x: 13,
                y: 37,
                width: screen.width as usize - 65,
                height: screen.height as usize - 53,
            };
            let view = View::fit(sub, 371, 253).unwrap();
            let projected = gpu.project_readback(view)?;
            let mut reference = Vec::new();
            pixels.preview_into(view, &mut reference)?;
            if projected.bgra() != reference {
                return Err("GPU preview differs from CPU".into());
            }
            let expected = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
            if (90..161).all(|y| {
                let i = (y * pixels.size().0 + 110) * 4;
                pixels.bgra()[i..i + 90 * 4]
                    .chunks_exact(4)
                    .all(|p| p[..3] == expected)
            }) {
                checks += 1;
                break;
            }
        }
    }
    println!(
        "mode={mode:?} render={:?} samples={total} partial={rectangles} checked={checks} shader_view={} projected=true last={last} elapsed_ms={}",
        gpu.adapter(),
        bound.is_some(),
        start.elapsed().as_millis()
    );
    drop(bound);
    drop(win);
    gpu.into_lease().detach()?;
    Ok(())
}
