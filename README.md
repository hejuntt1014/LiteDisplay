![LiteDisplay · Windows 虚拟显示与增量截图](docs/assets/litedisplay.svg)

<p align="center">
  <a href="README.en.md">English</a> &nbsp;·&nbsp;
  <a href="docs/api.md">SDK &amp; IPC</a> &nbsp;·&nbsp;
  <a href="docs/mcp.md">MCP</a> &nbsp;·&nbsp;
  <a href="docs/driver.md">驱动</a> &nbsp;·&nbsp;
  <a href="examples">示例</a>
</p>

**LiteDisplay** 是面向 Windows 的开源虚拟显示与增量截图工具。应用可以按需创建最多四块扩展屏，独立设置分辨率和刷新率，任务结束后自动释放。

同一块屏幕上，预览窗口可以显示整屏缩略图，自动化程序可以只观察一条进度条。两者分别记录上次读到的画面，各自获取后续变化。

## 快速开始

在 Windows 10 2004+ 或 Windows 11 x64 上安装 Rust MSVC、Visual Studio C++ Build Tools 和 Windows SDK。下面的示例**无需安装驱动，也不会读取桌面**。

```powershell
git clone https://github.com/hejuntt1014/LiteDisplay.git
cd LiteDisplay
cargo run --release --locked --example incremental
```

[示例](examples/incremental.rs) 合成三帧画面。第二帧在 `(60, 40)` 出现一个色块，第三帧保持不变。高亮部分是每次返回的像素。

![第一次返回 320 × 180 整图，第二次只返回 100 × 50 的色块，第三次没有图片](docs/assets/incremental.svg)

```text
Baseline    1354 PNG bytes  320x180 at (0, 0)
Patch        385 PNG bytes  100x50 at (60, 40)
Unchanged      0 PNG bytes
```

收到 `Patch` 时，把返回的图块贴回原图的对应位置。收到 `Unchanged` 时，直接复用缓存。切换分辨率或丢失缓存后，重新请求完整画面。

## 选择画面来源

| 来源 | 适用场景 | 要求 |
| --- | --- | --- |
| 虚拟工作屏 | 为应用分配独立的显示区域 | LiteDisplay 驱动，已解锁的本地桌面 |
| 现有显示器 | 采集已有的物理屏或虚拟屏 | 对应输出支持 DXGI Desktop Duplication |
| 合成画面 | 开发和调试截图、IPC 或 MCP 客户端 | 无需显示驱动 |

### 创建虚拟工作屏

> [!IMPORTANT]
> 当前驱动尚未正式签名。请在隔离的 Windows 测试机上按[驱动指南](docs/driver.md)安装。虚拟屏与主屏共享桌面、焦点和剪贴板。

安装一次后，普通用户即可在仓库根目录创建一块 1920 × 1080、60 Hz 的扩展屏。

```powershell
cargo run --release --locked --bin litedisplay -- virtual 1920x1080@60
```

按 **Enter** 释放屏幕。进程意外退出时，系统会在最后一个所属句柄关闭后回收对应屏幕。窗口摆放和输入由调用方管理，屏幕增减后请重新获取[桌面坐标和 DPI](docs/litecua.md)。

## 接入应用

### Rust

将 `litedisplay` 作为[本地路径依赖](docs/api.md)引入。下面的代码申请一块工作屏，读取首帧并在内存中编码为 PNG。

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

持续观察同一块屏幕时，保留 `WorkScreen` 和上一次成功应用的 `token`。用 `Reader::tiles` 取增量，用 `WorkScreen::after_change` 等待指定区域变化后稳定。保存、提交等操作是否成功，仍需读取应用状态确认。

### 其他客户端

| 入口 | 用法 |
| --- | --- |
| [JSON IPC](docs/api.md) | 启动 `litedisplay.exe serve --virtual`，通过标准输入输出逐行交换 JSON。使用 `--demo` 可调试合成画面。 |
| [MCP 与 Skill](docs/mcp.md) | 接入 Codex、Claude Code、Cursor 或 Hermes。MCP 仅能采集当前连接创建的工作屏。 |
| [LiteCUA 原生接入](docs/automation.md) | 让 [LiteCUA](https://github.com/hejuntt1014/LiteCUA) 的预览和自动化共用一块屏幕，分别维护画面版本和局部观察区域。 |

## 许可证

SDK、CLI 和示例采用 [MIT](LICENSE)。驱动采用 [MS-PL](driver/LICENSE)，包含 [Microsoft IddSampleDriver](https://github.com/microsoft/Windows-driver-samples/tree/main/video/IndirectDisplay/IddSampleDriver) 的代码。另见[第三方许可](docs/THIRD-PARTY.txt)。
