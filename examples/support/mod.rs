use litedisplay::*;

use windows::{
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
    core::w,
};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Window(pub HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
impl Window {
    pub fn new(screen: &Screen) -> Result<Self> {
        if screen.primary || screen.mirrored {
            return Err("requires a non-primary extended lab monitor".into());
        }
        unsafe {
            let h = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("LiteDisplay pixel lab"),
                WS_POPUP | WS_VISIBLE,
                screen.x,
                screen.y,
                screen.width as i32,
                screen.height as i32,
                None,
                None,
                None,
                None,
            )?;
            let _ = UpdateWindow(h);
            Ok(Self(h))
        }
    }
    pub fn draw(&self, color: u32, area: RECT) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            let dc = GetDC(Some(self.0));
            let brush = CreateSolidBrush(COLORREF(color));
            assert_ne!(FillRect(dc, &area, brush), 0);
            let _ = DeleteObject(brush.into());
            ReleaseDC(Some(self.0), dc);
            let _ = GdiFlush();
        }
    }
}
