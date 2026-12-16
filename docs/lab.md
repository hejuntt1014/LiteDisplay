# 独立测试机验收

只用于可随时回滚的已授权 Windows 测试机。先按 [驱动指南](driver.md)完成一次安装。使用已解锁的普通用户本地控制台。请使用完整包，运行时包不含绘制测试程序。测试桌面只放合成内容。记录系统构建号、显示设备、显卡驱动版本和基线 screens 输出。不要在日常桌面运行这些用例。

## 快速核验

```powershell
.\verify.ps1 -Demo
.\litedisplay.exe status
.\litedisplay.exe screens
.\examples\subscribe.ps1 -Lab
.\agent_loop.exe --lab
.\watch_lab.exe --lab
.\rate_lab.exe --lab
.\region_lab.exe --lab
.\recovery_lab.exe --lab
```

订阅脚本校验同槽模式切换、旧观察拒绝和区域边界。watch_lab 使用独立线程实际绘制闪烁光标并插入新色块。rate_lab 需要等待空闲门槛和切换冷却时间。region_lab 在订阅区内外分别绘制。recovery_lab 改变自有路径后重绑，挂起并让另一个租约占用原槽位，再确认新旧文件不会互相释放。

## 压力测试

```powershell
.\cycles.exe --lab 78 resize
.\cycles.exe --lab 1000 open
.\examples\parallel.ps1 -Lab -Seconds 1200 -Restarts 25 -Seed 5017
.\examples\long-run.ps1 -Lab -Mode 1920x1080 -Seconds 3660 | Tee-Object -FilePath .\workload.log
```

每条命令应独占测试流程。cycles 检查尺寸、刷新率、版本与拓扑恢复，resize 另查目标不变。parallel 只终止本脚本创建的子进程，核对活跃路径和最后的基线。工作进程主动输出进度并重建 PNG。long-run 记录进程 CPU 累计秒数、工作集字节、私有字节和句柄。压测程序显式请求持续呈现，结束时释放。普通 SDK 调用不会改变系统电源计划。

## 数据传输和性能

```powershell
.\texture_lab.exe --lab 0 250
.\projection_lab.exe --lab 0 100
.\projection_lab.exe --lab 10 100
.\tune.exe --lab 1920x1080 .\profile.json 60
.\compare.exe --lab 0 100
.\compare.exe --lab 0 100 passive
.\pixel_lab.exe cpu --warm
.\verify_delta.exe --lab 0 300
```

projection_lab 对同一 D3D11 纹理轮换执行两种读取顺序，舍弃着色器首次编译，要求每次得到的 BGRA 一致。tune 的输出文件必须不存在。compare.ps1 包含 VirtualDrivers 对照，要求另有一块测试专用、非主屏的 VDD by MTT。它会在该屏上创建绘制窗口。只在已确认具备条件时执行。

## 真实浏览器

测试机需装 Microsoft Edge。准备一个空的、可丢弃的、当前用户可写的本地文件夹。用例创建单独配置目录并识别自己启动的窗口，不读日常浏览器的配置。退出后可通过回滚测试机清理临时浏览器配置。

```powershell
New-Item -ItemType Directory .\browser-output
.\browser_lab.exe --lab .\browser-output 90
.\browser_lab.exe --lab .\browser-output 120 video
```

第一个页面滚动离线列表并绘制动态图形。第二个页面使用 MediaRecorder 把合成图案编码为本地 VP8 WebM，随后在 video 元素循环播放。计数来自工作屏画面中解码出的彩色色块序号。它表示观测到的不同标记，不代表显示器刷新率、源视频完整帧率或应用业务成功。

## 结束

核对原有设备和路径。修复、重启或卸载驱动前关闭所有客户端。移除测试包与专用测试证书，并核对 Windows 驱动存储区。源码中的 lock_lab 仅用于最后一步即将注销的专用测试账户，它会锁定会话，不包含解锁逻辑，不随运行时提供。
