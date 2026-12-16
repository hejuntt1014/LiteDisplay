use super::*;

#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Locate_DevNodeW(node: *mut u32, id: *const u16, flags: u32) -> u32;
    fn CM_Get_DevNode_PropertyW(
        node: u32,
        key: *const Key,
        ty: *mut u32,
        data: *mut GUID,
        bytes: *mut u32,
        flags: u32,
    ) -> u32;
}
#[repr(C)]
struct Key {
    fmt: GUID,
    id: u32,
}

// Hybrid adapters can present an indirect output under the rendering GPU's LUID
// with a remapped target number. Authenticate the connector via its PnP container.
fn connector(s: &Screen, slot: u32) -> bool {
    if slot >= 4 {
        return false;
    }
    let Some(path) = s.id.strip_prefix(r"\\?\") else {
        return false;
    };
    let instance = path.split('#').take(3).collect::<Vec<_>>().join("\\");
    let id: Vec<u16> = instance.encode_utf16().chain([0]).collect();
    let key = Key {
        fmt: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
        id: 2,
    };
    let (mut node, mut ty, mut bytes, mut guid) = (0, 0, 16, GUID::zeroed());
    unsafe {
        CM_Locate_DevNodeW(&mut node, id.as_ptr(), 0) == 0
            && CM_Get_DevNode_PropertyW(node, &key, &mut ty, &mut guid, &mut bytes, 0) == 0
            && ty == 13
            && bytes == 16
            && guid
                == GUID::from_u128(0x48260137_a63d_4ccb_b907_1e11534aaa3f + ((slot as u128) << 96))
    }
}

pub(crate) fn resolve_target(all: &[Screen], (a, t, slot): (u64, u32, u32)) -> Option<&Screen> {
    if let Some(s) = all.iter().find(|s| s.adapter == a && s.target == t) {
        return Some(s);
    }
    let mut found = all.iter().filter(|s| connector(s, slot));
    let s = found.next()?;
    found.next().is_none().then_some(s)
}

fn paths(
    flags: QUERY_DISPLAY_CONFIG_FLAGS,
) -> Result<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>)> {
    unsafe {
        let (mut n, mut m) = (0, 0);
        GetDisplayConfigBufferSizes(flags, &mut n, &mut m).ok()?;
        let mut p = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut d = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        QueryDisplayConfig(flags, &mut n, p.as_mut_ptr(), &mut m, d.as_mut_ptr(), None).ok()?;
        p.truncate(n as usize);
        d.truncate(m as usize);
        Ok((p, d))
    }
}
fn key(p: &DISPLAYCONFIG_PATH_INFO) -> (u64, u32) {
    let t = p.targetInfo;
    (
        (t.adapterId.HighPart as u64) << 32 | t.adapterId.LowPart as u64,
        t.id,
    )
}

// Limit clone recovery to a single unchanged physical panel. No persistent
// topology writes, and never remove an active display from the baseline.
pub(crate) fn extend_clone(
    old: &[Screen],
    all: &[Screen],
    s: &Screen,
    mode: crate::Mode,
    lease: (u64, u32, u32),
) -> bool {
    let [base] = old else { return false };
    if !base.primary
        || base.mirrored
        || !s.mirrored
        || s.id == base.id
        || !all.iter().any(|v| {
            v.id == base.id
                && v.primary
                && v.mirrored
                && v.size() == base.size()
                && v.rotation == base.rotation
        })
        || all.iter().any(|v| {
            v.id != base.id
                && v.id != s.id
                && !(v.mirrored
                    && v.name == "VDD by MTT"
                    && v.id.to_ascii_uppercase().contains("#MTT1337#"))
        })
    {
        return false;
    }
    let Ok((active, modes)) = paths(QDC_ONLY_ACTIVE_PATHS) else {
        return false;
    };
    let Ok((candidates, _)) = paths(QDC_ALL_PATHS) else {
        return false;
    };
    if active.len() != all.len()
        || !active
            .iter()
            .all(|p| all.iter().any(|x| key(p) == (x.adapter, x.target)))
    {
        return false;
    }
    let Some(mut main) = active
        .into_iter()
        .find(|p| key(p) == (base.adapter, base.target))
    else {
        return false;
    };
    let mut keep = vec![];
    unsafe {
        for idx in [
            &mut main.sourceInfo.Anonymous.modeInfoIdx,
            &mut main.targetInfo.Anonymous.modeInfoIdx,
        ] {
            if *idx == u32::MAX {
                continue;
            }
            let Some(m) = modes.get(*idx as usize) else {
                return false;
            };
            *idx = keep.len() as u32;
            keep.push(*m)
        }
    }
    for mut p in candidates {
        // A clone can have an active GPU alias but only expose free source
        // paths on the original IddCx target, with targetAvailable unset.
        if (key(&p) != (lease.0, lease.1) && key(&p) != (s.adapter, s.target))
            || (p.sourceInfo.adapterId == main.sourceInfo.adapterId
                && p.sourceInfo.id == main.sourceInfo.id)
        {
            continue;
        }
        p.flags = 1;
        p.sourceInfo.statusFlags = 0;
        p.sourceInfo.Anonymous.modeInfoIdx = keep.len() as u32;
        p.targetInfo.Anonymous.modeInfoIdx = u32::MAX;
        p.targetInfo.rotation = DISPLAYCONFIG_ROTATION_IDENTITY;
        p.targetInfo.scaling = DISPLAYCONFIG_SCALING_PREFERRED;
        p.targetInfo.refreshRate = Default::default();
        p.targetInfo.scanLineOrdering = Default::default();
        p.targetInfo.statusFlags = 0;
        let mut out = keep.clone();
        out.push(DISPLAYCONFIG_MODE_INFO {
            infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
            id: p.sourceInfo.id,
            adapterId: p.sourceInfo.adapterId,
            Anonymous: DISPLAYCONFIG_MODE_INFO_0 {
                sourceMode: DISPLAYCONFIG_SOURCE_MODE {
                    width: mode.width,
                    height: mode.height,
                    pixelFormat: DISPLAYCONFIG_PIXELFORMAT_32BPP,
                    position: POINTL {
                        x: base.width as i32,
                        y: 0,
                    },
                },
            },
        });
        let pair = [main, p];
        let flags = SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES;
        unsafe {
            if SetDisplayConfig(Some(&pair), Some(&out), flags | SDC_VALIDATE) == 0
                && SetDisplayConfig(Some(&pair), Some(&out), flags | SDC_APPLY) == 0
            {
                return true;
            }
        }
    }
    false
}
