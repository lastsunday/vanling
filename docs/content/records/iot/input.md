+++
title = "输入与触摸实现记录"
weight = 60
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 输入与触摸实现记录

`apps/iot` 的 button / touch / motion / capture 四路轮询、手势识别与页面循环。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

触摸路径**必须由人手按屏幕**——FT6336 的触控寄存器无法从主机伪造注入，所以这一段的证据全部来自人与硬件的组合。复现：从 `apps/iot/` 烧默认固件，串口读 `[INPUT] page is now` 与 `[INPUT] held the executor …`。

## 页面循环在硬件上是对的，2 秒窗口看不出页序

`[实测]` 一轮 46 次跃迁：连续重复页 0 次、偏离 `PageId::ALL` 次序 0 次、五页全部出现。`[测试]` `every_page_the_board_can_back_is_shown_on_the_way_round`（`core/src/state/mod.rs`）早就在 host 上钉住次序表，所以实测的价值是**驱动、识别、意图、状态、渲染整条链在硬件上确实只走一格**。

`[实测]` 一次错误判断值得记：`[DISPLAY]` 的成本报告是 **2 秒窗口**，只反映窗口结束时的页。同窗口里 `Ambient → Attitude → Audio` 完全可能发生，从「窗口末是 Audio」读成「跳过 Attitude」是错的。**人是准的，2 秒窗口不是。**

因此加了 `[INPUT] page is now <page>`，每次页切换一行：**按变化打不按操作打**（采集源每 20 ms 发一次 `Intent::Operation`），**打页名不打整个事件**（`AudioSample` 含 200 列 envelope，展开 1.6 KB）。

## 四路轮询里只有 capture 可以被关

`[实测]` `[INPUT] held the executor … worst source: …` 给出整次 tick、单次最长持有与四路各自最差。稳定形态：`button 0 ms, touch 1 ms, motion 3 ms, capture 16–20 ms`（capture 折叠一个样本要跑六阶 IIR）。

- `[测试]` 交互路径按设计不可关（`poll_plan_of` 对 `DemandKind::Interaction` 直接返回 `active: true`）。实测地板 **10.87%**（全部设备 `Off`，按 100 kHz 量）——剩下全是 button 与 touch。**一个什么都不给的设备，按下按钮仍必须被响应**，所以这是理论下限，不是调优空间。
- `[实测]` 节流让出的执行器会被动画时钟拿走：motion 批到 30 s 时 input 侧 49.5%→35.5%，`[DISPLAY]` 侧 45.3%→58.5%，设备总量 94.8%→94.0%。「input 侧便宜了」不等于「设备便宜了」。
- `[实测]` `[DEMAND]` 的 poll 侧按实际节奏缩放后对得上：默认 497_300 对实测 494_600（+0.6%），thrift 340_104 对 354_800（−4.1%）；缩放前 thrift 高报 40%。
- `[测试]` 采集那一路不许节流（`Es7210Rx::accepts_slower_poll()` 答 `false`），因为环只有 `sample()` 会排空。**`capture 0 ms` 不是变便宜，是没有环可排空**——见[音频记录](@/records/iot/audio.md)的失效链。

## I2C 100 → 400 kHz：输入侧持有砍半

`[实测]` 总线（PCA9557 按键、FT6336 触摸、QMI8658 姿态、ES7210/ES8311）从 esp-hal 默认 100 kHz 提到 fast mode 400 kHz（`lckfb_szpi_esp32s3/mod.rs` 的 `I2C_FREQ_HZ` 与 `i2c_config()`）：

| 窗口 | 100 kHz | 400 kHz |
| --- | --- | --- |
| `[INPUT] held`，5 s 稳态 | 1,293–1,302 ms（26%） | **531–574 ms（11%）** |
| 含开机关联那一个 5 s 窗口 | 1,871 ms | 1,147 ms |
| 单次最长持有，稳态 | 4 ms | 1–3 ms |

省下的全在轮询里：`worst write 15–17 ms` 两边一样（153,600 B / 80 MHz）。上板判据：`[HW] 7 devices: 7 present`、`[AUDIO] ES7210 serial: 16-bit word, I2S`、`[CAM] chain verified: 40 descriptors`、`[WIFI] Connected` 照旧，连续 70 s 无越界行。

`[实测]` **开机那个 597 ms 单次持有不是这一条能修的**：100 与 400 kHz 下都出现，落在哪个源随机（`touch 597 ms` / `motion 599 ms`），只在开机 5 s 窗口出现一次——那段时间整核停住一次（关联/拿地址），轮询只是恰好跑到谁身上。

## 触摸坐标要过一次帧变换，`IDENTITY` 一直是错的

`[据称]` 模组的数字转换器报**面板控制器自己的 240×320 竖幅窗口**，面板写成 320×240 横幅（`MADCTL = MV|MX`）：差一次**转置 + 镜像**，净变换是

```
raw(rx 0..240, ry 0..320)  →  fb(x, y) = (ry, 239 − rx)
```

给 `IDENTITY` 时同一次点按被读成 `(239 − fy, fx)`：列由纵向位置决定、行由横向位置决定，列还镜像。点 `7`（格心 `(96,133)`）命中 `(106,96)` 即 `2`；列表 band 由 `fx` 决定；灯页上下滑被判成 `Left`/`Right`。

取值是 `bsp-esp::components::ft6336::LANDSCAPE_MAP`：`TouchMap { swap_xy: true, mirror_x: false, mirror_y: true }`。名字里的 `mirror_y` 是**交换之后**的 `y`；用 `239 − rx` 而不是板厂的 `240 − rx`，后者把最上面一行落到 framebuffer 之外。

`[测试]`（`bsp-esp/src/components/ft6336.rs`，`iot:test-bsp`）：

- `a_finger_lands_where_the_panel_shows_it`：把 (96,133) 按逆变换写成原始坐标喂进 `read_sample`，断言交出的还是 (96,133)；改回 `IDENTITY` 立刻红。
- `the_panels_own_frame_is_transposed_and_mirrored`：四个角 `(0,0)→(0,239)`、`(239,0)→(0,0)`、`(0,319)→(319,239)`、`(239,319)→(319,0)`。转置在中段看不出来，只有角能钉住。

这个错能活下来，是因为之前上板只验过方向无关的点击（页循环点哪儿都算跃迁），而列表每行是整宽一条。**仍欠一次手指**：点 `abc` 出 `abc`、点 `7` 出 `7`、灯页上下滑改亮度。

## 抬手后立刻落下的一指不是同一根手指

缺陷来自用户：Widgets 页滑完滑块后点其他组件没反应。两条独立成因：

- **识别层把新手指并进旧接触**：`TouchContinuity` 匹配半径 `MAX_REACH_PX = 80`，而抬手要连续 `RELEASE_CONFIRM_SAMPLES = 3` 个空样本（30 ms）才确认，窗口里旧 tracker 仍 active；新落点在 80 px 内被并成 `Contact`，没有 `Press`，抬手按旧 `down_x/down_y` 发 `Tap`——点按算在滑块自己身上。
- **页面把按住状态留到下一次手势**：`WidgetsPage.values.pressed` 从不清，latch 还在时任何 ≥2 px 位移都被判成 `Slide`。

修法：`TrackerPoint.gap` 记漏掉的样本数，`gap == 0` 用 80 px（全速甩动相邻样本距离），`gap > 0` 用 `REACQUIRE_REACH_PX = 24`；页面在 `Release`（Swipe 抬手、Tap、LongPress 收尾）清零 latch。

`[测试]` `a_point_that_reappears_after_a_dropout_does_not_inherit_a_far_contact`、`a_tap_right_after_a_slide_reaches_the_control_it_lands_on`（全链，改回 80 立即红）、`a_slider_lets_go_of_the_finger_when_it_lifts`、`a_hold_that_never_became_a_swipe_also_lets_go`。

## 节拍追赶一次除法，零拍不自旋

`[测试]` `PollEntry::advance_past`（`app/src/input.rs`）把「下一格」推到 `now` 之后第一个格点。旧写法逐格 `+= cadence`：停一小时的源恢复（`set_active` 把下一格停在 0）要走 18 万次且跑在主栈上。现在一次除法定位，`a_source_that_resumes_after_an_hour_lands_on_the_next_slot_once` 钉住「第一格，不是晚几格」。

`cadence_ms == 0` 不是任何板子会接的值（`set_cadence_ms` 低于板层地板直接拒绝），但构造器收任意值，旧写法在它上面死循环；现在落到 `now + 1`，`a_zero_cadence_moves_the_schedule_instead_of_dividing_by_zero` 钉住。

## 手势只有一个入口

`services/gesture.rs` 的 `claim(op, target) -> Option<GestureIntent>` 是唯一入口：持有中的手指先归 `target.held()`，否则沿 `target.path(x, y)` 从最上层往下取第一个带 tag 的命中，按 `role` 换成 `Tap` 的 `value` 或把盒子与坐标写进 `Wheel` / `WheelEnd` / `Point`；`tag == 0` 且 `z_index > 0` 的高 z 背板直接答 `None`。`role == 0` 的非零 tag 是普通 `Tap`。

- 角色常量集中在 `shared/ui/foundation/role.rs`，含义只在 `claim` 里那张 `role -> fn` 清单解开；组件自己声明 tag、角色、盒子与 painter。
- `Pointers` 把每根手指绑到落点 tag；`Services::on_input` 先读 `Pointers::tag`，`Target::with_held` 让后续事件回到同一控件。
- `[测试]` `the_gesture_order_is_written_once`（`crates/tool/tests/module_boundaries.rs`）：`services/mod.rs` 的 `gesture::claim(` 恰好一次，页面不得出现 `role::` 或 `.interact(`。

## 指针租约与滚动归属

`shared/ui/interaction/pointer.rs` 记录每根手指按下时的那一帧：两个槽位以 `(surface, id)` 为键，存 `Layout`。抬手、拖动、换页都按这张表回读，页面因此拿不到「滑动后恰好停在手指下」的另一行。

- 换页时租约全部撤销，旧页欠下的抬手只回一次 `Gone`；未知 id 的 `Drag` 以首次出现的那一帧就地接管；第三个 id 出现时淘汰最久未见的租约（面板只有两个接触点）。
- FT6336 没有 `InputSource::held()`，租约不靠「触点仍按下」撤销，只靠换页与第三指淘汰。
- 滑行中的按下由 `LocalPage::scrolling` / `stop_scrolling` 接住：带 `Scroller` 的页在按下时清零速度并 `Scroller::stop(id)`，抬手回成 `Release`，不会变成对滑过那一行的点击。
- **停下滑行的那一手按在哪个 tag 上就点哪个**：点击读按下帧与按下点，不是滑过手指的那一行；只有收到 `Drag` 才失去点击资格。
- 双指串扰：`Tap`/`Swipe`/`LongPress` 读 `self.drag` 的区域时必须按 `id` 过滤（`tracked(id)`），否则第二根手指的抬手会被当成第一根的 `Release`；`press`/`slide` 也按手指两槽。`Scroller` 的 `Tap` 仍一次清空所有按下帧（`GestureIntent::Tap` 不带 `id`），是当前接口的已知限制。
- **背板必须挡住下面的滚动区**：`Layout::blocked(x, y)` 回答「最高命中是不是背板」，`Scroll::feed` / `sample` 在背板下既不记按下、也不认领拖动。否则日期对话框的 OK 被下面页面的滚动区抢成拖动，抬手回成 `Release`，对话框永远收不到 Tap——上板就是「Pick a date 点 OK 没反应」。
- 浮层按 z 序：`Style::z_index(u8)` + `Hit.z_index`，`Layout::hit` 取 `(z_index, 声明序)` 最大；z 只决定命中，不重排画面。
- 焦点一帧一槽：`Ui::focus(tag)` / `is_focused(tag)`，`Style::focusable()`；`Style::disabled()` 的盒子不进命中表。

`[测试]` 反向验证过的几条：`a_lift_is_read_against_the_frame_the_finger_landed_on`、`a_tap_that_stops_a_glide_taps_what_it_landed_on`、`a_page_turn_drops_the_finger_that_was_still_down`、`lifting_one_finger_leaves_the_other_dragging`、`a_tap_on_ok_by_its_coordinates_closes_the_dialog`。

## 仍未换的接口

「页面不再拿原始事件」不是本轮的范围：画布控件要原始坐标，收成只暴露 `hit` 的单一入口要同时重写所有画布与选择器。`LocalPage` 已有 `on_input` / `on_target` 与默认 `handle_event`，`a_page_reads_no_raw_event` 钉住页面不直接匹配 `GestureEvent::`；把画布也收进去是下一批入口，不是未跑完的检查。

触摸手感（滑行中按列表、双指独立、拖动中换页、浮层叠放）仍欠一次人手。
