//! Interactive guest only. All reads are restricted to a known extended test screen.
mod support;
use litedisplay::*;
use serde_json::json;
use std::{
    thread::sleep,
    time::{Duration, Instant},
};
use support::*;
use windows::Win32::{Foundation::*, Graphics::Gdi::*, UI::HiDpi::*};
const AREA: RECT = RECT {
    left: 80,
    top: 80,
    right: 176,
    bottom: 144,
};
fn stamp(frame: &Frame, color: u32) -> bool {
    let expected = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
    let (w, h) = frame.size();
    w >= 176
        && h >= 144
        && (80..144).all(|y| {
            frame.bgra()[(y * w + 80) * 4..(y * w + 176) * 4]
                .chunks_exact(4)
                .all(|p| p[..3] == expected)
        })
}
struct Gdi(Screen);
impl Source for Gdi {
    fn next(&mut self, _: u32) -> windows::core::Result<Option<Frame>> {
        let s = &self.0;
        let (w, h) = (s.width as i32, s.height as i32);
        unsafe {
            let src = GetDC(None);
            if src.0.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            let dst = CreateCompatibleDC(Some(src));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: 40,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = std::ptr::null_mut();
            let result = CreateDIBSection(Some(src), &info, DIB_RGB_COLORS, &mut pixels, None, 0)
                .and_then(|bitmap| {
                    let prev = SelectObject(dst, bitmap.into());
                    let copied = BitBlt(dst, 0, 0, w, h, Some(src), s.x, s.y, SRCCOPY | CAPTUREBLT);
                    let _ = GdiFlush();
                    let frame = copied.map(|_| {
                        Frame::new(
                            w as usize,
                            h as usize,
                            std::slice::from_raw_parts(pixels.cast::<u8>(), (w * h * 4) as usize)
                                .to_vec(),
                        )
                    });
                    SelectObject(dst, prev);
                    let _ = DeleteObject(bitmap.into());
                    frame
                });
            let _ = DeleteDC(dst);
            ReleaseDC(None, src);
            result
        }
    }
}
fn stats(mut vals: Vec<u64>) -> serde_json::Value {
    vals.sort_unstable();
    let n = vals.len();
    json!({"n":n,"p50":vals[(n-1)/2],"p95":vals[(n*95).div_ceil(100)-1],"max":vals[n-1],"mean":vals.iter().sum::<u64>()/n as u64})
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn GetProcessTimes(
        h: *mut std::ffi::c_void,
        a: *mut u64,
        b: *mut u64,
        k: *mut u64,
        u: *mut u64,
    ) -> i32;
}
fn cpu_time() -> u64 {
    let (mut a, mut b, mut k, mut u) = (0, 0, 0, 0);
    unsafe {
        assert_ne!(
            GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u),
            0
        )
    }
    (k + u) / 10
}
fn micros(t: Instant) -> u64 {
    t.elapsed().as_micros() as u64
}
fn wait<S: Source>(
    r: &mut Reader<S>,
    win: &Window,
    color: u32,
    screen: &Screen,
    prime: bool,
) -> Result<usize> {
    let start = Instant::now();
    let mut tries = 0;
    let area = if prime {
        RECT {
            left: 0,
            top: 0,
            right: screen.width as i32,
            bottom: screen.height as i32,
        }
    } else {
        AREA
    };
    win.draw(color, area);
    while start.elapsed() < Duration::from_secs(if prime { 8 } else { 3 }) {
        tries += 1;
        match r.poll(50) {
            Ok(_) => {
                if let Some(f) = r.latest() {
                    if f.size() != (screen.width as usize, screen.height as usize) {
                        return Err("bad dimensions".into());
                    }
                    if stamp(f, color) {
                        return Ok(tries);
                    }
                }
            }
            Err(e) if prime && e.code().0 as u32 == 0x80070015 => (),
            Err(e) => return Err(e.into()),
        }
        if prime {
            win.draw(color, area);
        }
        sleep(Duration::from_millis(1))
    }
    Err(format!("no matching color after {tries} attempts").into())
}
fn exercise<S: Source>(name: &str, screen: &Screen, win: &Window, src: S, n: usize) -> Result<S> {
    let mut reader = Reader::new(src);
    let prime = Instant::now();
    wait(&mut reader, win, 0x123456, screen, true)?;
    let first = micros(prime);
    sleep(Duration::from_millis(400));
    let mut times = vec![];
    let mut preview_bytes = vec![];
    let mut raw = vec![];
    let mut exact = 0;
    let started = Instant::now();
    let cpu = cpu_time();
    let mut attempts = 0;
    let mut idle = vec![];
    let mut region = vec![];
    let mut full = vec![];
    let mut thumbs = vec![];
    for i in 0..n {
        if i % 10 == 0
            && !screens()?
                .iter()
                .any(|s| s.same_surface(screen) && s.x == screen.x && s.y == screen.y)
        {
            return Err("topology changed".into());
        }
        let t = Instant::now();
        attempts += wait(
            &mut reader,
            win,
            0x547312u32.wrapping_add((i as u32 * 73313) % 0x9f0000),
            screen,
            false,
        )?;
        times.push(micros(t));
        let f = reader.latest().unwrap();
        let view = View::fit(f.full(), 320, 320).unwrap();
        let t = Instant::now();
        f.preview_into(view, &mut preview_bytes)?;
        raw.push(micros(t));
        exact += 1;
        let t = Instant::now();
        std::hint::black_box(f.png(
            Rect {
                x: 60,
                y: 60,
                width: 136,
                height: 104,
            },
            136,
        )?);
        region.push(micros(t));
        let t = Instant::now();
        std::hint::black_box(f.png(f.full(), 320)?);
        thumbs.push(micros(t));
        if i % 4 == 0 {
            let t = Instant::now();
            std::hint::black_box(f.png(f.full(), f.size().0)?);
            full.push(micros(t))
        }
        sleep(Duration::from_millis((i * 7 % 24) as u64 + 10));
        let t = Instant::now();
        reader.poll(0)?;
        idle.push(micros(t));
    }
    println!(
        "{}",
        json!({"source":name,"matched":exact,"elapsed_us":micros(started),"process_cpu_us":cpu_time().saturating_sub(cpu),"preview_bgra_us":stats(raw),"size":[screen.width,screen.height],"hz":screen.hz,"first_match_us":first,"draw_to_match_us":stats(times),"pulls":attempts,"poll_us":stats(idle),"crop_png_us":stats(region),"preview_png_us":stats(thumbs),"full_png_us":stats(full)})
    );
    Ok(reader.into_source())
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--lab") {
        return Err("--lab vdd|MODE [samples] [gdi|dxgi|direct|passive|all]".into());
    }
    let target = args.next().ok_or("target required")?;
    let count: usize = args.next().unwrap_or("40".into()).parse()?;
    if !(4..=10000).contains(&count) {
        return Err("samples must be 4..10000".into());
    }
    let path = args.next().unwrap_or("all".into());
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let before = screens()?;
    let (lease, screen) = if target == "vdd" {
        let s = before
            .iter()
            .find(|s| s.name == "VDD by MTT" && !s.primary && !s.mirrored)
            .ok_or("no VDD")?
            .clone();
        (None, s)
    } else {
        let m = target.parse()?;
        let (l, s) = if path == "passive" {
            Lease::extended_display_only(m, Duration::from_secs(6))?
        } else {
            Lease::extended(m, Duration::from_secs(6))?
        };
        (Some(l), s)
    };
    if target == "vdd" && (path == "direct" || path == "passive") {
        return Err("unsupported VDD path".into());
    }
    if !matches!(path.as_str(), "gdi" | "dxgi" | "direct" | "passive" | "all") {
        return Err("unknown path".into());
    }
    let win = Window::new(&screen)?;
    sleep(Duration::from_millis(600));
    if !screens()?
        .iter()
        .any(|s| s.same_surface(&screen) && s.x == screen.x && s.y == screen.y)
    {
        return Err("unstable display".into());
    }
    if path == "all" || path == "gdi" {
        exercise(
            &format!("{target}-gdi"),
            &screen,
            &win,
            Gdi(screen.clone()),
            count,
        )?;
    }
    if path == "all" || path == "dxgi" || path == "passive" {
        let d = displays()?
            .into_iter()
            .find(|d| d.id.eq_ignore_ascii_case(&screen.id));
        match d.map(|d| d.open()) {
            Some(Ok(s)) => {
                let transport = if path == "passive" { "passive" } else { "dxgi" };
                exercise(&format!("{target}-{transport}"), &screen, &win, s, count)?;
            }
            e => println!("DXGI unavailable: {:?}", e.map(|r| r.err())),
        }
    }
    if let Some(l) = lease {
        let l = if path == "all" || path == "direct" {
            let v = exercise(
                &format!("{target}-direct"),
                &screen,
                &win,
                l.source(),
                count,
            )?;
            println!(
                "backend={} adapter={:?} frame={}",
                v.backend,
                v.adapter(),
                v.sequence
            );
            println!(
                "event={} patches={} missed={} bytes={} error={:?}",
                v.event_driven(),
                v.partial,
                v.missed,
                v.transferred,
                v.gpu_error
            );
            v.lease
        } else {
            l
        };
        drop(win);
        l.detach()?;
        let t = Instant::now();
        while !screens().is_ok_and(|s| s == before) {
            if t.elapsed() > Duration::from_secs(6) {
                return Err("topology mismatch".into());
            }
            sleep(Duration::from_millis(80))
        }
    }
    Ok(())
}
