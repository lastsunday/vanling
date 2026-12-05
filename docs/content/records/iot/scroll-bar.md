+++
title = "滚动条三态与自动隐藏记录"
weight = 65
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 滚动条三态与自动隐藏记录

滚动条的 `Off`/`Auto`/`On` 三态、`Auto` 的 600 ms linger，以及 Scroll 演示页。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 三态跟着页面走，不是设备级开关

`Off` 永不画条，`On` 只要内容超出就画，`Auto`（默认）只在交互期间画。模式是页级默认（`ScrollConfig.bar`），`ScrollPage` 的 body 可再用 `LocalPage::scroll_bar()` 在运行时覆盖；没有设备级开关，因为「这个页面要不要条」是版式决定，跨页统一只会让演示页无法展示三态。

`[测试]` `the_three_modes_choose_the_bar` 钉住三种模式的选择；`a_tap_picks_the_mode_and_the_frame_follows` 钉住演示页的覆盖。

## Auto 用 600 ms linger，不淡出

`[测试]` `an_auto_bar_lingers_after_the_box_stops_then_hides`：停下后按 20 ms 步长正好在 600 ms 隐藏。没有淡出：面板是 320×240 的 RGB565，条宽 2 px，逐帧插值只多花帧预算，不增加可读性。

600 ms 取触摸设备的中间值：Android 约 300 ms（再淡出 250 ms），Flutter `Scrollbar` 约 600 ms（再淡出 300 ms），GTK4 约 2000 ms（再淡出 1000 ms）。`[据称]` 这些是上游默认值，未在本板复现；选 600 ms 是因为本板没有悬停态，条必须在手指离开后仍能被看到，又不该像桌面那样长期占住 2 px。

`[测试]` `only_auto_keeps_the_render_loop_awake` 钉住 `bar_active` 只属于 `Auto`：`On`/`Off` 不因条而让 `animating()` 保持 `TimeDriven`。

## Scroll 演示页

`services/scroll/` 是新的 `PageId::Scroll`：标题、`OFF`/`AUTO`/`ON` 分段控件、一行说明与 20 行长列表。页面实现 `scroll_bar()` 返回自己的模式，`ScrollPage::frame` 用 `ScrollFrame::of_with` 把覆盖叠在宿主 config 上。`[测试]` `the_page_publishes_the_mode_it_picked` 与 `an_auto_bar_hides_after_the_linger` 覆盖发布与隐藏。

本记录未在硬件上计时 600 ms；只描述设计与单测。首次烧录后应补一条从串口或目视确认的实测。
