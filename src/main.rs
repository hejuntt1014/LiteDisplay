mod ipc;
mod mcp;
use litedisplay::*;
use std::io::Write;
use std::{env, fs::File, io::BufWriter, time::Duration};
fn run(s: impl Source, cmd: &str, path: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
    let mut r = Reader::new(s);
    r.poll(2000)?;
    if r.latest().is_none() {
        return Err("no initial frame".into());
    }
    if cmd == "diff" || cmd == "demo" {
        println!("dirty {:?}", r.poll(1000)?)
    }
    if (cmd == "stable" || cmd == "demo")
        && !r.wait_stable(Duration::from_millis(300), Duration::from_secs(5))?
    {
        return Err("unstable".into());
    }
    let f = r.latest().unwrap();
    println!("frame {} {:?}", r.sequence(), f.size());
    if let Some(path) = path {
        let mut out = BufWriter::new(File::create_new(&path)?);
        if path.ends_with(".ppm") {
            f.write_ppm(out)?
        } else {
            out.write_all(&f.png(f.full(), f.size().0)?)?;
            out.flush()?
        }
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let cmd = args.next().unwrap_or_default();
    match cmd.as_str() {
        "--version" | "version" => println!("LiteDisplay {}", env!("CARGO_PKG_VERSION")),
        "status" => println!(
            "{}",
            serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"driver":Lease::capabilities().ok(),"interface_present":Lease::present()?,"architecture":std::env::consts::ARCH,"active_paths":screens()?.len(),"protocol":1})
        ),
        "mcp" => {
            let demo = match args.next().as_deref() {
                None => false,
                Some("--demo") => true,
                _ => return Err("usage: litedisplay mcp [--demo]".into()),
            };
            if args.next().is_some() {
                return Err("usage: litedisplay mcp [--demo]".into());
            }
            mcp::serve(demo)?
        }
        "serve" => ipc::serve(&args.next().unwrap_or_default())?,
        "screens" => println!("{}", serde_json::to_string_pretty(&screens()?)?),
        "modes" => println!("{}", serde_json::to_string_pretty(&MODES)?),
        "virtual" | "display-only" => {
            let mode: Mode = args.next().unwrap_or_else(|| "0".to_string()).parse()?;
            let lease = if cmd == "display-only" {
                Lease::extended_display_only(mode, Duration::from_secs(5))?.0
            } else {
                Lease::extended(mode, Duration::from_secs(5))?.0
            };
            println!("Target {:?}", lease.target()?);
            println!("Press Enter to release");
            std::io::stdin().read_line(&mut String::new())?;
            lease.detach()?
        }
        "demo" => run(Demo::default(), "demo", args.next())?,
        "list" | "doctor" => {
            let list = displays()?;
            println!("active DXGI outputs: {}", list.len());
            for d in list {
                println!("{} {} rotated={} {}", d.device, d.name, d.rotated, d.id);
                if cmd == "doctor" {
                    println!(
                        "DuplicateOutput (no frame requested): {:?}",
                        d.open().map(|_| ())
                    )
                }
            }
        }
        "capture" | "stable" | "diff" => {
            let id = args.next().ok_or("missing monitor id")?;
            let mut matches = displays()?
                .into_iter()
                .filter(|d| d.id.eq_ignore_ascii_case(&id));
            let d = matches.next().ok_or("unknown monitor")?;
            if matches.next().is_some() {
                return Err("ambiguous monitor".into());
            }
            let path = args.next();
            if cmd == "capture" && path.is_none() {
                return Err("missing .png output".into());
            }
            run(d.open()?, &cmd, path)?
        }
        _ => println!(
            "litedisplay mcp [--demo] | status | screens | list | doctor | demo [file.png] | capture ID file.png | diff ID | stable ID [file.png] | modes | virtual MODE | display-only MODE | serve (--virtual | --demo | ID)"
        ),
    }
    Ok(())
}
