//! D3D11 crop and nearest-neighbor scale. Command lists preserve the caller's immediate context.
use crate::{Frame, View};
use windows::{
    Win32::{
        Foundation::E_INVALIDARG,
        Graphics::{Direct3D::Fxc::D3DCompile, Direct3D11::*, Dxgi::Common::*},
    },
    core::{PCSTR, Result, s},
};

struct Output {
    size: (usize, usize),
    image: ID3D11Texture2D,
    uav: ID3D11UnorderedAccessView,
    stage: Option<ID3D11Texture2D>,
}
pub(crate) struct Projector {
    shader: ID3D11ComputeShader,
    input: ID3D11ShaderResourceView,
    constants: ID3D11Buffer,
    context: ID3D11DeviceContext,
    output: Option<Output>,
    last: Option<(u64, View)>,
}
impl Projector {
    pub fn new(dev: &ID3D11Device, source: &ID3D11Texture2D) -> Result<Self> {
        unsafe {
            let text = include_bytes!("scale.hlsl");
            let mut blob = None;
            D3DCompile(
                text.as_ptr().cast(),
                text.len(),
                PCSTR::null(),
                None,
                None,
                s!("main"),
                s!("cs_5_0"),
                0,
                0,
                &mut blob,
                None,
            )?;
            let blob = blob.unwrap();
            let mut shader = None;
            dev.CreateComputeShader(
                std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()),
                None,
                Some(&mut shader),
            )?;
            let mut constants = None;
            dev.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 32,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut constants),
            )?;
            let mut context = None;
            dev.CreateDeferredContext(0, Some(&mut context))?;
            let mut input = None;
            dev.CreateShaderResourceView(source, None, Some(&mut input))?;
            Ok(Self {
                shader: shader.unwrap(),
                input: input.unwrap(),
                context: context.unwrap(),
                constants: constants.unwrap(),
                output: None,
                last: None,
            })
        }
    }
    pub fn render(
        &mut self,
        dev: &ID3D11Device,
        immediate: &ID3D11DeviceContext,
        size: (usize, usize),
        seq: u64,
        v: View,
    ) -> Result<&ID3D11Texture2D> {
        unsafe {
            let r = v.region;
            if !r.valid(size)
                || v.width == 0
                || v.height == 0
                || v.width > r.width
                || v.height > r.height
                || size.0 > 16384
                || size.1 > 16384
            {
                return Err(E_INVALIDARG.into());
            }
            let dims = (v.width, v.height);
            if self.output.as_ref().is_none_or(|o| o.size != dims) {
                let mut image = None;
                dev.CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Width: v.width as u32,
                        Height: v.height as u32,
                        ArraySize: 1,
                        MipLevels: 1,
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        BindFlags: (D3D11_BIND_UNORDERED_ACCESS.0 | D3D11_BIND_SHADER_RESOURCE.0)
                            as u32,
                        ..Default::default()
                    },
                    None,
                    Some(&mut image),
                )?;
                let image = image.unwrap();
                let mut uav = None;
                dev.CreateUnorderedAccessView(&image, None, Some(&mut uav))?;
                self.output = Some(Output {
                    size: dims,
                    image,
                    uav: uav.unwrap(),
                    stage: None,
                });
                self.last = None;
            }
            let output = self.output.as_ref().unwrap();
            if self.last != Some((seq, v)) {
                let p = [
                    r.x as u32,
                    r.y as u32,
                    r.width as u32,
                    r.height as u32,
                    v.width as u32,
                    v.height as u32,
                    0,
                    0,
                ];
                let ctx = &self.context;
                ctx.UpdateSubresource(&self.constants, 0, None, p.as_ptr().cast(), 0, 0);
                ctx.CSSetShader(&self.shader, None);
                ctx.CSSetShaderResources(0, Some(&[Some(self.input.clone())]));
                ctx.CSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
                ctx.CSSetUnorderedAccessViews(0, 1, Some(&Some(output.uav.clone())), None);
                ctx.Dispatch(
                    (v.width as u32).div_ceil(8),
                    (v.height as u32).div_ceil(8),
                    1,
                );
                let mut cmd = None;
                ctx.FinishCommandList(false, Some(&mut cmd))?;
                immediate.ExecuteCommandList(&cmd.unwrap(), true);
                dev.GetDeviceRemovedReason()?;
                self.last = Some((seq, v));
            }
            Ok(&output.image)
        }
    }
    pub fn readback(&mut self, dev: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<Frame> {
        let output = self.output.as_mut().ok_or(E_INVALIDARG)?;
        let mut f = crate::desktop::read_format(
            dev,
            ctx,
            &mut output.stage,
            &output.image,
            DXGI_FORMAT_R8G8B8A8_UNORM,
        )?;
        for p in f.data.chunks_exact_mut(4) {
            p.swap(0, 2)
        }
        Ok(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    #[test]
    fn warp_projects_odd_rois_and_reuses_shader() -> Result<()> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )?;
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
            let (w, h) = (331usize, 187usize);
            let frame = Frame::new(
                w,
                h,
                (0..w * h * 4)
                    .map(|v| ((v * 3343 + v / 33) % 256) as u8)
                    .collect(),
            )
            .unwrap();
            let mut tex = None;
            dev.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: w as u32,
                    Height: h as u32,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: frame.bgra().as_ptr().cast(),
                    SysMemPitch: (4 * w) as u32,
                    SysMemSlicePitch: 0,
                }),
                Some(&mut tex),
            )?;
            let tex = tex.unwrap();
            let mut pipeline = Projector::new(&dev, &tex)?;
            let mut expected = vec![];
            for (i, (width, height)) in [(47, 33), (47, 33), (1, 1), (66, 12), (287, 175), (3, 9)]
                .into_iter()
                .enumerate()
            {
                let view = View::fit(
                    crate::Rect {
                        x: 19,
                        y: 7,
                        width: 287,
                        height: 175,
                    },
                    width,
                    height,
                )
                .unwrap();
                frame.preview_into(view, &mut expected).unwrap();
                pipeline.render(&dev, &ctx, (w, h), (i / 2) as u64, view)?;
                let got = pipeline.readback(&dev, &ctx)?;
                assert_eq!(got.size(), (view.width, view.height));
                assert_eq!(got.bgra(), expected)
            }
        }
        Ok(())
    }
}
