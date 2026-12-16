use litedisplay::*;
use std::time::{Duration, Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--lab") {
        return Err("--lab cycles [resize|open]".into());
    }
    let count = args.next().unwrap_or("26".into()).parse::<usize>()?;
    let live = args.next().as_deref() == Some("resize");
    let base = screens()?;
    let timeout = Duration::from_secs(6);
    let start = Instant::now();
    let mut times = vec![];
    let mut retries = 0;
    let mut held = None;
    let mut previous = None;
    for i in 0..count {
        let mode = MODES[i % MODES.len()];
        let t = Instant::now();
        if i % 50 == 0 {
            println!("starting={i}");
        }
        let mut work = if let Some(mut work) = held.take() {
            let w: &mut WorkScreen = &mut work;
            let original = w.reader().source().lease.target()?;
            w.resize(mode, timeout)?;
            assert_eq!(w.reader().source().lease.target()?, original);
            work
        } else {
            WorkScreen::open(mode, timeout)?
        };
        let frame = work.refresh(Duration::ZERO)?;
        let area = frame.full();
        assert_eq!(frame.size(), (mode.width as usize, mode.height as usize));
        if let Some(token) = previous.as_ref() {
            assert_eq!(work.reader().since(token, area), Difference::Resync)
        }
        previous = work.reader().token();
        if !live && work.reader().source().lease.activation_attempts() > 1 {
            retries += 1;
            println!("auto_recovered={i}");
        }
        let screen = work.screen();
        assert!(!screen.primary && !screen.mirrored && (screen.hz - mode.hz as f64).abs() < 1.0);
        times.push(t.elapsed().as_millis());
        if i < 13 || i % 50 == 49 {
            println!(
                "i={i} mode={}x{}@{} slot={} target={} ready_ms={} elapsed_s={} path={}",
                screen.width,
                screen.height,
                screen.hz,
                work.reader().source().lease.target()?.2,
                screen.target,
                times[i],
                start.elapsed().as_secs(),
                work.reader().source().backend
            );
        }
        if live {
            held = Some(work)
        } else {
            work.close()?
        }
    }
    if let Some(w) = held {
        w.close()?
    }
    std::thread::sleep(Duration::from_secs(1));
    let end = screens()?;
    if base.len() != end.len()
        || !base.iter().all(|s| {
            end.iter()
                .any(|e| e.same_surface(s) && e.x == s.x && e.y == s.y)
        })
    {
        return Err("baseline mismatch".into());
    }
    times.sort_unstable();
    if count > 0 {
        println!(
            "PASS resize={live} retries={retries} count={count} elapsed_ms={} ready_p50={} ready_p95={} max={} restored=true",
            start.elapsed().as_millis(),
            times[count / 2],
            times[(count * 95).div_ceil(100) - 1],
            times[count - 1]
        );
    }
    Ok(())
}
