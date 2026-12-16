use super::*;
impl Rect {
    pub fn valid(self, (w, h): (usize, usize)) -> bool {
        self.width > 0
            && self.height > 0
            && self.x <= w
            && self.width <= w - self.x
            && self.y <= h
            && self.height <= h - self.y
    }
    /// Map a pixel of a scaled crop to its source pixel.
    pub fn map(self, (x, y): (usize, usize), (w, h): (usize, usize)) -> Option<(usize, usize)> {
        if x >= w || y >= h || self.width == 0 || self.height == 0 {
            return None;
        }
        Some((
            self.x.checked_add(x.checked_mul(self.width)? / w)?,
            self.y.checked_add(y.checked_mul(self.height)? / h)?,
        ))
    }
}
impl Frame {
    pub fn full(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        }
    }
    pub fn png(&self, area: Rect, max_width: usize) -> io::Result<Vec<u8>> {
        if !area.valid(self.size()) || max_width == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let w = max_width.min(area.width);
        let h = (area.height * w / area.width).max(1);
        self.encode_png(View {
            region: area,
            width: w,
            height: h,
        })
    }
    pub fn rotate(self, deg: u32) -> Self {
        if deg == 0 {
            return self;
        }
        let (w, h) = self.size();
        let (tw, th) = if deg == 180 { (w, h) } else { (h, w) };
        let mut data = vec![0; self.data.len()];
        for i in 0..w * h {
            let (x, y) = (i % w, i / w);
            let k = match deg {
                90 => x * h + h - 1 - y,
                180 => w * h - 1 - i,
                270 => (w - 1 - x) * h + y,
                _ => return self,
            } * 4;
            data[k..k + 4].copy_from_slice(&self.data[i * 4..i * 4 + 4])
        }
        Self::new(tw, th, data).unwrap()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn region() {
        let f = Frame::new(3, 2, (0..24).collect()).unwrap();
        let r = Rect {
            x: 1,
            y: 0,
            width: 2,
            height: 2,
        };
        assert_eq!(r.map((1, 0), (2, 2)), Some((2, 0)));
        let png = f.png(r, 1).unwrap();
        let mut dec = png::Decoder::new(&png[..]).read_info().unwrap();
        let mut buf = [0; 3];
        dec.next_frame(&mut buf).unwrap();
        assert_eq!(buf, [6, 5, 4]);
        assert!(!Rect { x: usize::MAX, ..r }.valid((3, 2)));
        assert_eq!(
            f.rotate(90).rotate(270).bgra(),
            (0..24).collect::<Vec<u8>>()
        )
    }
}
