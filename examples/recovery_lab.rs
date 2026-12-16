use litedisplay::*;
use std::time::Duration;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() != Some("--lab") {
        return Err("--lab required".into());
    }
    let _display = DisplayActivity::begin()?;
    let limit = Duration::from_secs(7);
    let mut app = Workspace::open(Mode::default(), limit, true)?;
    let w = app.current().unwrap();
    let old = w.reader().token().unwrap();
    let old_id = w.screen().id.clone();
    let slot = w.reader().source().lease.target()?;
    w.reader().source().lease.resize(Mode::at(1)?, limit)?;
    let event = app.poll(Duration::ZERO, limit)?;
    assert_eq!(event, Refresh::Rebound);
    let w = app.current().unwrap();
    assert_eq!(w.screen().size(), (1280, 720));
    assert_eq!(old_id, w.screen().id);
    let area = w.reader().latest().unwrap().full();
    let token = w.reader().token().unwrap();
    assert!(app.validate(&old, area).is_err());
    app.suspend()?;
    assert!(app.current().is_none());
    let (other, s) = Lease::extended(Mode::at(1)?, limit)?;
    let event = app.poll(Duration::ZERO, limit)?;
    assert_eq!(event, Refresh::Recreated);
    let w = app.current().unwrap();
    let replacement = w.reader().source().lease.target()?;
    assert_ne!(replacement, other.target()?);
    assert!(app.validate(&token, area).is_err());
    app.close()?;
    let raw = other.screen()?.ok_or("other lease lost")?;
    let (survivor, repaired) = other.reconcile(&s, limit)?;
    assert!(s.same_surface(&survivor));
    std::thread::sleep(Duration::from_millis(900));
    let later = other.screen()?.ok_or("sibling missing")?;
    assert!(s.same_surface(&later));
    println!(
        "raw={:?} repaired={repaired} confirmed={:?}",
        raw.size(),
        later.size()
    );
    println!(
        "PASS slot={} survivor={} replacement={} rejected_old=2",
        slot.2,
        other.target()?.2,
        replacement.2
    );
    other.detach()?;
    Ok(())
}
