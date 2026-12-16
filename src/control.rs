//! Explicit opt-in control of a single LiteDisplay adapter.
use std::sync::{Arc, Mutex, Weak, atomic::AtomicU64};
use std::{
    ffi::{OsString, c_void},
    fs::{File, OpenOptions},
    io,
    os::windows::{ffi::OsStringExt, io::AsRawHandle},
};
use windows::core::GUID;
const INTERFACE: GUID = GUID::from_u128(0x99e33ab4_794f_4021_9584_e320a1475565);
#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Get_Device_Interface_ListW(
        class: *const GUID,
        instance: *const u16,
        buf: *mut u16,
        len: u32,
        flags: u32,
    ) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn DeviceIoControl(
        file: *mut c_void,
        code: u32,
        input: *const c_void,
        n: u32,
        output: *mut c_void,
        m: u32,
        returned: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
}
/// Owns the file handle for a single virtual monitor. Keep alive while in use.
pub struct Lease {
    pub(crate) live: Arc<Connection>,
    pub(crate) attempts: u8,
}
pub(crate) struct Connection {
    file: File,
    pub(crate) requested: AtomicU64,
    pub(crate) switching: Mutex<()>,
    custom: Vec<crate::Mode>,
}
// Weak references cannot extend a screen's lifetime. Revalidate the original
// file before any recovery, even when the OS has reused a connector or GDI name.
static LIVE: Mutex<[Weak<Connection>; 4]> = Mutex::new([const { Weak::new() }; 4]);
impl Lease {
    pub(crate) fn remember(&self, slot: u32) {
        if let Ok(mut table) = LIVE.lock()
            && let Some(entry) = table.get_mut(slot as usize)
        {
            *entry = Arc::downgrade(&self.live);
        }
    }
    pub(crate) fn sibling(&self, expected: &crate::Screen) -> Option<Self> {
        let table = LIVE.lock().ok()?.clone();
        for link in table {
            let Some(live) = link.upgrade() else { continue };
            if Arc::ptr_eq(&live, &self.live) {
                continue;
            }
            let holder = Self { live, attempts: 1 };
            if holder.screen().ok().flatten().is_some_and(|s| {
                s.id == expected.id && s.adapter == expected.adapter && s.target == expected.target
            }) {
                return Some(holder);
            }
        }
        None
    }
    pub fn activation_attempts(&self) -> u8 {
        self.attempts
    }
    pub fn attach() -> io::Result<Self> {
        Self::create(0)
    }
    pub fn create(mode: u64) -> io::Result<Self> {
        crate::Mode::at(mode)?;
        Self::request(mode)
    }
    /// A display-only lease skips private frame copies. Use external capture, e.g. DXGI.
    pub fn display_only(mode: crate::Mode) -> io::Result<Self> {
        Self::configured(mode, &[], true)
    }
    fn interface() -> io::Result<OsString> {
        let mut buf = vec![0u16; 32768];
        let status = unsafe {
            CM_Get_Device_Interface_ListW(
                &INTERFACE,
                std::ptr::null(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                0,
            )
        };
        if status != 0 {
            return Err(io::Error::other(format!("CONFIGRET {status:#x}")));
        }
        let mut paths = buf.split(|x| *x == 0).take_while(|p| !p.is_empty());
        let path = paths.next().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "LiteDisplay interface unavailable")
        })?;
        if paths.next().is_some() {
            return Err(io::Error::other("multiple LiteDisplay adapters"));
        }
        Ok(OsString::from_wide(path))
    }
    /// Interface presence only. Does not request a screen or open a handle.
    pub fn present() -> io::Result<bool> {
        match Self::interface() {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
    fn unbound() -> io::Result<Self> {
        Ok(Self {
            live: Arc::new(Connection {
                file: OpenOptions::new().write(true).open(Self::interface()?)?,
                requested: AtomicU64::new(0),
                switching: Mutex::new(()),
                custom: Vec::new(),
            }),
            attempts: 1,
        })
    }
    pub fn capabilities() -> io::Result<crate::Capabilities> {
        let l = Self::unbound()?;
        let mut data = [0u8; 32];
        if l.call(0x22a028, 0, &mut data)? != 32 || word(&data, 0) != 32 || word(&data, 4) != 1 {
            return Err(io::Error::other("DRIVER_PROTOCOL_MISMATCH"));
        }
        Ok(crate::Capabilities {
            major: word(&data, 4),
            minor: word(&data, 8),
            features: word(&data, 12),
            slots: word(&data, 16),
            presets: word(&data, 20),
            custom: word(&data, 24),
        })
    }
    fn request(mode: u64) -> io::Result<Self> {
        let lease = Self::unbound()?;
        lease
            .live
            .requested
            .store(mode, std::sync::atomic::Ordering::Relaxed);
        lease.call(0x22a000, mode, &mut [])?;
        Ok(lease)
    }
    pub(crate) fn configured(
        preferred: crate::Mode,
        extras: &[crate::Mode],
        passive: bool,
    ) -> io::Result<Self> {
        let mut custom = Vec::new();
        for m in std::iter::once(&preferred).chain(extras) {
            m.validate()?;
            if !crate::MODES.contains(m) && !custom.contains(m) {
                custom.push(*m)
            }
        }
        if custom.len() > 8 {
            return Err(io::Error::other("TOO_MANY_MODES"));
        }
        let flag = (passive as u64) << 32;
        if custom.is_empty() {
            return Self::request(preferred.index()? | flag);
        }
        let mut lease = Self::unbound()?;
        Arc::get_mut(&mut lease.live).unwrap().custom = custom;
        let index = lease.mode_index(preferred)? | flag;
        let mut data = index.to_le_bytes().to_vec();
        data.extend(1u32.to_le_bytes());
        data.extend((lease.live.custom.len() as u32).to_le_bytes());
        for mode in &lease.live.custom {
            for n in [mode.width, mode.height, mode.hz] {
                data.extend(n.to_le_bytes())
            }
        }
        lease
            .live
            .requested
            .store(index, std::sync::atomic::Ordering::Relaxed);
        lease.ioctl(0x22a02c, &data, &mut [])?;
        Ok(lease)
    }
    pub fn modes(&self) -> impl Iterator<Item = crate::Mode> + '_ {
        crate::MODES.iter().chain(&self.live.custom).copied()
    }
    pub(crate) fn mode_index(&self, mode: crate::Mode) -> io::Result<u64> {
        self.modes()
            .position(|m| m == mode)
            .map(|i| i as u64)
            .ok_or_else(|| io::Error::other("MODE_NOT_ADVERTISED"))
    }
    fn call(&self, code: u32, input: u64, out: &mut [u8]) -> io::Result<usize> {
        self.ioctl(code, &input.to_le_bytes(), out)
    }
    pub(crate) fn ioctl(&self, code: u32, bytes: &[u8], out: &mut [u8]) -> io::Result<usize> {
        let mut n = 0;
        let ok = unsafe {
            DeviceIoControl(
                self.live.file.as_raw_handle(),
                code,
                bytes.as_ptr().cast(),
                bytes.len() as u32,
                out.as_mut_ptr().cast(),
                out.len() as u32,
                &mut n,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }
    pub fn detach(self) -> io::Result<()> {
        let target = self.target();
        self.call(0x22a004, 0, &mut [])?;
        drop(self);
        // Departure is asynchronous. Wait briefly for the old path; another
        // owner may already have reacquired the slot, so never force removal.
        if let Ok(key) = target {
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(350) {
                if crate::screens()
                    .is_ok_and(|all| crate::screen::resolve_target(&all, key).is_none())
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        Ok(())
    }
    pub(crate) fn ready(&self, mode: crate::Mode) -> io::Result<bool> {
        let mut h = [0; 168];
        match self.call(0x22a014, 0, &mut h) {
            Ok(168) => Ok(word(&h, 16) == mode.width && word(&h, 20) == mode.height),
            Err(e) if e.raw_os_error() == Some(21) => Ok(false),
            Err(e) => Err(e),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
    pub fn target(&self) -> io::Result<(u64, u32, u32)> {
        let mut t = [0; 16];
        if self.call(0x22a008, 0, &mut t)? != 16 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((number(&t, 0), word(&t, 8), word(&t, 12)))
    }
    pub fn screen(&self) -> io::Result<Option<crate::Screen>> {
        let key = self.target()?;
        let all = crate::screens().map_err(io::Error::other)?;
        Ok(crate::screen::resolve_target(&all, key).cloned())
    }
    pub fn source(self) -> Virtual {
        let mut desc = [0u8; 136];
        let patches = self
            .call(0x22a018, 0, &mut desc)
            .is_ok_and(|n| n == 136 && matches!(word(&desc, 0), 1 | 2));
        let signal = if patches {
            Signal::open(&desc[8..])
        } else {
            None
        };
        Virtual {
            lease: self,
            sequence: 0,
            signal,
            atlas: patches && word(&desc, 0) == 2,
            patches,
            transferred: 0,
            partial: 0,
            atlases: 0,
            missed: 0,
            epoch: None,
            retry_gpu: None,
            qpc: 0,
            backend: "pending",
            gpu: true,
            transport: crate::Transport::Auto,
            dup: None,
            storage: vec![],
            gpu_error: None,
            cache: None,
        }
    }
}
pub(crate) fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
pub(crate) fn number(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
use crate::{Frame, Rect, Update};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> *mut c_void;
    fn WaitForSingleObject(object: *mut c_void, timeout: u32) -> u32;
}
struct Signal(OwnedHandle);
impl Signal {
    fn open(raw: &[u8]) -> Option<Self> {
        let name: Vec<_> = raw
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .chain([0])
            .collect();
        let handle = unsafe { OpenEventW(0x00100000, 0, name.as_ptr()) };
        if handle.is_null() {
            None
        } else {
            Some(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
        }
    }
    fn wait(&self, ms: u32) -> io::Result<()> {
        match unsafe { WaitForSingleObject(self.0.as_raw_handle(), ms) } {
            0 | 258 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}
pub struct Virtual {
    signal: Option<Signal>,
    patches: bool,
    atlas: bool,
    retry_gpu: Option<Instant>,
    pub epoch: Option<u64>,
    pub transferred: u64,
    pub partial: u64,
    pub atlases: u64,
    pub missed: u64,
    pub(crate) cache: Option<crate::desktop::Cache>,
    pub lease: Lease,
    pub sequence: u64,
    pub qpc: u64,
    pub backend: &'static str,
    pub gpu: bool,
    pub(crate) transport: crate::Transport,
    pub(crate) dup: Option<crate::Desktop>,
    storage: Vec<u8>,
    pub gpu_error: Option<String>,
}
impl Virtual {
    pub fn adapter(&self) -> Option<&str> {
        self.cache.as_ref().map(|c| c.name.as_str())
    }
    pub fn event_driven(&self) -> bool {
        self.signal.is_some()
    }
    pub(crate) fn accept(&mut self, h: &[u8], bytes: usize) {
        let id = number(h, 0);
        if self.sequence > 0 {
            self.missed += id.saturating_sub(self.sequence + 1)
        }
        self.sequence = id;
        self.qpc = number(h, 8);
        self.transferred += bytes as u64;
    }
    pub(crate) fn use_texture<T>(
        &mut self,
        has_base: bool,
        run: impl FnOnce(
            &mut crate::desktop::Cache,
            &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
            (usize, usize),
            Rect,
            &[TileCopy],
        ) -> windows::core::Result<T>,
    ) -> io::Result<Option<T>> {
        let mut packet = [0u8; 328];
        let delta = self.patches && (has_base || self.sequence == 0);
        let (code, len) = if delta && self.atlas {
            (0x22a020, 328)
        } else if delta {
            (0x22a01c, 192)
        } else {
            (0x22a010, 168)
        };
        let n = self.lease.call(code, self.sequence, &mut packet[..len])?;
        if n != len {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if number(&packet, 0) == self.sequence {
            return Ok(None);
        }
        let size = dimensions(&packet)?;
        let mut area = Rect {
            x: 0,
            y: 0,
            width: size.0,
            height: size.1,
        };
        let epoch = delta.then(|| number(&packet, 184));
        if delta {
            let x = word(&packet, 168) as usize;
            let y = word(&packet, 172) as usize;
            area = Rect {
                x,
                y,
                width: (word(&packet, 176) as usize).saturating_sub(x),
                height: (word(&packet, 180) as usize).saturating_sub(y),
            };
        }
        let (copies, extent) = tile_layout(&packet, size, area)?;
        let patch = (area.width, area.height) != size || !copies.is_empty();
        if !area.valid(size)
            || (patch
                && (!has_base
                    || self.epoch != epoch
                    || self.sequence.checked_add(1) != Some(number(&packet, 0))))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let value = crate::desktop::with_shared(
            &mut self.cache,
            number(&packet, 32),
            &packet[40..168],
            |cache, tex| {
                let mut desc = Default::default();
                unsafe { tex.GetDesc(&mut desc) }
                if (desc.Width as usize, desc.Height as usize) != extent
                    || desc.Format
                        != windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM
                {
                    return Err(windows::Win32::Foundation::E_INVALIDARG.into());
                }
                run(cache, tex, size, area, &copies)
            },
        )
        .map_err(io::Error::other)?;
        self.accept(&packet, extent.0 * extent.1 * 4);
        if !copies.is_empty() {
            self.atlases += 1
        }
        self.epoch = epoch;
        self.backend = "gpu";
        self.gpu_error = None;
        self.retry_gpu = None;
        if patch {
            self.partial += 1
        }
        Ok(Some(value))
    }
    fn shared(&mut self, has_base: bool) -> io::Result<Option<Update>> {
        self.use_texture(has_base, |c, tex, size, area, copies| {
            let pixels = crate::desktop::read(&c.dev, &c.ctx, &mut c.stage, tex)?;
            if !copies.is_empty() {
                let mut parts = Vec::with_capacity(copies.len());
                for copy in copies {
                    let mut buf = vec![];
                    pixels
                        .preview_into(
                            crate::View {
                                region: copy.from,
                                width: 64,
                                height: 64,
                            },
                            &mut buf,
                        )
                        .map_err(|_| {
                            windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG)
                        })?;
                    parts.push((copy.to, Frame::new(64, 64, buf).unwrap()));
                }
                return Ok(Update::Tiles(parts));
            }
            Ok(if size == (area.width, area.height) {
                Update::Full(pixels)
            } else {
                Update::Patch { area, pixels }
            })
        })
    }
    pub(crate) fn wait_for_event(&self, left: Duration) -> io::Result<()> {
        if let Some(s) = &self.signal {
            s.wait(left.as_millis().clamp(1, 250) as u32)
        } else {
            std::thread::sleep(Duration::from_millis(12).min(left));
            Ok(())
        }
    }
    fn staging(&mut self) -> io::Result<Option<Update>> {
        let mut h = [0u8; 168];
        if self.lease.call(0x22a014, 0, &mut h)? != 168 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if number(&h, 0) == self.sequence {
            return Ok(None);
        }
        let (w, y) = dimensions(&h)?;
        self.storage.resize(168 + w * y * 4, 0);
        let n = self
            .lease
            .call(0x22a00c, self.sequence, &mut self.storage)?;
        if n != self.storage.len() || dimensions(&self.storage)? != (w, y) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        h.copy_from_slice(&self.storage[..168]);
        self.accept(&h, w * y * 4);
        self.epoch = None;
        self.backend = "staging";
        Ok(Frame::new(w, y, self.storage[168..].to_vec()).map(Update::Full))
    }
    fn pull(&mut self, base: bool) -> io::Result<Option<Update>> {
        if self.gpu && self.retry_gpu.is_none_or(|at| Instant::now() >= at) {
            match self.shared(base && self.epoch.is_some()) {
                Ok(x) => return Ok(x),
                Err(e) if self.transport == crate::Transport::Shared => return Err(e),
                Err(e) if matches!(e.raw_os_error(), Some(21 | 5 | 6 | 1167)) => return Err(e),
                Err(e) => {
                    self.cache = None;
                    self.gpu_error = Some(e.to_string());
                    self.retry_gpu = Some(Instant::now() + Duration::from_secs(2));
                }
            }
        }
        self.staging()
    }
    fn acquire(&mut self, ms: u32, has_base: bool) -> io::Result<Option<Update>> {
        let start = Instant::now();
        let budget = Duration::from_millis(ms as u64);
        loop {
            match self.pull(has_base) {
                Ok(None) => (),
                Err(e)
                    if self.sequence == 0
                        && e.raw_os_error() == Some(21)
                        && start.elapsed() < budget => {}
                other => return other,
            }
            let left = budget.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(None);
            }
            self.wait_for_event(left)?;
        }
    }
}
fn dimensions(h: &[u8]) -> io::Result<(usize, usize)> {
    let (w, h) = (word(h, 16) as usize, word(h, 20) as usize);
    if (1..=4096).contains(&w) && (1..=4096).contains(&h) {
        Ok((w, h))
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}
impl crate::Source for Virtual {
    fn invalidate(&mut self) {
        self.sequence = 0;
        self.qpc = 0;
        self.epoch = None;
        self.retry_gpu = None;
    }
    fn generation(&self) -> Option<u64> {
        self.epoch
    }
    fn next(&mut self, ms: u32) -> windows::core::Result<Option<Frame>> {
        match self.update(ms, false)? {
            Some(Update::Full(frame)) => Ok(Some(frame)),
            None => Ok(None),
            _ => Err(windows::Win32::Foundation::E_UNEXPECTED.into()),
        }
    }
    fn update(&mut self, ms: u32, has_base: bool) -> windows::core::Result<Option<Update>> {
        if self.transport == crate::Transport::Dxgi {
            self.lease.target().map_err(|e| {
                windows::core::Error::new(
                    windows::core::HRESULT::from_win32(e.raw_os_error().unwrap_or(5) as u32),
                    e.to_string(),
                )
            })?;
            if self.dup.is_none() {
                self.select(crate::Transport::Dxgi).map_err(|e| {
                    windows::core::Error::new(
                        windows::Win32::Graphics::Dxgi::DXGI_ERROR_ACCESS_LOST,
                        e.to_string(),
                    )
                })?;
            }
            match self.dup.as_mut().unwrap().next(ms) {
                Ok(Some(f)) => {
                    self.backend = "dxgi";
                    self.sequence += 1;
                    self.transferred += f.bgra().len() as u64;
                    return Ok(Some(Update::Full(f)));
                }
                Ok(None) => return Ok(None),
                Err(e) => {
                    self.dup = None;
                    self.invalidate();
                    return Err(e);
                }
            }
        }
        self.acquire(ms, has_base).map_err(|e| {
            self.sequence = 0;
            self.cache = None;
            self.qpc = 0;
            self.epoch = None;
            self.retry_gpu = None;
            windows::core::Error::new(
                windows::core::HRESULT::from_win32(e.raw_os_error().unwrap_or(13) as u32),
                e.to_string(),
            )
        })
    }
}
pub(crate) struct TileCopy {
    pub from: Rect,
    pub to: Rect,
}
fn tile_layout(
    p: &[u8; 328],
    size: (usize, usize),
    area: Rect,
) -> io::Result<(Vec<TileCopy>, (usize, usize))> {
    let count = word(p, 192) as usize;
    let cols = word(p, 196) as usize;
    if count == 0 {
        return Ok((Vec::new(), (area.width, area.height)));
    }
    if count > 64 || cols != count.min(8) || size.0 < 64 || size.1 < 64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut list = Vec::with_capacity(count);
    for i in 0..count {
        let x = p[200 + 2 * i] as usize * 64;
        let y = p[201 + 2 * i] as usize * 64;
        if x >= size.0 || y >= size.1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        list.push(TileCopy {
            from: Rect {
                x: i % cols * 64,
                y: i / cols * 64,
                width: 64,
                height: 64,
            },
            to: Rect {
                x: x.min(size.0 - 64),
                y: y.min(size.1 - 64),
                width: 64,
                height: 64,
            },
        })
    }
    Ok((list, (cols * 64, count.div_ceil(cols) * 64)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atlas_clamps_partial_edge_and_rejects_invalid_descriptors() {
        let mut data = [0u8; 328];
        let full = Rect {
            x: 0,
            y: 0,
            width: 1366,
            height: 768,
        };
        data[192] = 2;
        data[196] = 2;
        data[202] = 21;
        data[203] = 11;
        let (tiles, extent) = tile_layout(&data, (1366, 768), full).unwrap();
        assert_eq!(extent, (128, 64));
        assert_eq!(
            tiles[1].to,
            Rect {
                x: 1302,
                y: 704,
                width: 64,
                height: 64
            }
        );
        for (i, v) in [(192, 65), (196, 0), (196, 3), (200, 22), (201, 12)] {
            let mut invalid = data;
            invalid[i] = v;
            assert!(tile_layout(&invalid, (1366, 768), full).is_err())
        }
    }
}
