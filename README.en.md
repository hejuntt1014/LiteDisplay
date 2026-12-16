![LiteDisplay · Virtual displays and incremental capture for Windows](docs/assets/litedisplay.svg)

<p align="center">
  <a href="README.md">中文</a> &nbsp;·&nbsp;
  <a href="docs/api.md">SDK &amp; IPC</a> &nbsp;·&nbsp;
  <a href="docs/mcp.md">MCP</a> &nbsp;·&nbsp;
  <a href="docs/driver.md">Driver</a> &nbsp;·&nbsp;
  <a href="examples">Examples</a>
</p>

**LiteDisplay** creates virtual monitors on demand and lets Windows applications capture just the pixels that changed. Create up to four displays with independent resolutions and refresh rates. Each one is released when its owner exits.

A preview can show the entire monitor while an automation task watches a single progress bar. Each reader tracks its own last frame, so refreshing the preview never consumes an update meant for the task.

## Quick start

**No driver or desktop access required.** On Windows 10 2004+ or Windows 11 x64, install Rust for MSVC, Visual Studio C++ Build Tools and the Windows SDK. Then run the following commands.

```powershell
git clone https://github.com/hejuntt1014/LiteDisplay.git
cd LiteDisplay
cargo run --release --locked --example incremental
```

The [example](examples/incremental.rs) reads three synthetic frames. A rectangle appears at `(60, 40)` in the second frame and stays put in the third. The highlights show which pixels the client receives.

![A 320 by 180 baseline, a 100 by 50 patch, then no image data](docs/assets/incremental.svg)

```text
Baseline    1354 PNG bytes  320x180 at (0, 0)
Patch        385 PNG bytes  100x50 at (60, 40)
Unchanged      0 PNG bytes
```

Apply each patch at its original coordinates. Reuse the cached image when nothing changes. Request a fresh baseline after a resolution change or a cache miss.

## Choose a source

| Source | Use case | Requirements |
| --- | --- | --- |
| Virtual monitor | Give a task its own display area | LiteDisplay driver and an unlocked local session |
| Existing monitor | Capture a physical or virtual display | Output supports DXGI Desktop Duplication |
| Synthetic frames | Develop capture, IPC or MCP clients | No display driver required |

### Create a virtual monitor

> [!IMPORTANT]
> The driver has no release signature. Follow the [driver guide](docs/driver.md) on an isolated Windows test machine. Virtual monitors share the desktop, focus and clipboard with the primary monitor.

After installation, a standard user can create a 1920 × 1080 display at 60 Hz from the repository root.

```powershell
cargo run --release --locked --bin litedisplay -- virtual 1920x1080@60
```

Press **Enter** to release the monitor. If the process exits unexpectedly, Windows reclaims the monitor when the last handle to its lease closes. Your application controls window placement and input. Refresh [coordinates and DPI](docs/litecua.md) when displays connect or disconnect.

## Integration

### Rust

Add `litedisplay` as a [local path dependency](docs/api.md). This example opens a virtual monitor and encodes its first frame as a PNG in memory.

```rust
use litedisplay::{Mode, WorkScreen};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut screen = WorkScreen::open(Mode::default(), Duration::from_secs(7))?;
    let frame = screen.refresh(Duration::ZERO)?;
    let png = frame.png(frame.full(), frame.size().0)?;
    println!("{} PNG bytes", png.len());
    screen.close()?;
    Ok(())
}
```

For repeated reads, keep the `WorkScreen` and the `token` from the last update you applied. Call `Reader::tiles` to get the next set of patches or `WorkScreen::after_change` to wait for a region to change and settle. Check application state to confirm that an action succeeded.

### Other clients

| Interface | Usage |
| --- | --- |
| [JSON IPC](docs/api.md) | Run `litedisplay.exe serve --virtual` and exchange newline-delimited JSON over stdio. Use `--demo` for synthetic frames. |
| [MCP and skill](docs/mcp.md) | Connect Codex, Claude Code, Cursor or Hermes. Each MCP connection can capture only the monitors it creates. |
| [Native integration](docs/automation.md) | Share a display between [LiteCUA](https://github.com/hejuntt1014/LiteCUA) automation and preview clients with independent revisions and regions. |

## License

The SDK, CLI and examples use [MIT](LICENSE). The driver uses [MS-PL](driver/LICENSE) and includes code from [Microsoft IddSampleDriver](https://github.com/microsoft/Windows-driver-samples/tree/main/video/IndirectDisplay/IddSampleDriver). See [third-party licenses](docs/THIRD-PARTY.txt).
