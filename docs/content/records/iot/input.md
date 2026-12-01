+++
title = "输入与触摸实现记录"
weight = 60
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 输入与触摸实现记录

`apps/iot` 的 button / touch / motion / capture 四路轮询、手势识别与页面循环。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

复现方式：从 `apps/iot/` 烧默认固件，串口读 `[INPUT] page is now`（每次页切换一行）与 `[INPUT] held the executor …`。触摸路径**必须由人手按屏幕**——FT6336 的触控寄存器无法从主机伪造注入，所以这一段的证据全部来自人与硬件的组合。

---

## 页面循环在硬件上是对的，而 2 秒窗口看不出页序

`[实测]` 复现：烧默认固件，请人按屏幕依次点完 `Ambient → Attitude → Audio → Speaker → Camera` 再绕回，重复若干分钟；串口读 `[INPUT] page is now`。

一轮 46 次跃迁的判据：

- 连续重复页 **0** 次
- 偏离 `PageId::ALL` 次序的跃迁 **0** 次
- 五个页全部出现
- 一次物理点击 = 一次跃迁（重复页为 0 即证明）

`[测试]` `every_page_the_board_can_back_is_shown_on_the_way_round`（`core/src/state/mod.rs`）早就在 host 上钉住了次序表，所以这条实测的价值不在于「次序对不对」，而在于**驱动、识别、意图、状态、渲染整条链在硬件上确实只走一格**。

`[实测]` 一次**错误判断**值得记下来，因为它改变了我读日志的方法：`[DISPLAY]` 的成本报告是 **2 秒窗口**，只反映窗口结束时的页。同一个窗口里 `Ambient → Attitude → Audio` 完全可能发生，而我从「窗口末是 Audio」读成了「跳过了 Attitude」，据此说过页面在乱跳。**人是准的，2 秒窗口不是**——同一个可疑现象，人眼观察直接推翻了我的日志结论。

因此加了一行 `[INPUT] page is now <page>`，每次页切换一行。两个细节是踩出来的：

- **按变化打，不按操作打。** 采集源每个 cadence tick 都发一次 `Intent::Operation`（每 20 ms 一次），所以「每操作一行」等于每 20 ms 一行。
- **打页名，不打整个事件。** `AudioSample` 内含 200 列 envelope，展开后一行 1.6 KB，一轮抓取就是几十 MB 噪声。

这行日志同时让「一次手势是否被判成多个操作」变成可证伪的——重复页计数就是判据。

---

## 四路轮询里只有一路可以被关

`[实测]` `[INPUT] held the executor … worst single hold … worst source: …` 一行给出整次 tick 的耗时、单次最长持有与四路各自的最差耗时。实测稳定形态：`button 0 ms, touch 1 ms, motion 3 ms, capture 16–20 ms`。capture 是最大的一项，因为折叠一个样本要跑六阶 IIR。

`[测试]` 交互路径按设计不可关（`poll_plan_of` 对 `DemandKind::Interaction` 直接返回 `active: true`）。实测地板 **10.87%**（全部设备 `Off` 的构建，8 个 5 s 窗口，离散 0.1 点）——剩下的全是 button 与 touch 的轮询。

`[实测]` 节流把这一侧让出来的执行器，动画时钟会拿走：只把 motion 批到 30 s 时 input 侧从 49.5% 降到 35.5%（等价于旧的 `IOT_BUDGET=thrift`，见[音频实现记录](@/records/iot/audio.md)），而 `[DISPLAY]` 那一侧从 45.3% 升到 58.5%，设备总量 94.8% → 94.0%。所以「input 侧便宜了」不等于「设备便宜了」，两者之和才是设备的占用。

`[实测]` 而且 `[DEMAND]` 的 poll 侧现在就跟得上：按实际节奏缩放后默认构建 497_300 对实测 494_600（+0.6%），thrift 340_104 对 354_800（−4.1%）。缩放之前 thrift 报的是 497_300，高了 40%。

`[实测]` 节流对最坏单次持有的作用：默认构建 22–23 ms（capture 每次都 due），thrift 构建 17–19 ms，个别 motion/capture 都没到期的窗口只有 1 ms。`MAX_SINGLE_HOLD_MS = 30` 在两种构建下都没有越界。

`[测试]` 采集那一路不许被节流（`Es7210Rx::accepts_slower_poll()` 答 `false`），因为环只有 `sample()` 会排空——见[音频实现记录](@/records/iot/audio.md)。

`[实测]` 把所有设备关掉后这个地板仍在，因为它与需求无关：**一个什么都不给的设备，按下按钮仍然必须被响应。** 所以它是理论下限，不是调优空间。

`[实测]` 采集那一路在 `capture 0 ms` 时不是「变便宜」，而是**没有环可排空**——见[音频实现记录](@/records/iot/audio.md)里那条失效链。读这行时 `0 ms` 与 `1 ms` 的含义完全不同，前者是故障。

---

## I2C 从 100 kHz 提到 400 kHz：输入侧持有砍半（2026-11-01）

`[实测]` 这条总线（PCA9557 按键、FT6336 触摸、QMI8658 姿态、ES7210 与 ES8311 两个 codec）一直跑在 esp-hal 的默认 **100 kHz** 上，而每一次轮询都是一次阻塞 `write_read`，直接吃协作执行器。改成 fast mode 的 **400 kHz**（`lckfb_szpi_esp32s3/mod.rs` 的 `I2C_FREQ_HZ` 与 `i2c_config()`）之后：

| 窗口 | 100 kHz | 400 kHz |
| --- | --- | --- |
| `[INPUT] held the executor`，5 s 稳态 | 1,293–1,302 ms（26%） | **531–574 ms（11%）** |
| 同上，含开机关联那一个 5 s 窗口 | 1,871 ms | 1,147 ms |
| 单次最长持有，稳态 | 4 ms | 1–3 ms |
| `[DISPLAY]` 侧同窗口 | 8–14% | 4–11% |

`[实测]` 省下来的全在轮询里：帧写窗口值两边一样（`worst write 15–17 ms`，即 153,600 B / 80 MHz）。稳态 11% 已经低于本记录上面那条「全部设备 `Off` 的地板 10.87%」——那个地板是按 100 kHz 量的。

`[实测]` 上板判据（`/dev/cu.usbmodem1442301`）：`[HW] 7 devices: 7 present, 0 degraded, 0 absent`；`[AUDIO] ES7210 serial: 16-bit word, I2S`、`[PLAY] Tap`、`[CAM] chain verified: 40 descriptors`、`[WIFI] Connected, address …` 全部照旧；连续 70 s 没有任何 `[INPUT]`/`[DISPLAY]` 越界行（100 kHz 下每个窗口都会打一行）。

`[实测]` **那 597 ms 不是这一条能修的**：同形态的 597–601 ms 单次持有在 100 kHz 与 400 kHz 下都出现，落在哪个源上随机（一次 `touch 597 ms`，一次 `motion 599 ms`），只在开机那个 5 s 窗口里出现一次，之后不再复现。所以它不是触摸驱动的开销，而是那段时间整核停住一次（关联/拿地址的窗口），轮询只是恰好跑到谁身上。

---

## 触摸坐标要过一次帧变换，`IDENTITY` 一直是错的

`[据称]` 这块模组的数字转换器报的是**面板控制器自己的 240×320 竖幅窗口**，而面板被写成 320×240 横幅（`MADCTL = MV|MX`）：两者差一次**转置 + 镜像**，正确的净变换是

```
raw(rx 0..240, ry 0..320)  →  fb(x, y) = (ry, 239 − rx)
```

在此之前给 FT6336 的是 `TouchMap::IDENTITY`，于是同一次点按被读成 `(rx, ry) = (239 − fy, fx)`：**列由手指的纵向位置决定、行由横向位置决定，列还是镜像的**。点 `7`（`pqrs`，格心 `(96,133)`）命中 `(106,96)`，也就是 `2`（`abc`）那一格；列表的 band 由 `fx` 决定（`(fx−47)/61`，纵向完全不参与）；灯页的物理上下滑被判成 `Left`/`Right` —— 改的是颜色，不是亮度。

依据两条，互相独立：

- 板厂对这块面板的触摸配置（wiki 第 9/11 章；例程 `08-lcd_lvgl` 与 `14-handheld` 是同一份，第三方 LVGL 移植博客亦然）：`.x_max = BSP_LCD_V_RES(240)`、`.y_max = BSP_LCD_H_RES(320)`、`swap_xy = 1`、`mirror_x = 1`、`mirror_y = 0`，配同一个显示配置（`swap_xy(true)` + `mirror(true, false)`，也就是 `MV|MX` = 本仓的 `MADCTL_LANDSCAPE = 0x60`）。
- 上游 `esp_lcd_touch.c` 的变换顺序是**先镜像（用 `x_max`/`y_max`，所以作用在原始轴上）再交换**，而 `esp_lcd_touch_ft5x06.c` 只把寄存器原样交出去；两条合起来正是 `(ry, 240 − rx)`。

所以这一侧的取值是 `bsp-esp::components::ft6336::LANDSCAPE_MAP`：`TouchMap { swap_xy: true, mirror_x: false, mirror_y: true }`。它名字里的 `mirror_y` 是**交换之后**的 `y`（`TouchMap::map` 先交换再镜像），跟板厂嘴里的 `mirror_x` 是同一件事；本仓用 `239 − rx` 而不是板厂的 `240 − rx`，因为后者把最上面一行落到了 framebuffer 之外。

`[测试]` 两条在 `bsp-esp/src/components/ft6336.rs`，跑在 `iot:test-bsp`（为此把 `ft6336` 加进该任务的 feature 列表——它是 bsp 里到那时唯一没有宿主机覆盖的驱动）：

- `a_finger_lands_where_the_panel_shows_it`：把「手指在 (96,133)」按逆变换写成原始坐标喂进 `read_sample`，断言交出来的还是 (96,133)。喂进去的一侧是照着 `LANDSCAPE_MAP` 反推的，所以把常量改回 `IDENTITY`，这条立刻红。
- `the_panels_own_frame_is_transposed_and_mirrored`：`(0,0)→(0,239)`、`(239,0)→(0,0)`、`(0,319)→(319,239)`、`(239,319)→(319,0)` 四个角。转置在任一轴的中段看不出来，只有角能钉住它。

这个错能活到今天，是因为**在此之前上板验过的触摸只有方向无关的点击**（页循环：点哪儿都算一次跃迁），而列表的每一行是整宽的一条——横向错位只有键盘的**列**会一眼暴露。

**还没验的**（软件合成不了触摸，只有 FT6336 产面板坐标）：点 `abc` 那一格必须出 `abc`、点 `7` 那一格必须出 `7`，灯页物理上下滑必须改亮度。

`[实测]` 这一版已经烧上 S3（bench 镜像，`IOT_PORT=/dev/cu.usbmodem1422301`）：`App/part. size: 880,112/6,291,456 bytes`、开机 `[IOT] boot page is Network`、无 panic，`[DISPLAY] Network 1 repaints in 5901 ms, held the executor 18 ms (0%)`——**所以板上跑的就是这一版**，上面那条只欠一次手指，不欠一次烧录。

---

## 抬手后立刻落下的一指不是同一根手指（`[测试]`，2026-11-23）

缺陷来自用户：Widgets 页滑动滑块之后，点其他组件没反应。

两条独立的成因，都要修：

- **识别层把新手指并进旧接触。** `TouchContinuity` 相邻样本的匹配半径是 `MAX_REACH_PX = 80`，而抬手要连续 `RELEASE_CONFIRM_SAMPLES = 3` 个空样本（`TOUCH_SCAN_MS = 10`，即 30 ms）才确认，这段窗口里旧 tracker 仍然 active。此时新落点若在旧位置 80 px 内就被并成 `Contact`；`TouchGestures` 只在槽位未 pressed 时发 `Press`，于是这一下没有 `Press`，抬手时按 `down_x/down_y`（滑块起点）发 `Tap`——点按被算在滑块自己身上。
- **页面把滑块的按住状态留到了下一次手势。** `WidgetsPage.values.pressed` 是滑块的 latch，`Release` 从不清它；latch 还在时任何 ≥ `MOVE_DEADBAND_PX = 2` 的位移都被 `bind` 判成 `Slide`，与第一触点漂 2 px 的普通点按永远变不成 `Tap`。

修法：`TrackerPoint.gap` 记被漏掉的样本数，`gap == 0` 用 80 px（全速甩动两个相邻样本的距离），`gap > 0` 用 `REACQUIRE_REACH_PX = 24`（一个漏拍里没有手指能走完的距离）；`WidgetsPage` 在 `Release`（Swipe 抬手、Tap、以及 `LongPress` 这条「按住没变成滑动」的收尾）清零 latch。

`[测试]` `a_point_that_reappears_after_a_dropout_does_not_inherit_a_far_contact`（core）：漏一拍后 60 px 是新接触，连续样本 60 px 仍是同一个 id。`a_tap_right_after_a_slide_reaches_the_control_it_lands_on`（app）走 raw → `TouchContinuity` → `TouchGestures` → 页面全链：滑完滑块、抬手后漏一拍、落在 58 px 外的 chip 上必须选中它；把 `REACQUIRE_REACH_PX` 改回 80 立即红。`a_slider_lets_go_of_the_finger_when_it_lifts` 与 `a_hold_that_never_became_a_swipe_also_lets_go` 钉住 latch 清零，前者还验了「下一次拖拽是滚动画廊，不是又滑了一次滑块」。

`[据称]` 板上确认仍欠一次手指：FT6336 产不出可注入的触摸，host 测试覆盖的是同一份识别与页面代码。

---

## 节拍追赶一次除法定位；零拍不再自旋（`[测试]`，2026-10-28）

`PollEntry::advance_past` 在每次轮询之后把「下一格」推到 `now` 之后的第一个格点（`app/src/input.rs:212`，输入任务的循环里）。旧写法是逐格 `+= cadence`：一个停了一小时的源恢复时（`set_active` 把下一格停在 0）要走 18 万次，而这段跑在主栈上。现在一次除法定位，落在同样的格子上——`a_source_that_resumes_after_an_hour_lands_on_the_next_slot_once` 钉住「第一格，不是晚几格」。

`cadence_ms == 0` 不是任何板子会接的值（`set_cadence_ms` 低于板层地板直接拒绝，见 `a_budget_can_never_shorten_a_cadence_the_board_wired`），但构造器收任意值，旧写法在它上面是死循环。现在落到 `now + 1`：这一 tick 不干活，下一 tick 再说。`a_zero_cadence_moves_the_schedule_instead_of_dividing_by_zero` 钉住它不挂。
---

## 手势层收成一个函数（`[测试]`，2026-11-30）

`services/gesture.rs` 的 `GestureLayers` 这个 trait 删掉了：它只为一件事存在——给六个手势页一个共同的 `sources()` 默认实现，而那套顺序本来就只写在 `sample` 里。现在六个页在 `bind` 里直接把 `&[&dyn GestureSource]` 交给 `gesture::sample`（planner 列出浮层、轮盘、选择器，其余五个只有页面自己），来源仍然各答各的 `overlay`/`captured`/`modal`/`held`/`fresh`。

`[测试]` `the_gesture_order_is_written_once`（`crates/tool/tests/module_boundaries.rs`）取代了 `the_gesture_pages_are_the_six_demos`：服务源码里不得再出现 `GestureLayers` 或 `fn sources(`，六个页必须调 `gesture::sample`，且 `services/gesture.rs` 里 `fn sample(` 只有一处。

`[测试]` 同一轮：`moon run iot:test`（681 passed）、`cargo test -p iot-tool --test module_boundaries`（36 passed）、`moon run iot:check-host` / `check-s3` / `check-c6` 全过。

`[实测]` 两块板都烧了这一版：S3 `App/part. size: 1,951,840/6,291,456 bytes`，C6 `1,746,352/6,291,456 bytes`，`espflash` 都报 `Flashing has completed!`。台架本轮只验到烧录与启动（`espflash monitor` 在无 TTY 的会话里拿不到 stdin，串口读数没取到）。

下一步（尚未动）：指针归属表 + `Cancel`（`shared/ui/pointer.rs`）、滚动状态进框架、`State` 的 `PRESSED`/`DRAGGED`/`SCROLLED_UNDER` 接上来源、意图 13→6、识别器从驱动上移。约束已经钉死：页面不得命名指针 id、不得用面板绝对坐标做命中、驱动的语义只能上移不能下放。

---

## 指针租约与滚动归属（`[测试]`，2026-11-30）

`shared/ui/pointer.rs` 记录每根手指按下时的那一帧：两个槽位以 `(surface, id)` 为键，存 `Layout`。抬手、拖动、换页都按这张表回读，页面因此拿不到「滑动后恰好停在手指下」的另一行。换页时租约全部撤销，旧页欠下的抬手只回一次 `Gone`；未知 id 的 `Drag` 以首次出现的那一帧就地接管；第三个 id 出现时淘汰最久未见的租约——面板只有两个接触点，第三个只能是硬件留下的旧 id。

`Services::bind` 在页面之前喂这张表。`gesture::sample` 在 `captured` 之后多了一层：`Scroller::owns(id)` 为真（拖动、侧滑或刚停住滑行）的手指直接交给盒子，六个页面里的 `dragging()` 预判随之删除，双指也不再互相压住。FT6336 没有实现 `InputSource::held()`，所以租约不靠「触点仍按下」撤销，只靠换页与第三指淘汰。

滑行中的按下由 `LocalPage::scrolling` / `stop_scrolling` 接住：九个带 `Scroller` 的页与 List 的 feed 在按下时把速度清零，`Scroller::stop(id)` 记下这只手；它的抬手由盒子回成 `Release`（0 行、0 速度），不会变成对滑过的那一行的点击。

`must_arrive` 收成 `InputEvent::is_lifecycle()`：Button、Press、Tap、Swipe、LongPress 为真，Drag、Ghost、原始帧为假；`every_gesture_with_a_terminal_semantic_is_a_lifecycle_event` 逐变体钉住。

`[测试]` 新增七条表测试（按下定格、换页作废、裸点按、未知 Move 接管、双指各读各帧、第三指淘汰）与三条页面行为测试：`a_lift_is_read_against_the_frame_the_finger_landed_on`、`the_touch_that_stops_a_glide_is_not_a_tap`（2026-12-01 改名 `a_tap_that_stops_a_glide_taps_what_it_landed_on`：没移动的停滑抬手仍算点击）、`a_page_turn_drops_the_finger_that_was_still_down`。三条都做过反向验证——把回读改回当前帧、删掉停滑分支、去掉指针表，测试立即红。

双指串扰在 `Scroller::sample` 里还漏了一处：`Tap`/`Swipe`/`LongPress` 读 `self.drag` 的区域时没有按 `id` 过滤，第二根手指的抬手会被当成第一根手指的 `Release`。现在区域按手指查（`tracked(id)`），`a_second_fingers_lift_does_not_release_the_first_fingers_drag` 钉住它：把过滤改回恒真，第二指立即拿到 `Release`，测试红。

`press` / `slide` 也从单槽改成按手指的两槽：两根手指先后按下时，后一根不再覆盖前一根的按下帧。`a_second_press_does_not_rewrite_the_first_fingers_origin` 让第一指横向拖动仍按自己的落点算位移。`Scroller` 的 `Tap` 仍一次清空所有按下帧（`GestureIntent::Tap` 不带 `id`），这是当前接口的已知限制。

`Style::modal` + `Layout.modal` 在 core 落地：声明为 modal 的盒子让框外命中一律为 `None`，`a_modal_layer_masks_every_point_outside_it` 覆盖。页面已经迁到它上面：`GestureSource::overlay()` 删除，`gesture::sample` 看这一帧的 `Layout.modal` 决定只问 `modal`；数据页的三种浮层、扩展页的键盘、计划页的日期/时间对话框都在自己是开的那一帧声明 `.modal()`。`module_boundaries::a_modal_layer_is_declared_in_the_frame` 钉住「来源不再自报浮层」。

焦点也收成一帧一槽：`Ui::focus(tag)` / `is_focused(tag)`，`field.rs` / `search_field.rs` 的私有 `focused` 删除，聚焦态由帧回答；`Style::focusable()` 标记可聚焦盒子。`Style::disabled()` 的盒子不进命中表，`a_disabled_control_is_not_a_hit_target` 覆盖。`module_boundaries::a_field_does_not_carry_its_own_focus` 钉住字段不再各存焦点。

`moon run iot:test` 713 passed（`iot-core` 580 passed）；`module_boundaries` 39 passed；`moon run iot:format` / `lint-smoke` / `lint` / `check-host` / `check-s3` / `check-c6` 全过。

`[实测]` S3 与 C6 重新编译并烧录：S3 `App/part. size: 1,958,464/6,291,456 bytes`（`IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3`），C6 `1,757,232/6,291,456 bytes`（`dist/…-esp32c6…-merged.bin` 写 `0x0`），两块都报完成。`espflash monitor --non-interactive` 无 TTY 也能读启动：S3 `[IOT] boot complete`、`[HW] 7 devices: 7 present`、`[IOT] boot page is Menu`；C6 `[IOT] boot complete`、`[HW] 2 devices: 2 present`、`[IOT] boot page is Headless`；均无 panic。交互式 monitor 仍报 `Failed to initialize input reader`，所以触摸仍欠一次人手。

识别上移完成：S3 板不再装 `TouchGestures`，触摸入口换成 `PassThrough`，只上报接触；识别器搬到 `app/shared/ui/recognize.rs`，`runtime/feature/input.rs` 用一只装箱的它把 `InputEvent::Touch` 折成手势，其余事件原样放行（按钮不进触摸状态）。`resolve` 是这条折叠的唯一入口，`a_contact_sample_is_classified_before_it_reaches_the_page` 与 `a_button_never_enters_the_touch_recognizer` 覆盖；17 条分类测试随结构体一起搬到 app，core 只留 `swipe_classify`/`direction_between`/`isqrt_u32` 的纯几何测试。`module_boundaries::the_board_reports_contacts_and_the_product_names_gestures` 同时钉住板层不提识别器、core 不再有 `TouchGestures`、app 必须有。

## 滚动归框架、识别上移与指针供源（`[测试]`，2026-11-30）

> 本节「滚动宿主进 `Services`」的部分已被下一节回退；识别上移与指针供源仍然成立。

滚动宿主从页面搬进运行时：`services/scrolls.rs` 的 `Scrolls` 由 `Services` 持有，每页一只 `Scroller`；`Services::{remeasure,tick,leave}` 驱动盒子的矩形、滑行与归零，页面在 `bind`/`publish` 里只借 `&mut Scroller`/`&Scroller`。`Layout::area_at(x, y)` 下沉 core，`Scroller::area_at` 成为它的调用者。`shared/scroll.rs` 与 `shared/gesture.rs` 两个桶随之删除，`services/gesture.rs` 保留唯一一份层序；`module_boundaries` 的共享桶清单从十项收到九项。`[测试]` `a_panel_point_finds_the_scroll_region_it_landed_in`（core）与 `moon run iot:test` 718 passed。

识别上移完成（C0）：S3 板不再装 `TouchGestures`，触摸入口换成 `PassThrough`，只上报接触；识别器搬到 `app/shared/ui/recognize.rs`，`runtime/feature/input.rs` 用一只装箱的它把 `InputEvent::Touch` 折成手势，按钮等事件原样放行。`resolve` 是唯一入口，`a_contact_sample_is_classified_before_it_reaches_the_page` 与 `a_button_never_enters_the_touch_recognizer` 覆盖；17 条分类测试随之搬家，core 只留 `swipe_classify`/`direction_between`/`isqrt_u32` 的纯几何。

指针表开始供出帧状态：`Pointers` 的租约记住按下帧的页与命中 tag，`pressed(page)` 给出仍按住的控制，`dragged(page)` 给出越过 slop 的那一只；`Services::snapshot` 把 `pressed` 写进 `PageSnapshot`，Widgets 页的按钮与滑轨据此画按住态，页面自己的 `values.pressed` 删除。`the_framework_supplies_the_pressed_control`、`a_held_finger_supplies_the_pressed_tag`、`a_control_is_dragged_only_after_the_finger_travels`、`a_lift_clears_the_pressed_tag` 钉住。`SCROLLED_UNDER` 仍无消费者，未接线。

`moon run iot:test` 718 passed（`iot-core` 581）；`module_boundaries` 39 passed；`moon run iot:format` / `lint-smoke` / `lint-host` / `lint` / `check-host` / `check-s3` / `check-c6` 全过。

`[实测]` 两块板重新编译并烧录：`moon run iot:image` 产出 S3 `App/part. size: 1,954,832/6,291,456 bytes`、C6 `1,755,424/6,291,456 bytes`；S3 走 `IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3`，C6 把 `dist/…-esp32c6…-merged.bin` 写到 `0x0`，都报完成。`espflash monitor --non-interactive` 读数：S3 `[IOT] boot complete`、`[HW] 7 devices: 7 present`、`[IOT] boot page is Menu`；C6 `[IOT] boot complete`、`[HW] 2 devices: 2 present`、`[IOT] boot page is Headless`；无 panic。交互式 monitor 仍报 `Failed to initialize input reader`，触摸仍欠一次人手。

**仍未换的接口**：`LocalPage::input(&Event)` 取代 `bind`、删 `Target`/`GestureSource` 不在本轮。识别虽已上移，页面仍按 `GestureEvent` 的变体读语义（画布控件要原始坐标），把它换成只暴露 `hit` 的 `Event` 需要同时重写所有画布与选择器；`module_boundaries` 的 R1–R7 因此仍缺页面无 `id: u8`、无常量命中、无 `GestureEvent::` 直匹配这几条。这是下一批的入口，不是本轮未跑完的检查。

## 滚动回到页面、浮层按 z 序（`[测试]`，2026-12-01）

滚动宿主进 `Services` 被回退：`services/scrolls.rs` 删除，`shared::ui::scroll::Scroll<N>` 回到页面，作为页面自己的一个字段。理由不是「框架不该管滚动」，而是滚动区属于页面版式：区名、`scroll` 声明与 `error` 都只写在页面的 `view` 里，宿主进运行时后每页都要向 `Services` 借 `&mut Scroller`，`bind`/`publish` 各多一段生命周期，换来的只是「框架认识偏移」。现在八个单区页各自持 `scroll: Scroll<1>`，构造时 `scroll_of(Self::view)` 用页面自己的声明量出首帧区域，`remeasure` 用画布刚布局出的 `Layout` 刷新，`tick` 推进滑行，`on_hide` 里 `reset()`；`Scroll::view`/`Scroll::measured` 删除，`shared/snapshot.rs` 的 `ScrollAreaViewData::of_scroll(&scroll)` 与 `services::scroll_of(view)` 接住这两个方向，`ui` 层不再依赖 `snapshot`。

`Scroll` 只有一个入口 `feed(op, layout, claimed) -> Option<GestureIntent>`：盒子已认领的手指（`owns(id)`）先归盒子，否则页面来源的 `claimed` 优先，再落到盒子按 tag 与区域自取。滑行中的按下先 `stop(id)` 并记住这只手：手指没再移动时，抬手仍按按下帧的坐标交给页面当点击（`Tap` 的坐标本来就是按下点），收到 `Drag` 后这一指只算滚动。拖动、侧滑、抬手都在盒子内部消化（内部 `Act` 不再借 `GestureIntent` 当命令），只有 `Slide`/`SlideEnd` 回给页面。`GestureIntent` 因此删 `Grab`/`Release`/`Scroll`，`Slide`/`SlideEnd` 补 `x`，滑块在第一次 `Drag` 采样（哪怕 `dx == 0`）就跟随手指。`holds(id)` 回答「这只手还记着按下」，`owns(id)` 回答「这次手势已经归盒子」，LongPress 与页面测试用前者。

页面 `bind` 固定两段式：先 `let claimed = gesture::sample(...)`，再 `self.scroll.feed(op, layout, claimed)`。把两者写成一次调用、在参数里借 `&self as &dyn GestureSource`，会同时借 `&mut self.scroll` 与 `&self`，E0502 直接拒绝；两段式也让「页面先答、盒子兜底」的顺序在代码里可见。

`text` 页保留自己的 `ScrollState<2>` 与 `press: [Option<Press>; 2]`：`Scroll<N>` 的拖动槽是单个 `Option<Drag>`，装不下两根手指同时拖两个区。这是唯一没有迁到 `Scroll` 的滚动页，`claim`/`tracked`/`sample` 留在页内。

浮层的 `modal` 被 `z_index` 取代：core 删 `Style::modal`/`is_modal`/`bits::MODAL` 与 `Layout.modal`，`Style` 加 `z_index(u8)`，`Hit` 带 `z_index`；`Layout::hit` 取 `(z_index, 声明序)` 最大的命中，无 tag 的高 z 节点是背板，框外的点落到它上面即 `None`。`tags()` 只列 tag != 0，`geometry()` 收 `tag != 0 || z_index > 0`，绘制仍按声明序自底向上——z 只决定命中，不重排画面。数据页的三个浮层各用一张全屏节点加自己的卡 tag，z 10/20/30，卡外点击回到 `Action::Dismiss`；扩展页与 Widgets 页的键盘是 z 10。`module_boundaries::a_modal_layer_is_declared_in_the_frame` 换成 `a_float_is_ordered_by_its_z_index`：来源不得有 `fn overlay(`，页面不得出现 `.modal()`，`measure.rs` 必须读 `z_index`。

背板也必须挡住它下面的滚动区：`Layout::hit` 只答 tag != 0，而 `Scroll` 原先用 `area_at` 直接认领按下，于是日期对话框的 OK 被下面页面的滚动区抢成拖动，抬手回成 `Release`，对话框永远收不到 Tap——上板表现就是「Pick a date 点 OK 没反应」。现在 `Layout::blocked(x, y)` 回答「最高命中是不是背板」，`Scroll::feed`/`sample` 在背板下既不记按下、也不认领拖动。回归测试 `a_tap_on_ok_by_its_coordinates_closes_the_dialog` 按 OK 的真实像素（不是合成的 `picker::OK` tag）按下再抬起；去掉 `blocked` 立即红。

Advanced 页的 STEPPER 与 Feedback 页的 BUSY OVERLAY 都在内容最底部，必须滚到底才看得见；滚动的抬手通常会带一段滑行，于是滚到底后的第一下在旧实现里被当成「停下滑行的手」，抬手被盒子吞成 `Release`，上板就是「点了没反应」，第二下才生效。现在停下滑行的那一手按在哪个 tag 上就点哪个——点击读的是按下帧（`Pointers` 留的那一帧）与按下点，不是滑过手指的那一行；只有收到 `Drag` 才失去点击资格。回归测试 `a_tap_that_stops_a_glide_still_steps_the_stepper`（按 STEPPER 的真实像素按下再抬起）、`a_drag_that_stops_a_glide_does_not_step_the_stepper`、`a_tap_that_stops_a_glide_taps_what_it_landed_on`；去掉 `Halt.moved` 或让 `owns` 无条件吞掉 halt，第一条立即红。

边界测试同时更新：共享桶清单收到八项（`scroll` 已不在 `shared/`），`LocalPage` 禁词加 `Scroller`，手势页列表改为 `advanced,data,extended,feedback,menu,planner,records,widgets` 并识别 `sample_layers`。

`[测试]` `cargo test -p iot-app --lib --no-default-features --features host` 713 passed；`cargo test -p iot-core --lib` 583 passed；`cargo test -p iot-tool` 39 passed；`moon run iot:format` / `lint-smoke` / `lint-host` / `lint` / `check-host` / `check-s3` / `check-c6` 全过。

`[实测]` `moon run iot:image` 产出 S3 `App/part. size: 1,960,640/6,291,456 bytes`、C6 `1,755,344/6,291,456 bytes`。S3 走 `IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3`（`Flashing has completed!`），C6 把 `dist/…-esp32c6…-merged.bin` 写到 `0x0`（`Binary successfully written to flash!`）。`espflash monitor --non-interactive`：S3 `[HW] 7 devices: 7 present`、`[IOT] boot page is Menu`、`[WATCHDOG] … this boot is healthy`；C6 `[HW] 2 devices: 2 present`、`[IOT] boot page is Headless`、`[WATCHDOG] … this boot is healthy`；均无 panic。交互式 monitor 仍报 `Failed to initialize input reader`，触摸手感（滑行中按列表、双指独立、拖动中换页、浮层叠放）仍欠一次人手。
