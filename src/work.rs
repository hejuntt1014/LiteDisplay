use crate::{Difference, Frame, Lease, Mode, Reader, Rect, Revision, Screen, Virtual, screens};
use std::{
    io,
    time::{Duration, Instant},
};
fn state(message: &str) -> io::Error {
    io::Error::other(message)
}
fn timeout() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "TIMEOUT")
}

impl Lease {
    // Windows may restore a saved multi-monitor layout on arrival. A sibling
    // is eligible only if its pre-arrival mode still matches its own request.
    fn restore_sibling(&self, before: &[Screen], current: &[Screen]) -> bool {
        for old in before {
            if old.primary || old.mirrored || old.rotation != 0 {
                continue;
            }
            let Some(now) = current
                .iter()
                .find(|s| s.id == old.id && s.adapter == old.adapter && s.target == old.target)
            else {
                continue;
            };
            if now.primary
                || now.mirrored
                || now.rotation != 0
                || (now.size() == old.size() && (now.hz - old.hz).abs() < 1.0)
            {
                continue;
            }
            let Some(owner) = self.sibling(old) else {
                continue;
            };
            let Ok(_change) = owner.live.switching.try_lock() else {
                continue;
            };
            let idx = (owner
                .live
                .requested
                .load(std::sync::atomic::Ordering::Relaxed)
                & 0xffff_ffff) as usize;
            let Some(m) = owner.modes().nth(idx) else {
                continue;
            };
            if old.size() == (m.width as usize, m.height as usize)
                && (old.hz - m.hz as f64).abs() < 1.0
                && owner.set_source_mode(now, m).is_ok()
            {
                return true;
            }
        }
        false
    }
    fn set_source_mode(&self, screen: &Screen, mode: Mode) -> io::Result<()> {
        use windows::{Win32::Graphics::Gdi::*, core::PCWSTR};
        if screen.primary || screen.mirrored || screen.device.is_empty() || screen.rotation != 0 {
            return Err(state("UNSAFE_TARGET"));
        }
        if screens().map_err(io::Error::other)?.iter().any(|other| {
            (other.adapter, other.target) != (screen.adapter, screen.target)
                && (other.adapter != screen.adapter || other.primary)
                && i64::from(other.x) < i64::from(screen.x) + i64::from(mode.width)
                && i64::from(screen.x) < i64::from(other.x) + i64::from(other.width)
                && i64::from(other.y) < i64::from(screen.y) + i64::from(mode.height)
                && i64::from(screen.y) < i64::from(other.y) + i64::from(other.height)
        }) {
            return Err(state("LAYOUT_CONFLICT"));
        }
        let device: Vec<u16> = screen.device.encode_utf16().chain([0]).collect();
        let ptr = PCWSTR(device.as_ptr());
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if !unsafe { EnumDisplaySettingsW(ptr, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() {
            return Err(state("NO_SOURCE_MODE"));
        }
        dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
        dm.dmPelsWidth = mode.width;
        dm.dmPelsHeight = mode.height;
        dm.dmDisplayFrequency = mode.hz;
        for flag in [CDS_TEST, CDS_TYPE(0)] {
            if !self.screen()?.is_some_and(|s| screen.same_layout(&s)) {
                return Err(state("TARGET_CHANGED"));
            }
            let result = unsafe { ChangeDisplaySettingsExW(ptr, Some(&dm), None, flag, None) };
            if result != DISP_CHANGE_SUCCESSFUL {
                return Err(state(&format!("MODE_UNAVAILABLE ({})", result.0)));
            }
        }
        Ok(())
    }
    /// Read only the currently owned target. Windows can restore an old
    /// resolution on a topology change. Repair only this same file's target.
    /// A true second value requires dropping any prior coordinate binding.
    pub fn reconcile(&self, expected: &Screen, limit: Duration) -> io::Result<(Screen, bool)> {
        let now = self.screen()?.ok_or_else(|| state("TARGET_MISSING"))?;
        if now.id != expected.id
            || now.adapter != expected.adapter
            || now.target != expected.target
            || now.primary
            || now.mirrored
            || now.rotation != 0
        {
            return Err(state("TARGET_CHANGED"));
        }
        let requested = self
            .modes()
            .nth(
                (self
                    .live
                    .requested
                    .load(std::sync::atomic::Ordering::Relaxed)
                    & 0xffffffff) as usize,
            )
            .ok_or_else(|| state("MODE_NOT_ADVERTISED"))?;
        if now.size() == (requested.width as usize, requested.height as usize)
            && (now.hz - requested.hz as f64).abs() < 1.0
        {
            let moved = !now.same_layout(expected);
            return Ok((now, moved));
        }
        let fixed = self.resize(requested, limit)?;
        if fixed.id != expected.id {
            return Err(state("TARGET_CHANGED"));
        }
        Ok((fixed, true))
    }
    /// Change the active source without detaching the connector. Roll back if the
    /// resulting desktop path or swap-chain dimensions cannot be verified.
    pub fn resize(&self, mode: Mode, limit: Duration) -> io::Result<Screen> {
        let _change = self
            .live
            .switching
            .try_lock()
            .map_err(|_| state("MODE_BUSY"))?;
        let requested = self.mode_index(mode)?;
        let passive = self
            .live
            .requested
            .load(std::sync::atomic::Ordering::Relaxed)
            & (1u64 << 32);
        let before = screens().map_err(io::Error::other)?;
        let old = crate::screen::resolve_target(&before, self.target()?)
            .ok_or_else(|| state("TARGET_MISSING"))?;
        let (adapter, id) = (old.adapter, old.target);
        if old.primary || old.mirrored || old.rotation != 0 {
            return Err(state("UNSAFE_TARGET"));
        }
        let previous = Mode::new(old.width, old.height, old.hz.round() as u32);
        if mode == previous && (passive != 0 || self.ready(mode)?) {
            self.live
                .requested
                .store(passive | requested, std::sync::atomic::Ordering::Relaxed);
            return Ok(old.clone());
        }
        self.set_source_mode(old, mode)?;
        let start = Instant::now();
        let mut last: Option<Screen> = None;
        while start.elapsed() < limit {
            if let Ok(paths) = screens()
                && let Some(s) = paths
                    .iter()
                    .find(|s| s.adapter == adapter && s.target == id)
                && s.id == old.id
                && !s.primary
                && !s.mirrored
                && s.rotation == 0
                && s.dpi != 0
                && s.width == mode.width
                && s.height == mode.height
                && (s.hz - mode.hz as f64).abs() < 1.0
                && before
                    .iter()
                    .filter(|p| p.adapter != adapter || p.primary)
                    .all(|p| paths.iter().any(|n| p.same_layout(n)))
            {
                if last.as_ref().is_some_and(|prev| prev.same_layout(s))
                    && (passive != 0 || self.ready(mode).unwrap_or(false))
                {
                    self.live
                        .requested
                        .store(passive | requested, std::sync::atomic::Ordering::Relaxed);
                    return Ok(s.clone());
                }
                last = Some(s.clone());
            } else {
                last = None
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if let Ok(Some(now)) = self.screen()
            && now.id == old.id
            && (now.size() != old.size() || (now.hz - old.hz).abs() >= 1.0)
        {
            self.set_source_mode(&now, previous)?;
        }
        Err(state("RESIZE_UNCONFIRMED"))
    }
    /// Open one monitor. Do not move or enable any other path.
    pub fn extended(mode: Mode, limit: Duration) -> io::Result<(Self, Screen)> {
        Self::activate(mode, limit, false, &[])
    }
    pub fn extended_display_only(mode: Mode, limit: Duration) -> io::Result<(Self, Screen)> {
        Self::activate(mode, limit, true, &[])
    }
    pub fn with_modes(mode: Mode, extras: &[Mode], limit: Duration) -> io::Result<(Self, Screen)> {
        Self::activate(mode, limit, false, extras)
    }
    fn activate(
        mode: Mode,
        limit: Duration,
        passive: bool,
        extras: &[Mode],
    ) -> io::Result<(Self, Screen)> {
        if limit.is_zero() {
            return Err(timeout());
        }
        let start = Instant::now();
        let first = if limit >= Duration::from_millis(2800) {
            (limit.min(Duration::from_secs(5)) * 3 / 5)
                .clamp(Duration::from_millis(1600), Duration::from_millis(2400))
        } else {
            limit
        };
        match Self::open_path(mode, first, passive, extras) {
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock
                    && limit.saturating_sub(start.elapsed()) > Duration::from_millis(500) =>
            {
                // One fresh arrival if the OS never activated the path or
                // retained an incompatible mode. No retry for busy or denied.
                std::thread::sleep(Duration::from_millis(200));
                let (mut lease, screen) =
                    Self::open_path(mode, limit.saturating_sub(start.elapsed()), passive, extras)?;
                lease.attempts = 2;
                Ok((lease, screen))
            }
            other => other,
        }
    }
    fn open_path(
        mode: Mode,
        limit: Duration,
        passive: bool,
        extras: &[Mode],
    ) -> io::Result<(Self, Screen)> {
        let baseline = screens().map_err(io::Error::other)?;
        if !baseline.iter().any(|s| s.primary) {
            return Err(state("NO_PRIMARY"));
        }
        let start = Instant::now();
        let lease = Self::configured(mode, extras, passive)?;
        let mut attempts = 0;
        let retry_at = [150, 650, 1500];
        let mut repairs = 0;
        let key = lease.target()?;
        let mut previous: Option<Screen> = None;
        let mut reason = "no active path";
        while start.elapsed() < limit {
            if let Ok(all) = screens() {
                if let Some(s) = crate::screen::resolve_target(&all, key) {
                    let (adapter, target) = (s.adapter, s.target);
                    reason = if s.primary || s.mirrored {
                        if s.mirrored
                            && attempts < retry_at.len()
                            && start.elapsed() >= Duration::from_millis(retry_at[attempts])
                            && previous.as_ref().is_some_and(|old| old.same_layout(s))
                        {
                            crate::screen::extend_clone(&baseline, &all, s, mode, key);
                            attempts += 1;
                        }
                        "not an independent extension"
                    } else if s.rotation != 0 || s.id.is_empty() || s.dpi == 0 {
                        "invalid monitor identity or orientation"
                    } else if s.width != mode.width
                        || s.height != mode.height
                        || (s.hz - mode.hz as f64).abs() >= 1.0
                    {
                        // Windows can reuse an older, scaled source mode for a reattached target.
                        // Never write to the registry or request a topology-wide reset.
                        if attempts < retry_at.len()
                            && start.elapsed() >= Duration::from_millis(retry_at[attempts])
                            && previous.as_ref().is_some_and(|old| old.same_layout(s))
                        {
                            lease.set_source_mode(s, mode)?;
                            attempts += 1;
                        }
                        "mode not applied"
                    } else if !previous.as_ref().is_some_and(|old| old.same_layout(s)) {
                        "waiting for stable path"
                    } else if !baseline.iter().all(|old| {
                        // A departing LiteDisplay path can still be reported by Windows.
                        // Trust the new file's target and first frame, never the prior GDI name.
                        let current = all
                            .iter()
                            .find(|now| now.adapter == old.adapter && now.target == old.target);
                        if old.adapter == adapter && !old.primary && !old.mirrored {
                            // Only positions of sibling leases may shift automatically.
                            old.target == target || current.is_none_or(|now| old.same_surface(now))
                        } else {
                            current.is_some_and(|now| old.same_layout(now))
                        }
                    }) {
                        if repairs < 3
                            && start.elapsed() >= Duration::from_millis(150 + repairs * 150)
                            && lease.restore_sibling(&baseline, &all)
                        {
                            repairs += 1;
                        }
                        "another display changed"
                    } else if passive || lease.ready(mode)? {
                        lease.remember(key.2);
                        return Ok((lease, s.clone()));
                    } else {
                        "waiting for first frame"
                    };
                    previous = Some(s.clone());
                } else {
                    previous = None;
                    reason = "no active path";
                }
            }
            std::thread::sleep(
                Duration::from_millis(25).min(limit.saturating_sub(start.elapsed())),
            );
        }
        let retry = matches!(
            reason,
            "no active path" | "mode not applied" | "waiting for stable path"
        );
        let _ = lease.detach();
        Err(io::Error::new(
            if retry {
                io::ErrorKind::WouldBlock
            } else {
                io::ErrorKind::Other
            },
            format!("NO_EXTENSION ({reason})"),
        ))
    }
}

/// A single in-process owner. UI and automation can keep independent revision tokens.
pub struct WorkScreen {
    screen: Screen,
    pub(crate) reader: Reader<Virtual>,
    recovery: Duration,
    recoveries: u64,
}
impl WorkScreen {
    pub fn open(mode: Mode, limit: Duration) -> io::Result<Self> {
        Self::with_modes(mode, &[], limit)
    }
    pub fn with_modes(mode: Mode, extras: &[Mode], limit: Duration) -> io::Result<Self> {
        let start = Instant::now();
        let (lease, screen) = Lease::with_modes(mode, extras, limit)?;
        let mut this = Self {
            screen,
            reader: Reader::new(lease.source()),
            recovery: Duration::from_millis(750),
            recoveries: 0,
        };
        this.refresh(limit.saturating_sub(start.elapsed()))?;
        Ok(this)
    }
    pub fn resize(&mut self, mode: Mode, limit: Duration) -> io::Result<&Screen> {
        self.ensure()?;
        let start = Instant::now();
        let path = self.reader.source().transport();
        if path == crate::Transport::Dxgi {
            self.select(crate::Transport::Auto)?;
        }
        self.reader.invalidate();
        self.screen = self.reader.source().lease.resize(mode, limit)?;
        if path == crate::Transport::Dxgi && self.select(path).is_err() {
            self.select(crate::Transport::Auto)?;
        }
        self.refresh(limit.saturating_sub(start.elapsed()))?;
        Ok(&self.screen)
    }
    pub fn screen(&self) -> &Screen {
        &self.screen
    }
    pub fn reader(&self) -> &Reader<Virtual> {
        &self.reader
    }
    /// Recovery never targets a different adapter or connector automatically.
    pub fn recoveries(&self) -> u64 {
        self.recoveries
    }
    pub fn set_recovery_budget(&mut self, budget: Duration) {
        self.recovery = budget.min(Duration::from_secs(5))
    }
    fn ensure(&mut self) -> io::Result<()> {
        let start = Instant::now();
        let mut lost = false;
        loop {
            let actual = self.reader.source().lease.screen();
            if let Ok(Some(now)) = &actual
                && now.same_surface(&self.screen)
            {
                if lost || !now.same_layout(&self.screen) {
                    self.reader.invalidate();
                    self.recoveries += 1
                }
                self.screen = now.clone();
                return Ok(());
            }
            self.reader.invalidate();
            if let Err(e) = &actual
                && (e.kind() == io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(6 | 1167)))
            {
                return Err(actual.err().unwrap());
            }
            if let Ok(Some(s)) = &actual
                && (s.id != self.screen.id || s.primary || s.mirrored || s.rotation != 0)
            {
                return Err(state("TARGET_CHANGED"));
            }
            if start.elapsed() >= Duration::from_millis(60)
                && start.elapsed() < self.recovery
                && let Ok(Some(s)) = &actual
                && s.id == self.screen.id
                && s.adapter == self.screen.adapter
                && s.target == self.screen.target
                && (s.size() != self.screen.size() || (s.hz - self.screen.hz).abs() >= 1.0)
            {
                let (fixed, _) = self
                    .reader
                    .source()
                    .lease
                    .reconcile(&self.screen, self.recovery.saturating_sub(start.elapsed()))?;
                if !fixed.same_surface(&self.screen) {
                    return Err(state("MODE_CHANGED"));
                }
                self.screen = fixed;
                self.recoveries += 1;
                return Ok(());
            }
            if start.elapsed() >= self.recovery {
                return Err(actual.err().unwrap_or_else(|| state("MODE_CHANGED")));
            }
            lost = true;
            std::thread::sleep(
                Duration::from_millis(25).min(self.recovery.saturating_sub(start.elapsed())),
            );
        }
    }
    /// Rebind the original file's current mode after an external display change.
    /// Always invalidates coordinates. Never changes the Windows primary.
    pub fn rebind(&mut self, limit: Duration) -> io::Result<&Screen> {
        self.reader.invalidate();
        let start = Instant::now();
        let mut last: Option<Screen> = None;
        loop {
            if let Some(now) = self.reader.source().lease.screen()? {
                if now.primary
                    || now.mirrored
                    || now.rotation != 0
                    || now.id != self.screen.id
                    || now.adapter != self.screen.adapter
                    || now.target != self.screen.target
                {
                    return Err(state("TARGET_CHANGED"));
                }
                if now.dpi > 0 && last.as_ref().is_some_and(|s| s.same_layout(&now)) {
                    self.screen = now;
                    self.select(crate::Transport::Auto)?;
                    self.refresh(limit.saturating_sub(start.elapsed()))?;
                    self.recoveries += 1;
                    return Ok(&self.screen);
                }
                last = Some(now)
            }
            if start.elapsed() >= limit {
                return Err(timeout());
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    /// Obtain the current frame. A timeout retains only a validated static frame.
    /// A swap-chain reset reacquires a full baseline with a bounded recovery budget.
    pub fn refresh(&mut self, wait: Duration) -> io::Result<&Frame> {
        let start = Instant::now();
        let mut retry: Option<Instant> = None;
        loop {
            self.ensure()?;
            let budget = if retry.is_some() {
                10
            } else {
                wait.saturating_sub(start.elapsed()).as_millis().min(30_000) as u32
            };
            match self.reader.poll(budget) {
                Ok(_) => {
                    self.ensure()?;
                    if self
                        .reader
                        .latest()
                        .is_some_and(|f| f.size() == self.screen.size())
                    {
                        if retry.is_some() {
                            self.recoveries += 1;
                        }
                        return Ok(self.reader.latest().unwrap());
                    }
                    self.reader.invalidate();
                }
                Err(e)
                    if matches!(
                        e.code().0 as u32,
                        0x80070015 | 0x887a0005 | 0x887a0007 | 0x887a0026
                    ) =>
                {
                    self.reader.invalidate();
                    if self.reader.source().transport() == crate::Transport::Dxgi {
                        self.select(crate::Transport::Auto)?
                    }
                }
                Err(e) => return Err(io::Error::other(e)),
            }
            let elapsed = retry.get_or_insert_with(Instant::now).elapsed();
            if elapsed >= self.recovery {
                return Err(state("FRAME_UNAVAILABLE"));
            }
            std::thread::sleep(Duration::from_millis(20).min(self.recovery - elapsed));
        }
    }
    /// Reject old coordinates even if the same slot was released and reused.
    /// Caller must separately check window identity, bounds and application state.
    pub fn validate(&mut self, revision: &Revision, area: Rect) -> io::Result<()> {
        self.refresh(Duration::ZERO)?;
        match self.reader.since(revision, area) {
            Difference::Same => Ok(()),
            _ => Err(state("STALE_OBSERVATION")),
        }
    }
    /// Wait for an application-specific pixel condition. A received frame or
    /// a quiet desktop alone does not establish task success.
    pub fn wait_for(
        &mut self,
        limit: Duration,
        mut ready: impl FnMut(&Frame) -> bool,
    ) -> io::Result<Revision> {
        let start = Instant::now();
        let mut wait = Duration::ZERO;
        loop {
            let before = Instant::now();
            if ready(self.refresh(wait)?) {
                return self.reader.token().ok_or_else(timeout);
            }
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(timeout());
            }
            if !wait.is_zero() {
                std::thread::sleep(
                    Duration::from_millis(8)
                        .min(left)
                        .saturating_sub(before.elapsed()),
                );
            }
            wait = Duration::from_millis(250).min(limit.saturating_sub(start.elapsed()));
        }
    }
    /// Require a change after a particular observation and then wait for
    /// quiet in the requested physical region. Never silently accepts a rebind.
    pub fn after_change(
        &mut self,
        base: &Revision,
        area: Rect,
        quiet: Duration,
        limit: Duration,
    ) -> io::Result<Revision> {
        let start = Instant::now();
        self.ensure()?;
        let left = || limit.saturating_sub(start.elapsed());
        match self.reader.since(base, area) {
            Difference::Resync => return Err(state("STALE_OBSERVATION")),
            Difference::Same => {
                if self
                    .reader
                    .wait_change(area, left())
                    .map_err(io::Error::other)?
                    .is_none()
                {
                    return Err(timeout());
                }
            }
            Difference::Changed(_) => (),
        }
        if !self
            .reader
            .wait_quiet(area, quiet, left())
            .map_err(io::Error::other)?
        {
            return Err(timeout());
        }
        self.ensure()?;
        if self.reader.since(base, area) == Difference::Resync {
            return Err(state("STALE_OBSERVATION"));
        }
        self.reader.token().ok_or_else(timeout)
    }
    pub fn close(self) -> io::Result<()> {
        self.reader.into_source().lease.detach()
    }
}
