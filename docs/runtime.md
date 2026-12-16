# LiteDisplay 0.7.0 Windows x64

仅供隔离测试机使用。归档包含独立 CLI、IPC 示例和未签名的 0.6.1.0 驱动包。驱动安装方法见 docs/driver.md，管理脚本需要在测试机上指定微软工具路径。内容校验不能替代数字签名。

```powershell
.\verify.ps1 -Demo
.\litedisplay.exe --version
.\litedisplay.exe status
.\litedisplay.exe modes
.\examples\client.ps1 -Demo -OutputPath synth.png
```

上述命令不取真实桌面图像。安装一次驱动后，从普通用户的已解锁本地控制台运行以下命令。第一条持有一块屏，按回车释放。订阅示例会在专用虚拟屏上测试分辨率、版本校验和区域订阅。

```powershell
.\litedisplay.exe virtual 1920x1080
.\examples\subscribe.ps1 -Lab
```

独立调用方以私有标准输入输出管道启动 `litedisplay.exe serve --virtual`，每行一条 UTF-8 JSON，每次读取一行应答。关闭标准输入会释放租约。仅对授权画面使用。

```jsonl
{"v":1,"op":"caps"}
{"v":1,"op":"open","mode":"1280x720","timeout_ms":6000}
{"v":1,"op":"tiles"}
{"v":1,"op":"resize","mode":"1920x1080@30","timeout_ms":6000}
{"v":1,"op":"png","width":320}
{"v":1,"op":"close"}
```

BSD、MIT 和其他第三方条款见 docs/THIRD-PARTY.txt。驱动使用 driver/LICENSE 的 MS-PL 条款。




双击 Connect.cmd 选择客户端和接入模式。详情见 [MCP 与 Skill](docs/mcp.md)。
