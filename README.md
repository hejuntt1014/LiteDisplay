# LiteDisplay 0.7.0

[MCP 与 Skill](docs/mcp.md) · [English](README.en.md) · [LiteCUA 接入](docs/automation.md) · [SDK 与 IPC](docs/api.md) · [驱动管理](docs/driver.md) · [显示器兼容性](docs/litecua.md) · [0.6.1.0 验收](docs/release.md) · [签名前核对单](docs/signing.md) · [0.5.0 实测](docs/validation.md) · [复测步骤](docs/lab.md)

Windows 10 2004+ / Windows 11 x64 的虚拟工作屏与按需采集 SDK。每份租约独占一块扩展屏，最多四块。最后一个所属文件句柄关闭时回收屏幕，未申请时不增加屏幕。工作屏与其他显示器共享当前用户的桌面、焦点和剪贴板。

**测试发行版。** 本地构建生成未签名 CAT。公开部署仍需要微软签名和物理机验证。请仅在授权的隔离 Windows 来宾中安装实验驱动。

## 从源码运行

在 Windows x64 上安装 Rust MSVC 工具链、Visual Studio C++ Build Tools 和 Windows SDK。使用 PowerShell 7 运行以下命令。合成画面模式无需安装驱动。

```powershell
cargo build --release --locked
cargo test --release --locked
.\target\release\litedisplay.exe mcp --demo
```

最后一条命令启动标准输入输出 MCP 服务，等待客户端请求。运行 `.\build.ps1` 可构建含实验驱动的完整包。仓库不提供已签名驱动。`-ReuseDriver` 需要另行准备与冻结清单匹配的驱动包。

## 接入 AI 客户端

解压后双击 Connect.cmd，选择 Codex、Claude Code、Cursor 或 Hermes。Demo 只用合成画面。命令行可用 .\connect.ps1 Codex -Demo 或 .\connect.ps1 Codex -SkillOnly。正式模式使用 .\connect.ps1 Codex。MCP 仅能捕获本连接创建的工作屏。应用版本 0.7.0，实验驱动版本 0.6.1.0。[配置、权限和卸载](docs/mcp.md)

## 体验与安装

在完整包或运行时包的解压目录里运行。以下命令不会申请虚拟屏或读取真实桌面。verify 校验随包清单，不能替代数字签名。

```powershell
.\verify.ps1 -Demo
.\litedisplay.exe --version
.\litedisplay.exe status
.\litedisplay.exe modes
.\examples\client.ps1 -Demo -OutputPath synth.png
```

按[测试机指南](docs/driver.md)安装一次后，在已解锁的本地控制台用普通用户运行。第一条持有一块屏，回车释放。第二条在自己申请的工作屏上核对模式切换、截图版本、稳定检测和固定区域订阅。

```powershell
.\litedisplay.exe virtual 1920x1080@60
.\examples\subscribe.ps1 -Lab
```

现有显示器可单独使用 DXGI，不要求安装 LiteDisplay 或其他虚拟显示驱动。用 screens 查看实际路径和工作区，用 list 查找 DXGI 输出，doctor 只尝试初始化复制接口。只在获得授权后使用 capture、diff 和 stable 获取对应屏幕的画面。

## 接口选择
支持按租约声明自定义模式。预热、窗口客户区跟踪、历史帧和画面健康提示均通过 Rust SDK 接入，见[候选版功能](docs/release.md)。


| 场景 | 接口 |
|---|---|
| 同一屏幕同时供应 AI 和预览 | WorkScreen、Reader::tiles、Frame::preview_into，每个消费者保留自己的版本 |
| 固定的局部观察 | Lease::region，区域外更新可仅返回元数据 |
| GPU 预览 | TextureReader::project，按需 project_readback |
| 安静区间或变化条件 | Reader::watch、WorkScreen::wait_for、after_change |
| 屏幕生命周期、切换及恢复 | WorkScreen::resize、Workspace::poll、Lease::reconcile |
| 自适应节奏与实测调优 | Adaptive、Profile、WorkScreen::open_tuned |
| 非 Rust 调用方 | 私有标准输入输出管道，serve --virtual |
| 外部抓屏 | display-only，跳过驱动的私有帧复制 |

位置、工作区和 DPI 取自 Windows。SDK 在已核对的自有扩展路径上临时设置模式。Windows 可在插拔时重排显示器，应刷新坐标并重新校验。窗口位置、输入、界面预览和操作结果由上层负责。

## 构建与验收

构建环境为 Rust 1.92 MSVC x64、VS 2022 C++ Build Tools、Windows SDK 10.0.26100.0、PowerShell 7。Cargo 可以独立构建。完整包使用 -ReuseDriver 保留已验收驱动。只有需要全新实验驱动时才运行不带参数的 build.ps1，脚本会下载 WDK、生成新 DLL 和 CAT。

```powershell
cargo build --release --locked
cargo test --release --locked
.\build.ps1 -ReuseDriver .\driver\package
```

target 下的 LiteDisplay-win-x64.zip 包含源码、CLI、测试程序和驱动。LiteDisplay-runtime-win-x64.zip 仅含运行时、管理脚本、示例和许可。driver.zip 为纯驱动文件。测试二进制仅限专用虚拟机。

SDK、CLI 和示例采用 [MIT](LICENSE)。驱动目录采用 [MS-PL](driver/LICENSE)，包含来自 [Microsoft IddSampleDriver](https://github.com/microsoft/Windows-driver-samples/tree/main/video/IndirectDisplay/IddSampleDriver) 的代码。另见 [Cargo 依赖许可](docs/THIRD-PARTY.txt)。
