# LiteDisplay

[中文](README.md) · [Rust SDK and IPC](docs/api.md) · [MCP and skill](docs/mcp.md) · [LiteCUA integration](docs/automation.md) · [Driver installation](docs/driver.md)

LiteDisplay creates virtual monitors on demand and captures frames on Windows 10 2004+ and Windows 11 x64. Applications can read only the regions that changed or wait for a stable frame before saving a screenshot.

- **Virtual monitors** — Create up to four independent displays with their own resolutions and refresh rates. Releasing a lease or exiting the application frees the corresponding display.
- **On-demand capture** — Read the latest frame, a crop or a thumbnail. Screenshots and previews can track changes independently.
- **Existing monitors** — Capture outputs that support DXGI Desktop Duplication without installing a virtual display driver.

Monitors share the Windows desktop, input focus and clipboard. The calling application handles window placement and input.

## Quick start

Install Rust for MSVC x64, Visual Studio C++ Build Tools and the Windows SDK. Run these commands in PowerShell 7 from the repository root.

~~~powershell
cargo build --release --locked
.\target\release\litedisplay.exe demo .\target\demo.png
~~~

The demo uses synthetic frames. It needs no driver and never reads the desktop. It prints the changed region and saves a stable frame to `target\demo.png`. Use a new file name for each run.

## Create a virtual monitor

The driver has no release signature. Use it only on an isolated test machine. Follow the [driver guide](docs/driver.md), then run these commands in an unlocked local desktop session.

~~~powershell
.\target\release\litedisplay.exe modes
.\target\release\litedisplay.exe virtual 1920x1080@60
~~~

The first command lists the presets. The second creates a 1080p display at 60 Hz. Press Enter to release it. Windows can rearrange the desktop as monitors connect or disconnect. Refresh [display coordinates and DPI](docs/litecua.md) before using them.

## Integration

| Client | Interface |
|---|---|
| Rust | Manage the display with `WorkScreen`, read changes with `Reader::tiles` and wait for a condition with `WorkScreen::wait_for` |
| Other languages | Launch `litedisplay.exe serve --virtual` and exchange [JSON messages](docs/api.md) over stdio |
| AI clients | Connect Codex, Claude Code, Cursor or Hermes through [MCP and the skill](docs/mcp.md). Each connection can capture only the monitors it creates |

## License

The SDK, CLI and examples use [MIT](LICENSE). The driver uses [MS-PL](driver/LICENSE) and includes code from [Microsoft IddSampleDriver](https://github.com/microsoft/Windows-driver-samples/tree/main/video/IndirectDisplay/IddSampleDriver). See [third-party licenses](docs/THIRD-PARTY.txt).
