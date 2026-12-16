//! Explicit calibration on a private synthetic test screen. No physical output is selected.
mod support;
use litedisplay::*;
use std::{
    fs::File,
    io::Write,
    thread::sleep,
    time::{Duration, Instant},
};
use support::*;
use windows::Win32::{Foundation::RECT, UI::HiDpi::*};
fn quantile(mut v: Vec<u64>, pct: usize) -> u64 {
    v.sort_unstable();
    v[(v.len() * pct).div_ceil(100) - 1]
}
fn show(w: &mut WorkScreen, win: &Window, colour: u32) -> Result<u64> {
    let t = Instant::now();
    let color = [(colour >> 16) as u8, (colour >> 8) as u8, colour as u8];
    let rect = RECT {
        left: 110,
        top: 110,
        right: 205,
        bottom: 169,
    };
    win.draw(colour, rect);
    loop {
        let f = w.refresh(Duration::from_millis(100))?;
        if (110..169).all(|y| {
            let p = (y * f.size().0 + 110) * 4;
            f.bgra()[p..p + 95 * 4]
                .chunks_exact(4)
                .all(|px| px[..3] == color)
        }) {
            return Ok(t.elapsed().as_micros() as u64);
        }
        if t.elapsed() > Duration::from_secs(6) {
            return Err("pixel check failed".into());
        }
        if t.elapsed() > Duration::from_millis(200) {
            win.draw(colour, rect)
        }
    }
}
fn trial(w: &mut WorkScreen, win: &Window, path: Transport, n: usize) -> Result<Trial> {
    w.select(path)?;
    show(w, win, 0x232425)?;
    let mut latency = vec![];
    let mut poll = vec![];
    for i in 0..n {
        latency.push(show(w, win, 0x608020 + (i as u32 * 65437) % 0x730000)?);
        sleep(Duration::from_millis(10 + ((11 * i) % 19) as u64));
        let start = Instant::now();
        w.refresh(Duration::ZERO)?;
        poll.push(start.elapsed().as_micros() as u64);
    }
    Ok(Trial {
        path,
        samples: n,
        verified: n,
        p50_us: quantile(latency.clone(), 50),
        p95_us: quantile(latency, 95),
        poll_us: quantile(poll, 50),
        failures: 0,
    })
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--lab") {
        return Err("--lab MODE output.json [samples]".into());
    }
    let mode: Mode = args.next().ok_or("missing mode")?.parse()?;
    let output = args.next().ok_or("missing profile output")?;
    let n: usize = args.next().unwrap_or("60".into()).parse()?;
    if !(30..=500).contains(&n) {
        return Err("expected 30..500 samples".into());
    }
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let timeout = Duration::from_secs(7);
    let mut w = WorkScreen::open(mode, timeout)?;
    let win = Window::new(w.screen())?;
    show(&mut w, &win, 0x261178)?;
    sleep(Duration::from_millis(800));
    let mut trials = vec![];
    for path in [Transport::Shared, Transport::Dxgi, Transport::Staging] {
        let t = trial(&mut w, &win, path, n).unwrap_or_else(|e| {
            eprintln!("{path:?}: {e}");
            Trial {
                path,
                samples: n,
                verified: 0,
                p50_us: 0,
                p95_us: 0,
                poll_us: 0,
                failures: 1,
            }
        });
        println!("{t:?}");
        trials.push(t);
    }
    if trials.iter().all(|t| t.failures != 0) {
        return Err("no verified path".into());
    }
    let profile = Profile::measured(w.screen(), trials);
    println!("recommendation={:?}", profile.choose(w.screen()));
    drop(win);
    w.close()?;
    let mut check = WorkScreen::open_tuned(mode, timeout, &profile)?;
    let win = Window::new(check.screen())?;
    show(&mut check, &win, 0x128361)?;
    println!("verified path={}", check.reader().source().backend);
    drop(win);
    check.close()?;
    File::create_new(output)?.write_all(&serde_json::to_vec_pretty(&profile)?)?;
    Ok(())
}
