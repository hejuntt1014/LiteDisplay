# LiteDisplay 驱动 0.6.1.0 验收

应用与 SDK 版本为 0.7.0。驱动目标为 Windows 10 2004+ 和 Windows 11 x64。测试环境为 PVE Windows 11 25H2（26200），安全启动开启，使用来宾内的临时测试签名。供核验的原始包未签名。

## 接入方式

- 通过 litedisplay.exe status 或 Lease::capabilities 查询协议。主版本 1，四槽，13 个预设，单个租约最多声明 8 种额外模式。IPC 版本仍为 1。
- 自定义模式采用 WIDTHxHEIGHT@HZ。宽 640–4096，高 480–4096，刷新率 24–120 Hz。限制为 8,847,360 像素、530,841,600 像素每秒。驱动和 SDK 均校验。通过范围检查不保证操作系统接受。确认实际桌面和交换链尺寸后再使用。
- Rust 使用 WorkScreen::with_modes 或 Lease::with_modes 传入预选模式、附加模式切片和等待时长。预选的自定义模式计入 8 个名额，去掉预设与重复值。创建后只能切换到本次声明过的模式或预设。超出列表需主动释放并重新申请。没有跨租约修改其他工作屏的接口。
- Budget::prewarm 提前开屏并取得基线。Warm::claim 在业务准备完成后检查年龄并交付，一次性使用。未领取时应及时 drop。Limits 仅对同一个共享 Budget 的调用者生效，约束槽数、目标像素和历史 PNG 的预留字节，不能当作整机 CPU、GPU 或内存硬限制。
- TaskScreen::remember 按需记录所选区域，默认关闭，最多 32 条。历史记录存于进程内存，超限淘汰旧记录。clear 主动清理。不要将敏感画面写入日志。HealthReport 的 near_black 按网格采样，suspect_stall 只有在调用方明确期待变化时才提示。黑底、无新帧和业务失败不可等同。
- ClientWindow::bind 接受 HWND 和预期 PID。snapshot 每次读取客户区、线程和窗口类，并在取帧及编码后复核位置。validate 检查窗口身份、坐标和像素版本。只返回本屏上可见的客户区合成结果，被遮挡时可能包含覆盖物，不能当作独立的后台窗口采集。窗口移动、最小化、销毁或越界时应重新绑定或观察。

```jsonl
{"v":1,"op":"caps"}
{"v":1,"op":"open","mode":"1728x972@60","extra_modes":["1536x864","1440x960@75"],"timeout_ms":5000}
{"v":1,"op":"resize","mode":"1536x864","timeout_ms":5000}
{"v":1,"op":"resize","mode":"1440x960@75","timeout_ms":5000}
{"v":1,"op":"close"}
```

## 验收结果

- 四屏同时开启，系统报告 LiteDisplay 1–4，各有独立的设备型号和目标编号。四份 256 字节描述通过 EDID 与 DisplayID 校验。
- 13 种预设模式各两轮。26 次切换和 26 次开关均无重试，原显示拓扑恢复。切换就绪时间中位数 187 ms，P95 为 339 ms。开屏就绪时间中位数 408 ms，P95 为 674 ms。数据仅代表该虚拟机。
- 同进程多屏恢复保留原有租约，拒绝旧坐标。LiteCUA 独立版与 Hermes Lite 内置引擎分别通过测试窗口点击和拖动检查，三组颜色的截图像素值与预期一致。
- 测试 DLL 的 SHA-256 为 694C78D905EC84EF43D1E99AED88477F667B6377F5366D7C880EA0FC00168BE8。原始文件与 driver/frozen.json 匹配。InfVerif /u、/w、/h、ApiValidator 和 Inf2Cat 检查通过。
- 尚未验证本版本在 Windows 10、实体显卡及睡眠恢复场景中的表现。正式签名回包需要独立验签及安装测试。见[签名前核对单](signing.md)。
