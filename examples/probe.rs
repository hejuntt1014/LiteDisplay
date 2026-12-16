use litedisplay::*;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (lease, screen) = Lease::extended(
        std::env::args().nth(1).unwrap_or("1".into()).parse()?,
        std::time::Duration::from_secs(6),
    )?;
    println!("{screen:?}");
    let mut v = lease.source();
    println!("target {:?}", v.lease.target());
    for i in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if i % 8 == 0 {
            println!("{:?}", v.lease.screen());
        }
        match v.next(0) {
            Ok(Some(f)) => {
                println!(
                    "{} {:?} {} {:?} {}",
                    v.backend,
                    f.size(),
                    v.sequence,
                    v.gpu_error,
                    v.qpc
                );
                break;
            }
            Err(e) if i % 8 == 0 => println!("{e:?}"),
            _ => (),
        }
    }
    println!("{:?}", screens());
    let delivered = v.sequence != 0;
    v.lease.detach()?;
    if !delivered {
        return Err("no frame received".into());
    }
    Ok(())
}
