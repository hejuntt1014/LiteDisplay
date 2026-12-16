# LiteDisplay 0.7.0 • Rust SDK and IPC v1

The DLL and SDK in this package are a matched pair. Use a path dependency in a Windows x64 Rust client. Rust 2024, MSVC. The application is responsible for authorization, foreground policy, input, window restoration and UI.

```toml
[dependencies]
litedisplay = { path = "../LiteDisplay" }
```

## Native quick start

```rust
use litedisplay::{WorkScreen, Mode};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let limit = Duration::from_secs(7);
    let mut work = WorkScreen::open(Mode::default(), limit)?;
    let area = work.refresh(Duration::ZERO)?.full();
    let plan = work.reader().tiles(area, None, 0, 32)?;
    for view in &plan.parts {
        let bytes = work.reader().latest().unwrap().encode_png(*view)?;
        println!("{:?} {} bytes", view.region, bytes.len());
    }
    work.validate(&plan.token, area)?;
    work.close()?;
    Ok(())
}
```

- WorkScreen::open requires an unlocked console, a distinct extension and a matching driver frame. Mode accepts a numeric index, WIDTHxHEIGHT or WIDTHxHEIGHT@HZ. Index 0 is 1920×1080 at 60 Hz. Declare up to eight additional modes at creation with WorkScreen::with_modes or extra_modes in IPC. See [candidate notes](release.md). List the 13 presets with `litedisplay modes`. Use WorkScreen::resize on the same lease. Hold the lease throughout the task.
- Reader::poll(ms) receives one publication if available. Reader::latest borrows tightly packed BGRA8. A timeout retains a validated static frame. Errors invalidate the reader cache. sequence counts received frames, timestamp_us is wall-clock receive time, token identifies content. On every successful observation, use the new token for the next poll by that same consumer.
- Coordinates are physical pixels. Screen::local converts an absolute rectangle to monitor-local coordinates. View::fit preserves aspect ratio without upsampling. View::local maps preview pixels to source pixels with floor sampling. View::desktop adds the current signed monitor offset. Requery position after topology changes. Do not apply DPI twice.
- WorkScreen::wait_for takes an application-specific predicate. WorkScreen::after_change requires a change since the supplied revision followed by quiet in the selected area. A frame being available does not establish success. Never retry an irreversible action solely because a frame did not change.
- Reader::tiles returns a coherent set of non-scaled crops. Deliver all parts or discard the batch. Each part replaces its local rectangle. Restart with None when the consumer changes its crop or loses its buffer. A baseline is automatic for expired revisions, large damage and identity changes. Reader::observe produces a single crop or a fresh scaled image. Keep different cursors for previews and the agent.
- Use Lease::extended for lower-level control. Lease::create and attach merely request arrival. Lease::screen only queries the OS. Lease::reconcile checks whether Windows has restored a cached mode after a sibling was removed, and re-applies the requested mode only to that same owned target. WorkScreen performs this check on refresh. Display-only mode omits private texture copies.
- Workspace::poll reports Current, Rebound or Recreated. Recheck window bindings on either recovery event. A replacement lease is opt-in. It never claims a slot still owned by another handle. Permission, lock and ownership failures are not automatic reinstallation requests. A fresh slot may differ from the old one.
- DisplayActivity::begin is an explicit, thread-scoped presentation request. Keep it alive only when appropriate. It does not change the power plan, wake an already powered-off display or unlock a session.

## Process interface

Launch one child per stream using private inherited stdin/stdout pipes. Choose `litedisplay.exe serve --virtual`, `serve --demo` or `serve "exact monitor ID"`. Keep stderr separate. UTF-8 JSON lines, one request at a time, up to 16,384 bytes per request including newline. Oversize requests terminate the child. This endpoint is not a network listener. Keep output draining or close the child.

```jsonl
{"v":1,"op":"caps"}
{"v":1,"op":"open","mode":"1920x1080@60","timeout_ms":6000}
{"v":1,"op":"tiles","max_parts":32}
{"v":1,"op":"watch","rect":{"x":80,"y":80,"width":400,"height":220},"watch":{"quiet_ms":300,"tolerance":2,"max_changed_bp":5,"learn_animation":true}}
{"v":1,"op":"resize","mode":"1280x720@30","timeout_ms":6000}
{"v":1,"op":"png","width":320}
{"v":1,"op":"close"}
```

Example of a fixed crop subscription. All later rect fields are local to the 191×91 crop. Only an owner with a valid control request can acquire the underlying image. A caller with authority to create another full-screen subscription can of course request one separately.

```jsonl
{"v":1,"op":"open","mode":1,"region":{"x":107,"y":225,"width":191,"height":91}}
{"v":1,"op":"png"}
{"v":1,"op":"close"}
```

Success returns v=1, ok=true and data. Errors return ok=false and error. Use `timeout_ms` for a wait budget, default 3,000, maximum 30,000. OS calls and encoding can add latency. Use an independent caller deadline. EOF closes the lease when no other process inherits the pipe or duplicates the handle.

| Operation | Fields and semantics |
|---|---|
| caps | Scope, modes, supported operations, history length and wait cap. Actual availability depends on the selected scope. |
| open | Virtual modes by name or index. Optional transport is auto, shared, staging or dxgi. Alternatively provide a profile object from tune. A fixed region subscription uses the shared crop path exclusively. |
| info | Current metadata. No request for a new image. |
| next | Pull latest. Pass after equal to the last local seq to wait for the next publication. |
| tiles | Optional since containing the previous data.revision. Returns delivery baseline, patch or unchanged with parts containing rect and base64 png. Default padding 0, max_parts 32, valid range 1–64. |
| observe | Optional since. Returns one changed rectangle and PNG, no PNG when unchanged. Default padding 20. Use max_side to cap the longer edge. |
| png | Latest image as base64, optional rect and width cap. The server caches one encode by content and view. |
| check | Required since, optional rect. Rejects stale observations. It does not perform or authorize input. |
| change | Wait for visible changes in rect, optionally considering history since the supplied token. |
| stable | Wait for quiet_ms in rect, default 300. |
| watch | Filtered region stability. Returns data.watch.outcome as quiet, timeout or no_change. Inspect the outcome even when ok=true. |
| resize | Only supported on a full LiteDisplay stream. Invalidates old observations. |
| close | Detach and release the current handle. |

Use monitor-local x, y, width, height. Bounds are half-open. The full-screen rect is the default. Never mix a revision from a different scope, baseline or scale. On MODE_CHANGED reopen, on STALE_OBSERVATION or LAYOUT_CHANGED refresh and recompute coordinates. A TIMEOUT is not a failure of the underlying task. OS error 170 indicates capacity, 5 means access denied. Windows may report a transient mode settlement delay. The checked open path permits at most one additional arrival within the original deadline for missing or mismatched activation. It never retries a busy slot on another device.

## Filtering and tuning

Watch.ignore lists explicit masks. Thresholds compare the maximum of max_changed_pixels and max_changed_bp in basis points of unmasked pixels. tolerance applies to visible RGB channels. The reference advances on significant change so slow drift remains visible. require_change prevents early quiet without a change. Optional learn_animation tracks repeated patterns in 16×16 cells. The default animation_budget_bp is 150. A novel pattern resets recognition. Learned masks never remove pixels from captures or suppress revision invalidation.

Adaptive::default limits preview traffic only. Calling next with a time budget coalesces updates. Hidden previews do not poll. Adaptive::new(true) also enables explicit apply_refresh calls for 720p or 1080p at 30/60 Hz. An 8 s idle interval can reduce refresh rate. The mode change cooldown is 5 s. Applications should call activity before an interaction.

Use tune.exe in an isolated guest to measure three paths. Profiles contain a display adapter LUID, dimensions, Hz, DPI and verified timing samples. WorkScreen::open_tuned rejects stale profile identity, requires at least 30 successful evaluations and keeps auto for inconclusive differences. A profile is tied to the measured environment. Retest after hardware, OS or driver changes.

## Transport

UMDF checks the file object, active unlocked console session and impersonated owner SID. The producer uses private copies and never hands out the OS swap-chain surface. Named snapshot handles have a read-only owner ACL. Keyed client waits are bounded to 100 ms. On gaps, mode resets or invalid metadata, request a complete baseline. Valid disjoint damage can travel in one compact atlas with up to 64 cells of 64×64. GPU projection uses a Shader Model 5 compute shader. It returns an RGBA8 texture. project_readback converts only the scaled output to CPU BGRA. If shader projection is unavailable, use readback and preview_into. Region subscriptions do not silently expand into a full image.

backend=gpu describes D3D11 transport and may use a software renderer. Check render_adapter and gpu_error. driver_seq, qpc, missed, patches and atlases characterize direct transport. bgra_bytes counts raw payload bytes, not internal memory traffic or on-wire PNG size. A software-rendering VM cannot report physical GPU throughput.

Windows monitors share a desktop. This is not a security boundary against other local desktop applications. Do not rely on it for secrets, elevation dialogs or DRM. Restricted surfaces are refused. Verify hardware and user-switch behavior before production rollout.

[IddCx damage](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/iddcx/nf-iddcx-iddcxswapchaingetdirtyrects) · [Display settings](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-changedisplaysettingsexw) · [D3D11 sharing](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgiresource1-createsharedhandle) · [Execution state](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setthreadexecutionstate)


