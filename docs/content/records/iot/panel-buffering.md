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

`[实测]` **不做。** 面板保持单缓冲：模型是 153,600 B 的 DRAM arena（与相机环共用），画完直接投递并等 SPI 传完。

暂存双缓冲（模型留 DRAM，另在 PSRAM 分配 153,600 B，按 damage 拷贝后投递）换来 +16% 帧率（24→28 fps），但 `held the executor` 40%→82–84%，且 Wi-Fi 关联窗口出现一帧 **674 ms**（同窗口单缓冲最大 25 ms）。省下的 20 ms 等待是空闲，换来的 13 ms 拷贝是占用——留给定时器与 Wi-Fi worker 的只剩 18%。`worst write` 与 chunk 也略涨（DMA 从 PSRAM 取数更慢）。

放不进快内存：两块整屏 307,200 B，本板 `dram_seg` 余量 0，主栈到任务下限只剩 16,760 B。条带双缓冲（16 KB ≈ 34 行）收益上限与整屏双缓冲相同，未实现。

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
