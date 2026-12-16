//! Explicit opt-in for a visible task that needs continuous presentation.
//! It does not unlock the desktop or modify any power plan.
use std::{cell::Cell, io, marker::PhantomData, rc::Rc};
const CONTINUOUS: u32 = 0x80000000;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetThreadExecutionState(flags: u32) -> u32;
}
thread_local! { static CLAIM:Cell<(u32,u32)>=const{Cell::new((0,0))}; }
#[must_use = "hold the guard only for the duration of the interactive task"]
pub struct DisplayActivity(PhantomData<Rc<()>>);
impl DisplayActivity {
    pub fn begin() -> io::Result<Self> {
        CLAIM.with(|c| {
            let (n, last) = c.get();
            if n == 0 {
                let before = unsafe { SetThreadExecutionState(CONTINUOUS | 3) };
                if before == 0 {
                    return Err(io::Error::last_os_error());
                }
                c.set((1, before))
            } else {
                c.set((n + 1, last))
            }
            Ok(Self(PhantomData))
        })
    }
}
impl Drop for DisplayActivity {
    fn drop(&mut self) {
        let _ = CLAIM.try_with(|c| {
            let (n, saved) = c.get();
            if n == 1 {
                unsafe {
                    SetThreadExecutionState(CONTINUOUS | saved);
                }
            }
            c.set((n.saturating_sub(1), saved))
        });
    }
}
