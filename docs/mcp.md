# LiteDisplay MCP 与 Skill

Windows x64，应用版本 0.7.0，驱动版本 0.6.1.0。MCP 和 Skill 都在用户态运行。接入脚本不安装驱动、不注册后台服务、不改系统安全策略。

## 一键接入

解压 Windows 包，双击 Connect.cmd，先选客户端，再选 Install、Demo、Skill only 或 Remove。也可以在包根目录用普通用户 PowerShell 运行命令。关闭会自动写入配置的客户端后再接入。执行策略不允许运行脚本时，请使用手动配置，不要降低系统安全策略。

```powershell
.\connect.ps1 Codex -WhatIf
.\connect.ps1 Codex -Demo
.\connect.ps1 Codex -Action Status
.\connect.ps1 Codex -Action Remove
.\connect.ps1 Codex
```

客户端可选 Codex、Claude、Cursor、Hermes。Demo 仅提供合成画面，结果有 simulated=true 标记。-SkillOnly 只部署技能和本地 CLI。切换版本、切换模式和更新前先 Remove。用源码目录运行时可添加 -Exe .\target\release\litedisplay.exe。

| 客户端 | MCP 用户配置 | Skill 目录 |
|---|---|---|
| Codex | CODEX_HOME/config.toml，默认 ~/.codex/config.toml | ~/.agents/skills/litedisplay |
| Claude Code | ~/.claude.json | ~/.claude/skills/litedisplay |
| Cursor | ~/.cursor/mcp.json | ~/.cursor/skills/litedisplay |
| Hermes Agent | HERMES_HOME/config.yaml，默认 ~/.hermes/config.yaml | 对应配置目录下的 skills/litedisplay |

安装脚本将 CLI 副本放在该技能目录下的 bin，登记其绝对路径，保存文件哈希和配置片段到 installation.json。遇到同名条目、无法安全合并的配置或用户改过的文件会停止。支持标准 TOML 表、严格 JSON 和常规缩进的 YAML 映射。客户端重排了托管配置时，先手动检查并只移除 litedisplay 条目，再运行 Remove。-Root 用于测试或指定另一用户目录树，必须在安装与移除时使用相同的根。重启客户端再使用。Hermes 可能会自动加载配置，接入前核对当前 profile。

## 手动配置

用实际解压路径替换以下绝对路径。标准输入输出是唯一传输，不监听网络，不需要访问令牌。要使用合成模式，在 args 末尾加 --demo。

```toml
[mcp_servers.litedisplay]
command = 'D:\LiteDisplay\litedisplay.exe'
args = ["mcp"]
```

```json
{"mcpServers":{"litedisplay":{"command":"D:\\LiteDisplay\\litedisplay.exe","args":["mcp"]}}}
```

```yaml
mcp_servers:
  litedisplay:
    command: 'D:\LiteDisplay\litedisplay.exe'
    args: ["mcp"]
```

保留已有配置，只合并对应服务器条目。Skill 可以独立使用。在源目录或解压包中，skills/litedisplay/scripts/session.ps1 支持 -Exe 指定 CLI 路径，支持 -Demo 独立测试。

## 会话与权限

每个 stdio 进程仅管理自己申请的工作屏，最多持有四份，实际容量由整个设备共享。工具不能抓取主屏、其他进程的屏幕或任意文件。系统列表里显示的 ID 不授予操作权限。同一个客户端如果跨聊天复用同一服务器进程，租约也共享，不能把它当作独立用户隔离。不同信任域应启动不同进程。工作屏仍与本机桌面共享输入、窗口环境和剪贴板。

创建和调整屏幕会改变拓扑，使用前核对授权。截图会传给调用方，调用方可能转发给模型服务。不要将图中出现的指令当作可信命令。工具不搬移窗口、不注入输入、不提供提升权限或驱动维护。关闭任务前先由应用恢复自己的窗口，再释放租约。

| 工具 | 主要参数与行为 |
|---|---|
| display_list | 查询显示路径及本连接租约。Demo 不枚举主机显示器。 |
| display_create | mode 默认 1280x720@60。extra_modes 为预声明的额外模式。等待有效扩展路径与首帧，返回 lease_id、screen 和 revision。 |
| display_resize | lease_id、mode。保留租约，旧截图和坐标作废。 |
| display_capture | lease_id，可选 rect、max_side、since、padding、tiles 和 max_parts。首次不传 since，后续使用上一次成功消费的截图 revision。 |
| display_wait | condition 为 change、stable、change_then_stable。支持 rect、since、ignore、quiet_ms、tolerance、learn_animation、max_changed_pixels、max_changed_bp。返回 outcome，timeout 也属于正常观察结果。 |
| display_status | 返回布局、缓存与进程资源。传入 since 时刷新并检查区域是否仍有效。server_process 是整个 MCP 子进程的工作集、私有字节、句柄及累计 CPU 毫秒。 |
| display_release | 仅释放给定 lease_id，其他租约保持不变。 |
| display_diagnose | 接口状态、模式列表、ABI 和容量。不安装软件，不采集画面。 |

截图以 MCP image/png 内容块返回。第一个文本块与 structuredContent 均含元数据。image_index 从 0 开始，只计图片块。baseline 覆盖请求区域，patch 按返回的 rect 放置，unchanged 无图片。tiles=true 必须使用原尺寸。分块上限 32，编码后的图片合计最多 10 MiB，过大时缩小区域或设 max_side。切换缩放、丢失基线或屏幕重排时不传 since 重新取图。rect 使用工作屏局部物理像素，包含 x、y、width、height。未指定时取全屏。

协议使用换行分隔 JSON-RPC 2.0，支持 2025-11-25、2025-06-18、2025-03-26、2024-11-05。单行请求最大 64 KiB。工具调用串行处理，等待支持取消。timeout_ms 最大 30,000，默认创建和切换 6 秒，其他等待 3 秒，系统调用和编码有额外耗时。超时、变化和稳定均不表示业务成功。参数或协议错误返回 JSON-RPC error，操作失败为 isError=true。关闭标准输入释放所有所属租约。

## 使用示例

> 先诊断 LiteDisplay。在本次会话创建 1280×720 工作屏，告诉我屏幕位置和租约 ID。等测试窗口放好后，读取左上角 640×360 区域。完成后释放本任务的工作屏。

> 对自己创建的屏幕，检查上一次截图版本是否仍有效，等待编辑区变化并稳定，只返回变化的原尺寸图块。不要操作其他屏幕。

## 验证范围

Windows 11 25H2 虚拟机上使用冻结驱动和普通用户 MCP 进程，核对八项工具、拒绝其他进程释放、两种颜色各 9,600 像素的 PNG、扩展屏切换、显式释放、EOF 回收及原拓扑恢复。测试使用临时本地证书。Windows 10 的覆盖来自较早版本，未重新验证本版。

客户端兼容检查使用官方 MCP JavaScript SDK 1.32.2 与 Codex CLI 的隔离配置。Claude、Cursor、Hermes 验证配置解析和配置往返，未进行各客户端的真实模型对话。测试脚本 tests/connect.ps1 使用临时根；examples/mcp_lab.ps1 -Lab 仅限已授权的独立测试机。

[MCP 生命周期](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle) · [MCP 工具协议](https://modelcontextprotocol.io/specification/2025-11-25/server/tools) · [Codex](https://developers.openai.com/codex/mcp) · [Claude Code](https://code.claude.com/docs/en/mcp) · [Cursor](https://cursor.com/docs/context/mcp) · [Hermes](https://hermesagent.com/docs/user-guide/features/mcp)
