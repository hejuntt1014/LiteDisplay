//! Track visible client pixels on the leased display. This is not PrintWindow.
use crate::{Bounds, Rect, Revision, Screen, View, WorkScreen};
use std::{io, time::Duration};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::ClientToScreen,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientWindow {
    hwnd: usize,
    pid: u32,
    thread: u32,
    class: Vec<u16>,
}
pub struct WindowImage {
    owner: ClientWindow,
    pub area: Rect,
    pub revision: Revision,
    pub view: View,
    pub png: Vec<u8>,
}
impl ClientWindow {
    pub fn bind(handle: usize, expected_pid: u32) -> io::Result<Self> {
        unsafe {
            let h = HWND(handle as *mut _);
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(h, Some(&mut pid));
            let mut buf = [0u16; 256];
            let n = GetClassNameW(h, &mut buf);
            if thread == 0 || pid == 0 || pid != expected_pid || n <= 0 {
                return Err(io::Error::other("WINDOW_IDENTITY"));
            }
            Ok(Self {
                hwnd: handle,
                pid,
                thread,
                class: buf[..n as usize].to_vec(),
            })
        }
    }
    pub fn area(&self, s: &Screen) -> io::Result<Rect> {
        unsafe {
            let h = HWND(self.hwnd as *mut _);
            if Self::bind(self.hwnd, self.pid)? != *self
                || !IsWindowVisible(h).as_bool()
                || IsIconic(h).as_bool()
            {
                return Err(io::Error::other("WINDOW_UNAVAILABLE"));
            }
            let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            if old.0.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut r = RECT::default();
            let mut p = POINT::default();
            let ok = GetClientRect(h, &mut r).is_ok() && ClientToScreen(h, &mut p).as_bool();
            let _ = SetThreadDpiAwarenessContext(old);
            if !ok {
                return Err(io::Error::other("WINDOW_GEOMETRY"));
            }
            s.local(Bounds {
                x: p.x,
                y: p.y,
                width: r.right as u32,
                height: r.bottom as u32,
            })
            .ok_or_else(|| io::Error::other("WINDOW_OUTSIDE_LEASE"))
        }
    }
    pub fn snapshot(&self, work: &mut WorkScreen, max_width: usize) -> io::Result<WindowImage> {
        let area = self.area(work.screen())?;
        work.refresh(Duration::ZERO)?;
        if self.area(work.screen())? != area {
            return Err(io::Error::other("WINDOW_MOVED"));
        }
        let r = work.reader();
        let view = View::fit(area, max_width, area.height).ok_or(io::ErrorKind::InvalidInput)?;
        let png = r.latest().unwrap().encode_png(view)?;
        if self.area(work.screen())? != area {
            return Err(io::Error::other("WINDOW_MOVED"));
        }
        Ok(WindowImage {
            owner: self.clone(),
            area,
            revision: r.token().unwrap(),
            view,
            png,
        })
    }
    pub fn validate(&self, work: &mut WorkScreen, img: &WindowImage) -> io::Result<()> {
        if self != &img.owner {
            return Err(io::Error::other("WINDOW_IDENTITY"));
        }
        work.validate(&img.revision, img.area)?;
        if self.area(work.screen())? != img.area {
            return Err(io::Error::other("WINDOW_MOVED"));
        }
        Ok(())
    }
}
