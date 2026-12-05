+++
title = "高级组件与 Feed"
description = "组件与页面的分层、手势归属、滚动与 Feed、被否抽象。"
weight = 70
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 高级组件与 Feed

`docs/content/development/iot/widgets.md` 的组件清单全部落地，外加 `Feed`（列表 + 下拉刷新 + 上拉加载）。本文只记当前结构、会静默失败的陷阱与被否抽象；每轮改动的大小归 `git log`。

> 矢量字模已整体移除，字号只剩 12 / 24 px 点阵（`ui12.bin` 整倍放大）。`vector.bin`、`iot-tool outline` 都是历史。

## 分层

通用机制回 `iot-core`，页面与功能知识回各自模块。

- **`services/` 只有两种模块**：Page（`impl LocalPage`：版式、组件填充、手势翻译）与 Service（`impl Service`：业务）。两者互不调用，跨页只走 `BusinessIntent`；分派只写 `services/mod.rs`；`apply` 不碰版式，盒子在 `remeasure` 里量。
- **页面只做四件事**：版式（`root` 返回值树）、组件填充、事件翻译、业务处理。
- **共享组件自己声明** tag、角色、盒子与 painter；角色到几何的换算（`row_at` / `day_at` / `star_at` / `column_at` / `key_at` / `cell_at`）留在组件文件里。`services/gesture.rs` 只剩命中链遍历和一张 `role -> fn` 清单。
- **页面私有的画布**（`attitude` 罗盘、`network` 视图、`list` 列表）仍可 `paint`，但没有角色，不进共享词汇表。
- `shared/` 是九个桶；`shared/ui` 不许反向依赖 `shared/snapshot`。

边界测试（`iot-tool` 的 `module_boundaries`）钉住这些：`a_page_does_not_wire_a_component_by_hand`（`services/**` 除 `gesture.rs` 外不得出现 `role::` 或 `.interact(`）、`a_page_reads_no_raw_event`、`the_gesture_order_is_written_once`（`services/mod.rs` 的 `gesture::claim(` 恰好一次）。

## 页面唯一 trait：`LocalPage`

`LocalPage: Service` 的 `root` 是唯一必填项；`view` 有默认实现（`PageContext` → `focus` → `root`），`publish` / `controllers` / `on_action` / `handle_event` / `on_tick` / `on_enter` / `on_leave` / `on_input` / `on_target` / `frame` / `remeasure` / `descriptor` / `tick` 也全有默认。

- 页面的事件入口只剩 `on_action(tag, value, state) -> Option<BusinessIntent>`。`handle_event` 先问 `controllers()`，任一 `Handled` 即止；没被认领的 `Tap` 才到 `on_action`，其余手势到页面即止。
- `controllers()` 与 `handle_event` 带 `where Self: Sized`，`&dyn LocalPage` 仍可做输入表。
- 滚动页写成 `impl Service` + `impl LocalPage`，`ScrollPage<B, N>` 只写滚动那半：转发 `root` / `view` / `focus` / `publish` / `controllers` / `on_action` / `on_tick` / `on_enter` / `on_leave`，加 `on_input` / `on_target`（`gesture::claim` → `Scroll::feed` → 页面 `on_target` → `handle_event`）、`frame`、`remeasure`、`descriptor`（`scrolling`）、`tick`（先 `scroll.tick`，再控制器，再 `on_tick`）。
- `on_leave` 默认 `controllers().reset()`；`ScrollPage` 先归零滚动、重置控制器，再转给页面。

## 声明层是值树

页面以前靠闭包嵌套：`page::body(ui, |ui| { ... ui.row(style, |ui| { ... }) })`。加一层包装、一个条件或一次循环，就得挪闭包边界；`if` 里要提前 `return` 时，返回值只能穿过闭包；兄弟多了就出现 `ui.row(... |ui| { for .. { ui.add(..) } })` 与值类型混写。Flutter / SwiftUI 的源码读起来是树，这里读起来是调用栈，差别不在语法糖，而在“结构是否可被外层组合”。

现在 `Widget` 仍是单个节点的接口，组合交给 `core::ui::widget` 旁的 `Children`：

| 写法 | 含义 | 实现 |
| --- | --- | --- |
| `W: Widget` | 一个子节点 | blanket `impl<W: Widget> Children for W` |
| 元组 / `()` | 兄弟 / 空 | 最多 24 个（`data` 页最长） |
| `Option<W>` | 无 `else` 的 `if` | 不取分支就不声明 |
| `Either<A, B>` | `if`/`else`、两臂 `match` | `Either::new(cond, left, right)` |
| `Each<I, F>` | `for` | `I: IntoIterator`，闭包返回 `Children` |

容器 `Column` / `Row` / `Stack` / `Wrap` / `ScrollView` 与叶子 `Text` / `Node` / `Spacer` 只把参数转给原有的 `ui.column` / `ui.row` / ...；**节点数与闭包写法逐项相等**。闭包 API 没删，它是引擎；页面层不再直接用它。

值树故意不做的：**没有 key**（每帧重建，状态在快照 / 页面记录 / Controller，节点身份不承担状态）；**没有 `Visibility`**（`Option` 让子树根本不进声明，节点按屏幕内容算）；**没有 Environment / InheritedWidget**（`Theme` 与快照显式传）；**没有懒列表**（`Each` 只用于固定或预算内的行，长列表仍是 Cell）。这些不是暂缺，是面板预算与“每帧纯声明”的直接结果。

迁移只改了声明层。页面骨架收成 `Body` / `Title` / `Caption` / `Section` / `Scroller` / `Scaffold`，`Section` 实现 `Children` 而不是 `Widget`，与 blanket impl 不重叠。`Either::new` 直接收两臂，`Left`/`Right` 各自保留类型。

**读数行与自绘叶子也是值**。格式化函数（`format_u16` / `format_i32` / `format_tenths` / `format_pair` …）返回拥有型的 `Fmt<N>`（`Deref<Target = [u8]>` + `AsRef<[u8]>`），调用点不再准备栈缓冲，读数行写成 `Row::new(page::FIELD, (Text::new(label, page::RUN), Text::new(value, page::RUN)))`。`page::FIELD` 是 84 px 定宽（14 个 ASCII 格）+ `between()`，`page::RUN` 是 `nowrap`，值槽 `page::VALUE` 是 66 px（11 格）右对齐，所以数字位数变化不会让列宽跳动。自绘叶子用 `Paint<F>`（`Fn(&mut Canvas, Rect, Screen) + 'static`）作为值，`page::band` 返回它，替代了原来把 `Ui` 塞进闭包的 `Mount`。

`Mount` 已删除：它只服务「必须拿到 `Ui`」的片段，而这些片段现在都能写成 `Widget` / `Children` 值（读数行、`Either::new`、`Paint`、`Each`）。`page::typing` 也随之删除，聚焦态直接写成 `Either::new(focus, (field, keyboard::Keyboard::new(text)), rest)`。

节点预算因此从 64 抬到 `MAX_NODES = 128`：一行读数从 1 个 `Mount` 节点变成 `Row` + 两个 `Text`，Attitude 页的 33 行仍在一页之内。`Ui` 由 `Ui::boxed_with_height` 堆分配，节点数翻倍只动堆（23,928 B，约 23.4 KiB），不占主栈。页面构造时的那次测量也一样：节点翻倍后 `Ui::headless` 留在栈上会让 S3 启动即 panic（`esp-rtos` 任务栈溢出），所以它同样堆分配（`Ui::boxed_headless`）。

### 页面作者接口：`root` + `PageContext`

`LocalPage` 现在只要求 `root(&PageContext<'_>) -> impl Children`：页面直接返回值树，`PageDescriptor` 仍存 `view` 函数指针，默认实现先 `PageContext::capture` 读一次画布（`ground` 与相机帧指纹），把 `LocalPage::focus` 交给 `Ui::focus`，再 `root(&ctx).build(ui)`。`PageContext` 收 `snapshot` / `screen` / `ground` / `frame`，页面不必为了 `ui.screen()` 或 `canvas.ground()` 借 `Ui`；`focus` 默认 `0`，`widgets` / `extended` 覆盖它。20 个页面已全部改成 `root`，`ui.add(` 不再出现在页面里；`ScrollPage` 只转发 `root` / `focus` / `view`。

`Style` 同时补了 `width_len` / `height_len` / `size_len` / `min_width_len` / `max_width_len` / `basis_len`，收 `Length`（`Px` / `Percent` / `Dp` / `Rem`），与像素 setter 同义。

尺寸从 `panel::{LINE, GLYPH, TOUCH_MIN}` 派生，并在常量旁用 `const assert!` 钉住当前面板的结果：`FIELD_W = 14 * GLYPH = 84`、`VALUE_W = 11 * GLYPH = 66`、菜单 `BUTTON_W = (CONTENT_W - 2 * GAP) / 3 = 98`、表盘 `DIAL = 8 * LINE = 96`、灯效行宽 `CONTENT_W = page::CONTENT_W = 306`（标签与值槽各 `6 * GLYPH = 36`，滑杆 `222`）；对话框 `CARD_W = PANEL_COLUMNS * 3 / 4 = 240`、抽屉 `WIDTH = PANEL_COLUMNS * 11 / 16 = 220`、取色方块 `11 * LINE = 132`、滚轮 `56 × 132`、日期选择头 `32`、头像 `24`、评分格 `44`、网络对话框 `256 × 118`、Text 页头 `13` 也一并派生。触摸目标补齐到 `TOUCH_MIN = 44`：`Switch` / `Checkbox` / `Radio` 用 44×44 命中区包住原视觉尺寸，`Slider` 高 44，`TreeView` 行高 44，键盘键高 44，`Accordion` 头 44，日历单元格高 44，`Wheel` 最小行高 44；灯效页因此改成 `ScrollPage<LightingBody, 1>`，44 px 的滑杆行仍可滚动。测试直接断言交互节点矩形，黄金指纹随像素变化重录。

## 手势归属

节点自己带交互角色：core 的 `Style::interact(role, a, b)` 存 `Interaction { role, a, b }`，`Layout::path(x, y)` 按 `(z_index, 声明序)` 从最上层往下给命中链，`Layout::by_tag(tag)` 供持有中的手指取回落点。app 的角色常量集中在 `shared/ui/foundation/role.rs`，含义只在 `services/gesture.rs::claim` 一处解开。

- 沿 `path` 取第一个带 tag 的命中，按角色换成 `Tap` 的 `value`，或把盒子与坐标写进 `Wheel` / `WheelEnd` / `Point`；无 tag 的高 z 背板让 `claim` 直接答 `None`。`role == 0` 的非零 tag 是普通 `Tap`。
- `Pointers` 把每根手指绑到落点 tag；`Services::on_input` 先读 `Pointers::tag`，`Target::with_held` 让后续事件回到同一控件。
- **浮层按 z 序**：`Style::z_index(u8)` + `Hit.z_index`；`Layout::hit` 取 `(z_index, 声明序)` 最大的命中。`overlay::State` 统一 trigger / dismiss tag、open、anchor：触发控件的 `rect.bottom()` 直接成为锚点，`dismiss` 只在 `open` 时认领。
- **背板必须挡住下面的滚动区**：`Layout::blocked(x, y)` 回答「最高命中是不是背板」，`Scroll::feed` / `sample` 在背板下既不记按下、也不认领拖动。否则日期对话框的 OK 会被下面页面的滚动区抢成拖动。
- **停下滑行的那一手按在哪个 tag 上就点哪个**：点击读按下帧与按下点，不是滑过手指的那一行；只有收到 `Drag` 才失去点击资格。
- **控制器**：`Controller`（`handle_event` / `tick` / `reset`）持有手指 + 自己的视图状态，不读 `DeviceState`、不拿页面记录。`PagerState` / `CarouselState` / `ReorderState` / `keyboard::Field` / `slider::SliderState` / `keypad::KeypadState` / `swipe_action::Reveal` 都实现它。放哪按「需要知道什么」判：几何 + 一个视图值进 Widget / Cell，手指 + 局部状态进 Controller，读写页面记录或组合控件进页面。**判据补名字，不补抽象**：值树只用 `Children` 统一，不引入注册表或宏。

## 滚动与 Feed

- **一只手指一条拖动槽**。`Scroll<N>` 的 `drag` 是 `[Option<Drag>; MAX_LEASES]`：`claim` 只拒绝「这根手指已有区」或「这个区已有手指」，`release` 按手指找到自己的槽；一区被按住后就归它的手指，另一根可以同时拖另一区。`text` 页因此迁到 `Scroll<TEXT_AREAS>`，不再自持手势。
- `Scroll` 只有一个入口 `feed(op, layout, claimed) -> Option<GestureIntent>`：盒子已认领的手指（`owns(id)`）先归盒子，否则页面来源的 `claimed` 优先，再落到盒子按 tag 与区域自取。页面 `on_input` 固定两段式：先 `gesture::claim`，再 `scroll.feed`。
- 滑行中的按下先 `stop(id)` 并记住这只手：手指没再移动时，抬手仍按按下帧的坐标当点击；收到 `Drag` 后这一指只算滚动。
- **`Feed` 把原始输入收进 `feed::Host`**：滚动、refresh/more 两个 latch、`Drag`/`Finger`、`Reveal`、选中与边缘假工作都在一个记录里。`Host::consume(&InputIntent) -> Option<Event>`、`Host::tick -> Option<Event>`；页面只把 `Event`（`Select` / `Delete` / `Edge`）翻译成数据变更，不再 `match GestureEvent`、不再拿坐标。行内容仍由页面给（`Source`）。
- 下拉 `PULL_MIN = 28 px`，上拉 `LOAD_AHEAD = 24 px`，页脚 `FOOTER_H = 26` 始终算在内容里，`More::End` 之后不再请求。同一次行数只问一次。

## 会静默失败的陷阱

- **canvas 槽没有 tag，点击会被当成拖动**：按下点 `tag_at` 得 0，`Scroller::apply(Press)` 把这次手势认领成拖动，抬手时 `dragging()` 为真，页面 Tap 分支整段跳过。带 tag 的按钮正常，所以只有自绘槽里的行、柱、盘、格全点不动。测试必须发 `Press` 再发 `Tap`，只发 `Tap` 测不出这条路径。
- **根节点上的 `absolute` 子节点量不到尺寸**：flex / wrap / scroll 只排 in-flow 子节点，出流子节点从没被 `layout_node` 量过，`paint_rect` 得到 `0×0`；`stack` 是唯一会摆它们的地方。`place_absolute` 让四种流都摆出流子节点。
- **滚动体 `grow(1) + basis(0)` 会量出 0 宽**，标签被裁成空；滚动体与 `Tabs` / `Segmented` / `Stepper` / `NavigationBar` / `FilterChips` 的行都要 `stretch`。
- **拖动后的抬手仍是一枚 `Tap`**：表格行、键格、卡片会在拖动结束时各选一个。页面 Tap 分支先问 `Scroller::dragging()`。
- **`Dialog` 包在 `ui.stack(grow(1).basis(0))` 里会让滚动区拿到 0 高**：stack 不是 flex，in-flow 的 `Scroller` 行不会拉伸。让 scroller 留在正常流里，Dialog 作为同级 `absolute` 盖上去。
- **多实例控件不能共用模块级 `TAG`**：持有中的手指分不清是哪一只；tag 由调用方传入。
- **滚动页必须让 `ScrollPage::tick` 先 `scroll.tick`**，否则八个宿主页的滑行不再推进。
- **滚动页自己翻译手势时必须走 `on_target`**：`ScrollPage::on_target` 先把 `feed` 的账记完，再问 `body.on_target`；只实现 `on_input` 的 body（Lighting）因此能收到 Press / Drag / Tap。被盒子吞掉的抬手不交给页面，页面自己认领的 Tap 与滑杆抬手仍到页面。
- **滚动页的行宽用 `page::CONTENT_W`，不是 `PANEL_COLUMNS - MARGIN`**：滚动区右边还有 2 px 滑轨 + 2 px gap，按面板算出的 310 宽会让右对齐的值被裁掉 4 px；灯效行用 `LABEL_W + SLIDER_W + VALUE_W + 2 * GAP == CONTENT_W` 的 `const assert!` 钉在 306。
- **滑杆抬手别把值弹回起点**：识别器给 `Tap` 的坐标是按下点，滑过的滑杆要记「这一指已经滑过」，抬手只清 grip。
- **`Ui::custom_state` 的 painter 每帧最多 10 个小 `Box`**（`PAINTS = 10`），超了就撞断言。

## 旁值何时合法

两轮都在处理「一束值该不该打包」，判据先定死，缺一条就是「参数们」换了名字：

1. 有唯一所有者，且只有一处构造；
2. 字段由它所跨的那条边界先验确定，不是某次调用凑出来的；
3. 生存期长于一次签名——跨任务、跨帧，或过界之后还得在；
4. 内容来自接收方或所有者，不是调用方当场才有的东西；
5. 名字是领域名词，不是 `Args` / `Params` / `Frame` 这类容器名；
6. 真的减少依赖，或跨过签名本身跨不过的边界；
7. 不含「可选、很少用」的字段。

出处一致：Fowler 的 *Data Clump* 与 *Flag Argument*、J2EE 的 Context Object、Go `context` 的三条用法、ISP。clippy 的 `too_many_arguments` 门槛是 7，所以「参数太多」本身不构成理由。

- **合法的旁值**：`Wiring`、`Io`、`NetCtx`、`ScreenContext`、`BootFacts`。`BootFacts` 是安全模式两条会话共用、开机后四项不变的事实；`heap_free` 保持 `fn() -> usize`，因为开机拿到哪个堆要等 `run` 才知道。两条栅栏：`context_types_live_only_at_boundaries`（`Ctx` / `Context` 结尾的类型必须恰好是 `NetCtx` 与 `ScreenContext`）、`a_bundle_is_built_where_it_is_owned`（五个旁值只在所有者文件与入口构造）。
- **被否的打包**：`Frame { bus, capture, network, dropped, readiness }`——五个字段没有共同概念，只因为 `run_loop` 一起用就被打包，签名不再说明它读什么。现在 `run_loop` 收七个具名参数，正好卡在 clippy 门槛内。`scan(ring, dropped)`、`hold(deadline, pause)`、`(mac, aps)` 同理不打包。
- **不是 clump 的单个值**：`secured: bool`、`Report.station: bool`；改它要动驱动契约，收益为零。MAC newtype 也不做：`embassy-net` / `smoltcp` 已经是 `EthernetAddress([u8; 6])`。

## 多语言 catalog

`shared/i18n/msg.rs` 只留 `Msg` 枚举、`ALL`（`cfg(test)`）与按 `Lang` 分发；每种语言一个文件（`en.rs` / `zh_hans.rs` / `zh_hant.rs`），加语言 = 新增文件 + 一行分发 + 菜单一个 chip。`Msg::ALL` 由 `messages!` 宏从同一份清单生成，避免第二份清单漂移。页面在 `root` / `declare` 顶部取一次 `lang`，静态词走局部 `let t = move |msg: Msg| msg.bytes(lang);`；`format_*`、`const fn` 与 helper 仍显式收 `lang`，语言不从环境里猜。

仍手工拼接、不进 `Msg` 的是带参数的网路线：`AP <name>`、`PASS <psk>`、`JOINING <name>`、`<verb> "<ssid>"?`。静态前缀与动词已进 catalog，名字与引号仍按字节拼；参数化模板等需求增长再做。phase 状态码、键盘图例、`SHOW` / `HIDE`、`OPEN` 标记与 header 的 `AP` / `PSK` / `IP` / `ST ` 保持 ASCII。

## 被否的抽象

- **`Control` 表 / 常驻组件注册表**：要求组件持状态、页面交出 `&mut` 分片，而现在的组件都是无状态声明 + 页面持有记录；改成注册表会把 `Ui` 生命周期、`&mut` 拆分和 8 格 painter 侧表一起翻新，收益只是省掉每页一个 `match`。安全网是每页一份显式 `tags()` 清单测试。
- **`Ui::env`**（`lang` / `theme` 放进声明上下文）：局部 `t` 已收掉静态词，再省只剩 `format_*` 的 `lang`；收益只是少传一个参数，而 `Ui` 已占 13,048 / 13,312 B。
- **`ROUTES` / `DESCRIPTORS` 表**：`route()` 是 `const fn`，`path()` / `from_path()` 也靠它 const 求值，表化后两者都得挪到运行期；服务是拥有所有权的值，`get` / `service_mut` 也查不了表。
- **`PageSnapshot` 枚举化**：每帧只发布一页，枚举化换个名字而已，等真有第二处消费者再说。
- **把滚动宿主搬进 `Services`**：已回退。滚动区属于页面版式，区名、`scroll` 声明与 `error` 都只写在页面 `view` 里；宿主进运行时后每页都要向 `Services` 借 `&mut Scroller`，`bind` / `publish` 各多一段生命周期，换来的只是「框架认识偏移」。

## 当前实测

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-core` 592 + 10 doc；`cargo test -p iot-app --lib --no-default-features --features host` 748，0 failed |
| 工具测试 | `cargo test -p iot-tool --no-default-features`：58 passed（`module_boundaries` 44） |
| 黄金图 | 38 行像素与两条 `Planner` 指纹已重录；`menu` 两行随第五个语言 chip 重录 |
| 镜像 | S3 2,018,224 / 6,291,456 B（32.08%）；C6 1,817,200 / 6,291,456 B（28.88%） |
| S3 主栈 | 串口 `main stack 85,880 B`；第二核 `core 1 peak 2,912 B of 12,288 B` |
| 烧录 | S3 与 C6 各烧一次，两边都印 `this boot is healthy`；启动页 S3 `Menu`、C6 `Headless` |
