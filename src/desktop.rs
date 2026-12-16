use super::*;
use windows::{
    Win32::Graphics::{
        Direct3D::*,
        Direct3D11::*,
        Dxgi::{Common::*, *},
        Gdi::*,
    },
    core::*,
};
fn string(s: &[u16]) -> String {
    String::from_utf16_lossy(s.split(|x| *x == 0).next().unwrap())
}
pub struct Display {
    pub id: String,
    pub name: String,
    pub device: String,
    pub rotated: bool,
    adapter: IDXGIAdapter1,
    output: IDXGIOutput,
}
pub fn displays() -> Result<Vec<Display>> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut list = vec![];
        for i in 0.. {
            let adapter = match factory.EnumAdapters1(i) {
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                a => a?,
            };
            for j in 0.. {
                let output = match adapter.EnumOutputs(j) {
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    a => a?,
                };
                let d = output.GetDesc()?;
                if !d.AttachedToDesktop.as_bool() {
                    continue;
                }
                let mut m = DISPLAY_DEVICEW {
                    cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                    ..Default::default()
                };
                let device = string(&d.DeviceName);
                let id = if EnumDisplayDevicesW(PCWSTR(d.DeviceName.as_ptr()), 0, &mut m, 1)
                    .as_bool()
                    && m.DeviceID[0] != 0
                {
                    string(&m.DeviceID)
                } else {
                    format!("session:{device}")
                };
                list.push(Display {
                    id,
                    name: string(&m.DeviceString),
                    device,
                    rotated: d.Rotation != DXGI_MODE_ROTATION_IDENTITY,
                    adapter: adapter.clone(),
                    output,
                });
            }
        }
        Ok(list)
    }
}
pub struct Desktop {
    rotation: u32,
    dup: IDXGIOutputDuplication,
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    stage: Option<ID3D11Texture2D>,
}
fn device(a: &IDXGIAdapter, kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut dev, mut ctx) = (None, None);
    unsafe {
        D3D11CreateDevice(
            Some(a),
            kind,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )?
    }
    Ok((dev.unwrap(), ctx.unwrap()))
}
impl Display {
    pub fn open(&self) -> Result<Desktop> {
        unsafe {
            let (dev, ctx) = device(&self.adapter, D3D_DRIVER_TYPE_UNKNOWN)?;
            let dup = self.output.cast::<IDXGIOutput1>()?.DuplicateOutput(&dev)?;
            Ok(Desktop {
                rotation: (self.output.GetDesc()?.Rotation.0 as u32).saturating_sub(1) * 90,
                dup,
                dev,
                ctx,
                stage: None,
            })
        }
    }
}
pub(crate) fn read(
    dev: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    stage: &mut Option<ID3D11Texture2D>,
    tex: &ID3D11Texture2D,
) -> Result<Frame> {
    read_format(dev, ctx, stage, tex, DXGI_FORMAT_B8G8R8A8_UNORM)
}
pub(crate) fn read_format(
    dev: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    stage: &mut Option<ID3D11Texture2D>,
    tex: &ID3D11Texture2D,
    format: DXGI_FORMAT,
) -> Result<Frame> {
    unsafe {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut d);
        if d.Format != format {
            return Err(DXGI_ERROR_UNSUPPORTED.into());
        }
        if let Some(t) = stage.as_ref() {
            let mut old = Default::default();
            t.GetDesc(&mut old);
            if old.Width != d.Width || old.Height != d.Height {
                *stage = None
            }
        }
        if stage.is_none() {
            d.Usage = D3D11_USAGE_STAGING;
            d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            d.BindFlags = 0;
            d.MiscFlags = 0;
            dev.CreateTexture2D(&d, None, Some(stage))?
        }
        let dst = stage.as_ref().unwrap();
        ctx.CopyResource(dst, tex);
        let (w, h) = (d.Width as usize, d.Height as usize);
        let mut data = vec![0; w * h * 4];
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(dst, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        for (i, row) in data.chunks_exact_mut(w * 4).enumerate() {
            std::ptr::copy_nonoverlapping(
                map.pData.cast::<u8>().add(i * map.RowPitch as usize),
                row.as_mut_ptr(),
                row.len(),
            )
        }
        ctx.Unmap(dst, 0);
        Ok(Frame::new(w, h, data).unwrap())
    }
}
impl Source for Desktop {
    fn next(&mut self, ms: u32) -> Result<Option<Frame>> {
        unsafe {
            let mut resource = None;
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            match self.dup.AcquireNextFrame(ms, &mut info, &mut resource) {
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
                other => other?,
            }
            if info.ProtectedContentMaskedOut.as_bool() {
                self.dup.ReleaseFrame()?;
                return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
            }
            let result = resource
                .unwrap()
                .cast()
                .and_then(|tex| read(&self.dev, &self.ctx, &mut self.stage, &tex));
            self.dup.ReleaseFrame()?;
            result.map(|f| Some(f.rotate(self.rotation)))
        }
    }
}
#[test]
fn warp_readback() -> Result<()> {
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
        let dev = dev.unwrap();
        let ctx = ctx.unwrap();
        let data: Vec<u8> = (0..204 * 7).map(|i| i as u8).collect();
        let mut tex = None;
        dev.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: 51,
                Height: 7,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            },
            Some(&D3D11_SUBRESOURCE_DATA {
                pSysMem: data.as_ptr().cast(),
                SysMemPitch: 204,
                SysMemSlicePitch: 0,
            }),
            Some(&mut tex),
        )?;
        assert_eq!(read(&dev, &ctx, &mut None, &tex.unwrap())?.bgra(), data);
        Ok(())
    }
}
pub(crate) struct Cache {
    pub name: String,
    pub luid: u64,
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub stage: Option<ID3D11Texture2D>,
}
pub(crate) fn with_shared<T>(
    cache: &mut Option<Cache>,
    luid: u64,
    bytes: &[u8],
    run: impl FnOnce(&mut Cache, &ID3D11Texture2D) -> Result<T>,
) -> Result<T> {
    unsafe {
        let name: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .chain([0])
            .collect();
        if cache.as_ref().is_none_or(|c| c.luid != luid) {
            let factory: IDXGIFactory4 = CreateDXGIFactory1()?;
            let a: IDXGIAdapter = factory.EnumAdapterByLuid(windows::Win32::Foundation::LUID {
                LowPart: luid as u32,
                HighPart: (luid >> 32) as i32,
            })?;
            let (dev, ctx) = device(&a, D3D_DRIVER_TYPE_UNKNOWN)?;
            *cache = Some(Cache {
                name: string(&a.GetDesc()?.Description),
                luid,
                dev,
                ctx,
                stage: None,
            })
        }
        let c = cache.as_mut().unwrap();
        let t: ID3D11Texture2D = c
            .dev
            .cast::<ID3D11Device1>()?
            .OpenSharedResourceByName(PCWSTR(name.as_ptr()), DXGI_SHARED_RESOURCE_READ.0)?;
        let lock: IDXGIKeyedMutex = t.cast()?;
        let hr = (lock.vtable().AcquireSync)(lock.as_raw(), 1, 100);
        if hr.0 != 0 {
            return Err(DXGI_ERROR_WAIT_TIMEOUT.into());
        }
        let f = run(c, &t);
        lock.ReleaseSync(0)?;
        f
    }
}
