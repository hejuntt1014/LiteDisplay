use crate::{Frame, Lease, Rect, Source, Virtual};
use std::{
    io,
    time::{Duration, Instant},
};
use windows::Win32::{Foundation::E_INVALIDARG, Graphics::Direct3D11::*};

/// Lease-bound D3D11 reader. The working texture belongs to the application.
/// All calls and immediate-context rendering belong on the same thread.
pub struct TextureReader {
    stream: Virtual,
    surface: Option<Surface>,
}
struct Surface {
    projector: Option<crate::project::Projector>,
    image: ID3D11Texture2D,
    size: (usize, usize),
    luid: u64,
    area: Rect,
}
/// Borrowed until the next poll. The immediate context has submitted all copies.
/// Do not retain cloned COM references as immutable snapshots.
pub struct TextureFrame<'a> {
    pub device: &'a ID3D11Device,
    pub texture: &'a ID3D11Texture2D,
    pub size: (usize, usize),
    pub transferred_region: Rect,
    pub sequence: u64,
    pub qpc: u64,
}
impl Lease {
    pub fn textures(self) -> TextureReader {
        TextureReader {
            stream: self.source(),
            surface: None,
        }
    }
}
impl TextureReader {
    pub fn lease(&self) -> &Lease {
        &self.stream.lease
    }
    pub fn into_lease(self) -> Lease {
        self.stream.lease
    }
    pub fn adapter(&self) -> Option<&str> {
        self.stream.adapter()
    }
    fn copy(&mut self) -> io::Result<bool> {
        let dst = &mut self.surface;
        let got =
            self.stream
                .use_texture(dst.is_some(), |cache, tex, size, area, copies| unsafe {
                    if dst
                        .as_ref()
                        .is_none_or(|s| s.size != size || s.luid != cache.luid)
                    {
                        if !copies.is_empty() || (area.width, area.height) != size {
                            return Err(E_INVALIDARG.into());
                        }
                        let mut desc = D3D11_TEXTURE2D_DESC::default();
                        tex.GetDesc(&mut desc);
                        desc.MiscFlags = 0;
                        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
                        let mut image = None;
                        cache.dev.CreateTexture2D(&desc, None, Some(&mut image))?;
                        *dst = Some(Surface {
                            projector: None,
                            image: image.unwrap(),
                            size,
                            luid: cache.luid,
                            area,
                        });
                    }
                    let surface = dst.as_mut().unwrap();
                    if copies.is_empty() {
                        cache.ctx.CopySubresourceRegion(
                            &surface.image,
                            0,
                            area.x as u32,
                            area.y as u32,
                            0,
                            tex,
                            0,
                            None,
                        );
                    } else {
                        for op in copies {
                            let r = op.from;
                            let b = D3D11_BOX {
                                left: r.x as u32,
                                top: r.y as u32,
                                front: 0,
                                right: (r.x + r.width) as u32,
                                bottom: (r.y + r.height) as u32,
                                back: 1,
                            };
                            cache.ctx.CopySubresourceRegion(
                                &surface.image,
                                0,
                                op.to.x as u32,
                                op.to.y as u32,
                                0,
                                tex,
                                0,
                                Some(&b),
                            );
                        }
                    }
                    cache.dev.GetDeviceRemovedReason()?;
                    surface.area = area;
                    Ok(())
                })?;
        Ok(got.is_some())
    }
    /// Returns true only when a new publication is copied. No CPU map or image encoding.
    pub fn poll(&mut self, timeout: Duration) -> io::Result<bool> {
        let start = Instant::now();
        loop {
            match self.copy() {
                Ok(true) => return Ok(true),
                Ok(false) => (),
                Err(e)
                    if self.surface.is_none()
                        && e.raw_os_error() == Some(21)
                        && start.elapsed() < timeout => {}
                Err(e) => {
                    self.surface = None;
                    self.stream.cache = None;
                    self.stream.invalidate();
                    return Err(e);
                }
            }
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(false);
            }
            self.stream.wait_for_event(left)?;
        }
    }
    pub fn latest(&self) -> Option<TextureFrame<'_>> {
        let s = self.surface.as_ref()?;
        Some(TextureFrame {
            texture: &s.image,
            device: &self.stream.cache.as_ref()?.dev,
            size: s.size,
            transferred_region: s.area,
            sequence: self.stream.sequence,
            qpc: self.stream.qpc,
        })
    }
    /// Shader-readable RGBA8 crop and scale, without mapping host memory.
    pub fn project(&mut self, view: crate::View) -> windows::core::Result<&ID3D11Texture2D> {
        let s = self.surface.as_mut().ok_or(E_INVALIDARG)?;
        let cache = self.stream.cache.as_ref().ok_or(E_INVALIDARG)?;
        if s.projector.is_none() {
            s.projector = Some(crate::project::Projector::new(&cache.dev, &s.image)?)
        }
        s.projector.as_mut().unwrap().render(
            &cache.dev,
            &cache.ctx,
            s.size,
            self.stream.sequence,
            view,
        )
    }
    /// Only the scaled crop crosses the GPU-to-CPU boundary.
    pub fn project_readback(&mut self, view: crate::View) -> windows::core::Result<Frame> {
        self.project(view)?;
        let cache = self.stream.cache.as_ref().ok_or(E_INVALIDARG)?;
        self.surface
            .as_mut()
            .unwrap()
            .projector
            .as_mut()
            .unwrap()
            .readback(&cache.dev, &cache.ctx)
    }
    /// Optional on-demand full-resolution readback from the same private texture.
    pub fn readback(&mut self) -> windows::core::Result<Option<Frame>> {
        let (Some(s), Some(cache)) = (&self.surface, self.stream.cache.as_mut()) else {
            return Ok(None);
        };
        crate::desktop::read(&cache.dev, &cache.ctx, &mut cache.stage, &s.image).map(Some)
    }
}
