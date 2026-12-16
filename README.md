# LiteDisplay

[English](README.en.md) · [Rust SDK 与 IPC](docs/api.md) · [MCP 与 Skill](docs/mcp.md) · [LiteCUA 接入](docs/automation.md) · [驱动安装](docs/driver.md)

LiteDisplay 为 Windows 10 2004+ 和 Windows 11 x64 提供按需创建的虚拟扩展屏和画面采集。应用可以只读取发生变化的区域，也可以等待画面稳定后保存完整截图。

- **虚拟工作屏**　最多同时创建四块屏幕，分别设置分辨率和刷新率。应用释放屏幕或退出后，系统自动回收对应的屏幕。
- **按需采集**　获取最新帧、局部截图或缩略图。截图和预览可以独立跟踪变化。
- **现有显示器**　支持 DXGI 桌面复制的显示器可以直接采集，无需安装虚拟显示驱动。

虚拟屏与其他屏幕共享桌面、输入焦点和剪贴板。窗口摆放和输入控制由调用方负责。

## 快速体验

安装 Rust MSVC x64 工具链、Visual Studio C++ Build Tools 和 Windows SDK，在项目根目录用 PowerShell 7 运行以下命令。

~~~powershell
cargo build --release --locked
.\target\release\litedisplay.exe demo .\target\demo.png
~~~

示例使用合成画面，无需安装驱动，也不会读取桌面。终端会显示变化区域，画面稳定后生成 `target\demo.png`。再次运行时请使用新的文件名。

## 创建虚拟屏

当前驱动尚未正式签名，仅供隔离测试机使用。按[驱动指南](docs/driver.md)安装后，在已登录且解锁的本地桌面运行以下命令。

~~~powershell
.\target\release\litedisplay.exe modes
.\target\release\litedisplay.exe virtual 1920x1080@60
~~~

第一条命令列出预设模式。第二条命令创建一块 1080p、60 Hz 的扩展屏，按回车释放。Windows 可能在屏幕增减时重新排列桌面，使用坐标前请重新读取[屏幕位置和 DPI](docs/litecua.md)。

## 应用接入

| 用途 | 接口 |
|---|---|
| Rust 应用 | 用 `WorkScreen` 管理工作屏，用 `Reader::tiles` 读取变化区域，用 `WorkScreen::wait_for` 等待指定条件 |
| 其他语言 | 启动 `litedisplay.exe serve --virtual`，通过标准输入输出交换 [JSON 消息](docs/api.md) |
| AI 客户端 | 通过 [MCP 与 Skill](docs/mcp.md) 接入 Codex、Claude Code、Cursor 或 Hermes。每个连接只能采集自己创建的工作屏 |

## 许可证

SDK、CLI 和示例采用 [MIT](LICENSE)。驱动采用 [MS-PL](driver/LICENSE)，包含 [Microsoft IddSampleDriver](https://github.com/microsoft/Windows-driver-samples/tree/main/video/IndirectDisplay/IddSampleDriver) 的代码。另见[第三方许可](docs/THIRD-PARTY.txt)。
