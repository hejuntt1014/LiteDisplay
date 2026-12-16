use windows::{
    Win32::{Devices::Display::*, Foundation::*, Graphics::Gdi::*, UI::HiDpi::*},
    core::*,
};
mod indirect;
pub(crate) use indirect::{extend_clone, resolve_target};
#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct Screen {
    pub id: String,
    pub device: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub working_area: Option<Bounds>,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub hz: f64,
    pub rotation: u32,
    pub primary: bool,
    pub mirrored: bool,
    pub adapter: u64,
    pub target: u32,
}
impl Screen {
    pub fn size(&self) -> (usize, usize) {
        (self.width as usize, self.height as usize)
    }
    /// Convert a desktop rectangle to local physical pixels without clipping.
    pub fn local(&self, b: Bounds) -> Option<crate::Rect> {
        let r = crate::Rect {
            x: usize::try_from(b.x.checked_sub(self.x)?).ok()?,
            y: usize::try_from(b.y.checked_sub(self.y)?).ok()?,
            width: b.width as usize,
            height: b.height as usize,
        };
        r.valid(self.size()).then_some(r)
    }
    pub fn desktop_point(&self, (x, y): (usize, usize)) -> Option<(i32, i32)> {
        if x >= self.width as usize || y >= self.height as usize {
            return None;
        }
        Some((
            self.x.checked_add(i32::try_from(x).ok()?)?,
            self.y.checked_add(i32::try_from(y).ok()?)?,
        ))
    }
    /// Windows may compact the desktop when another virtual output departs.
    /// A physical origin is not a monitor identity.
    pub fn same_surface(&self, s: &Self) -> bool {
        self.id == s.id
            && self.target == s.target
            && self.adapter == s.adapter
            && self.device == s.device
            && self.size() == s.size()
            && self.primary == s.primary
            && self.mirrored == s.mirrored
            && self.rotation == s.rotation
            && self.dpi == s.dpi
            && (self.hz - s.hz).abs() < 0.1
    }
    pub(crate) fn same_layout(&self, s: &Self) -> bool {
        self.same_surface(s) && self.x == s.x && self.y == s.y
    }
}
pub fn screens() -> Result<Vec<Screen>> {
    for _ in 0..4 {
        match query() {
            Err(e) if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => continue,
            other => return other,
        }
    }
    query()
}
fn query() -> Result<Vec<Screen>> {
    unsafe {
        let (mut n, mut m) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m).ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut n,
            paths.as_mut_ptr(),
            &mut m,
            modes.as_mut_ptr(),
            None,
        )
        .ok()?;
        paths.truncate(n as usize);
        let mut list = vec![];
        for path in &paths {
            let s = path.sourceInfo;
            let t = path.targetInfo;
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: s.adapterId,
                    id: s.id,
                },
                ..Default::default()
            };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: t.adapterId,
                    id: t.id,
                },
                ..Default::default()
            };
            WIN32_ERROR(DisplayConfigGetDeviceInfo(&mut source.header) as u32).ok()?;
            WIN32_ERROR(DisplayConfigGetDeviceInfo(&mut target.header) as u32).ok()?;
            let mode = modes
                .get(s.Anonymous.modeInfoIdx as usize)
                .ok_or_else(|| Error::from(E_FAIL))?
                .Anonymous
                .sourceMode;
            let mut dpi = 0;
            let mut y = 0;
            let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mon = MonitorFromPoint(
                POINT {
                    x: mode.position.x,
                    y: mode.position.y,
                },
                MONITOR_DEFAULTTONULL,
            );
            let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let working_area = GetMonitorInfoW(mon, &mut info).as_bool().then(|| {
                let r = info.rcWork;
                Bounds {
                    x: r.left,
                    y: r.top,
                    width: (r.right - r.left).max(0) as u32,
                    height: (r.bottom - r.top).max(0) as u32,
                }
            });
            if !old.0.is_null() {
                SetThreadDpiAwarenessContext(old);
            }
            let st = |b: &[u16]| String::from_utf16_lossy(b.split(|x| *x == 0).next().unwrap());
            let mirrored = paths
                .iter()
                .filter(|p| p.sourceInfo.id == s.id && p.sourceInfo.adapterId == s.adapterId)
                .count()
                > 1;
            list.push(Screen {
                id: st(&target.monitorDevicePath),
                device: st(&source.viewGdiDeviceName),
                name: st(&target.monitorFriendlyDeviceName),
                x: mode.position.x,
                y: mode.position.y,
                working_area,
                width: mode.width,
                height: mode.height,
                dpi,
                hz: t.refreshRate.Numerator as f64 / t.refreshRate.Denominator.max(1) as f64,
                rotation: (t.rotation.0 as u32).saturating_sub(1) * 90,
                primary: mode.position.x == 0 && mode.position.y == 0,
                mirrored,
                adapter: (t.adapterId.HighPart as u64) << 32 | t.adapterId.LowPart as u64,
                target: t.id,
            });
        }
        Ok(list)
    }
}
