+++
title = "高级组件与 Feed"
description = "25 个高级组件、一条 Feed 与六个画廊已落地：host 733 条测试、38 行黄金图，S3 主栈 91,960 B（峰值 38,152 B），镜像 1,962,544 / 1,764,688 B 并已烧进两块板。"
weight = 70
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 高级组件与 Feed

> 2026-11-25：矢量字模已整体移除，字号只剩 12 / 24 px 点阵。本文中的 `vector.bin`、`vector-sample.txt` 与 `iot-tool outline` 是当时状态，现由 `ui12.bin` 整倍放大取代。

`docs/content/development/iot/widgets.md` 的清单里，原先只是计划的高级组件全部实现，并加了 `Feed`：一个组件同时做列表、下拉刷新和上拉加载。演示分三页，菜单从 9 个入口变成 12 个，仍是四行、约 24 px 的滚动余量。

## 落地范围

| 页 | 内容 |
| --- | --- |
| `Advanced` | `AppBar` / `NavigationBar` / `Tabs` / `PageIndicator`、`Accordion` / `Segmented` / `Stepper`、`Banner` / `Toast` / `Skeleton` / `LoadingOverlay`，11 个控件 |
| `Extended` | `SearchField` / `FilterChips` / `FormField` / `NumberField` / `Keypad`、`Table` / `Chart` / `Gauge` / `SwipeAction` / `EmptyState`、`Dialog` / `PopupMenu` / `Sheet`，13 个控件 |
| `List` | `Feed`：34 行、每页 8 行、600 ms 假工作；下拉重置、上拉续页、左滑删除、空态 |

新文件都在 `shared/ui/widgets`，`Feed` 在 `shared/ui/feed.rs`。`ListView` 不再单列，长列表由 `Feed` 承担。

## Feed 的两个边缘

两种手势共用一个 `ScrollState<1>`：拆开只会重复 offset、拖动与 fling 状态。

- 下拉：`ScrollConfig.pull > 0` 才允许顶端过拉，松手过 `PULL_MIN = 28 px` 进入 `Refresh::Running`。下拉时内容跟着走，松手后弹回；指示器浮在顶端，不占内容高度。
- 上拉：距底 `LOAD_AHEAD = 24 px` 内松手，且当前行数与 `asked_at` 不同，才进入 `More::Running`。同一次行数只问一次，`loaded(rows, end)` 或 `failed()` 之后按新行数重开。
- 页脚：`FOOTER_H = 26` 始终算在内容里，`max` 不因加载状态跳变；`More::End` 之后不再请求。
- 删除与选中留在页面：`FeedView` 只收 `selected` 与 `reveal: Option<(row, px)>`，`SwipeAction` 与行数据都不进组件。

## 页面的两处硬约束

`shared::intent` 不能引用 `shared::route`（`intents_name_what_is_asked_and_not_what_answers_it` 扫描 shipping 源码）。画廊意图因此带路由码：

```rust
BusinessIntent::Gallery { wire: u8, intent: GalleryIntent }
```

`Services::apply` 用 `PageId::from_code` 换回页面；`advanced` / `extended` 的 `apply` 也只比较 `wire`。这比把 `PageId` 塞进意图少一条反向依赖，且和 `NavigationIntent::Go(u8)` 同一套说法。

`Extended` 的 Dialog 一开始包在 `ui.stack(grow(1).basis(0))` 里，结果滚动区拿到 0 高：stack 不是 flex，in-flow 的 `page::scroller` 行不会拉伸。改成让 scroller 留在 `page::body` 的正常流里，Dialog 作为同级的 `absolute` custom 节点盖上去。这样滚动区仍按 `grow` 拿满剩余高度，卡片不随列表滚走；页面在 `dialog` 为真时先收 Tap，命中用 `Ui::paint_rect` 的矩形与 `dialog::action_at`。

custom 槽用量：`Extended` 6 个（键盘/键格、表格、图表、仪表、滑动行、对话框），`Advanced` 1 个（轮播点），都低于 `PAINTS = 8`。

## 实测

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**523 passed** |
| 工具测试 | `cargo test -p iot-tool`：**31 + 4 passed** |
| 格式 / lint | `cargo fmt --all`、`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 无输出 |
| 目标检查 | `moon run iot:check-host` / `check-s3` / `check-c6` 全部通过 |
| 黄金图 | 页面表 22 → **28 行**（`advanced` / `extended` / `list` 各 debug 两态）；菜单因 12 个入口重录 |
| 矢量字模 | 306 字形、**157,460 B**，比上一版 140,826 B 多 16,634 B |
| S3 主栈 | `nm`：`_stack_start_cpu0 − _stack_end_cpu0 = 0x3fce9710 − 0x3fcd5538 = 82,392 B`；串口同一行 `[DISPLAY] main stack 82392 B` |
| 镜像 | S3 **2,014,432 / 6,291,456 B**（32.02%）；C6 **1,812,672 / 6,291,456 B**（28.81%） |
| 烧录 | S3 与 C6 各烧一次，校验通过；S3 启动落 `Menu`、C6 落 `Input`，两边都印 `this boot is healthy` |

## 手感：只能用手确认的那几项

仲裁阈值是 `DRAG_SLOP = GLYPH − 1 = 5 px`（`shared/ui/scroll.rs`），翻卡阈值是卡宽的四分之一（`pager.rs::turn`），圆点命中区是中心两侧各 `TOUCH_MIN / 2`。测试钉住的是「按哪条规则走」，起手 5 px 内算点、翻卡是否太灵敏只有手指能判；调这两处不动页面代码。

## 手感未代测

黄金图钉住的是像素，`Feed` 的阈值与回弹只有手指能确认：下拉到 28 px 的触发感、松手回弹、上拉触底是否太早/太晚。代码里这三个常量集中在 `shared/ui/feed.rs` 顶部（`PULL_MIN`、`LOAD_AHEAD`、`FOOTER_H`），改动不需要碰页面。

## 后续：四页拆分与手势仲裁

上一版把 24 个组件塞进 `Advanced` / `Extended` 两页，交互项高度多为 22~30 px，页面底部控件很难点中；从带 tag 的控件起手纵向拖动，前几像素被当成点击，滚动还会丢。这一轮把画廊拆成四页，并把按下、拖动、点击放进同一个仲裁器。

| 页 | 内容 |
| --- | --- |
| `Advanced` | `AppBar` / `NavigationBar` / `Tabs` / `PageIndicator` / `Pager`、`Accordion` / `Segmented` / `Stepper` |
| `Feedback` | `Banner` / `Toast` / `Skeleton` / `LoadingOverlay` |
| `Extended` | `SearchField` / `FilterChips` / `FormField` / `NumberField` / `Keypad` |
| `Data` | `Table` / `Chart` / `Gauge` / `SwipeAction` / `EmptyState`、`Dialog` / `PopupMenu` / `Sheet` |

`Menu` 从 12 个入口变成 14 个，五行；最后一行要滚动。`PageId::ALL` 16 项，`COUNT` 与 `ROWS` 都由它推出来，不再写死数字。

## Pager 与圆点

`shared/ui/widgets/pager.rs` 是横向卡片条：卡宽取滚动区宽的三分之二，步距四分之三，相邻卡片露一条边。`turn(index, count, rect, dx)` 在松手时按四分之一宽判一张；`page_at(rect, index, count, x, y)` 用同一份几何判点落在哪张卡上，卡片之间的缝返回 `None`。`PageIndicator` 的每个点在中心有 `TOUCH_MIN` 宽的命中区（`dot_at`），`fit` 收起放不下的点。`Advanced` 页的拖动、点卡、点圆点三条路都落到同一个 `pager` 索引。

## 手势仲裁

`services/gallery.rs` 的 `Scroller` 在 `Press` 时只记 `{ id, tag, x, y }`，不立即认领。第一次位移超过 `DRAG_SLOP` 才分方向：

- 纵向：认领按下点所在的滚动区，并把已经走过的位移补进第一次 `Drag`，开头几像素不再丢。
- 横向且 tag 是滑动控件：交给页面进入 `Slide`，页面自己持有预览位移。
- 未过阈值：等 `Tap`，控件仍然收到点击。

第一个认领者独占本次手势，`Slide` / `Drag` 不会互抢。`Menu`、`Widgets`、`Data` 的滑动行都接同一套 `Press` / `Slide` / `SlideEnd`。透明层（`LoadingOverlay`）只在显示时带 tag，点击能把它收掉。

## 尺寸

可点元素统一到 `TOUCH_MIN = 44`：`Tabs` / `Segmented` / `Stepper` / `NavigationBar` 行高、`Accordion` 头、`Banner` 动作、`NumberField` 加减、`Keypad` 单格。Canvas 组件的尺寸从 `rect` 与文字度量推：`Table` 表头 `LINE + 4`、行高 `TOUCH_MIN`；`Dialog` 动作带 `TOUCH_MIN`，卡片高由动作带、标题/正文行与 `MARGIN` 相加；`Chart` / `Gauge` / `Keypad` 随 `rect`；页面 custom 槽用 `page::TOUCH` 的整数倍。少掉的示例高度是 22/26/28/30 与 `KEY_H = 30`。

## 实测

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**552 passed** |
| 工具测试 | `cargo test -p iot-tool`：**31 + 4 passed** |
| 格式 / lint | `cargo fmt --all -- --check`、host/riscv/xtensa clippy 均无输出 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 28 → **32 行**（新增 `feedback` / `data` 各两态；`menu`、`advanced`、`feedback`、`extended` 因布局重录） |
| custom 槽 | `Advanced` 2（卡片条、圆点）、`Feedback` 0、`Extended` 1（键格/键盘）、`Data` 5（表、图、表盘、滑动行、对话框） |
| 镜像 | S3 **2,037,312 / 6,291,456 B**（32.38%）；C6 **1,833,280 / 6,291,456 B**（29.14%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 − _stack_end = 0x3fce9710 − 0x3fcd55b8 = 82,264 B`；串口同一行 `[DISPLAY] … main stack 82264 B`，峰值 20,696 B |
| 烧录 | S3 与 C6 各烧一次，校验通过；S3 启动落 `Menu`、C6 落 `Input`，两边都印 `this boot is healthy` |

## 手感：只能用手确认的那几项

仲裁阈值是 `DRAG_SLOP = GLYPH − 1 = 5 px`（`shared/ui/scroll.rs`），翻卡阈值是卡宽的四分之一（`pager.rs::turn`），圆点命中区是中心两侧各 `TOUCH_MIN / 2`。测试钉住的是「按哪条规则走」，起手 5 px 内算点、翻卡是否太灵敏只有手指能判；调这两处不动页面代码。

## 可读性一轮：说明行、遮罩与手势收尾

四个画廊原先只有分区词，底部样例看不出叫什么、能不能点。这一轮给每个样例加一行说明（`page::caption`）：名字加手势，例如 `TABLE / TAP A ROW`，中英各一条 `Msg`（新增 24 条 `Cap*`）。`Advanced` / `Extended` 的分区词因此删掉，`Data` 的浮层一带保留 `page::section`（一条线加名字）。说明行是 muted 的 `nowrap`，不带 tag。

顺带修掉的三处：

- **说明行与页签文字宽度为 0**。`page::scroller` 的滚动体没有拉伸，`grow(1) + basis(0)` 的行量出自然宽度 0，标签被裁成空。滚动体改为 `stretch`（Flutter `ListView` 给子节点整条交叉轴的语义），`Tabs` / `Segmented` / `Stepper` / `NavigationBar` / `FilterChips` 的行也各自 `stretch`，分格才真分到宽度。
- **根节点上的 `absolute` 子节点量不到尺寸**。flex / wrap / scroll 只排 in-flow 子节点，出流子节点从来没被 `layout_node` 量过，`paint_rect` 得到 `0×0`；`stack` 是唯一会摆它们的地方。抽出 `place_absolute` 让四种流都摆出流子节点，scroll 额外带上内容位移；回归测试 `an_absolute_child_of_a_row_or_a_scroll_is_placed_too`。
- **拖动后的抬手被当成点击**。线上抬手仍是一枚 `Tap`，`Data` 的表格行、`Extended` 的键格、`Advanced` 的卡片会在拖动结束时各选一个。`Scroller::dragging()` 暴露仲裁状态，三页的 Tap 分支先问它；测试从按下、拖动到抬手，断言什么都没选、下一次拖动照常滚。

界面调整：`Dialog` 的遮罩改成不透明的 `theme.ground`，卡片用新的 `theme.surface`（`rgb(0x22,0x22,0x22)`）加 muted 描边，槽从滚动区挪到根节点 `320×228`，卡片在内容区正中；`NavigationBar` 换成 `surface` 条上内嵌选中胶囊，与 `Tabs` 的整格 accent 区分；`Accordion` 的展开体挪进标题那张纸；`Pager` 每张卡各自裁切；`Table` 行高从 `TOUCH_MIN = 44` 降到 `LINE × 2 + 4 = 28`，`TABLE_H = 128`。

`Style::overflow` 补上 Flutter `TextOverflow` 里 `nowrap` 段能用的那一档：`Clip`（默认）/ `Ellipsis`，`.ellipsis()` 是简写，落在 `Banner` / `Button` / `EmptyState` / `FilterChips` / `Segmented` / `Stepper` 上。矢量表本就有 `…`（`iot-tool outline` 固定补 `…` 与 `□`），不必改 `vector-sample.txt`。

中文说明行需要 44 个新汉字与 `-`，`vector-sample.txt` 随之扩行，`vector.bin` 重切为 351 字形 / **182,810 B**（上一版 306 字形 / 157,460 B）。

### 实测

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**557 passed** |
| 工具测试 | `moon run iot:test-tool`：**31 + 4 passed** |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；riscv `cargo clippy --workspace --exclude iot-tool --target riscv32imac-unknown-none-elf -- -D warnings`、S3 `iot-xtensa.sh clippy …`、`cargo clippy -p iot-core --all-targets -- -D warnings` 均通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 仍 32 行；`advanced` / `feedback` / `extended` / `data` 因拉伸、说明行、遮罩与行高重录，`menu` / `widgets` 未变 |
| custom 槽 | `Advanced` 2、`Feedback` 0、`Extended` 1（键盘与键格共用一个槽）、`Data` 5 |
| 镜像 | S3 **2,064,128 / 6,291,456 B**（32.81%）；C6 **1,861,584 / 6,291,456 B**（29.59%） |
| S3 主栈 | 串口 `[DISPLAY] … main stack 82264 B`，峰值 20,696 B；`[STACK] core 1 peak 2000~2176 B of 24576 B`（两次启动） |
| 烧录 | S3 `/dev/cu.usbmodem1442301`、C6 `/dev/cu.usbmodem14201` 各烧一次，两边都印 `this boot is healthy` |

`moon run iot:flash` 在无 tty 的 shell 里刷完最后一步会失败：espflash 烧录后要开交互式 monitor，`Failed to initialize input reader` 退出码 1。镜像已经写完（日志里的 `Flashing has completed!` 在前），抓启动日志用 `espflash monitor --non-interactive --after hard-reset`，不必重烧。

## 四个手感缺陷：未带 tag 的 canvas 槽与浮层补全

用户报的四处（`Extended` 键格无反应、键盘标点不全、`Data` 菜单/抽屉太单薄、图表/表盘点击无响应）里，三处是同一个根因。

线上一次点击是 `Press` 后跟 `Tap`。`page::scroller` 里的 canvas 槽（`TABLE_SLOT` / `CHART_SLOT` / `GAUGE_SLOT` / `KEY_SLOT`）原先**没有 tag**：按下点 `tag_at` 得 0，`Scroller::apply(Press)` 于是把这次手势认领成拖动（`tag == 0 → claim`），抬手时 `dragging()` 为真；两页的 Tap 分支都以 `!self.scroll.dragging()` 为前置，整段跳过，`Tap` 被 `scroll.bind` 当 `Release` 吃掉。带 tag 的按钮 / chip 正常，所以只有这些槽里的行、柱、盘、格全点不动——用户没报表格，其实表格也一起坏了。旧测试只发 `Tap`、不发 `Press`，测不出这条路径。

修法：给四个槽各带 tag（`TAG_TABLE` / `TAG_CHART` / `TAG_GAUGE` / `TAG_KEYPAD`），`TagTable` 容量各加 3 / 1；按下只记住，超过 `DRAG_SLOP` 才认领滚动。回归测试走 `bind` 的 `Press → Tap` 整链，断言行 / 柱 / 盘 / 格真的落到意图，并另钉一条“每个 canvas 热区中心 `tag_at` 非 0”。

键盘补全：新增 `Layer::More`，放 `SYMBOLS` 没覆盖的 22 个标点（`" ' ( ) [ ] { } < > / \ & % + = * $ ~ ^ | ` `` ` ``），四层（字母 / 数字 / 符号 / 更多）合起来正好打出 `0x20..=0x7E` 全部可打印 ASCII。纯 ASCII，`ui12.bin` 已含全部字符，不必重切 `vector.bin`。

菜单 / 抽屉：从常驻内联 `Widget` 改成和 `Dialog` 同构的 canvas 浮层（`card` + `item_at` / `row_at` + `draw`，不透明遮罩）。`Data` 在根节点新增两个常驻 `absolute` 槽 `MENU_SLOT` / `SHEET_SLOT`，按开合绘制；触发按钮带 tag，菜单锚在触发按钮下边缘（快照发布 `menu_anchor`，绘制时夹在内容区内），抽屉从内容区底边升起；浮层打开时 `bind` 在滚动区之前先收 Tap，点项选中并关闭、点遮罩或外部关闭，其余手势一律吞掉。选中结果用 `page::reading` 印在触发按钮下。

### 实测

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**568 passed** |
| 工具测试 | `moon run iot:test-tool`：**4 passed** |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过（`--tests` 下 4 条既有告警在未改动的 `i18n/lang.rs`、`render/engine/test_support.rs`、`render/screen/painter.rs`） |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 仍 32 行，`data` 默认态未变（触发按钮在首屏之下、浮层默认关闭），未重录 |
| custom 槽 | `Data` 7（`TABLE` / `CHART` / `GAUGE` / `SWIPE` / `DIALOG` / `MENU` / `SHEET`） |
| 镜像 | S3 **2,065,824 / 6,291,456 B**（32.84%）；C6 **1,866,448 / 6,291,456 B**（29.67%） |
| S3 主栈 | 串口 `[DISPLAY] … main stack 82296 B`；`[STACK] core 1 peak 2000 B of 24576 B` |
| 烧录 | S3、C6 各烧一次，两边都印 `this boot is healthy` |

## 手势与重绘的共同入口

画廊各页原先各写一套样板：`TagTable` 加 `SubTag<FIRST, COUNT>` 家族常量、`tag_at` 闭包、`*_moved` 重绘判据和 `*_shift` 滚动平移。这一轮把这些搬到框架能回答的地方，页面只剩「哪个控件被碰了」和「本页变了」。

- **Action**：每页一个 fieldless `#[repr(u16)] enum Action`，`tag()` 就是判别值，`ALL` 列出本页能报出的每个变体（盒子加上算术返回的族基础），默认 `from_tag` 线性扫 `ALL`，所以每个报出去的 tag 都能解回来。`SubTag` 与 `TAG_*` 全部删除；日历的一天、一颗星、弹窗月格、表格行、图表柱、热力图格、列表行的下标走 `GalleryIntent::Tap { tag, value }` / `Press { id, tag, value, x, y }` 的 `value`，页面一次 `match` 分完，`mark_at` 直接返回 `(tag, value)`，不再做 `tag - 基数` 反解。族基础变体不进 `ALL`，`every_control_is_drawn_once` 仍逐个对得上。
- **命中**：`Layout` 存的从 `(tag, rect)` 换成 `Hit { tag, slide, rect }` 加一个私有的裁剪区号。`hit` 取最上层，后声明的盒子盖住先声明的；`slides` 回答 `Style::slide()` 推出的横向拖动能力，页面不再给 `Scroller` 传判断闭包；被滚动框裁掉的那段不参与命中，`rect` 仍报完整盒子（滑杆与菜单锚点要整块几何）。`Scroller::bind(op, wire, layout)` 只收 `&Layout`，两个闭包参数删掉。
- **重绘与滚动**：一条 `Repaint::Page`（浮层页用 `PageOrOverlay`）判页戳、`lang`、`theme`、`backed`、`glow`、`backlight` 和本页快照，18 个 `*_moved` 删除；纯滚动只剩 `Pages::scroll` / `settled`、`Descriptor::with_scroll()` 与一个泛化的 `gallery::shift`，11 个 `*_shift` 删除（含 `lighting_moved`、`text_moved` 与文本页自己的 `scroll_shift`）。
- `CONTENT_W` 原本七个页面各抄一份，收进 `shared::page`；日期、时间与两位补零收进新的 `shared/ui/fmt.rs`。

`PageSnapshot` 仍是 12 个字面字段，没有改成枚举：每帧只发布一页，枚举化换个名字而已，等真有第二处消费者再说。

### 暂缓

- `Ui::env`（`lang` / `theme` 放进声明上下文，省掉 199 处 `Msg::X.bytes(lang)`）：纯机械替换，收益只是少传一个参数，而 `Ui` 已占 13,048 / 13,312 B。
- `ROUTES` / `DESCRIPTORS` 表：`route()` 是 `const fn`，`path()` / `from_path()` 也靠它 const 求值，表化后两者都得挪到运行期；服务是拥有所有权的值，`get` / `service_mut` 也查不了表。

### 实测

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test`：core **594** + app **676**，0 failed |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-core --all-targets -- -D warnings`、`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 均通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：本轮只动命中与重绘入口，32 行像素不变 |
| 镜像 | S3 **1,940,448 / 6,291,456 B**（30.84%）；C6 **1,734,064 / 6,291,456 B**（27.56%） |
| S3 主栈 | `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2738 = 94,168 B`，扣掉 57,344 B 底座余 **36,824 B**；串口 `main stack 94168 B`，峰值 15,144 B |
| 烧录 | S3 与 C6 各烧一次，两边串口都印 `this boot is healthy` |

## 弹窗归组件

`Planner` 之前把弹窗的一切摊在页面里：`Wheels` 枚举区分 inline 轮、日期轮与时间轮，`DIALOG_RECT`、`WheelDrag`、`picker_drag`、日期 / 月格 / 时间三份状态，以及每个手势该动哪组轮子，全由页面自己判。页面于是同时是组合者、几何所有者和手势仲裁者，`GalleryIntent::Wheel` 还得带 `area`，让 `apply` 知道该找谁。

这一轮按「谁画谁持有」拆开：

- `wheel::Grab` 收下一次按住的全部生命周期：按下停轮、逐样本跟手、抬手吸附或点行，内部复用 `shared::ui::scroll::Drag`；`wheel::Columns` 让单轮（`WheelState`）与三列轮（`DateWheels`、`TimeState`）共用同一套按列拖动，`DateWheels` 的月长夹取仍留在自己的 `drag` / `release` / `tap_row` 里。
- `picker::Dialog` 持有 overlay 矩形、打开的种类、日期三列、月格、时间三列与当前 `Grab`；`hit` 给出 OK / 取消 / 上下一月 / 日格，`column_at`、`step`、`end` 自己管滚轮手势，`declare` / `draw` 自己声明卡片与四列槽并画它们。页面只传 overlay 与三行文案（标题、取消、确定），不再有 `DIALOG_RECT`。
- `GalleryIntent::Wheel` 去掉 `area`，`WheelEnd` 连 `column` 一起去掉：`bind` 按「弹窗开着没有 + 哪个 `Grab` 持有这根手指」路由，`apply` 把意图交给 `Dialog` 或页面的 inline `WheelState`。原先「未知轮组编号直接忽略」的防御随枚举消失——线上不再有编号可伪造。
- 槽位顺序断言从 `planner.rs` 挪到 `widgets/mod.rs`：`calendar < wheel < rating < color_picker < picker::SLOT`，且 `picker::COLUMN + 3 <= PAINTS`；`Style::at(rect)` 收掉每页重复的 `absolute + left/top/width/height`，`page::OVERLAY` 收掉两份 overlay 常量。
- `PickerOpen` / `PickerView` 跟着 `Dialog` 搬进 `picker.rs`，`snapshot.rs` 只做 re-export；`MonthView` / `TimeView` 的导入随之收紧。

黄金指纹未变：声明顺序、槽位、样式与指纹盐都保持原样（卡片即使关闭也占 `SLOT`，状态仍是 `open | lang << 8`，四列只在打开时声明）。

### 实测

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test`：core **594** + app **676**，0 failed |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-core --all-targets -- -D warnings`、`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 均通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：32 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,940,528 / 6,291,456 B**（30.84%）；C6 **1,735,184 / 6,291,456 B**（27.58%） |
| S3 主栈 | `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2758 = 94,136 B`，扣掉 57,344 B 底座余 **36,792 B**；串口 `main stack 94136 B`，峰值 15,176 B |
| 烧录 | S3 `/dev/cu.usbmodem1442301`、C6 `/dev/cu.usbmodem14201` 各烧一次，两边串口都印 `this boot is healthy` |

## 命中与归属

弹窗搬走后还剩两处页面自己重算：命中与 inline 轮的 latch。

- **命中**：press 与 tap 原先先问 `scroll.area().rect`，再用 `layout.slot` 取日历 / 星 / 色方 / 小时轮的矩形。这四个叶子都是一个 `custom_state` 同时带 tag 与槽，`layout.hit(x, y)` 给的 `Hit { tag, rect }` 就是同一块几何，还顺带处理了滚动框裁剪。页面现在只比 `hit.tag`，删掉 `picker_at`、`inline_point` 与 tap 里的三次 `slot` 查询。
- **归属**：inline 轮原先由页面持有 `WheelState` + `inline_grab`，`apply` / `bind` / `on_hide` 各写一遍 `filter` / `take_if`。新的 `wheel::Wheel` 把状态与当前 `Grab` 收成一个值，页面只调 `step` / `end` / `held` / `cancel`，与 `picker::Dialog` 同形。
- **测试**：`picker::Dialog` 的月格分支此前没有测试走到（320×228 的 body 只够三滚轮）。补一条 480×320：`open_date` 进 `Month`、点日格得 `Hit::Day`、点上月得 `Hit::NextMonth`、`pick_day` / `turn` / `commit` 返回日期，跨月把 31 号夹到 28。

`GalleryIntent` 的 wire 形状不变，`area` 没有加回来；`bind` 仍按 `dialog.open()` 重判一次目标，这与 `bind` / `apply` 成对执行的事件模型一致，生态里对应的是 pointer capture。

### 实测

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test`：core **594** + app **677**，0 failed（新增月格 1 条） |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-core --all-targets -- -D warnings`、`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 均通过 |
| 目标检查 | `moon run iot:check-host` / `check-s3` / `check-c6` 全部通过 |
| 黄金图 | 未重录：32 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,940,640 / 6,291,456 B**（30.85%）；C6 **1,735,040 / 6,291,456 B**（27.58%） |
| S3 主栈 | `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2758 = 94,136 B`，扣掉 57,344 B 底座余 **36,792 B**；串口 `main stack 94136 B`，峰值 15,176 B |
| 烧录 | S3 `/dev/cu.usbmodem1442301`、C6 `/dev/cu.usbmodem14201` 各烧一次，两边串口都印 `this boot is healthy` |


## 绘制归属：叶子自己带 painter（2026-11-28）

- **问题**：`Descriptor::with_custom` 让页面 `view` 建完树后，再由页面 `match slot` 画所有自绘叶子。新增一个自绘组件要改页面、改 `PAINT_SLOT` 顺序，还可能撞上 `PAINTS = 8`；`Widget` 只有 `build`，节点只存 `slot + state`。
- **改法**：`Widget::build` 在声明处用 `Ui::custom_state(style, state, painter)` 交出闭包；`Ui` 用固定 8 格的 `[Option<Box<dyn Paint + 's>>; PAINTS]` 侧表按声明顺序存，`draw_all` 按节点 `slot` 调用。`NodeKind::Paint` 的 `slot` 只作 damage 指纹与侧表下标，不再由页面给。
- **API**：删 `Custom` / `no_custom` / `Descriptor::custom` / `with_custom` / `Ui::paint_rect` / `Layout::slot` / `Tree::paint_rect`；`Ui::paint` 与 `paint_measured` 不再收回调。几何只走 `Layout::rect(tag)` 与 `Hit`。
- **组件**：`Calendar::new(tag, year, month, day)`、`HourWheel::new(tag, view, labels)`、`Stars::new(tag, count, whole)`、`Swatch::new(tag, picker)` 自己画；`PickerView::declare(ui, overlay, lang)` 声明卡片与 0..3 列；删 `PAINT_SLOT` / `SLOT` / `COLUMN` 与 `widgets/mod.rs` 的顺序断言。
- **页面**：`planner` / `advanced` / `data` / `list` / `records` / `widgets` / `extended` / `attitude` / `audio` / `network` 删 `custom` 与 `with_custom`；`list` 的 feed、`widgets` / `extended` 的键盘、`attitude` 的表盘各补一个 tag（键盘用 900，避开控件枚举的密集编号）。
- **代价**：每帧最多 8 次小 `Box`；S3 镜像 +40,464 B、C6 +28,144 B，主栈总预算 94,232 B、峰值 15,016 B，余 36,888 B。像素与两条 `Planner` 指纹未变。

### 实测（2026-11-28）

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test`：core **594** + app **677**，0 failed |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-core --all-targets -- -D warnings`、`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 均通过 |
| 目标检查 | `moon run iot:check-host` / `check-s3` / `check-c6` 全部通过 |
| 黄金图 | 未重录：32 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,980,992 / 6,291,456 B**（31.49%）；C6 **1,763,328 / 6,291,456 B**（28.03%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd26f8 = 94,232 B`；串口 `[DISPLAY] stack peak 15016 B of 94232 B` |
| 烧录 | S3 `/dev/cu.usbmodem1442301`、C6 `/dev/cu.usbmodem14201` 各烧一次，两边串口都印 `this boot is healthy` |

## 输入归属：组件自己的 tag、`Target` 与一次分派（2026-11-29）

> 同日晚些：`services/gallery.rs` 已删除，`GalleryPage`/`GesturePage` 并入 `LocalPage` 的默认方法（见下一节）。本节保留当时的形状。

- **问题**：六个画廊页各写一遍同一套顺序——浮层先收 Tap、被按住的手势先归控件、没认领才问滚动框——每页的 `bind` 都重排一次，改一处顺序要动六份。控件族的 tag 也留在页面：每个族在 `Action` 里占一个变体，页面的 `match` 把坐标翻成 `(tag, value)`，组件自己只知道矩形。
- **顺序**：`services/gallery.rs` 的 `GesturePage::route` 按 `Stage` 分派：`Modal`（浮层占满面板）→ `Held`（某根手指已归某个控件）→ `Fresh`（先问 `fresh_bind`，没认领才落到 `Scroller::bind`）。`Held` 不落到滚动，拖动中的抬手不会同时被读成滚动；`Fresh` 的页用 `!scroll.dragging()` 挡住拖动后的抬手。页面 `bind` 只剩 `self.route(op, &Target::new(layout, &op.event))`。
- **预命中**：`shared/ui/target.rs` 的 `Target` 在输入边界把 `Layout` 命中一次。`Press` / `Tap` 带点，所以进页面前就 `layout.hit` 并随事件下传；`Drag` / `Swipe` 只带手指，命中已归认领者。`Target::control(tag)` 只在自己那格命中时给出 `Hit`，页面不再先取矩形再判包含。
- **tag 归组件**：`table` / `chart` / `gauge` / `heatmap` / `pager` / `carousel` / `dots` / `reorderable_list` / `keypad` / `keyboard` / `picker` / `dialog` / `popup_menu` / `sheet` / `tree_view` / `timeline` 各自导出 `TAG`（以及 `CARD` / `ROW` / `ITEM` / `OK` / `CANCEL` / `PREV` / `NEXT` / `DAY`）与把坐标翻成 `(tag, value)` 的函数。页面的 `Action` 因此只剩它自己画的按钮：`planner` 4 项、`data` 6 项、`advanced` 13 项、`extended` 7 项、`feedback` 4 项，`records` 一项都不剩。
- **没做**：`Control` 表 / 常驻组件注册表。它要求组件持状态、页面交出 `&mut` 分片，而现在的组件都是无状态声明 + 页面持有记录；改成注册表会把 `Ui` 的生命周期、`&mut` 拆分和 8 格 painter 侧表一起翻新，收益只是省掉每页一个 `match`。安全网是每页一份显式的 `tags()` 清单测试：同页重号会让 `assert_eq!(drawn, expected)` 失败，跨页重号由 `Layout` 的页戳隔开。
- **不变**：`GalleryIntent` 的 wire 形状、`area` 字段、`text` 的两区 + 宽度一遍、`list` / `Feed` 的虚拟行、32 行黄金图与两条 `Planner` 指纹。

### 实测（2026-11-29）

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test`：core **594** + `aec_erle` **10** + app **677**，0 failed |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过（`--all-targets` 的 4 条既有告警仍在未改动的 `i18n/lang.rs`、`render/engine/test_support.rs`、`render/screen/painter.rs`、`services/tests.rs`） |
| 目标检查 | `moon run iot:check-host` / `check-s3` / `check-c6` 全部通过 |
| 黄金图 | 未重录：32 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,950,608 / 6,291,456 B**（31.00%）；C6 **1,745,376 / 6,291,456 B**（27.74%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd26f8 = 94,232 B`，扣掉 57,344 B 底座余 **36,888 B**；串口 `main stack 94232 B`，本次启动峰值 **40,488 B** |
| 烧录 | S3 `/dev/cu.usbmodem1442301`、C6 `/dev/cu.usbmodem14201` 各烧一次，两边串口都印 `this boot is healthy` |

峰值比上一条记录的 15,016 B 高：`Scroller::measured` 在每页构造时跑一次 headless 布局（`Ui` 约 13 KB 加页面的 `view` 局部），峰值取整个启动过程的最大值。A/B 实测：把 HEAD（`356b74ed`，已含 `measured`、不含本轮改动）单独建树烧进同一块 S3，峰值同样是 **40,488 B**，本轮没有改变它；40,488 B 仍低于 57,344 B 的主栈下限，余量 53,744 B。

## Page 与 Service 分家：`services/` 只留两种模块（2026-11-29）

- **问题**：`services/gallery.rs` 是六个画廊页的输入骨架，`GalleryPage::PAGE` 让每页比较自己的线码，`GesturePage::route` 之外每页还各写一份 `gallery_intent`。`Service::apply` 收 `&Layout`，于是业务面也在读几何：`lighting` 的滑杆、`widgets` 的滑轨、`planner` 的轮与色盘、`records` 的列表、`data` 的菜单锚点都在 `apply` 里 `layout.rect`。
- **规则**：`services/` 只有 Page（`impl LocalPage`：版式、组件、手势翻译）与 Service（`impl Service`：业务），两者互不调用，跨页只走 `BusinessIntent`；跨页输入骨架不建在这一层，分派只写 `services/mod.rs`；`apply` 不碰版式，盒子在 `remeasure` 里量。
- **落地**：
  - `services/gallery.rs` 删除。`route`/`scroll_bind`/`fresh_bind`/`modal`/`held`/`action_tap` 成为 `LocalPage` 的默认方法，`Stage` 与 `PAGE` 常量随之消失（关联常量会破坏 `&dyn LocalPage`）。
  - `Service::apply(&BusinessIntent, &mut DeviceState)` 去掉 `&Layout`。页面自己的手势词汇走新的 `Service::gallery(GalleryIntent, &mut DeviceState)`：`Services::apply` 的 `Gallery { wire, intent }` 臂用 `PageId::from_code` 选中页面再调用，六个 `gallery_intent` 副本与页面里的 `wire` 比较一起消失。
  - 新增 `LocalPage::remeasure(&mut self, &Layout)`：框架每帧在意图之前调用，页面收下 `apply` 里要用的盒子（planner 的轮与色盘、advanced 的翻页条与轮播、data 的菜单锚点、records 的列表、lighting 与 widgets 的滑轨）。
  - `Scroller::bind` 不再替页面答 `Tap`（那是底层分派页按钮的残留）；页自己画的按钮用 `LocalPage::action_tap::<Action>(target)` 认领。`GalleryIntent::Drag` 带 `tag`，`Scroller::apply` 只移动 `tag == 0` 的拖动，records 的 `handled` 旗标因此删掉。
  - 滑杆坐标不进意图：`LightingIntent::{Slide,Tap}` 与 `WidgetsIntent::Slide` 改带 `pct`，`bind` 用当帧 `Layout` 换算，`apply` 只写值。
  - tag 收进一个值空间：`shared/ui/tag.rs` 的 `#[repr(u16)] enum Slot` + `Tag` trait，16 个组件族的 `TAG` 改成 `Slot::X as u16`；`tree_view` 的 100 与 `calendar` 撞号，改成 101。`a_page_never_draws_one_tag_twice` 钉住同页不重号。
  - 跨域写回给记录：`settings` 不再直接调 `clicks().set()`，`Effects` 新增 `clicks: Option<(ClickPattern, u16)>`，由 `write.rs::apply_effects` 安装；`outage_announced` 从 `NetworkState` 移到 `DeviceState`（`note_outage_once()`），`NetworkState::apply/report` 改收 `&mut bool`。
- **边界测试**：`every_service_module_is_a_page_or_a_service`（`services/` 顶层模块必须是两者之一，服务自己的子模块允许）、`apply_never_reads_the_layout`（`apply` 恰好三个参数且不出现 `Layout`）；`a_service_does_not_import_another_service` 改为只看 shipping 代码（原先会扫到页面的测试夹具）。`shared/` 现在是九个桶，`scroll` 补进 `the_shared_buckets_are_the_nine_the_taxonomy_names` 与 `every_shared_bucket_has_two_product_readers`。
- **不变**：`GalleryIntent` 的 wire 形状、32 行黄金图、`Scroller` 的滚动与回弹、`text` 的两区、`list`/`Feed` 的虚拟行。

### 实测（2026-11-29）

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test` 全绿：core **594** + app **679**，0 failed |
| 工具测试 | `cargo test -p iot-tool`：**47 passed**（`module_boundaries` **33**） |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-s3` / `check-c6` 全部通过 |
| 黄金图 | 未重录：32 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,956,432 / 6,291,456 B**（31.10%）；C6 **1,752,224 / 6,291,456 B**（27.85%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd26f8 = 94,232 B`，扣掉 57,344 B 底座余 **36,888 B**；串口 `main stack 94232 B`，本次启动峰值 **40,568 B** |
| 烧录 | S3 与 C6 各烧一次（`IOT_PORT` 显式指定），两边串口都印 `this boot is healthy` |

## 输入阶段进 `bind`：planner 只发落定值（2026-11-29）

- **问题**：上一轮把 `apply` 的 `&Layout` 拿掉，但 planner 的 `bind` 仍只做 `GestureLayers::route`，把 `BusinessIntent::Gesture { tag, value }` 原样丢给 `apply`。于是控件状态机（picker 的按下/取消、`Dialog` 的滚轮仲裁、inline 的时间轮）和 tag 解码都留在业务面：`apply` 里既有 `settle`/`action`，又要比较 `calendar::TAG`、`rating::TAG`，`BusinessIntent` 成了通用 UI 信封。
- **规则**：`apply` 只接落定的业务值（「选中 15 号」），中间过程归 `bind`。页面的输入阶段可以推进自己的控件，`BusinessIntent` 不携带 tag、`rect`、`value` 这类几何/控件词汇。
- **落地**：
  - `GestureLayers::sample` 给出采样（`GestureIntent`），`route` 再包成 `BusinessIntent::Gesture`；五个纯逻辑页仍用 `route`，只把 `fn bind(&self)` 改成 `&mut self`，逻辑未动。
  - `LocalPage::bind(&mut self)`；`Services::bind(&mut self)` 用 `get_mut(here)`。`write.rs` 在同一 `apply_intent` 里先 `bind` 后 `apply_business`，中间没有一帧，时序与之前逐位相同。
  - planner 的 `bind` 只有 `sample` → `deliver`：`deliver` 把采样交给 `scroll`、`picker`、`dialog`/`inline`，`tap` 解 tag 后返回 `Option<PlannerIntent>`。`apply` 只 `match BusinessIntent::Planner` 的五个臂：`TurnMonth(i8)`、`PickDay(u8)`、`Rate(u8)`、`SetDate{year,month,day}`、`SetTime{hour,minute,second}`；`settle` 与 `action` 删除。
  - `picker::Dialog::apply(tag, value) -> Option<Answer>`（`Handled` / `Commit`）保留为控件内部 API；`date_picker::MonthDay::pick` 更名 `set_day`（它就是写值）；`rating::apply` 删除（页面直接写 `rating`）。
  - `Scroller::bind` 拆成 `sample` + 一层 `bind` 包装，滚动自己的测试仍以 `BusinessIntent` 说话。
  - 测试侧：`support::translate` 收 `&mut Services`；`DeviceManager::translate(&mut self, op)` 作为 `#[cfg(test)]` 的输入入口，8 处 `manager.services()` 的翻译调用改用它；planner 的夹具改成 `tap(tag, value)` 直接走页面的 `tap`，再 `apply` 返回的 `Some`。
- **边界测试**：`the_planner_settles_records_without_reading_the_gesture` 断言 planner 的 `impl Service` 体内不出现 `GestureIntent`/`tag`/`rect`/`value`（去注释、去测试后按 `item_end` 截取）。
- **不变**：`GestureIntent` 仍是页面内采样词汇（tag/`rect` 留在这一层）；`GalleryIntent` 的 wire 形状；32 行黄金图与两条 `Planner` 指纹（`0x60b8ab8a`/`0x3371ef3a`）。

### 实测（2026-11-29）

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test` 全绿：core **594** + app **681**，0 failed |
| 工具测试 | `cargo test -p iot-tool`：**50 passed**（`module_boundaries` **36**，本轮 +1） |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-s3` / `check-c6` 全部通过 |
| 黄金图 | 未重录：32 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,952,224 / 6,291,456 B**（31.03%）；C6 **1,747,072 / 6,291,456 B**（27.77%） |
| S3 主栈 | 串口 `main stack 94232 B`，本次启动峰值 **40,488 B**（与上一轮 A/B 基线同值，本轮未改变） |
| 烧录 | S3（`/dev/cu.usbmodem1442301`）与 C6（`/dev/cu.usbmodem14201`）各烧一次，两边串口都印 `this boot is healthy`；C6 启动页 `Headless`，S3 `Menu` |

## 示例页只留 UI：页面状态回页，组件连状态一起抽（2026-11-30）

- **问题**：九个 `SectionUi` 示例页仍把页面动词经 `BusinessIntent` 送进 `apply`，`apply` 里再写记录；页面自己的滚动、翻页、重排、滑出、输入框状态散在页面与 `shared/snapshot.rs` 之间，同一个状态机（pager / carousel / reorder / reveal / field）在几页各写一份。灯光的呼吸参数挂在页面快照上，日期与时间以裸字段在 planner 和 picker 之间来回。
- **规则**：示例页是纯 UI 例子——页面在 `bind` 里消费自己的动词，`impl Service` 为空，`apply` 不接页面手势；页面私有的记录留在页模块，只有多页会读的状态才进 `DeviceState`；可复用的组件把输入逻辑、换算与状态一起抽走。
- **落地**：
  - 删除 `BusinessIntent::{Gesture, Planner, Widgets, List, Text}` 与分派臂；`WidgetsIntent` / `ListIntent` / `TextIntent` 移进各自页面模块，`GestureLayers::route` 与 `Scroller::bind` 删除，页面只保留 `sample`。
  - 九个示例页的 `apply` 为空；`AdvancedState` / `FeedbackState` / `ExtendedState` / `DataState` / `RecordsState` / `WidgetsState` / `TextContent` 定义回页模块，`snapshot()` 组装发布的扁平快照。
  - 新增 `PagerState` / `CarouselState` / `ReorderState<N>` / `Reveal` / `keyboard::Field<N>` / `slider::pct_at`，Advanced、Records、Data、List、Widgets、Extended 改用；滑杆的逆换算以旋钮中心为准，widgets 右缘期望由 99 改为 100。
  - P2：`Glow { scope, breath }` 进 `DeviceState`，Lighting 写 `state.glow`，投影读同一份；`LightingSnapshot` 与 `PageSnapshot.lighting` 删除。
  - P3：`MonthDay` / `TimeOfDay` 进 `shared/model/time.rs`，`picker::Commit::{Date(MonthDay), Time(TimeOfDay)}`，Planner 快照与视图统一用值类型；`calendar` 的 `days_in_month` / `first_weekday` 归 `time.rs`。
- **边界测试**：`the_section_ui_demos_leave_apply_empty` 断言九个示例页的 `impl Service` 体为空，替换旧的 planner `apply` 断言。
- **不变**：32 行黄金图与两条 `Planner` 指纹（`0x60b8ab8a` / `0x3371ef3a`）。

### 实测（2026-11-30）

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test`：core **594** + `aec_erle` **10** + app **681**，0 failed |
| 工具测试 | `cargo test -p iot-tool`：**50 passed**（`module_boundaries` **36**） |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：32 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,951,072 / 6,291,456 B**（31.01%）；C6 **1,744,816 / 6,291,456 B**（27.73%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd25b8 = 94,552 B`，扣掉 57,344 B 底座余 **37,208 B**；串口 `main stack 94552 B`，本次启动峰值 **39,192 B** |
| 烧录 | S3 `/dev/cu.usbmodem1442301`、C6 `/dev/cu.usbmodem14201`（显式 `IOT_PORT`）各烧一次，两边串口都印 `this boot is healthy` |

## 页面与滚动重组：`PageBody` / `ScrollPage` / 一张 `ScrollFrame`（2026-12-01）

- **问题**：十个滚动页各自把 `scroll: Scroll<N>`、`publish` 里的区域拷贝、`area`/`moving` 快照字段和 `LocalPage` 成员写了一遍；每页记录都存一份滚动视图，`PageSnapshot::scroll(page)` 再按页挑回来，`FrameSnapshot::animating()` 也按页重复。页面词汇同时把 `Descriptor`、`bind`、`on_show`/`on_hide` 与业务动词混在一起。
- **规则**：滚动页的无滚动一半是 `PageBody`（`view`/`publish`/`claim`/`handle`/`remeasure`/`tick`/`on_enter`/`on_leave`），`ScrollPage<B, N>` 只多持 `B` 与 `Scroll<N>`：`on_input` 先 `B::claim`、再 `Scroll::feed`、盒子留下的意图回 `B::handle`；`on_leave` 先归零滚动再转给 body。整帧只带一张 `ScrollFrame`（`PageSnapshot.scroll`），由 `Services::snapshot(page)` 的 `scroll_frame(page)` 从当前页宿主取一次；页记录不再各存 `area`/`moving`。
- **落地**：
  - 词汇：`Descriptor` → `PageDescriptor`，`LocalPage::bind` → `on_input`，`on_show`/`on_hide` → `on_enter`/`on_leave`，`publish(out)` → `publish(pages)`；页面别名保留 `FeedbackPage` 等公开名。
  - 八个单区页（menu/widgets/data/extended/advanced/feedback/records/planner）迁到 `ScrollPage<PageBody, 1>`；`text`/`list` 仍自持宿主，但各写 `frame()` 补齐 `ScrollFrame`（text 带 header/gutter，list 无 thumb）。
  - `ScrollFrame::{of,new,views,first,settled}`；默认 `count = MAX_SCROLL_AREAS`，构造期读 `first()` 不会越界。`shift()`、`PageSnapshot::settled()` 与 `FrameSnapshot::animating()` 改成读这一张帧；`animating` 只额外看 `widgets.spinning`、`advanced.autoplay`、`planner.dialog.moving`。
  - 测试与边界：`layout_of`/`layout_at` 泛化到 `ScrollPage<B, N>`；`module_boundaries` 允许页内 `crate::services::{ScrollPage, PageBody}` 并识别 `impl PageBody`；示例页空 `apply` 断言同时接受 body 形态。
- **不变**：38 行黄金图与两条 `Planner` 指纹不变。

### 实测（2026-12-01）

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test`：app **713 passed**，0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：**53 passed**（`module_boundaries` **39**、`page_table` **4**） |
| 格式 / lint | `cargo fmt --all -- --check`（根与 `apps/iot`）无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,951,360 / 6,291,456 B**（31.02%）；C6 **1,749,120 / 6,291,456 B**（27.80%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`，扣掉 57,344 B 底座余 **34,776 B**；串口 `main stack 92120 B`，本次启动峰值 **38,024 B** |
| 烧录 | S3 `/dev/cu.usbmodem1442301`（watchdog reset）与 C6 `/dev/cu.usbmodem14201`（hard reset）各烧一次；两边串口都印 `this boot is healthy` |

## 原始输入归组件：`feed::Host` 吸收手指与边缘（2026-12-02）

- **问题**：List 页仍把按压、横滑揭示、选中、边缘等待这七个状态写在自己身上，`on_input` 直接 `match GestureEvent` 取坐标，再用 `ListIntent` 转一道手交给同文件的 `press`/`drag_to`/`release`/`tap`。`Feed` 只管滚动和两个 latch，于是「一条列表的手势」被切成页面与组件各一半：组件不知道手指，页面知道 `ROW_H`、`REVEAL_MAX` 和边缘计时。每迁一个控件都要把这套骨架再抄一遍。
- **规则**：有状态组件的原始输入归组件。`feed::Host` 吸收 `Press`/`Drag`/`Tap`/`Swipe`/`LongPress` 与边缘的假工作，页面只调 `consume`/`tick` 拿 `Event`，再把它翻译成数据变更；页面不再 `match GestureEvent`、不再拿坐标。组件只发布手指的效果（`feed::View`）与它自己的题面，行内容仍由页面给（`Source`）。
- **落地**：
  - `Feed` 并入 `Host`：滚动、refresh/more 两个 latch、`Drag`/`Finger`、`Reveal`、选中与边缘等待收进一个记录；`Host::consume(&InputIntent) -> Option<Event>`、`Host::tick -> Option<Event>`，`moving()` 自己算上在飞的边缘。
  - `feed::Event { Select(Option<u16>), Delete(u16), Edge(Edge) }`：删除只报可见行号，页面删完数据回 `Host::removed(rows)`；刷新成功回 `reloaded`（清揭示与选中），加载成功回 `loaded(rows, end)`，失败回 `failed`。
  - `feed::View { pull, refresh, more, selected, reveal }` 进 `ListSnapshot`，快照只剩 `feed + loaded + removed`；`draw` 改收 `(&View, &dyn Source, offset, &Words, …)`，offset 仍来自唯一那张 `ScrollFrame`。
  - `LocalPage::frame()` 默认给空帧，`ScrollPage` 用 `ScrollFrame::of`，`text`/`list` 各自覆盖；`Services::snapshot` 调 `self.get(page).frame()`，`service_mut` 的 20 条页面臂委托 `get_mut(page)`，`scroll_frame` 删除。
  - 页内记录直接就是快照：widgets/extended/feedback 三个 `XxxState` 去掉，`publish` 用 `..self.view` 补键盘的 `focus`/`text`，不再有逐字段的 `snapshot()`。
- **边界**：`shared/ui` 不许反向依赖 `shared/snapshot`，所以 `Host` 不产出 `ScrollFrame`，帧由页面的 `frame()` 组装。`module_boundaries` 的 `the_ui_stays_below_frame_data` 当场抓到 `feed.rs` 里那一行 `use crate::shared::snapshot`，这条边没有豁免。
- **不变**：38 行黄金图与两条 `Planner` 指纹未重录。
- **下一轮**：已由下一节完成（多指 `Scroll<N>`、`Grip`、demo 行表）。

### 实测（2026-12-02）

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test`：app **715 passed**（core 583、`aec_erle` 10 同轮通过），0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：**53 passed**（`module_boundaries` **39**、`page_table` **4**） |
| 格式 / lint | 根与 `apps/iot` 的 `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,952,416 / 6,291,456 B**（31.03%）；C6 **1,751,360 / 6,291,456 B**（27.84%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`，扣掉 57,344 B 底座余 **34,776 B**；串口 `main stack 92120 B`，本次启动峰值 **38,024 B** |
| 烧录 | S3 `/dev/cu.usbmodem1442301`（watchdog reset）与 C6 `/dev/cu.usbmodem14201`（merged.bin 写 `0x0`，hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |

## 多指滚动、`Grip` 与 demo 行表（2026-12-02）

- **问题**：`Scroll<N>` 的拖动槽只有一份 `Option<Drag>`，Text 的两区只能轮着拖；Text 因此把 `TextIntent`、`claim`/`tracked`/`sample`/`handle` 和 `drag` 槽全写在自己身上，测试还要读页面私有字段。Lighting 的 `grab: Option<(u8, LightingControl)>` 也是同一只手在页面里再记一遍。Records 的样例是四组平行数组，Widgets 的三颗按钮、两枚 chip、三颗 radio 逐条 `ui.add`，改一条样例要动几处。
- **规则**：一只手指一条拖动槽。`Scroll<N>` 的 `drag` 改成 `[Option<Drag>; MAX_LEASES]`：`claim` 只拒绝「这根手指已有区」或「这个区已有手指」，`release` 按手指找到自己的槽，`Drag` 落到空槽；一区被按住后就归它的手指，另一根可以同时拖另一区。Text 迁到 `Scroll<TEXT_AREAS>`，`TextIntent` 与页面级手势匹配全部删除，`on_input` 只剩一次 `feed`。Lighting 的 `grab` 收进 `shared/ui/grip.rs` 的 `Grip`：按住绑定 `(id, tag)`，只有这根手指能滑/抬，换手指或离开页面清空。
- **demo 行表**：Records 的树与时间线从平行数组收成 `TreeDemo`/`EntryDemo` 行表，列表详情本来就统一为 `Msg::Detail`；Widgets 的 `ACTIONS`/`CHIPS`/`RADIOS` 各是一张表。声明顺序与节点数不变，黄金表因此不动。
- **不变**：38 行黄金图与两条 `Planner` 指纹未重录。
- **测试**：Text 的 30 条改走 `on_input` 语义入口（多指、甩动、长按、点击、第三指、离页）；Records/Widgets 的现有表断言直接覆盖新表。

### 实测（2026-12-02）

| 项 | 结果 |
| --- | --- |
| host 测试 | `moon run iot:test`：core **583** + `aec_erle` **10** + app **718**，0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：**53 passed**（`module_boundaries` **39**、`page_table` **4**） |
| 格式 / lint | 根与 `apps/iot` 的 `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,957,088 / 6,291,456 B**（31.11%）；C6 **1,755,664 / 6,291,456 B**（27.91%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`，扣掉 57,344 B 底座余 **34,776 B**；串口 `main stack 92120 B` |
| 烧录 | S3 `/dev/cu.usbmodem1442301`（watchdog reset）与 C6 `/dev/cu.usbmodem14201`（merged.bin 写 `0x0`，hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |

## 页面惯用法收敛：默认 `claim`、`paint` 与页面家具（2026-12-02）

- **问题**：八个滚动页各写一遍 `fn claim`（内容都是 `gesture::sample(self, …)`）、一个固有 `handle` 再由 `impl PageBody::handle` 转发；每个 `fresh` 重复「取 Tap → `target.hit()` → 转坐标」；painter 里反复 `Theme::of(screen.theme)`；`data` 的三个浮层各写一遍 `if open { tag+z } else { at }` + `custom`；`extended` / `widgets` 的 field+键盘段几乎相同；`widgets` 还留着本地 `section`/`caption`，`Slider` 留着一个没人设的 `theme` 字段，`TextPage::frame` 手拼 header/gutter。
- **规则**：
  - `PageBody::claim` 给默认实现，`where Self: GestureSource + Sized` 直接调 `gesture::sample(self, …)`；单来源页面不再写 `claim`，只有 `planner` 用 `gesture::sample_layers` 覆盖（四层来源）。
  - `handle` 只存在于 `impl PageBody`，不再有固有 `handle` + 转发。
  - `gesture::tap_point(target, op)` 一次给出 `(Hit, x, y)`，消掉每个 `fresh` 的前言。
  - `widgets::paint` / `paint_state` 是 `Ui::custom` / `custom_state` 的调色板版本：`Theme::of` 只查一次，painter 收 `&'static Theme`；页面声明处用 `page::theme(snapshot)`。
  - `page::overlay(ui, open, z, tag, draw)` 收浮层的开合、层级与 tag；`page::typing(ui, focus, field, text)` 收 field+键盘，返回键盘节点。
  - `ScrollAreaViewData::with_header(of, bar, header_px, gutter_px)` 收 text 页的手拼视图；删 `Slider::theme` 与 `widgets` 本地 `section`/`caption`（改用 `page::section`/`page::caption`）。
- **边界（`module_boundaries`）**：
  - `the_gesture_order_is_written_once`：只有 `planner` 出现 `gesture::sample_layers(`；`services/mod.rs` 的 `gesture::sample(` 恰好一次（默认 `claim`）。
  - `a_page_body_translates_gestures_in_its_source`：`impl PageBody` 的页面，`GestureEvent::` 不得出现在 `impl GestureSource` 之外。
  - `a_page_reads_its_theme_through_the_furniture`：`services/**` 禁 `Theme::of(`；原生 `ui.custom(` 只允许 `audio`（它的 painter 要 `screen.probe` 做栈探针，不是调色板查询）。
- **不变**：38 行黄金图与两条 `Planner` 指纹未重录。

### 实测（2026-12-02）

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**718 passed**，0 failed |
| 工具测试 | `cargo test -p iot-tool`：**55 passed**（`module_boundaries` **41**、`page_table` **4**、其余 10） |
| 格式 / lint | `cargo fmt --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,956,960 / 6,291,456 B**（31.11%）；C6 **1,755,808 / 6,291,456 B**（27.91%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`，扣掉 57,344 B 底座余 **34,776 B**；串口 `stack peak 38120 B of 92120 B` |
| 烧录 | S3（watchdog reset）与 C6（merged.bin 写 `0x0`，hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |

## 页面记录直存、`Grip` 收编与第三种形态（2026-12-02）

- **问题**：`advanced` / `data` / `records` 各有一份页面私有 `*State` 加一个 `snapshot()` 逐字段抄进发布记录，加字段忘同步就静默丢状态；`color_picker::Touch` 又手写了一遍 `Option<u8>` 抓取，而 `Grip` 早就是通用原语。`development/iot/widgets.md` 仍写着组件只有 Widget / Cell 两种形态，持手指与局部状态的交互控件没有名字，于是每加一个都要再发明一套捕获协议。
- **规则**：页面直接持发布记录（`view: AdvancedSnapshot` 等），`publish` 只补组件算出的字段（pager / carousel / reveal / menu_anchor / reorder）；删 `*State` 与逐字段镜像。`Grip` 加 `const fn new()`，`color_picker::Touch` 改用它，`held` / `cancel` / `press` 语义不变。文档补第三种形态 **Controller**：持手指 + 自己的视图状态、不读 `DeviceState`、不拿页面记录；放哪按「需要知道什么」判——几何 + 一个视图值进 Widget / Cell，手指 + 局部状态进 Controller，读写页面记录或组合控件进页面。判据补名字，不补抽象：不引入注册表、统一 trait 或宏。
- **不变**：38 行黄金图与两条 `Planner` 指纹未重录；每页 tag 清单测试不动。

### 实测（2026-12-02）

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**718 passed**，0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：**55 passed**（`module_boundaries` **41**、`page_table` **4**、其余 10） |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,957,088 / 6,291,456 B**（31.11%）；C6 **1,756,032 / 6,291,456 B**（27.91%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`，扣掉 57,344 B 底座余 **34,776 B**；串口 `stack peak 38120 B of 92120 B` |
| 烧录 | S3（watchdog reset）与 C6（merged.bin 写 `0x0`，hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |

C6 的 `iot:flash` 自带 `--monitor`，无 TTY 时会在镜像写完后以 `Failed to initialize input reader` 退出；烧录本身已完成，读串口用 `script -q /dev/null espflash monitor --chip esp32c6 --port …` 提供 pty 后再按 `Ctrl+R` 复位。

## 原始输入归共享源：`PageBody::layer` 收走页面手势（2026-12-02）

- **问题**：八个 `PageBody` 页面各写一遍 `impl GestureSource`，在页面里匹配 `GestureEvent` 并自己换算坐标；`widgets` / `extended` / `advanced` / `data` 的 `fresh` 只是同一段「取 Tap → 找控件 → 换算」；`planner` 还要手写 `claim` 覆盖四层顺序。控件把绘制与命中测试各写一遍，页面再加第三遍。
- **规则**：`PageBody` 只声明输入层顺序 `fn layer(&self) -> impl GestureSource + '_`，默认 `claim` 调一次 `gesture::sample(&self.layer(), …)`。控件模块自己实现 `GestureSource`：`keyboard::Field<N>`、`keypad::Pad`、`dots::Dots`、`PagerState`、`CarouselState`、`table::Rows`、`chart::Columns`、`tree_view::Rows`、`timeline::Rows`、`heatmap::Grid`、`calendar::Days`、`rating::Stars`、`ReorderState<N>`、`popup_menu::MenuSource`、`sheet::SheetSource`、`dialog::DialogSource`。`shared/ui/source.rs` 收 `tap_point` / `tap_on`、`AnyTag`、`Tags<A>`、`Single`，以及元组与 `&T` 的组合：`held` 只问持有该手指的层，`fresh` 按顺序短路。`services/gesture.rs` 只剩 `sample` / `sample_layers`。
- **页面**：`menu` 是 `AnyTag`；`feedback` / `widgets` / `extended` / `advanced` / `data` / `planner` 把控件源与 `Tags<Action>` 排成元组；`records` 是 `&ReorderState` 加树、时间线、热力图三个源。八个页面不再导入 `GestureEvent` / `InputEvent` / `Target`。
- **边界（`module_boundaries`）**：`services/**` 的 `impl PageBody` 必须有 `fn layer(`，且不得出现 `GestureEvent::` 或 `impl GestureSource for`；`the_gesture_order_is_written_once` 改为页面不得直接写 `gesture::sample_layers(`；`services/mod.rs` 的 `gesture::sample(` 仍恰好一次。
- **不变**：38 行黄金图与两条 `Planner` 指纹未重录。

### 实测（2026-12-02）

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**721 passed**，0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：**55 passed**（`module_boundaries` **41**、`page_table` **4**、其余 10） |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,957,968 / 6,291,456 B**（31.12%）；C6 **1,756,256 / 6,291,456 B**（27.91%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`，扣掉 57,344 B 底座余 **34,776 B**；串口 `stack peak 38120 B of 92120 B` |
| 烧录 | S3 `/dev/cu.usbmodem1442301`（watchdog reset）与 C6 `/dev/cu.usbmodem14201`（merged.bin 写 `0x0`，hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |

## 输入从帧里长出来：删掉 `GestureSource` 与 `layer()`（2026-12-02）

- **问题**：页面用 `layer()` 再列一遍控件，等于把帧的树抄成第二份；每个控件实现 `GestureSource`，页面还要按层写 `fresh`。多实例控件共用模块级 `TAG`，持有中的手指分不清是哪一只。加一个控件要改控件、来源列表和页面三处。
- **规则**：节点自己带交互角色——core 的 `Style::interact(role, a, b)` 存不透明的 `Interaction { role, a, b }`，`Layout::path(x, y)` 按 `(z_index, 声明序)` 从最上层往下给出命中链，`Layout::by_tag(tag)` 供持有中的手指取回落点。app 的角色常量集中在 `shared/ui/role.rs`，含义只在 `services/gesture.rs::claim` 一处解开：沿 `path` 取第一个带 tag 的命中，按角色用 `day_at` / `star_at` / `row_at` / `column_at` 换成 `Tap` 的 `value`，或把盒子与坐标写进 `Wheel` / `WheelEnd` / `Point`；无 tag 的高 z 背板让 `claim` 直接答 `None`。`role == 0` 的非零 tag 是普通 `Tap`。
- **持有**：`Pointers` 把每根手指绑到落点 tag；`Services::on_input` 在 `observe` 吃掉租约之前先读 `Pointers::tag`，`Target::with_held` 让后续事件回到同一控件，页面不再自己配对。
- **声明处**：控件在自己的 `build` 里标角色（`calendar`、`rating`、`wheel`、`color_picker`、`picker::Dialog`），页面自绘的画布在 `view` 声明处标（`table`、`chart`、`tree_view`、`timeline`、`heatmap`、`reorderable_list`、`pager`、`dots`、`carousel`）与浮层（`MENU` / `SHEET` / `DIALOG`）。多实例控件补 tag 参数，不再共用模块级 `TAG`。
- **删除**：`GestureSource`、`layer()`、`sample`、`sample_layers`、元组组合宏、各控件的 `impl GestureSource`；`shared/ui/source.rs` 改名 `shared/ui/role.rs` 并摊平为模块级常量。
- **边界（`module_boundaries`）**：`the_gesture_order_is_written_once` 要求 `services/**` 无 `fn layer(` / `gesture::sample`，`services/mod.rs` 的 `gesture::claim(` 恰好一次、`services/gesture.rs` 的 `pub fn claim(` 恰好一次；`a_page_body_reads_no_raw_event` 要求 `impl PageBody` 页面无 `GestureEvent::` 与 `impl GestureSource for`；`a_float_is_ordered_by_its_z_index` 改读 `shared/ui/role.rs`。
- **不变**：38 行黄金图与两条 `Planner` 指纹未重录。

### 实测（2026-12-02）

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**723 passed**，0 failed |
| core 测试 | `cargo test -p iot-core`：**583 + 10** passed，0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：**55 passed**（`module_boundaries` **41**、`page_table` **4**、其余 10） |
| 格式 / lint | `cargo fmt --all -- --check` 无输出；`cargo clippy -p iot-core --all-targets`、`-p iot-app --lib`、`-p iot-app --bin host-smoke`（host）均 `-D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过；`moon run iot:build-s3` 完成 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,963,648 / 6,291,456 B**（31.21%）；C6 **1,763,504 / 6,291,456 B**（28.03%） |
| S3 主栈 | `nm`：`_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`，扣掉 57,344 B 底座余 **34,776 B**；串口 `stack peak 38168 B of 92120 B` |
| 烧录 | S3 `/dev/cu.usbmodem1442301`（watchdog reset）与 C6 `/dev/cu.usbmodem14201`（merged.bin 写 `0x0`，hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |

## 组件自己声明、自己换算：`gesture.rs` 只剩清单（2026-12-02）

- **问题**：角色虽已挂在节点上，声明仍散在页面——`table` / `chart` / `tree_view` / `timeline` / `heatmap` / `reorderable_list` / `pager` / `dots` / `carousel` 的 tag、角色、盒子与 painter 由页面拼 `Style` 再调 `paint`；`services/gesture.rs` 用 21 个 `match` 臂把每个角色的几何又写一遍。加一个组件要改组件、页面和 `gesture.rs` 三处。
- **规则**：共享组件实现 `Widget`，在 `build` 里自己定盒子、tag、角色与 painter；页面只写 `ui.add(Widget::new(...).width(..).tag(..))`。行表组件（`TreeView` / `Timeline` / `ReorderableList` / `Pager` / `Carousel`）改成自带定长数组，数据随闭包移入——借用切片会把 `'s` 卡在调用方。
- **换算**：每个角色模块导出 `resolve(hit, gesture) -> Option<GestureIntent>`，几何（`row_at` / `day_at` / `star_at` / `column_at` / `key_at` / `cell_at`）留在自己的文件里；`services/gesture.rs` 只留 `claim` 的命中链遍历与一张 `role -> fn` 清单，无几何、无 21 臂 `match`。
- **浮层**：`OVERLAY` 与 `layer(open, z, tag, role, a, b)` 从 `shared/page.rs` 移到 `shared/ui/widgets`（`shared/ui` 不能反向依赖 `page`）；`PopupMenu` / `Sheet` / `Dialog` 自带 `open` / `anchor` / `edge` / `dismiss`，关闭时只铺背板、不接命中。
- **键盘**：`page::typing` 改返回 `bool`，键盘由 `keyboard::Keyboard` 自己声明宽度、高度、层与角色；页面不再拼 `Style`。
- **边界**：新增 `a_page_does_not_wire_a_component_by_hand`——`services/**`（除 `gesture.rs`）不得出现 `role::` 或 `.interact(`；页面私有的画布（`attitude` 罗盘、`network` 视图、`list` 列表）仍用 `paint`，但没有角色，不属共享组件。
- **不变**：38 行黄金图与两条 `Planner` 指纹未重录；`Widget::build` 的签名与 `Ui::add` 的生命周期约束未动，容器闭包仍要求 `'static`。

### 实测（2026-12-02）

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**723 passed**，0 failed |
| core 测试 | `cargo test -p iot-core`：**583 + 10** passed，0 failed |
| 目标检查 | `moon run iot:check-host` / `check-s3` / `check-c6` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,961,200 / 6,291,456 B**（31.17%）；C6 **1,763,824 / 6,291,456 B**（28.04%） |
| S3 主栈 | 串口 `main stack 91960 B`，`stack peak 38168 B of 91960 B` |
| 烧录 | S3 `/dev/cu.usbmodem1442301`（watchdog reset）与 C6 `/dev/cu.usbmodem14201`（hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |

## 手势归组件，页面只留缺口：`handle_tap` / `handle_other` / `settle`（2026-12-03）

- **问题**：`PageBody` 的默认 `handle_event` 只认 `Tap`，八个页面各写一遍 `handle_event` 去接 `Slide` / `SlideEnd` / `Key` / `Pad`；这些分支和控件自己的 `TAG` 是同一件事，`PagerState` / `CarouselState` / `ReorderState` / `keyboard::Field` 却仍由页面推。`planner` 还要整段覆盖 `handle_event`，只为在控制器之后取一次弹窗提交；`on_leave` 逐页写 `blur` / `close` / `reset`。
- **规则**：四个控件直接实现 `Controller`（`handle_event` / `tick` / `reset`），页面用 `controllers()` 组合；`PageBody` 的默认顺序固定为「控制器 → `handle_tap` / `handle_other` → `settle`」，控制器 `Handled` 时只跑 `settle`。`handle_tap` 增一个 `rect`（菜单锚点直接从触摸帧取，`apply` 仍不读布局）；`handle_other` 收所有非 Tap 手势；`settle` 是控制器之后、无论谁答都要跑的钩子。`on_leave` 的默认实现改成 `controllers().reset()`。
- **页面**：`advanced` 只留 `(pager, carousel)` 与 `Action` 的 tap，删掉 `tick` / `on_leave`；`records` 只留 `reorder`；`widgets` / `extended` 只留 `field`，滑块与键格分别进 `handle_other`；`data` 的 `Slide` / `SlideEnd` 进 `handle_other`，`MenuOpen` 的锚点改由 `rect.bottom()` 给；`planner` 的弹窗提交从 `handle_event` 挪进 `settle`。`menu` / `feedback` 只改签名。
- **Canvas 页**：`lighting` 的原始 `GestureEvent` 匹配、`Grip` 读取与 `travel` 搬进 `services/lighting/controller.rs::bind`；页面仍持有 `Grip`，`apply` 仍是唯一改业务状态的地方。
- **零碎**：`text.publish` 调 `self.text.published()`；`WidgetsAction` 从 `shared/intent/action.rs` 搬回 `services/widgets`；只靠滚动的 `Text` / `List` 用 `PageDescriptor::scrolling(view)`；`network` 的四个绝对定位层收进 `page::band`。
- **不变**：没有宏，没有新抽象层；38 行黄金图与两条 `Planner` 指纹未重录。

### 实测（2026-12-03）

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**730 passed**，0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：**58 passed**（`module_boundaries` **44**、`page_table` **4**、其余 10） |
| 格式 / lint | `cargo fmt --check`（根与 `apps/iot`）无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,962,288 / 6,291,456 B**（31.19%）；C6 **1,764,576 / 6,291,456 B**（28.05%） |
| S3 主栈 | 与同一 HEAD 的 `git stash -u` 基线逐字节同址：`_stack_end_cpu0 0x3fcd2fd8`、`_stack_start_cpu0 0x3fce9710` = **91,960 B**，扣掉 57,344 B 底座余 **34,616 B**；本轮静态量 **0 B**，串口 `stack peak 38152 B of 91960 B` |
| 烧录 | S3 `/dev/cu.usbmodem1442301`（watchdog reset）与 C6 `/dev/cu.usbmodem14201`（hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |

## 页面只留一个事件钩子：`on_action` 与共享浮层状态（2026-12-03）

- **问题**：上一轮把控件手势收进 `Controller`，但页面仍有三处事件缺口：`handle_tap` 收 Tap、`handle_other` 收其余手势、`settle` 收控制器之后的提交。`data` 还要自己存菜单锚点、逐个关浮层、在 `on_leave` 里再关一次；`planner` 的 OK/CANCEL 在 `picker` 里被吞成 `pending_commit`，页面靠 `take_commit` 回拉；滑块、键格与揭示动画的非 Tap 手势仍由页面解释。
- **规则**：页面的事件入口只剩 `on_action(tag, value, state) -> Option<BusinessIntent>`。`PageBody::handle_event` 只做两步：先问 `controllers()`，任一 `Handled` 即止；没被认领的 `Tap` 才到 `on_action`，其余手势到页面即止。`handle_other` 与 `settle` 删除。浮层共用 `overlay::State`（trigger / dismiss tag、open、anchor）：触发控件的 `rect.bottom()` 直接成为锚点，`dismiss` 只在 `open` 时认领，避免第一个关闭的浮层抢走共用 tag。`slider::SliderState`、`keypad::KeypadState`、`swipe_action::Reveal` 实现 `Controller`。
- **页面**：`widgets` / `extended` 各加一个状态控制器并只发布它的值；`data` 换成三个 `overlay::State` 加 `Reveal`，删掉 `anchor` 字段、`close_overlays` 与 `on_leave`；`planner` 在 `on_action` 里处理 `picker::OK` / `CANCEL`，自己调 `commit()` / `cancel()`；`menu` / `records` / `advanced` 只改名并去掉 `Rect` 参数。
- **Picker**：删 `pending_commit` / `take_commit`，`apply` 只留 PREV / NEXT / DAY，OK 与 CANCEL 作为普通 Tap 到页面，写记录仍只发生在页面。
- **不变**：没有宏，没有新抽象层；38 行黄金图与两条 `Planner` 指纹未重录；`list` 与 `lighting` 仍留在 `PageBody` 外。

### 实测（2026-12-03）

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**733 passed**，0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：**58 passed**（`module_boundaries` **44**、`page_table` **4**、其余 10） |
| 格式 / lint | `cargo fmt --check`（根与 `apps/iot`）无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变 |
| 镜像 | S3 **1,962,544 / 6,291,456 B**（31.19%）；C6 **1,764,688 / 6,291,456 B**（28.05%） |
| S3 主栈 | `_stack_end_cpu0 0x3fcd2fd8`、`_stack_start_cpu0 0x3fce9710` = **91,960 B**，扣掉 57,344 B 底座余 **34,616 B**；串口 `stack peak 38152 B of 91960 B` |
| 烧录 | S3 `/dev/cu.usbmodem1442301`（watchdog reset，`iot:flash-s3`）与 C6 `/dev/cu.usbmodem14201`（`espflash write-bin` 写 merged.bin 到 `0x0`，hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |

## 页面只留一个 trait：`PageBody` 并入 `LocalPage`（2026-12-03）

- **问题**：`PageBody` 与 `LocalPage` 各写页面的一半：`view`/`publish`/`controllers`/`on_action`/`on_tick`/`on_enter`/`on_leave` 在 body，`on_input`/`frame`/`remeasure`/`descriptor` 在宿主。八个滚动页因此要写两个 `impl`（`impl Service` 还是空的），`on_tick` 与 `tick` 同名不同义；`ScrollPage::tick` 只转 `body.tick`，上一轮把 `Scroll::tick` 从页面拿走后，八个宿主页的滑行再也没推进（`text`/`list` 自持宿主不受影响）。
- **规则**：`LocalPage: Service` 吸收 `PageBody`，`view` 是唯一必填项；`publish`/`controllers`/`on_action`/`handle_event`/`on_tick`/`on_enter`/`on_leave`/`on_input`/`on_target`/`frame`/`remeasure`/`descriptor`/`tick` 全部有默认。`controllers` 与 `handle_event` 带 `where Self: Sized`，`&dyn LocalPage` 仍可做输入表。滚动页写成 `impl Service` + `impl LocalPage` 的具体页，`ScrollPage<B, N>` 只写滚动那半：七个转发，加 `on_input`/`on_target`（`gesture::claim` → `Scroll::feed` → `handle_event`）、`frame`、`remeasure`、`descriptor`（`scrolling`）、`tick`（先 `scroll.tick`，再控制器，再 `on_tick`）；`on_leave` 归零滚动、重置控制器后转给页面。`impl Service for ScrollPage` 把 `apply` 转给 body，不再空实现。
- **页面**：`planner` 先迁，其余七个滚动页同形；`widgets` 的动画从 `tick` 改到 `on_tick`，不再自己推控制器；`text`/`list`/`network`/`audio` 仍自持输入，只补 `impl Service`。
- **边界**：`module_boundaries` 的 `PageBody` 识别改为 `LocalPage`；`a_page_reads_no_raw_event` 与「盒子随意图到达」跳过自己实现 `on_input`/`on_target` 的页面；`the_gesture_order_is_written_once` 仍要求 `services/mod.rs` 恰好一次 `gesture::claim(`。
- **测试**：`planner` 新增 `a_fling_advances_on_the_page_clock`（`fling` → `tick(16)` → `offset > 0`）。
- **不变**：没有新 trait、没有宏、没有新依赖；38 行黄金图与两条 `Planner` 指纹未重录。

### 实测（2026-12-03）

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-app --lib --no-default-features --features host`：**734 passed**，0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：**58 passed**（`module_boundaries` **44**、`page_table` **4**、其余 10） |
| 格式 / lint | `cargo fmt --check`（根与 `apps/iot`）无输出；`cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` 通过 |
| 目标检查 | `moon run iot:check-host` / `check-c6` / `check-s3` 全部通过 |
| 黄金图 | 未重录：38 行像素与两条 `Planner` 指纹不变（快照文件不在改动内，黄金测试通过） |
| 镜像 | S3 **1,963,584 / 6,291,456 B**（31.21%）；C6 **1,766,800 / 6,291,456 B**（28.08%） |
| S3 主栈 | `_stack_end_cpu0 0x3fcd2fd8`、`_stack_start_cpu0 0x3fce9710` = **91,960 B**，扣掉 57,344 B 底座余 **34,616 B**；串口 `stack peak 38152 B of 91960 B` |
| 烧录 | S3 `/dev/cu.usbmodem1442301`（watchdog reset，`iot:flash-s3`）与 C6 `/dev/cu.usbmodem14201`（`espflash write-bin` 写 merged.bin 到 `0x0`，hard reset）各烧一次；两边串口都印 `this boot is healthy`，启动页 S3 `Menu`、C6 `Headless` |
