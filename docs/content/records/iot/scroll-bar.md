+++
title = "滚动条三态、淡出与越界缩短记录"
weight = 65
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 滚动条三态、淡出与越界缩短记录

滚动条的 `Off`/`Auto`/`On` 三态、`Auto` 的 600 ms 保持 + 300 ms 淡出、越界时缩小的 thumb，以及 Scroll 演示页。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 三态跟着页面走，不是设备级开关

`Off` 永不画条，`On` 只要内容超出就画，`Auto`（默认）只在交互期间画。模式是页级默认（`ScrollConfig.bar`），`ScrollPage` 的 body 可再用 `LocalPage::scroll_bar()` 在运行时覆盖；没有设备级开关，因为「这个页面要不要条」是版式决定，跨页统一只会让演示页无法展示三态。

`[测试]` `the_three_modes_choose_the_bar` 钉住三种模式的选择；`a_tap_picks_the_mode_and_the_frame_follows` 钉住演示页的覆盖。

## Auto 保持 600 ms 后淡出 300 ms

`bar_alpha(区, mode)` 把三种模式收成一个不透明度：`Off` 恒为 0，`On` 恒为 255，`Auto` 在 `BAR_HOLD_MS = 600` 内保持 255，再用 `BAR_FADE_MS = 300` 线性降到 0。计时器按区独立（`bar_ms: [u16; N]`），`Text` 页并排两区只有被滑的那一区亮，另一区保持透明。`[测试]` `the_three_modes_choose_the_bar` 钉住模式，`an_auto_bar_holds_then_fades_after_the_box_stops` 逐 20 ms 步进钉住保持/淡出/归零，`each_region_keeps_its_own_bar_timer` 钉住按区计时。

淡出只改 alpha，不改几何，所以帧间比较命中「同结构、只有 bar 的 paint state 变」：`Style::fingerprint()` 只哈希 `ColorId` 不含调色板颜色值，因此 alpha 必须进 `custom_state` 才产生损伤；否则淡出那几帧指纹不变，画面停在上一档。损伤只落在 2 px 的条上，整页不重绘。`[测试]` `the_three_modes_choose_the_bar` 与 Scroll 演示页的 `an_auto_bar_fades_after_the_hold` 覆盖发布与归零。

任一区的 `bar_active` 在保持与淡出全程为真，`FrameSnapshot::animating()` 因此让渲染器保持 `TimeDriven` 直到所有区归零；`On`/`Off` 不因条而空转（`only_auto_keeps_the_render_loop_awake`）。

900 ms 取触摸设备的中间值：Android 约 300 ms（再淡出 250 ms），Compose Material3 约 400 ms（再淡出 250 ms），Flutter `Scrollbar` 约 600 ms（再淡出 300 ms），GTK4 约 2000 ms（再淡出 1000 ms）。`[据称]` 这些是上游默认值，未在本板复现；选 600 + 300 是因为本板没有悬停态，条必须在手指离开后仍能被看到，又不该像桌面那样长期占住 2 px。

## 越界时 thumb 缩小并贴边

`thumb()` 的长度仍是视口占内容的比例，位置仍是偏移占行程的比例；额外读越界量：`offset < 0` 或 `offset > max` 时，越界越大，thumb 越短。到 `viewport / SHRINK_SPAN`（`SHRINK_SPAN = 5`，即视口五分之一）时降到下限 `max(正常长度 / 2, 4 px)`，同时贴住顶/底边。`[测试]` `an_overscrolled_thumb_shrinks_at_the_edge`、`a_partial_pull_only_partly_shrinks_the_thumb`、`a_long_thumb_stops_at_the_shrunken_floor` 分别钉住贴边、部分缩短与 4 px 地板。

这与 Flutter 的 `minOverscrollLength` 有意不同：本板条宽只有 2 px，再缩到几像素几乎看不见，所以改用「最多减半、地板 4 px」并让缩短量随越界线性推进。AOSP 在越界时不缩 thumb。`[据称]` 上游行为，未在本板对照。

越界时偏移本身在变，走的是既有的滚动位移重绘路径（重画窄条与 gutter），thumb 几何变化不会额外扩大损伤。

## Scroll 演示页

`services/scroll/` 是新的 `PageId::Scroll`：标题、`OFF`/`AUTO`/`ON` 分段控件、一行说明与 20 行长列表。页面实现 `scroll_bar()` 返回自己的模式，`ScrollPage::frame` 用 `ScrollFrame::of_with` 把覆盖叠在宿主 config 上。`[测试]` `the_page_publishes_the_mode_it_picked` 与 `an_auto_bar_fades_after_the_hold` 覆盖发布与隐藏。

900 ms 的时序只有单测，未在硬件上计时；首次烧录后应补一条从串口或目视确认的实测。
