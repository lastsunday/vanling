+++
title = "面板双缓冲：测过，否决"
description = "PSRAM 暂存换 +16% 帧率，代价是核心占用 40%→84%、Wi-Fi 关联窗口出现 674 ms 一帧；真因是灯呼吸驱动整屏重绘，已解耦为 `GlassBreath`。"
weight = 25
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 面板双缓冲：测过，否决

`apps/iot` 面板路径能否靠双缓冲重叠绘制与 SPI 传输。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

依据标注沿用本域约定：**`[测试]`** 有单元测试，**`[实测]`** 有硬件测量并附复现，**`[据称]`** 未复现只留痕。

## 结论

`[实测]` **整屏双缓冲不做。** 当时面板保持单缓冲：模型是 153,600 B 的 DRAM arena（与相机环共用），画完直接投递并等 SPI 传完。2026-12-30 起面板不再是整屏单缓冲，而是 320×24 的内部 SRAM 条带（见文末「条带渲染」）；下面保留双缓冲实测与否决依据。

暂存双缓冲（模型留 DRAM，另在 PSRAM 分配 153,600 B，按 damage 拷贝后投递）换来 +16% 帧率（24→28 fps），但 `held the executor` 40%→82–84%，且 Wi-Fi 关联窗口出现一帧 **674 ms**（同窗口单缓冲最大 25 ms）。省下的 20 ms 等待是空闲，换来的 13 ms 拷贝是占用——留给定时器与 Wi-Fi worker 的只剩 18%。`worst write` 与 chunk 也略涨（DMA 从 PSRAM 取数更慢）。

放不进快内存：两块整屏 307,200 B，本板 `dram_seg` 余量 0，主栈到任务下限只剩 16,760 B。条带双缓冲（16 KB ≈ 34 行）当时未实现；2026-12-30 以两条 15,360 B 的内部 SRAM 条带 + 规划帧落地（见文末「条带渲染」），Widgets 页稳定 50 fps。

## 要提帧率先压 paint

`[实测]` 单缓冲每帧 = paint 19–20 ms + wire 15–16 ms。双缓冲只能动后半段且离不开 PSRAM；前半段（`fill` 只占 1–2 ms）是唯一不需要额外内存的路。

## 局部重绘：框架自己算 damage

`[实测]` 页面不再指定重绘矩形。布局后框架给每个节点算 `structure`（节点数 + kind、矩形、裁剪）与 `content`（`Style` 逐字段哈希、文本字节、自绘叶子 `state`）两份指纹；上一帧只留 `FramePrint { structure, content: [u32; 64], len }`（约 262 B，栈上）。结构变了整帧，否则只重绘 content 变了的节点矩形（与裁剪求交）。`Ui::custom_state(style, state, painter)` 用一个 `u32` 声明叶子这次是否同一张图；`Ui::custom` 表示不描述像素，快照一动就重画。

- partial 帧先把 damage 铺回底色（文字靠反色地面绘制，同一块画两遍会翻转），再按树序重画相交节点，后画的卡片与 scrim 自动盖回。
- 弹窗每列声明 `Style::cover()`（整块矩形自己上色），框架据此跳过被完全盖住的节点：不声明时弹窗滚轮 ≈35 fps，声明后 50 fps。`Picker` 的 scrim 仍是卡片四周条带。
- `[实测]` 弹窗滚轮 45–50 fps、`held` 46%、`worst render` 10–15 ms；内联小时轮 50 fps、`held` 26–29%、`worst render` 5–9 ms（整帧基线 19 fps / 66% / 36 ms）。50 fps 是 `STEP_MS = 20` 的上限，不是渲染能力。像素与整帧逐点相同（测试对比 partial 与整帧结果）。

## 呼吸重绘：真因不在缓冲

`[实测]` 整屏重绘的触发者是灯：`ColorOutput::step` → `Screen::set_rgb` → `fill` + `page_dirty`。灯呼吸一次，整屏重画一帧（19 ms 绘制 + 15 ms 上线）；Camera、Network 自带 `ground()` 反而静止，证明问题在底色跟着灯走。解耦后普通页每 2 s 2–4 次重绘、`held` 0–1%（改动前 47–49 次/2 s、40%）。

屏幕呼吸现在是显式能力 `GlassBreath { period_ms, hue, saturation, min_value, max_value }`（`shared/model/light.rs`）。`DeviceState.glass_breath` 是全局（报警）入口，`PageSnapshot.glow` 是页面私有入口，投影在 `FrameSnapshot.glass_breath` 合成（全局优先）。默认 `None`：进页或换灯色只铺一次静止底色，`step()` 返回 `Idle`。自带 `ground()` 的页面仍自己铺满，报警呼吸不覆盖它们。

背光只取 `Backlight`，不再随呼吸走，0 即全黑。让背光跟随灯亮度没有做：默认 boot 呼吸 `max_brightness=80` 会把整屏压到约 72%，风险大于收益。

## 复现

```sh
IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3
espflash monitor --port /dev/cu.usbmodem1442301 --non-interactive
```

读每 2 s 一行的 `[DISPLAY] … repaints in … held the executor …%, worst render … ms (fill …), worst wait … ms, worst write … ms (longest chunk … ms)`。判定门槛：`worst write` ≤17 ms、无花屏、Wi-Fi 关联窗口无 600 ms 级卡顿——第三条未过，故否决。

`IOT_LOG_LEVEL` 缺省 `info` 时未超预算的窗口不打印（`over_budget` 只看 25% 与 20 ms），所以普通页「没有行」本身就是达标信号。呼吸的两组数字需 `IOT_LOG_LEVEL=debug`。

## 条带渲染：320×24 双条带乒乓与规划帧（2026-12-30）

`[测试]` 面板不再持有整屏帧缓冲：`boards/lckfb_szpi_esp32s3/mod.rs` 的 `PANEL_STRIP_A` / `PANEL_STRIP_B` 各 320×24×2 = **15,360 B**（内部 SRAM，按 24 行分 10 带），`Screen::new` 接受两块整行条带，要求 `len % stride == 0 && len / stride <= height && len > 0`，并在整帧目标（条带行数等于面板高）与条带目标上都工作。相机 DVP ring 独立成 `FRAME_ARENA` 38,400 B（160×120 RGB565），不再与面板缓冲共用；三块静态区合计 69,120 B，比原来的 153,600 B 少 84,480 B。当前镜像实测（`moon run iot:tool -- elf symbol`）：`PANEL_STRIP_A +0x3c00`、`PANEL_STRIP_B +0x3c00`、`FRAME_ARENA +0x9600`。

- **双条带乒乓**：`Panel` 的请求队列容量 2，`Ticket` 带 slot，`SHIPPED_0` / `SHIPPED_1` 两个完成信号；`submit(slot, ...)` / `wait(slot)` 按槽等待，复用某槽前只等该槽上一笔 DMA 完成。`Screen.next_strip` 在每次提交后指向另一槽，单带帧在两槽间交替，绘制当前条带与另一槽的 SPI 传输重叠；相机/页脚路径仍固定用 slot 0 串行 `write`。
- **规划帧与按 damage 调度**：页面帧先在 `ScreenPainter::begin_frame` 一次性声明、布局并算出整帧 `FrameDamage`；`flush_pending` 只对与 damage 相交的条带 fill/paint/submit，未命中的条带整条跳过。同一棵已布局 `Ui` 被各条带通过 `draw_on` 复用，不再每带重新声明；跨帧用 `PreparedView` 复用 `Ui` 分配，`Tree` 对节点几何做逐节点 replay（节点数/kind/矩形/裁剪/文本与 `Style` 打包指纹），失配时整树重新布局。末带被跳过时由 `end_frame` 提交 `last`/`print`/`layout`/`footer`。滚动路径在条带目标上**不做 `scroll_blit`**：`Source::Diff` 每带从 ground 重绘，damage 取整个滚动盒/头/滚动条/toast/页脚集合。
- **`RemoteOutput` 规划模式**：只把与 damage 相交的条带像素合并进整帧聚合缓冲，并在 `end_frame` 交付；若远端/捕获需求新出现或帧缓存失效则强制完整重绘，避免交付旧像素或零像素。
- **tick 侧配套**：`Differ` 基线改为共享 `Rc<FrameSnapshot>`，每帧在原地重填并复用无其他持有者的分配，不再每帧拷贝数 KB 快照；`Style::fingerprint` 改为打包 word 的 FNV 折叠；`Retained::publish_if_changed` 原地比较并只在变化时唤醒，`WebSystem` 不再保留 `seen` 影子副本；S3 温度采样改为跨帧非阻塞状态机，避免每 2 s 在 coordinator 帧循环里自旋约 50 ms。
- `[测试]` 覆盖：`a_band_canvas_maps_screen_rows_into_its_own_slice`、`a_band_canvas_clips_clear_and_blit_to_its_rows`、`a_sensor_frame_scales_two_for_two_into_a_panel_band`、`a_same_size_picture_copies_each_band_unchanged`、`a_banded_paint_matches_the_whole_frame_paint`、`a_planned_band_frame_draws_only_damage_and_matches_whole_frame_pixels`、`remote_output_reassembles_banded_frames_before_offering_them`、`remote_output_tracks_planned_band_damage_and_rebuilds_after_a_demand_gap`、`a_page_with_late_style_updates_replays_its_geometry`、`footer_equality_ignores_attitude_noise_below_the_drawn_step`、`an_unchanged_value_is_not_republished_or_woken_for`。
- `[实测]` 2026-12-30 S3 产品镜像（240 MHz），经 `POST /api/v1/action {"op":"page","path":"widgets"}` 进入 Widgets 页，用 `iot-tool log s3 --no-reset` 连续读 4 个 2 s 窗口：`100 / 100 / 101 / 100 repaints in 2000–2018 ms`（稳定 50 fps，即 20 ms 节拍上限），`held the executor 963–976 ms (48%)`，`worst render 11–13 ms`，`worst wait 0–1 ms`，`worst write 0 ms`，无 panic。调优期间临时性能探针本身把每帧成本抬到约 19–20 ms（约 33 fps），收尾时已全部删除；上面是最终无探针构建的数字。
- `[未验证]` 160×120 ratio 10 相机在条带路径上的真实画面/像素检查、长时 soak，以及除 Widgets 外其它页面的逐页实测。
