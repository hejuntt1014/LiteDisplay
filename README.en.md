# LiteDisplay 0.7.0

[中文](README.md) · [API](docs/api.md) · [Driver guide](docs/driver.md) · [Monitor compatibility](docs/litecua.md) · [0.6.1.0 results](docs/release.md) · [Signing](docs/signing.md)

Virtual monitors and on-demand capture for Windows 10 2004+ and Windows 11 x64. The experimental 0.6.1.0 driver is for isolated labs. The catalog has no public release signature. Each lease owns a connector until its last file handle closes. Up to four concurrent monitors are supported. Monitors share the Windows desktop, clipboard and focus.

## Build from source

Use Windows x64 with Rust MSVC, Visual Studio C++ Build Tools, Windows SDK and PowerShell 7. The synthetic MCP server uses stdio and waits for client requests. No display driver is needed for this check.

```powershell
cargo build --release --locked
cargo test --release --locked
.\target\release\litedisplay.exe mcp --demo
```

Run `.\build.ps1` to build the full archive with an unsigned lab driver. The source tree excludes driver binaries. The `-ReuseDriver` option requires a separately supplied package matching the frozen hashes.

## Using a package

From the extracted package, these checks use synthetic data or metadata only.

```powershell
.\verify.ps1 -Demo
.\litedisplay.exe status
.\litedisplay.exe modes
.\examples\client.ps1 -Demo -OutputPath client.png
```

After [lab installation](docs/driver.md), run `.\examples\subscribe.ps1 -Lab` from an unlocked local console. In the full archive, `.\agent_loop.exe --lab` exercises content-based waiting and stale observations. Windows can reposition displays on arrival and departure. Applications own window placement, input and result verification.

For Rust, use WorkScreen with independent revision tokens for screenshots and previews. Use Reader::tiles to encode only changed regions. Lease::region subscribes to a fixed crop. TextureReader::project performs GPU crop and scale. Watch supports optional masks, thresholds and repeating-animation detection. Adaptive can limit preview traffic and explicitly switch eligible monitors between 30 and 60 Hz. Workspace offers bounded recovery. Other runtimes can launch a private stdio child using serve --virtual. Existing DXGI outputs do not require the driver.

Build using Rust 1.92 x64 MSVC, VS 2022 C++ Build Tools, Windows SDK 10.0.26100.0 and PowerShell 7. Use `cargo build --release --locked` for the SDK and CLI or `.\build.ps1 -ReuseDriver .\driver\package` for the full and runtime archives under target. No installation occurs during the build. No certificate or private key is distributed.

The SDK and examples use [MIT](LICENSE). Driver sources use [MS-PL](driver/LICENSE) and incorporate [Microsoft IddSampleDriver](https://github.com/microsoft/Windows-driver-samples/tree/main/video/IndirectDisplay/IddSampleDriver). See [third-party licenses](docs/THIRD-PARTY.txt).


Run Connect.cmd or .\connect.ps1 Codex -Demo to try the [MCP server and skill](docs/mcp.md).
