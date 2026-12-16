use crate::{Frame, Rect, Screen};
use std::io;

/// A crop and its projection into a pixel buffer. Coordinates refer to pixel origins.
#[derive(Clone, Copy, Debug, serde::Serialize, PartialEq, Eq)]
pub struct View {
    pub region: Rect,
    pub width: usize,
    pub height: usize,
}
impl View {
    pub fn fit(region: Rect, width: usize, height: usize) -> Option<Self> {
        if region.width == 0 || region.height == 0 || width == 0 || height == 0 {
            return None;
        }
        let w = width.min(region.width);
        let h = height.min(region.height);
        let rw = region.width as u128;
        let rh = region.height as u128;
        let (width, height) = if (w as u128) * rh <= (h as u128) * rw {
            (w, ((((w as u128) * rh + rw / 2) / rw) as usize).max(1))
        } else {
            (((((h as u128) * rw + rh / 2) / rh) as usize).max(1), h)
        };
        Some(Self {
            region,
            width,
            height,
        })
    }
    pub fn local(&self, x: usize, y: usize) -> Option<(usize, usize)> {
        self.region.map((x, y), (self.width, self.height))
    }
    pub fn desktop(&self, screen: &Screen, x: usize, y: usize) -> Option<(i32, i32)> {
        if !self.region.valid(screen.size()) {
            return None;
        }
        screen.desktop_point(self.local(x, y)?)
    }
}
impl Frame {
    fn check_view(&self, v: View) -> io::Result<()> {
        if v.width == 0
            || v.height == 0
            || v.width > v.region.width
            || v.height > v.region.height
            || !v.region.valid(self.size())
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(())
    }
    /// Reuse the caller's buffer for top-down BGRA8, without lossy image encoding.
    pub fn preview_into(&self, view: View, out: &mut Vec<u8>) -> io::Result<()> {
        self.check_view(view)?;
        let a = view.region;
        out.resize(view.width * view.height * 4, 0);
        for (y, dst) in out.chunks_exact_mut(view.width * 4).enumerate() {
            let off = ((a.y + y * a.height / view.height) * self.width + a.x) * 4;
            let row = &self.data[off..off + a.width * 4];
            if view.width == a.width {
                dst.copy_from_slice(row);
                continue;
            }
            for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                let i = (x * a.width / view.width) * 4;
                px.copy_from_slice(&row[i..i + 4])
            }
        }
        Ok(())
    }
    pub fn encode_png(&self, view: View) -> io::Result<Vec<u8>> {
        self.check_view(view)?;
        let a = view.region;
        let mut rgb = vec![0; view.width * view.height * 3];
        for (y, dst) in rgb.chunks_exact_mut(view.width * 3).enumerate() {
            let off = ((a.y + y * a.height / view.height) * self.width + a.x) * 4;
            let row = &self.data[off..off + a.width * 4];
            if view.width == a.width {
                for (p, q) in dst.chunks_exact_mut(3).zip(row.chunks_exact(4)) {
                    p.copy_from_slice(&[q[2], q[1], q[0]])
                }
            } else {
                for (x, p) in dst.chunks_exact_mut(3).enumerate() {
                    let i = (x * a.width / view.width) * 4;
                    p.copy_from_slice(&[row[i + 2], row[i + 1], row[i]])
                }
            }
        }
        let mut buf = Vec::new();
        let mut enc = png::Encoder::new(&mut buf, view.width as u32, view.height as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_compression(png::Compression::Fast);
        enc.write_header()?.write_image_data(&rgb)?;
        Ok(buf)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixels_match_coordinates() {
        let f = Frame::new(
            103,
            79,
            (0..103 * 79 * 4).map(|n| (n % 251) as u8).collect(),
        )
        .unwrap();
        let region = Rect {
            x: 8,
            y: 7,
            width: 91,
            height: 63,
        };
        let mut out = Vec::new();
        for (w, h) in [(5, 10), (75, 43), (200, 300), (1, 1)] {
            let v = View::fit(region, w, h).unwrap();
            f.preview_into(v, &mut out).unwrap();
            let png = f.encode_png(v).unwrap();
            let mut dec = png::Decoder::new(&png[..]).read_info().unwrap();
            let mut pixels = vec![0; dec.output_buffer_size()];
            dec.next_frame(&mut pixels).unwrap();
            for (i, p) in out.chunks_exact(4).enumerate() {
                let (x, y) = v.local(i % v.width, i / v.width).unwrap();
                let j = (103 * y + x) * 4;
                assert_eq!(p, &f.bgra()[j..j + 4]);
                assert_eq!(pixels[i * 3..i * 3 + 3], [p[2], p[1], p[0]]);
            }
        }
    }
    #[test]
    fn signed_coordinates() {
        let mut s = Screen {
            id: String::new(),
            device: String::new(),
            name: String::new(),
            x: -1920,
            y: -300,
            working_area: None,
            width: 1920,
            height: 1080,
            dpi: 144,
            hz: 60.,
            rotation: 0,
            primary: false,
            mirrored: false,
            adapter: 0,
            target: 0,
        };
        let area = s
            .local(crate::Bounds {
                x: -1900,
                y: -200,
                width: 600,
                height: 400,
            })
            .unwrap();
        let v = View::fit(area, 300, 200).unwrap();
        assert_eq!(v.desktop(&s, 50, 30), Some((-1800, -140)));
        assert!(v.desktop(&s, 300, 0).is_none());
        s.x = 0;
        assert!(
            s.local(crate::Bounds {
                x: -3,
                y: 0,
                width: 4,
                height: 2
            })
            .is_none()
        )
    }
}
