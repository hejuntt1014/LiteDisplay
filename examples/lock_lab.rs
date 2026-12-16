//! Only for a disposable VM login scheduled for logoff. Does not request any pixels.
use litedisplay::{Lease, Mode};
use std::{
    thread::sleep,
    time::{Duration, Instant},
};
#[link(name = "user32")]
unsafe extern "system" {
    fn LockWorkStation() -> i32;
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() != Some("--lock-disposable-session") {
        return Err("Requires --lock-disposable-session. The account will remain locked.".into());
    }
    let (lease, _) = Lease::extended_display_only(Mode::at(1)?, Duration::from_secs(6))?;
    let slot = lease.target()?.2;
    if unsafe { LockWorkStation() } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        sleep(Duration::from_millis(100));
        match lease.target() {
            Err(e) if e.raw_os_error() == Some(5) => {
                for _ in 0..5 {
                    sleep(Duration::from_millis(300));
                    if lease.target().err().and_then(|e| e.raw_os_error()) != Some(5) {
                        return Err("inconsistent denial".into());
                    }
                }
                println!(
                    "PASS slot={slot} metadata_denied=6 error=5 elapsed_ms={}",
                    start.elapsed().as_millis()
                );
                return Ok(());
            }
            Err(e) => return Err(e.into()),
            _ => (),
        }
    }
    Err("lock did not prevent metadata calls".into())
}
