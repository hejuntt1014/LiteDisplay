# LiteCUA 原生调用

## 工作屏

一个任务持有一个 WorkScreen。启动后读取 screen 中的 id、adapter、target、working_area、位置和 DPI。设备名可能改变。屏幕的位置由 Windows 决定，窗口身份、摆放和输入由调用方控制。结束前先归还仍属于任务的窗口，再关闭租约。

```rust
use litedisplay::{Mode, WorkScreen, View};
use std::{io, time::Duration};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut work = WorkScreen::open(Mode::default(), Duration::from_secs(7))?;
    let full = work.refresh(Duration::ZERO)?.full();
    let r = work.reader();
    let baseline = r.tiles(full, None, 0, 32)?;
    let frame = r.latest().ok_or_else(|| io::Error::other("no pixels"))?;
    for piece in &baseline.parts {
        let png = frame.encode_png(*piece)?;
        println!("{:?} {} bytes", piece.region, png.len());
    }
    let view = View::fit(full, 480, 270).unwrap();
    let mut bgra = Vec::new();
    frame.preview_into(view, &mut bgra)?;
    let _point = view.desktop(work.screen(), 120, 90);
    work.validate(&baseline.token, full)?;
    work.close()?;
    Ok(())
}
```

首次呈现可能是壁纸或系统动画。wait_for 可执行应用定义的像素条件。点击前同时核对 HWND、进程、边界、焦点、当前显示目标和观察版本。after_change 可等待操作后的局部变化与安静区间。保存、提交等操作应通过应用状态验证。不要因为某一帧没有变化而重复提交。

## 分块协议

- 预览和自动化各持一份独立 revision。按显示器、区域和缩放分别保存基线。完整快照或丢失缓存时传 None。
- Reader::tiles(area, since, padding, max_parts) 返回 baseline、patch 或 unchanged。max_parts 取 1 到 64。patch 按每个 view 的绝对屏幕局部 region 复制，所有片段都来自同一帧。整批成功后才推进游标。中途失败时丢弃未提交的图像，下一次重取基线。
- 驱动收到多块分散的系统更新区域时，最多把 64 块 64×64 像素组合到一张紧凑共享纹理。只有明显省空间且上一帧连续时才采用。边缘单元往内对齐。移动、大范围更新、未知元数据、帧号跳变或重新绑定走完整传输。Rust 在本地另做像素比对，应用分块不依赖驱动一定提供多矩形。
- 同时变化的两处控件不必发送它们之间的空白区域。改动覆盖请求区大部分时直接返回基线。保留 64 个内容版本的区域记录，过期或跨屏请求会重新给基线。check 对旧坐标保守拒绝。图像片段本身不包含独立窗口的层次和可见性信息。
- 模型端仅支持整图时，可在 LiteCUA 本地拼好再发送。减少驱动载荷或 PNG 字节数并不保证降低模型视觉计费。

## 只订阅一块区域

`Lease::extended(mode, timeout)?.0.region(rect)?` 得到 RegionReader，交给 Reader::new。传输纹理只含该区域。连续新帧的脏区域完全在外面时只收元数据。区域内的坐标从零开始。先加 region 原点，再用 screen.desktop_point 转换到桌面。换订阅区域需重新建立基线。该策略不会把区域共享失败自动改为整屏 CPU 读取。

同一进程中需要整屏预览和多个局部观察者时，用一份 WorkScreen 和多个 tiles 游标。单独只读固定区域才使用 RegionReader。不能为不同消费者各调用一次 open 来共享同一块屏，每次 open 都会申请独立租约。

## 稳定条件

Watch 默认不学习动画、不排除任何矩形，比较可见 RGB。ignore 为排除矩形列表，tolerance 是通道噪声上限。max_changed_pixels 与 max_changed_bp 两者取较宽松阈值，后者以未排除像素的万分比计。低于阈值的小变化继续和上次显著变化的基线比较，避免缓慢漂移被吞掉。

可显式启用 learn_animation。16×16 小块需要反复回到已知状态，才允许在 animation_budget_bp 的面积上限内忽略。新状态立即恢复检测。它适合闪烁光标等低状态数周期图案，不应把持续视频或未知弹窗视为背景。动画忽略只用于等待，不修改像素、分块历史和输入版本。require_change 要求至少一次超过阈值的变化。报告中的 quiet、timeout、no_change 都只描述画面。

## 自适应与渲染

- Adaptive::default() 仅调预览频率。next 按需等待，活动时上限 15 fps，连续变化 30 fps，空闲 2 fps，隐藏时不发起读取。明确的操作调用 activity，窗口隐藏或显示调用 visible。自动化截图仍可主动 refresh。
- Adaptive::new(true) 允许调用 apply_refresh。当前仅对 720p 和 1080p 的 30/60 Hz 模式对生效。持续安静至少 8 秒可降到 30 Hz，活动或连续运动可升至 60 Hz，两次切换之间至少 5 秒。模式切换会使旧观察失效，延迟敏感动作前需确认新的屏幕和内容。
- TextureReader::project 使用 D3D11 计算着色器裁剪并按点采样输出 RGBA8。project_readback 只读回缩小后的纹理，转换成 BGRA8。使用同一 D3D11 设备和线程。渲染器不能把 COM 对象克隆当作冻结的快照。需要 Shader Model 5，缺失时可使用完整读回与 CPU 的 preview_into。
- 工作站没有后台高频轮询任务。DisplayActivity::begin 仅供需要持续呈现的显式任务使用，在当前线程临时申请显示和系统保持运行，丢弃后恢复该线程原请求。不会解锁会话，也不会修改系统电源计划。若屏幕已经关闭，先通过正常方式恢复已解锁控制台。隐藏自动化默认不申请保持亮屏。

## 重建与恢复

`WorkScreen::resize` 不释放租约。切换前后都要验证扩展路径、目标、尺寸、刷新率和第一帧。不要复用切换前的坐标。Windows 可能在同类屏幕插拔时重排位置或恢复旧模式。WorkScreen 在读取时重新确认目标，若是自己的原目标且只是模式漂移，则尝试恢复请求值。低层 Lease::screen 仅查询，需主动 reconcile。屏幕变为主屏、镜像或身份变化时拒绝继续。

`Workspace::open(mode, timeout, allow_replacement)` 提供监督模式。poll 返回 Current、Rebound 或 Recreated。后两种必须重新枚举窗口并放弃正在排队的输入。allow_replacement 显式打开后，设备句柄失效或调用 suspend 释放后，允许在后续 poll 内限时重试，创建独立新租约。不会借用原槽位当前所有者的句柄。权限拒绝、锁屏或满员时上报错误。没有自动提权、安装驱动或修改其他屏幕。

## 设备实测调优

仅在专用测试机运行 `tune.exe --lab 1920x1080 profile.json 60`。它创建自己的测试窗口，每条路径至少测 30 次，逐次检查已知像素。对通过的路径按 p50 + 2 × p95 + 非阻塞查询 p50 计分。相对直接共享优势不到 10% 时仍保留 Auto。profile 绑定当前适配器 LUID、模式和 DPI，只用于当前环境。重启、更换适配器或模式变化后重新标定。可将结果反序列化为 Profile 并交给 WorkScreen::open_tuned。测量程序会再用选择结果重新申请并验证一次。
