use litedisplay::*;
use std::time::Duration;
use windows::{Win32::Graphics::Gdi::*, core::PCWSTR};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--lab") {
        return Err("--lab MODE".into());
    }
    let start = args.next().unwrap_or("0".into()).parse()?;
    let lease = Lease::create(start)?;
    std::thread::sleep(Duration::from_millis(1500));
    let s = lease.screen()?.ok_or("missing")?;
    println!("{s:?}");
    let name: Vec<u16> = s.device.encode_utf16().chain([0]).collect();
    let mut available = vec![];
    for i in 0..4096 {
        let mut d = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if !unsafe {
            EnumDisplaySettingsW(PCWSTR(name.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(i), &mut d)
        }
        .as_bool()
        {
            break;
        }
        if d.dmBitsPerPel == 32 {
            available.push(format!(
                "{}x{}@{}",
                d.dmPelsWidth, d.dmPelsHeight, d.dmDisplayFrequency
            ))
        }
    }
    println!("{available:?}");
    for a in args {
        let mode: Mode = a.parse()?;
        println!(
            "request={mode:?} result={:?}",
            lease
                .resize(mode, Duration::from_secs(3))
                .map(|s| (s.width, s.height, s.hz))
        );
        std::thread::sleep(Duration::from_millis(300));
    }
    lease.detach()?;
    Ok(())
}
