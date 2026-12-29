+++
title = "页脚时钟与 SNTP 记录"
weight = 74
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 页脚时钟与 SNTP 记录

`apps/iot` 页脚状态带的时间来源、瞬时提示与定时唤醒。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 时间来源与降级

`[测试]` 时钟显示优先级为 RTC → 联网 SNTP → 隐藏：RTC 接入点是 `DeviceManager::apply_wall_time(now_ms, TimeOfDay)`（`StatusBand::set_wall`），SNTP 走 `SystemIntent::SetTime`（`Effects::wall_time` → `StatusBand::arm_wall`），两者都没有时 `StatusBand::clock()` 为 `None`，页脚不画时间、也不显示占位符。`SystemIntent::SetTime` 不计入动作（`BusinessIntent::is_action()` 为 `false`），避免同步时间触发页面动作。当前没有时区配置，页脚显示 UTC `HH:MM`；跨午夜由 `WallClock::at` 对 86,400 秒取模。

- `WallClock` 只保存锚点 `base_ms` 与 `base_secs`，推进在读取时按 uptime 计算；`next_minute_ms` 给出下一个 `HH:MM` 边界用于 park 唤醒。
- 触摸手势名与远程动作：`DeviceManager::apply_input` 采集 Tap/LongPress/Swipe（忽略 Press/Drag/Ghost）；`StatusBand::mark_touch` 在下一帧 tick 打上 3 秒 deadline，重复手势会刷新计时。WebSocket/REST 的浏览器意图经 `Intent::Remote` 进入同一最新输入槽位，显示 8 px 远程图标与短词（`PAGE` / `LIGHT` / `AUDIO` / `PLAY` / `MUTE` / `REC` / `NET` / `REBOOT` / `SET`），覆盖旧提示并重置计时，与文字共用同一 3 秒淡化；本地输入、按键、worker 上报与 `SessionStop` 清理不加远程标记。`[测试]` `shared::model::status::tests::input_and_link_news_fade_over_three_seconds_and_a_repeat_refreshes_the_timer`、`a_remote_mark_overwrites_the_input_slot_and_shares_its_fade`；`state::tests::status::a_remote_intent_marks_the_input_slot_while_local_actions_do_not`。
- 网络相位与流量提示：`NetworkState::report` 在相位**类**变化时给出 `link_notice`（`Off` / `Joining` / `Up` / `Failed`）；同类内部变化（如 `Scanning` ↔ `Connecting`）不重复上报，也不刷新已有提示计时。`DeviceManager::apply_effects` 只在 `backed.network` 时记录；无网卡板子不显示网络图标与提示。网络任务按 250 ms 采样驱动层收发计数，只在活动状态变化时发 `LinkIntent::Traffic { upload, download }`；`NetworkState::apply` 只在线路 `Connected` 时置位，空闲窗口或断开/失败即清零，且不产生相位提示。`[测试]` `state::tests::status::*`（8 个集成测试）。
- 到期与分钟边界：`StatusBand::next_wake_ms(now_ms)` 返回最早期限；若某个 deadline 在 tick 与 park 之间已经过去，返回 `now_ms` 强制再画一帧，且优先于尚未到期的分钟边界。`run_loop` 的 `Wait::Park` 分支用 `select6` 等待 bus/capture/scan/http/media wake 或 `Timer::after`。`[测试]` `a_deadline_reached_after_the_tick_asks_for_one_immediate_frame`。
- 布局：左侧 `HH:MM` 与事件提示按剩余空间截断；右侧从右往左固定槽位为 debug 帧率槽（24 px：8×8 来源图标 `PANEL`/`REMOTE` 加 4 px 间距和两位 `00`–`99`，速率是设备逻辑屏输出帧率；`PANEL` 用 `success`，`REMOTE` 用 `info`，数字保持前景色）→ 服务器槽 → 下载 `↓` → 上传 `↑` → 链路图标 → 10×10 姿态 → `CAM` → `MUTE` → 合并活动图标 → 64 px 双通道波形（视觉从左到右即波形、紧贴其右的活动图标、`MUTE`、`CAM`、姿态、链路、上传↑、下载↓、服务器槽、帧率槽）。活动槽是纯状态图标、无触摸动作：仅麦克风响应（`mic_live`）画 `REC`（`recording`）、仅扬声器响应（`speaker_live`）画 `PLAY`（`playing`）、同时响应用独立合并图标（`info`）、都无响应留空；按 500 ms 活跃窗口跟随真实采样/输出，不依赖业务阶段。两支流量箭头常驻，平时 `muted` 灰，上传活跃 `success`、下载活跃 `info`。`CAM` 覆盖本地 Camera 页预览采集与远程 `WANT_VIDEO`，仅 `WANT_REMOTE` 不亮。姿态用 10×10 水平仪：外框与中心基准点取 `outline`，2×2 重力点取 `info`，roll/pitch 按 15° 量化到框内 ±3 px，忽略 yaw，约 ±7.5° 内保持居中。持续标记只在活跃期间显示，不做 3 秒停留。`MUTE` 用带斜杠的扬声器图形（与 `PLAY` 三角区分），仅在 `muted` 锁存时以 `warning` 绘制。`[测试]` `shared::surface::status::tests::*`、`runtime::coordinator::systems::capture::tests::camera_live_covers_local_preview_and_remote_video_only`。
- 双通道波形与活跃期限：`mic_live`/`speaker_live` 使用 `WAVE_LIVE_MS = 500` 的窗口；`apply_capture` 记 `note_mic`，`PlaybackSystem` 只在混音器 `output_active` 时记 `observe_playback_peaks`（`note_speaker`），停止时 `clear_playback_peaks` 立即清零并清扬声器活跃位。两路柱高用 `wave_level(peak)` 的线性占满刻度比例（0–255 向上取整）按 7 px 等比例绘制，任一非零列至少 1 px、满刻度 7 px，平常 -3 dBFS 播放峰值约 5 px 留出余量。`tick` 到期清除活跃位，`StatusSnapshot` 在窗口外输出零数组；`animating()` 包含录音、播放与两路活跃窗口，`next_wake_ms` 与 `run_loop` 的 park 等待覆盖这两个到期点，本地录音或任一波形活跃时协调者保持唤醒；离页本地录音由 `DemandSystem` 把 `DemandKey::AUDIO` 提到 `Continuous`。`[测试]` `shared::model::status::tests::waveform_liveness_expires_without_new_samples_and_clears_immediately_when_stopped`、`runtime::coordinator::systems::demand::tests::local_recording_and_media_capture_boost_audio_demand_off_the_audio_page`、`runtime::coordinator::systems::playback::tests::speaker_peaks_follow_output_activity_and_clear_when_it_stops`、`shared::model::audio::tests::a_stopped_capture_keeps_what_it_caught`；线性等比例柱高见 `drivers::audio::tests::wave_level_is_a_linear_fraction_of_full_scale`、`shared::surface::status::tests::the_wave_bars_scale_linearly_with_peak_amplitude`。
- 相机流式期间的页脚：`WANT_VIDEO` 流式输出不画整页，相机占用帧缓冲时由 `ScreenPainter::paint_footer` 在底部 12 行重画状态带并只下发 `footer_damage()`，且只在传感器门控后的 `CapturePass::Gated` 拍绘制（DMA 活跃的 `Running` 拍不写共享缓冲，见 `@/records/iot/camera.md`）；`AppPainter` 的 `FooterPrint` 包含 `status`/`theme`/`overlay`/`fps`/`fps_source`/`ground`，`overwritten` 在传感器写过缓冲时强制恢复，`footer_changed` 同时比较状态带与主题。`[测试]` `render::screen::painter::tests::a_footer_only_paint_restores_the_band_overwritten_by_the_camera`、`render::screen::repaint::tests::the_footer_band_earns_a_repaint_on_any_page_and_even_without_the_overlay`、`services::tests::a_status_band_change_repaints_the_same_pixels_as_a_full_frame`。

## SNTP 客户端

`[测试]` `iot-core::drivers::network::sntp` 负责报文：48 字节版本 4 客户端请求（mode 3），应答要求 mode 4、stratum 1..15、非零 transmit timestamp；小数秒部分 `>= 2^31` 进位到下一秒，再减去 1900→1970 的整日偏移并取当日秒数（跨日回绕）。`apps/iot/crates/app/src/runtime/feature/network/sntp.rs` 通过 `embassy-net` 的 UDP/DNS 每轮尝试一次：DNS/收发 5 秒超时，失败后 30 秒重试，成功后 6 小时或链路断开前刷新；应答成功经总线发送 `SetTime` 并打印 `[SNTP] UTC time locked to HH:MM`。链路栈 socket 数从 `4 + HTTP_LANES + STA_PAGE_SOCKETS` 调到 `5 + HTTP_LANES + STA_PAGE_SOCKETS` 容纳 SNTP UDP socket。

## 硬件实测

`[实测，2026-12-23，HEAD 6fd0df04 的未提交工作树，S3 台架，release 镜像由 moon run iot:image-s3 构建]`

复现：`moon run iot:image-s3`，`IOT_PORT=<s3-port> moon run iot:flash-s3`，随后用不触碰 DTR/RTS 的被动串口读取器抓 80 秒（不发送复位）。

- 启动 `[WIFI] network stack up, DHCP requested`（+1.903 s）与 `[WATCHDOG] the first frame was shown and the network path settled; this boot is healthy`（+2.905 s）。
- SNTP 在 +4.779 s 打印 `[SNTP] UTC time locked to 03:18`，时间与主机 UTC 一致到分钟。
- 80 秒抓取共 57 行日志，跨过至少一个分钟边界，无 panic、无看门狗复位；`[WIFI] Connected` 在 +6.495 s 出现。
- 排障注意：espflash 烧录结束时以 `Resetting device with watchdog` 复位，紧接着的首个启动报告 `reset reason Some(SysRtcWdt) (3); 1 crashed boot(s) in a row; Normal start`，这是烧录器终止上一轮启动的痕迹，不是本轮应用崩溃。调试期用 `iot:tool reset` 或 `espflash monitor` 会进入 `waiting for download` 或触发 USB 重枚举，不能据此判断应用复位循环；应使用不拉流控线的只读串口抓取。

## 页脚合并活动、双通道波形与流式页脚验证

`[测试]` 2026-12-23 未提交工作树：`cargo fmt --all -- --check` 通过；`moon run iot:test` 为 679 + 10 + 1132 passed、0 failed；`moon run iot:lint`、`iot:lint-host`、`iot:lint-smoke` 零警告；`moon run iot:check-s3`、`iot:check-c6`、`iot:check-host` 通过。覆盖活动槽按真实响应四态（仅 `mic_live` `REC` / 仅 `speaker_live` `PLAY` / 同时响应独立图标 / 空）、仅逻辑状态无响应不亮、活动图标紧贴波形右侧、双通道波形同时绘制与 `WAVE_LIVE_MS = 500` 活跃到期、停止即清零并清活跃位、柱高按线性峰值比例等比例映射且 -3 dBFS 峰值保留余量、10×10 姿态水平仪的中心/roll/pitch/yaw 忽略、离页本地录音把 `DemandKey::AUDIO` 提到 `Continuous`、状态带动画与 park 唤醒、相机流式 `paint_footer` 只重画底部 12 行并只下发 `footer_damage()`、状态带与主题变化进入重绘判据。

`[测试/实测]` 2026-12-23 静音图标跟进：`MUTE` 换为 8×8 带斜杠的扬声器位图（与 `PLAY` 三角区分），只在 `status.muted` 时以 `warning` 绘制，槽位和颜色不变；`shared::surface::status::tests::the_mute_mark_is_a_slashed_speaker_not_a_play_triangle` 钉住位图、颜色和斜杠缺口。`cargo fmt --all -- --check`、`moon run iot:check-s3`、`iot:check-c6`、`iot:check-host`、`iot:lint-host`、`moon run iot:test`（app 1133 passed、0 failed）与 `moon run docs:check-translation`（72 篇同步）通过；`IOT_PORT=<s3-port> moon run iot:flash-s3` 重编并烧录成功（`App/part. size: 4,898,272/6,291,456 bytes, 77.86%`）。

`[实测，2026-12-23，同一未提交工作树，S3 台架]` `moon run iot:image-s3` 生成 release 镜像（`App/part. size: 4,898,272/6,291,456 bytes, 77.86%`）；`IOT_PORT=<s3-port> moon run iot:tool -- flash s3 --flash-size 16mb --partition-table partitions/lckfb-szpi-esp32s3.csv target/xtensa-esp32s3-none-elf/release/vanling` 烧录完成；`IOT_PORT=<s3-port> moon run iot:tool -- log s3 --until "boot page is" --secs 20` 在 2.3 s 命中 `[IOT] boot page is Menu`，开机日志含 `[HW] 7 devices: 7 present, 0 degraded, 0 absent; 5 read, 2 declared`、`[WATCHDOG] armed for 5000 ms, fed every 1000 ms from the coordinator`，无 panic 或看门狗复位。

未测项：合并活动图标、姿态水平仪与等比例双通道波形在面板上的像素外观、录音与播放同时进行时的肉眼行为、以及浏览器视频流期间底部状态带的实时刷新未用相机或肉眼核验（仅由主机渲染/重绘/截断测试覆盖）；C6 未烧录。

## 未测项

- 真实 RTC 芯片接入未做（当前只有 `apply_wall_time` 接口与主机测试路径）。
- 无网络/SNTP 不可达时的板载重试与时钟隐藏只有主机测试覆盖，未在台架上断网实测。
- C6 只通过 `moon run iot:check-c6` 编译，未烧录；屏幕像素外观未用相机或肉眼核验（布局由主机渲染测试覆盖，串口只证明时间锁定与运行稳定）。

## 页脚帧率语义与来源图标（2026-12-29）

`[测试]` 页脚帧率槽改为「8×8 来源图标 + 固定两位帧率」并收紧为 24 px 紧凑槽（8 px 图标 + 4 px 间距 + 12 px 两位数字，图标左缘贴槽位起点）：`FpsSource::Panel` 画本机屏幕图标并用 `success`，`FpsSource::Remote` 画远程图标并用 `info`，两位数字仍由 `format_fps` 限幅 0–99 并保持前景色；来源只改槽位内图标像素与颜色，不移动相邻槽位；槽宽较旧 36 px 收窄 12 px 使服务器槽及其左侧固定槽整体右移 12 px（`shared::surface::status::tests::fps_source_changes_only_the_source_icon_inside_the_fps_slot`、`fps_uses_a_two_digit_slot_without_moving_other_slots`、`slots_keep_server_left_of_fps_and_activity_next_to_the_wave`）。语义是**设备逻辑屏输出帧率**：面板路径 `ScreenContext.fps` 取 `ScreenMetrics::fps()` 并标 `Panel`；S3 `RemoteOnly`/headless 离屏路径经 `OffscreenSurface` 的 500 ms `windowed_rate` 计量实际栅格输出帧并标 `Remote`，活跃窗口时间驱动步进、无新帧后归零停车、切离目标/释放时重置，快照请求只带当前离屏覆盖值而不计帧（`a_dark_panel_still_paints_for_a_remote_view_without_lighting`、`a_headless_remote_screen_counts_its_offscreen_output_fps_and_source`、`offscreen_fps_restarts_after_the_view_leaves_and_returns`、`a_headless_snapshot_request_offers_remote_sourced_overrides`）。纯 FPS 诊断发布重绘 `count_frame=false` 且受 `owed` 约束，避免调试页脚自身把窗口续满；`WANT_VIDEO`/`WANT_REMOTE`/Camera 页等接管输出的 lane 会暂停并清零离屏窗口（`an_offscreen_rate_window_pauses_while_a_video_lane_owns_output`、`a_camera_page_does_not_keep_the_offscreen_rate_window`）。`SnapshotRenderer` 在 C6 场景路径同样输出 `FpsSource::Remote` 与 500 ms 场景帧率；`FooterPrint` 增加 `fps_source` 比较，来源变化也会触发页脚重绘。VSF1/VSD1 帧版本升至 4 并在 `fps` 后携带 `fps_source` 字节，旧版本显式拒绝（`shared::snapshot::codec::tests::paint_overrides_round_trip_and_old_versions_are_rejected`）。50 页黄金指纹因帧率槽收窄导致右侧固定槽位移（`debug=false` 也绘制右侧图标）而全部重新生成。

`[测试]` 门禁（2026-12-29 未提交工作区）：`cargo test -p iot-ui-core --all-features` 1008 通过；`cargo test -p iot-app --lib --no-default-features --features host,localpage` 818 通过；`apps/iot` 下 `cargo fmt --all -- --check`、host `iot-app` 与 `iot-ui-core --all-features` clippy 通过；`moon run iot:check-s3`、`moon run iot:check-c6`、`moon run iot:check-host` 通过；`moon run docs:check-translation` 通过。本轮改动未重新烧录，未做面板肉眼/相机像素核验。
