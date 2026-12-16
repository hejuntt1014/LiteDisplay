//! Single-reader workload with two independently paced consumers.
mod support;
use litedisplay::*;
use std::thread::sleep;
use std::time::{Duration, Instant};
use support::*;
use windows::Win32::{Foundation::RECT, UI::HiDpi::*};
const ROI: Rect = Rect {
    x: 84,
    y: 94,
    width: 124,
    height: 62,
};
const BLOCK: RECT = RECT {
    left: 84,
    top: 94,
    right: 208,
    bottom: 156,
};

fn correct(f: &Frame, color: u32) -> bool {
    correct_at(f, color, ROI)
}
fn correct_at(f: &Frame, color: u32, roi: Rect) -> bool {
    let bgr = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
    (roi.y..roi.y + roi.height).all(|y| {
        let off = (y * f.size().0 + roi.x) * 4;
        f.bgra()[off..off + roi.width * 4]
            .chunks_exact(4)
            .all(|p| p[..3] == bgr)
    })
}
fn apply(pixels: &mut [u8], stride: usize, region: Rect, png: &[u8]) -> Result<()> {
    let mut d = png::Decoder::new(png).read_info()?;
    let mut data = vec![0; d.output_buffer_size()];
    let info = d.next_frame(&mut data)?;
    if (info.width as usize, info.height as usize) != (region.width, region.height) {
        return Err("unexpected PNG size".into());
    }
    for (y, src) in data.chunks_exact(region.width * 3).enumerate() {
        let i = ((region.y + y) * stride + region.x) * 3;
        pixels[i..i + src.len()].copy_from_slice(src);
    }
    Ok(())
}
fn check_replica(pixels: &[u8], frame: &Frame) -> bool {
    pixels
        .chunks_exact(3)
        .zip(frame.bgra().chunks_exact(4))
        .all(|(p, b)| p == [b[2], b[1], b[0]])
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--lab") {
        return Err("--lab MODE seconds".into());
    }
    let mode = args.next().unwrap_or("0".into()).parse()?;
    let duration = Duration::from_secs(args.next().unwrap_or("30".into()).parse()?);
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _display = DisplayActivity::begin()?;
    let start = Instant::now();
    let mut work = WorkScreen::open(mode, Duration::from_secs(6))?;
    let ready = start.elapsed().as_millis();
    let mut screen = work.screen().clone();
    let window = Window::new(&screen)?;
    let (w, h) = screen.size();
    let full = Rect {
        x: 0,
        y: 0,
        width: w,
        height: h,
    };
    let mut replica = vec![0; w * h * 3];
    let mut preview = vec![];
    let mut preview_token = None;
    let mut agent_token = None;
    let mut actions = 0usize;
    let mut encoded = 0usize;
    let mut baselines = 0usize;
    let far = Rect {
        x: w - 204,
        y: h - 165,
        width: 91,
        height: 52,
    };
    let right = RECT {
        left: far.x as i32,
        top: far.y as i32,
        right: (far.x + far.width) as i32,
        bottom: (far.y + far.height) as i32,
    };
    let mut multi = 0;
    let mut pieces = 0;
    let mut encoded_area = 0u64;
    let mut union_area = 0u64;
    let mut redraws = 0u64;
    let mut buckets = [0u64; 4001];
    let mut observed = 0usize;
    let mut rejected = 0usize;
    let mut last_report = Instant::now();

    let fill = RECT {
        left: 0,
        top: 0,
        right: w as i32,
        bottom: h as i32,
    };
    let warm = Instant::now();
    loop {
        window.draw(0x19202a, fill);
        if correct(work.refresh(Duration::from_millis(60))?, 0x19202a) {
            break;
        }
        if warm.elapsed() > Duration::from_secs(7) {
            return Err("canvas unavailable".into());
        }
    }
    println!(
        "ready_ms={ready} match_ms={} mode={mode:?} slot={} events={} adapter={:?}",
        start.elapsed().as_millis(),
        work.reader().source().lease.target()?.2,
        work.reader().source().event_driven(),
        work.reader().source().adapter()
    );
    sleep(Duration::from_millis(500));
    let run = Instant::now();
    while run.elapsed() < duration {
        let old = work.reader().token().unwrap();
        let color = 0x213049 + ((actions as u32 * 27197) % 0xb00000);
        let t = Instant::now();
        let other = color ^ 0xcadc55;
        if actions.is_multiple_of(53) {
            for row in 0..16i32 {
                let line = RECT {
                    left: 40,
                    top: 180 + row * 13,
                    right: w as i32 - 60,
                    bottom: 185 + row * 13,
                };
                window.draw(
                    if (row as usize + actions).is_multiple_of(2) {
                        0xd7b98b
                    } else {
                        0x673445
                    },
                    line,
                );
            }
        }
        window.draw(color, BLOCK);
        window.draw(other, right);
        loop {
            let f = work.refresh(Duration::from_millis(100))?;
            let matched = correct(f, color) && correct_at(f, other, far);
            if screen.x != work.screen().x || screen.y != work.screen().y {
                screen = work.screen().clone();
                println!("reflow={} x={} y={}", actions, screen.x, screen.y);
                // Window placement belongs to the test application.
                unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    SetWindowPos(
                        window.0,
                        None,
                        screen.x,
                        screen.y,
                        w as i32,
                        h as i32,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    )?;
                }
                window.draw(0x19202a, fill);
                window.draw(other, right);
                redraws += 1;
                window.draw(color, BLOCK);
                continue;
            }
            if matched {
                break;
            }
            if t.elapsed() > Duration::from_secs(4) {
                return Err(format!("no update at {actions}").into());
            }
            if t.elapsed() > Duration::from_millis(300) {
                window.draw(other, right);
                redraws += 1;
                window.draw(color, BLOCK)
            }
        }
        buckets[t.elapsed().as_millis().min(4000) as usize] += 1;
        if actions.is_multiple_of(10) {
            match work.validate(&old, ROI) {
                Err(e) if e.to_string() == "STALE_OBSERVATION" => rejected += 1,
                _ => return Err("stale token not rejected".into()),
            }
        }
        let r = work.reader();
        let plan = r.observe(full, preview_token.as_ref(), 0, 320)?;
        let frame = r.latest().unwrap();
        if let Some(v) = plan.view {
            frame.preview_into(v, &mut preview)?;
            let local = v.local(v.width / 2, v.height / 2).unwrap();
            assert_eq!(
                v.desktop(&screen, v.width / 2, v.height / 2),
                screen.desktop_point(local)
            );
        }
        preview_token = Some(plan.token);
        if actions.is_multiple_of(4) {
            let combined = r.observe(full, agent_token.as_ref(), 0, 0)?;
            if let Some(v) = combined.view {
                union_area += (v.width * v.height) as u64;
            }
            let plan = r.tiles(full, agent_token.as_ref(), 0, 32)?;
            if plan.delivery == Delivery::Baseline {
                baselines += 1
            }
            if plan.parts.len() > 1 {
                multi += 1
            }
            for v in plan.parts {
                let png = frame.encode_png(v)?;
                encoded += png.len();
                encoded_area += (v.width * v.height) as u64;
                pieces += 1;
                apply(&mut replica, w, v.region, &png)?;
            }
            if !check_replica(&replica, frame) {
                return Err("PNG reconstruction failed".into());
            }
            agent_token = Some(plan.token);
            observed += 1;
        }
        actions += 1;
        if last_report.elapsed() >= Duration::from_secs(30)
            || run.elapsed() + Duration::from_millis(100) >= duration
        {
            let v = r.source();
            let percentile = |p: usize| {
                let mut sum = 0;
                for (ms, n) in buckets.iter().enumerate() {
                    sum += *n as usize;
                    if sum * 100 >= actions * p {
                        return ms;
                    }
                }
                4000
            };
            println!(
                "sec={} actions={} observed={} full={} rejected={} p50_ms={} p95_ms={} patches={} atlases={} missed={} bytes={} png={} multi={} parts={} area={} bound={} redraws={} backend={}",
                run.elapsed().as_secs(),
                actions,
                observed,
                baselines,
                rejected,
                percentile(50),
                percentile(95),
                v.partial,
                v.atlases,
                v.missed,
                v.transferred,
                encoded,
                multi,
                pieces,
                encoded_area,
                union_area,
                redraws,
                v.backend
            );
            last_report = Instant::now();
        }
        sleep(Duration::from_millis(125).saturating_sub(t.elapsed()));
    }
    println!("recoveries={}", work.recoveries());
    drop(window);
    work.close()?;
    println!("complete actions={actions} observed={observed} rejected={rejected}");
    Ok(())
}
