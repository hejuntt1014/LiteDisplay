//! Physical pixel dimensions and integer refresh rates.
use std::{io, str::FromStr};
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
}
#[path = "../driver/limits.rs"]
mod limits;
impl Mode {
    pub fn validate(self) -> io::Result<()> {
        if limits::lite_valid_mode(self.width, self.height, self.hz) {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unsupported resolution or refresh rate",
            ))
        }
    }
    pub const fn new(width: u32, height: u32, hz: u32) -> Self {
        Self { width, height, hz }
    }
    pub fn index(self) -> io::Result<u64> {
        MODES
            .iter()
            .position(|m| *m == self)
            .map(|i| i as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "unsupported mode"))
    }
    pub fn at(index: u64) -> io::Result<Self> {
        MODES
            .get(index as usize)
            .copied()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "unsupported mode"))
    }
}
impl FromStr for Mode {
    type Err = io::Error;
    fn from_str(s: &str) -> io::Result<Self> {
        if let Ok(id) = s.parse::<u64>() {
            return Self::at(id);
        }
        let (size, rate) = s.split_once('@').unwrap_or((s, "60"));
        let err = || io::Error::new(io::ErrorKind::InvalidInput, "expected WIDTHxHEIGHT@HZ");
        let (w, h) = size.split_once('x').ok_or_else(err)?;
        let number = |s: &str| s.parse().map_err(|_| err());
        let mode = Self::new(number(w)?, number(h)?, number(rate)?);
        mode.validate()?;
        Ok(mode)
    }
}
impl Default for Mode {
    fn default() -> Self {
        MODES[0]
    }
}
pub const MODES: [Mode; 13] = [
    Mode::new(1920, 1080, 60),
    Mode::new(1280, 720, 60),
    Mode::new(1600, 900, 60),
    Mode::new(2560, 1440, 60),
    Mode::new(1024, 768, 60),
    Mode::new(800, 600, 30),
    Mode::new(1366, 768, 60),
    Mode::new(1440, 900, 60),
    Mode::new(1920, 1200, 60),
    Mode::new(1080, 1920, 60),
    Mode::new(3840, 2160, 60),
    Mode::new(1920, 1080, 30),
    Mode::new(1280, 720, 30),
];
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_roundtrip() {
        for (i, m) in MODES.iter().enumerate() {
            assert_eq!(m.index().unwrap(), i as u64);
            assert_eq!(
                m,
                &format!("{}x{}@{}", m.width, m.height, m.hz)
                    .parse::<Mode>()
                    .unwrap()
            );
        }
        for s in [
            "",
            "@60",
            "13",
            "0x1",
            "1080x1920@144",
            "-1",
            "1280x720@60@",
        ] {
            assert!(s.parse::<Mode>().is_err())
        }
    }
}

#[test]
fn custom_presets() {
    let mode: Mode = "1728x972".parse().unwrap();
    assert!(mode.index().is_err());
    assert!(mode.validate().is_ok());
    for bad in [
        "4096x2160@120",
        "400x400",
        "1920x1080@0",
        "0x999@60",
        "4096x4096",
        "-1x1080",
    ] {
        assert!(bad.parse::<Mode>().is_err())
    }
}
