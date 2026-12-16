fn main() -> std::io::Result<()> {
    if std::env::args().nth(1).as_deref() != Some("--attach-in-test-vm") {
        return Err(std::io::Error::other("expected --attach-in-test-vm"));
    }
    let lease = litedisplay::Lease::extended(
        litedisplay::Mode::default(),
        std::time::Duration::from_secs(6),
    )?
    .0;
    println!("Press Enter to disconnect");
    std::io::stdin().read_line(&mut String::new())?;
    lease.detach()
}
