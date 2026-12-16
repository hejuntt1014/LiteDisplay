//! Launch only an isolated Edge profile, using an offline generated page.
use litedisplay::*;
use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::BOOL,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct TestBrowser {
    child: Child,
    handle: HWND,
}
impl TestBrowser {
    fn find(&mut self) -> bool {
        unsafe extern "system" fn locate(hwnd: HWND, lp: LPARAM) -> BOOL {
            unsafe {
                let app = &mut *(lp.0 as *mut TestBrowser);
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == app.child.id() && IsWindowVisible(hwnd).as_bool() {
                    let mut title = [0; 256];
                    let n = GetWindowTextW(hwnd, &mut title);
                    if n > 0
                        && String::from_utf16_lossy(&title[..n as usize])
                            .contains("LiteDisplay synthetic browser lab")
                    {
                        app.handle = hwnd;
                        return BOOL(0);
                    }
                }
                BOOL(1)
            }
        }
        unsafe {
            let _ = EnumWindows(Some(locate), LPARAM(self as *mut Self as isize));
        }
        !self.handle.0.is_null()
    }
    fn open(screen: &Screen, folder: PathBuf, video: bool) -> Result<Self> {
        let exe =
            PathBuf::from(std::env::var_os("ProgramFiles(x86)").ok_or("64-bit Windows required")?)
                .join(r"Microsoft\Edge\Application\msedge.exe");
        let root = folder
            .canonicalize()?
            .join(format!("edge-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let page = root.join("fixture.html");
        let source = if video {
            include_str!("video.html")
        } else {
            include_str!("page.html")
        };
        std::fs::write(&page, source)?;
        let path = page
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .replace('\\', "/");
        let profile = root.join("Profile");
        let child = Command::new(exe)
            .arg(format!(
                "--user-data-dir={}",
                profile.to_string_lossy().trim_start_matches(r"\\?\")
            ))
            .arg(format!("--app=file:///{path}"))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-background-networking")
            .arg("--force-device-scale-factor=1")
            .arg(format!(
                "--window-position={},{}",
                screen.x + 12,
                screen.y + 12
            ))
            .arg(format!(
                "--window-size={},{}",
                screen.width - 30,
                screen.height - 85
            ))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let mut this = Self {
            child,
            handle: HWND::default(),
        };
        let started = Instant::now();
        while !this.find() {
            if this.child.try_wait()?.is_some() || started.elapsed() > Duration::from_secs(28) {
                return Err("Offline Edge fixture not ready".into());
            }
            sleep(Duration::from_millis(150))
        }
        unsafe {
            SetWindowPos(
                this.handle,
                Some(HWND_TOPMOST),
                screen.x + 12,
                screen.y + 12,
                screen.width as i32 - 30,
                screen.height as i32 - 85,
                SWP_NOACTIVATE,
            )?;
        }
        Ok(this)
    }
}
impl Drop for TestBrowser {
    fn drop(&mut self) {
        unsafe {
            let mut owner = 0;
            if !self.handle.0.is_null() {
                GetWindowThreadProcessId(self.handle, Some(&mut owner));
                if owner == self.child.id() {
                    let _ = PostMessageW(Some(self.handle), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            for _ in 0..40 {
                if self.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                sleep(Duration::from_millis(100));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
fn read_code(f: &Frame) -> Option<u8> {
    let (w, h) = f.size();
    if w < 720 || h < 480 {
        return None;
    }
    let sample = |x: usize, y: usize| {
        let k = (w * y + x) * 4;
        let p = &f.bgra()[k..k + 3];
        if p[2] > 200 && p[0] < 65 && p[1] < 105 {
            Some(1u8)
        } else if p[0] > 200 && p[1] > 122 && p[1] < 176 && p[2] < 65 {
            Some(0)
        } else {
            None
        }
    };
    for y in (10..340).step_by(6) {
        'line: for x in (30..270).step_by(7) {
            if sample(x, y) != Some(1) || sample(x + 32, y) != Some(0) {
                continue;
            }
            let mut n = 0;
            for i in 0..8 {
                let Some(bit) = sample(x + i * 32, y) else {
                    continue 'line;
                };
                if sample(x + i * 32, y + 4) != Some(bit) {
                    continue 'line;
                }
                n |= bit << i;
            }
            if n & 3 == 1 {
                return Some(n >> 2);
            }
        }
    }
    None
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--lab") {
        return Err("--lab TEMP_DIRECTORY [seconds]".into());
    }
    let folder = PathBuf::from(args.next().ok_or("disposable profile directory required")?);
    let seconds: u64 = args.next().unwrap_or("60".into()).parse()?;
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _active = DisplayActivity::begin()?;
    let before = screens()?;
    let mut w = WorkScreen::open(Mode::default(), Duration::from_secs(7))?;
    let video = args.next().is_some_and(|kind| kind == "video");
    let app = TestBrowser::open(w.screen(), folder, video)?;
    w.wait_for(Duration::from_secs(22), |f| read_code(f).is_some())?;
    let start = Instant::now();
    let mut changes = 0;
    let mut invalid = 0;
    let mut refreshes = 0;
    let mut last = None;
    let mut last_changed = Instant::now();
    let mut worst = Duration::ZERO;
    let mut png = 0;
    let mut preview = vec![];
    let mut encoded = 0;
    let mut verified = 0;
    while start.elapsed() < Duration::from_secs(seconds) {
        let f = w.refresh(Duration::from_millis(150))?;
        refreshes += 1;
        if let Some(n) = read_code(f) {
            if last != Some(n) {
                changes += 1;
                last = Some(n);
                worst = worst.max(last_changed.elapsed());
                last_changed = Instant::now();
                let v = View::fit(f.full(), 480, 270).unwrap();
                f.preview_into(v, &mut preview)?;
                if changes % 20 == 1 {
                    let bytes = f.encode_png(v)?;
                    png += bytes.len();
                    encoded += 1;
                    let mut decoder = png::Decoder::new(&bytes[..]).read_info()?;
                    let mut raw = vec![0; decoder.output_buffer_size()];
                    decoder.next_frame(&mut raw)?;
                    if !raw
                        .chunks_exact(3)
                        .zip(preview.chunks_exact(4))
                        .all(|(a, b)| a == [b[2], b[1], b[0]])
                    {
                        return Err("preview mismatch".into());
                    }
                    verified += 1;
                }
            }
        } else {
            invalid += 1
        }
        if last_changed.elapsed() > Duration::from_secs(4) {
            return Err("no visible browser progress".into());
        }
    }
    let stream = w.reader().source();
    println!(
        "video={video} duration_s={seconds} calls={refreshes} changes={changes} invalid={invalid} max_gap_ms={} snapshots={encoded} verified={verified} png_bytes={png} backend={} transferred={} atlases={}",
        worst.as_millis(),
        stream.backend,
        stream.transferred,
        stream.atlases
    );
    drop(app);
    w.close()?;
    sleep(Duration::from_secs(1));
    if screens()? != before {
        return Err("baseline mismatch".into());
    }
    if changes < seconds * 3 || verified == 0 {
        return Err("insufficient samples".into());
    }
    Ok(())
}
