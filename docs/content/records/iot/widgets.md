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
- **提示条与跑马灯不进 `animating()` 就永远不动**：`FrameSnapshot::animating()` 只认滚动、spinner、autoplay 与 picker；`ToastHost` 的到期和 `Marquee` 的位移都靠 `tick`，页面不把 `toast.open` / `widgets.marquee` 报进去，帧循环弹出后就睡死。
- **`Toast` 的 `bottom` 相对根内容区，不是面板整高**：根节点已经是 `CONTENT_BOTTOM`（228），再减 `FOOTER_ROWS` 会把提示抬高一整条页脚；`bottom = MARGIN` 才落在页脚上沿的留白里（实测底边 218）。
- **自绘叶子只能收 `'static` 数据**：`paint` / `Ui::custom` 的 painter 比 widget 活得久，`Marquee` / `Sparkline` 的构造函数可泛型，但 `impl Widget` 只对 `'static` 成立；借用数据要走 `ui.text` 的声明节点，不是 painter。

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

## 首轮烧板后的三个回修

三个现象都不是布局算错，而是「像素从哪来」：

- **提示条跟着滚动跑**：滚动快路径 `scroll_blit` 搬的是整个视口矩形，`Toast` 是绝对定位的浮层、画在视口下沿，于是它的像素也被一起搬走；`scroll_damage` 只报新露出的行与滑轨，没人重画它。修法是把上一帧 `layout.rect(toast.tag)` 的矩形按位移向上扩 `|delta|` 加进 `repaint` 与 `ship`，`draw_all` 依树序把浮层和它下面的内容重画。前提是板子每帧给 `ScreenTarget.ground` 一个颜色（`bsp-esp` 先 `fill_pixels`），`Canvas::clear` 才真能把残留抹成底色；host 测试也必须给 ground，否则这条测不出来。
- **骨架屏看着缺一半**：占位块高 `TOUCH * 2`（88 px），三条 6 px 灰条合计 24 px，下面 64 px 空着。改成条高 12 px、间距 4 px，三条正好 44 px，块高收成 `page::TOUCH`；`skeleton.rs` 的 `const` 断言把 `3 * BAR + 2 * GAP == TOUCH_MIN` 钉死。
- **跑马灯不动**：示例文案量出来没超过 `CONTENT_W`（306 px），painter 走 `width <= rect.w` 分支直接静态画完；而且它按 UTF-8 **字节**迭代，真溢出时中文会被拆成乱码。改成 `font::Chars` 按 `char` 推进，三种语言的样本都加长到确定溢出（`the_marquee_sample_is_wider_than_its_box_in_every_language` 钉住），盒子抬到 `page::TOUCH` 并垂直居中，点按目标从 14 px 变成 44 px；默认就在走，点一下暂停。

代价：跑马灯常走让 `Widgets` 页的 `animating()` 常真，而 `settled()` 只抹滚动偏移，于是这一页滚动时 `shift()` 不成立，退回整页 diff 重绘。画廊页本来就要整页重画，接受；真嫌贵再谈把位移挪出 `settled()` 比较，但那会让滚动中的跑马灯冻住。

## 第二轮：滑行行与提示条

- **`SwipeRow` 露出后中间一条黑**：`SwipeAction::draw` 把内容画在 `Rect::new(rect.x - shift, rect.y, rect.w - shift, rect.h)`——x 左移了 `shift`，宽度又减了 `shift`，内容只盖到 `right - 2*shift`，而动作带从 `right - shift` 开始，中间空出 `shift`（最大 72 px）。行在 `reveal > 0` 时是选中态，`ListTile` 铺了 `selection` 灰底，这块裸底就显成黑块。修法是宽度保持 `rect.w`、只左移 x，裁剪仍交给 `push_clip(rect.w - shift)`。
- **同一处的文字不跟着走**：`ListTile` 的标题/副标题和 `Slot::Text/Mark` 用 `left.max(0)`，滑到负坐标会被钉在 x=0（左边缘留半截字）。`Canvas::draw_text_at` 的 `left` 改 `isize` 并加 `draw_text_signed`，这几处改用它，内容才能滑出盒子。
- **Toast 配色**：Info 用 `muted` 灰纸 + 黑字、Warn 用 `accent_pressed` 深蓝纸 + 黑字，调色板里又没有绿/琥珀，四个 tone 只能借蓝和灰。改成 `surface` 纸 + `foreground` 文字，1 px 描边与动作字取 tone 色；`Theme` 补 `success` / `warning`（暗色 `5FD07A` / `F0B450`，亮色 Solarized `859900` / `B58900`）。

两条像素测试钉住：选中态 `REVEAL_MAX` 时动作带左侧无纯 ground 像素；未选中时可见区无残留字形。Toast 的测试钉住四态共用 `surface` 纸且描边四色互异。

## 第三轮：树、键盘、幻影滚动与换行

- **树不展开**：`TREE` 是 6 行常量、`TreeDemo.open` 写死，tap 只写 `view.tree`，`TreeView` 永远按 6 行画。`RecordsSnapshot` 加 `open: u8` 位图（默认 `0b1001`），`TREE` 加 `parent`；页面按位图压紧可见行，`TreeView::count(n)` 同时收高度、命中与绘制；`on_action` 在可见索引与原始索引之间映射，分支 tap 切换并选中自己，叶子只选中。
- **键盘最后一行被切**：聚焦分支是 `Title + field + keyboard` 顺排，8 + 24 + 1 + 44 + 1 + 176 = 254 > 220。`Keyboard` 加 `.docked()`（`absolute().left(0).bottom(0)`），`Title` 移进非聚焦分支；field 底 52 正好压住键盘顶 52，键盘底 228。
- **聚焦后幻影滚动、画面错位**：聚焦帧不声明 `Scroller`，`remeasure_at(None)` 直接 return，留下上一帧画廊矩形；键盘上的拖动被旧区域认领，`scroll_blit` 搬错像素。`remeasure_at(None)` 现在清空 `id/rect/content/viewport` 与该槽的 `velocity/held/bar_ms`，保留 `offset`；`moving()` 跳过无名区域，避免清空后被当成越界回弹。
- **Data 左滑后的灰带**：`SwipeRow` 在 `reveal > 0` 时被标成选中，`ListTile` 把整条可见带铺上 `selection`；第二批文字滑出后只剩灰条。去掉 `.selected(w.reveal > 0)`：选中只表示被挑选，不表示被拉开。
- **Records 换行死区**：列表是单节点、`resolve` 对任何 Drag 都返回 `Drag`；标签侧按下没被认领，拖动却被列表吞掉，`ReorderState` 又没 holding，滚动拿不到。`ReorderableList` 改成 stack：绘制体带 `TAG`、`Percent(100)` 填满，右侧 44 px 手柄是独立绝对节点（`Slot::ReorderHandle = 601` + `role::HANDLE`）；`ReorderState` 只认 `HANDLE_TAG`，标签侧拖动落回滚动，手柄拖动靠运行时租约跟手。

测试钉住：折叠后高度 6×44 → 4×44、可见行映射与叶子只选中；聚焦帧 field 底 == 键盘顶、键盘底 == 228、`area().id` 为空且键盘拖动不改 offset；`remeasure_at(None)` 清矩形保留 offset；左滑 72 px 后行左侧像素等于页面 ground；列表在屏内时标签侧拖动滚动、手柄拖动照旧换位。黄金 40 行未变（树默认两分支展开、Data 默认 `reveal = 0`）。

## 第四轮：拼音输入与文本选择

- **拼音表是生成物，不是运行时词库**：`iot-tool pinyin --from kMandarin.txt [--freq kHanyuPinlu.txt]` 把 `mozillazg/pinyin-data` 的读音与 `ui12.bdf` 的 CJK 覆盖取交集，去声调、`ü→v`，按音节分组；频率表只用来把常用字排在稀有字前面。产物 `assets/pinyin.bin` 是 `VLP1` 头 + 406 组 × 10 B + 14,530 × 2 B = 33,132 B，随固件编译进 rodata，不占栈。
- **查找是前缀而不是 T9**：`shared/intent/ime` 先扫完全匹配的音节，再扫以输入为前缀的音节；每页 5 个候选，`>` 翻页，单字提交。候选条顶替输入框，键盘仍 docked 在底部；空前缀不显示候选。
- **选择用 UTF-8 字节锚点 + 焦点**：`keyboard::Text` 存 `Selection { anchor, focus }`，范围取两者较小/较大；长按全选，拖动改焦点，按下收起；`offset_at` 按字模 advance 把 x 换成字符边界，不会切在 UTF-8 中间。动作条两行三列（复制 / 剪切 / 粘贴 / 全选 / 取消），剪贴板空时粘贴 `DISABLED`。
- **剪贴板只在 RAM**：`DeviceState.clipboard` 32 B，`Clipboard` 的 `Debug` 只印长度；写入走 `BusinessIntent::Clipboard(ClipboardIntent::Copy { bytes, len })` 到 Settings，页面从 `FrameSnapshot.clipboard` 读可用性。跨页粘贴因此是设备级，不是页面级。
- **绝对子节点会塌**：候选条最初和键盘都 `absolute()`，`Body` 没有流内子节点，键盘矩形变成 0×0，后续点击全部落空。候选条改成流内（正好接输入框的槽），键盘保持 `docked()`。
- **无 tag 的高 z 包装会挡住命中**：候选条外层行带 `z_index(20)` 却没有 tag，`claim` 沿 `Target::path` 先遇到它就答 `None`，里面的候选格永远收不到点击。去掉包装层 z；它本来就不和键盘重叠。
- **IME 首击必须开始组合**：`edit` 若用 `composing()` 作条件，第一次字母会直接写进文本。条件只留 `letter(face)`（它自己检查 `ime` 与字母层）。
- **退格按字符**：旧实现 `len -= 1` 会把 CJK 截成半个 UTF-8；`pop_char` 现在回退到上一个起始字节。
- **控制器要认自己的盒子**：`Field<N>` 存页面给的 tag，`Press` / `Drag` / `Hold` 只在 tag 匹配时处理；否则任意长按都会全选。

测试钉住：`zho` / `zhong` 的首个候选都是“中”，`shi` 能翻页且每个候选都在字模里；退格删掉整个“中”；反向选择仍取同一段；粘贴放不下时原样保留；剪贴板 32 B 截断且 `Debug` 不含正文；页面级 IME（点 `中/EN`、组合 `zho`、点第一个候选）与跨页粘贴。

## 第五轮：候选条、简繁切换与只读选择

- **一条候选轨而不是翻页**：候选条从 5 格 + `>` 改成单节点滑动：`CandidateStrip` 用 `paint` 画左侧组合字母与右侧窗口，`Style::slide()` 让滚动层把 Press/Drag 交出来；`role::CANDIDATE` 的 `a` 是窗口首格序号、`b` 是总数（不是像素，像素偏移会超 `u16`），点格按 `(x - rect.x - COMPOSE_W) / CELL + a` 换算。松手 `slide_end` 按 `CELL/2` 吸最近格，两端 clamp；本轮没有惯性。
- **VLP3**：`iot-tool pinyin --st/--ts` 读 OpenCC `STCharacters` / `TSCharacters`，每个音节存简/繁两条候选轨（只留字模覆盖的字，简轨排除繁体专用、繁轨排除简体专用，各自按词频排），外加单字映射表；文件 75,724 B（14,530 字 / 406 音节 / 11,912 + 12,212 候选 / 2,340 + 2,694 映射）。旧 VLP1/VLP2 的 `>` 页与 `Key::Page` 一起删除。
- **整框 1:1 转换**：长按 `中/EN` 只切当前中文输入的整个输入框；BMP 字符简繁都是 3 字节，UTF-8 长度不变，所以光标与选区偏移不重映射。多目标 OpenCC 条目取第一个目标；字模没有的目标丢弃。
- **长按选词，不是全选**：`Key` 的 `Hold` 带 x/y，`Text::select_word` 按 `word_at` 选手指下的词。两个手柄是输入框内未打 tag 的绝对子节点，`Text` 用 x 距离 ±12 px 判 grab；**先判左端会在短选区上抓错**（两端都在 12 px 内时），改成取更近的一端。grab 存逻辑 anchor/focus 的 `Side`，按下时先归一化 (start,end)，越过另一端不会跳。
- **只读选择共享同一套**：`SelectState`（选区 + grab + `select_word`）落在 `foundation/selection.rs`；`Text` 页按行用 `SelectableText` 画同一段的交集，句柄是滚动内容里的未打 tag 绝对叶子（随内容滚动），页面按 12 px 邻近判 grab。没有选区时 Press/Drag 仍交给 `Scroll`，有选区时拖动改焦点、滚动不动；点条外清空，点手柄后的抬起只松手不清。
- **剪贴板 192 B 是预算值**：`CLIP_BYTES` 从 32 加到 192（不是 256），因为 `Intent` 会随 `ClipboardIntent::Copy { bytes }` 进 intent ring；`a_capture_window_costs_one_slot_beside_the_ring` 要求 ring 的一槽小于音频 capture window。复制按 192 截断。`IntentBus::try_send` 返回 `Result<(), Full>`（零大小错误），避免 clippy 的 `result_large_err` 把 192 B 的 Err 当成问题。

测试钉住：滑动夹取与吸格、点绝对序号提交、简/繁各只出自己的字、整框转换后字节长度不变、长按选词、手柄越界交换、短选区最近端优先、跨行复制字节、选区增长时滚动不动、Copy / All / Cancel 三个动作。

## 第六轮：空候选槽、未聚焦长按与动作条

- **空槽画成豆腐块不是字库缺字**：`CandidateStrip::draw` 固定画 `WINDOW`（8）格，没填满的槽是 0，`char::from_u32(0)` 得到 NUL，字模回落到 `MISSING`（U+25A1）。`a` / `ang` / `de` 这类短音节最明显。现在只画 `min(count.saturating_sub(start), WINDOW)` 格；`count` 是整条轨的总数，`start` 是窗口首格，`start` 可能大于 `count`，所以先饱和减。
- **未聚焦字段只认 Tap**：普通 tag 的解析器原来只把 `Tap` 翻成意图，长按落在未聚焦字段上直接 `None`；`ScrollPage` 又把这次 Press 记成自己的（`owns` 只算拖动、滑动与停机，不算一次按下），长按随之被滚动层当 `Release` 吃掉。`gesture::resolve` 现在把普通 tag 的 `LongPress` 也翻成 `Hold`，`keyboard::Field` 在 `select_word` 前先置 `focused`：一次长按完成「聚焦 + 选词」。全仓只有它消费 `Hold`。
- **只读条在 Press 就自毁**：真实手势先 `Press` 再 `Tap`，`TextPage` 的 Press 分支无条件 `select.press(offset_at)`，把选区收成空；随后 Tap 的 `select.active()` 已经为假，`Copy` / `All` / `Cancel` 全不执行。现在用三个动作按钮的并集（含按钮间 3 px 缝）作为条带：Press / Drag 落在条上只记 `bar_press`，不碰选区也不滚内容；Tap 先判按钮动作，落在缝里保留选区，条外才按原逻辑清空或松手柄。`copy(&mut self)` 成功后清选区，只读页复制完条就收起。
- **条透明**：`CopyBar` / `SelectionBar` 是绝对定位、无底色的容器，`Outlined` / `Text` 按钮内部直接透出正文。两个容器都加 `theme.surface` 整条底，按钮几何不变。

测试钉住：短轨 / 整窗 / 轨尾 / 越过轨尾四种候选格数；普通 tag 的长按翻成 `Hold`；未聚焦字段长按后已聚焦且有选区；字段条真实 Press + Tap 复制；`Text` 页真实 Press + Tap 的 Copy / All / Cancel、复制后条消失、按钮缝保留选区、从条上拖动不改选区；条缝像素等于 `theme.surface` 的 RGB565。

## 第七轮：选区组件化、GLYPHS 整页可选与粘贴容量

- **选区交互收成 `SelectSession`**：`foundation/select.rs` 持有 `SelectState`、拖拽点、边缘计时与条带声明，页面只留 `doc` / `offset_at` / `point_of` / `line_px` 四个几何函数。`begin` / `select_word` / `press` / `track` / `drag` / `lift` / `select_all` / `selected` / `edge_step` 是唯一入口；`Handles` 从 Text 页移到 `widgets::SelectionHandles`，三处重复的 8 行复制收成 `intent::copy_intent`。`Widgets` / `Extended` 继续用 `keyboard::Text`，不重复实现。
- **GLYPHS 是一份文档**：18 行用 `\n` 连成 `GLYPH_DOC`，`GLYPH_BASES[i]` 是每行首字节（`sum(len + 1)`，末行后无换行），`SelectState` 原样工作；跨行选中的复制内容带换行，绘制时每行仍按自己的 `base` 与范围求交。`TextSnapshot.active`（0 段 / 1 行）让声明只给所属区域画选区与手柄；按到另一区先清旧选区再换 owner，同一时刻只有一个选区。
- **拖动到边缘自动滚**：`SelectSession::edge_step` 在距区域上下边 12 px 时每 48 ms 要一行；Text 页把目标偏移夹在 `[0, max]` 后按差量走 `Scroll::drag`，所以最后一行刚好停在 `max`，不会借 `bounce` 弹出去；随后把同一屏幕点重新映射成偏移，焦点跟着新行走。
- **粘贴按容量启用**：`Text::room_for` 用 `len - selected + clip` 判容量（选区算作已释放），`SelectionBar` 只在放得下时画 Paste；不可用的按钮 `tag = 0`，完全退出命中，避免灰字仍可点。`on_action` 里也再判一次，放不下整段拒绝，字段原样保留。

测试钉住：GLYPHS 长按选词并从整份文档取字节、跨行复制的 `b"Z\nabc"` 带换行、按到另一区清旧选区并换 owner、边缘停留 48 ms 滚一行且停在 `max` 不回弹、`room_for` 把选区算作容量、粘贴按钮随容量出现 / 消失、放不下的整段拒绝。

## 第八轮：按住即选、手柄取更近端与空字段粘贴

- **按住即选**：`TextPage` 在 `tick` 里为待定的按下累计 `LONG_PRESS_MS`；到点先 `Scroll::let_go`（丢掉 press / drag / halt、清 `held`，不甩不步），再切 owner 并对按下点 `begin` 选词，同一手势余下部分直接扩选。`DRAG_SLOP` 内的 `Drag` 不喂给滚动，内容不动；越过即放弃计时、按滚动处理。该手指的抬手 `Tap` / `LongPress` / `Swipe` 由 `live` 吸收，抬起不会在按下点重选或滚一屏；`on_leave` 一并清空。
- **手柄取更近端**：`handle_at` 量两端到各自绘制线段的距离（横向 12 px、纵向以线段上下各 8 px 对称），取更近的一端；短选区不再永远抓左端。
- **空字段长按出折叠光标**：`Text::select_word` 返回是否选中词；`Field` 的 `Hold` 选不到就落 `Text::caret_at`（折叠选区 + 光标）。`SelectionBar::new` 收 `copy` 与 `paste`，无字节时复制 / 剪切禁用且 `tag = 0`，粘贴仍按剪贴板与容量。

测试钉住：599 / 600 ms 的边界、按住后拖动只扩选不滚动、抬手被吸收（保留拖动后的范围、不甩）、先拖动仍滚动、短选区按近端、手柄上下 8 px 命中、空字段长按留光标且 Paste 在而 Copy / Cut 不在。

## 第九轮：粘贴前缀、手柄释放与选区中的滚动

- **粘贴按不动**：`room_for` 要求整段剪贴板放得下；从整段换行文本复制来的 192 B 剪贴板永远进不了 24 B 字段，Paste 被 `tag = 0` 摘掉。现在 `Text::fitting` 按 UTF-8 字符边界算最长可行前缀（选区算作已释放），`room_for = fitting > 0`，`paste` 插入该前缀；只要首字符放得下按钮就出现，整段再长也不会全拒。
- **拖手柄时手柄跳动 / 消失**：慢拖的释放是 `LongPress`，`TextPage` 落回 `begin` 重选手指下的词；快拖是 `Swipe`，落到 `scroll.feed` 步进 3 行并滑行。字段侧同理：`Hold` 重选词，`Swipe` 不被 `field::resolve` 认领而交给页面滚动。
- **选区在场时正文拖不动、松手还清选区**：`Press` 把任意按压当 `SelectSession::press(at, side)`（无手柄就塌成光标），`Drag` 只改焦点不喂滚动，`Tap` 无 grab 就 `clear`。现在 Press 只把两端手柄交给 `session`；正文按压先 `scroll.feed` 再布 `hold`；`Drag` 只有 `grab` 或开词的 `live` 手指才改边界，其余落回滚动；`Tap` 只有「没行程」的 `hold` 才清选区，滚过的保留。
- **搜索框按偏约 10 px**：字段按压从盒子左缘 + `FIELD_PAD` 起算，而搜索框的值在 `?` 标记 + 4 px 之后。`search_field::lead()` 统一行距、手柄基线与 `Field::lead` 的按压平移。
- **手柄释放只放手**：`LongPress` / `Swipe` / `Tap` 落在已 grab 的手柄上只 `lift`，保留拖动后的范围，也不喂滚动；字段 `Hold` 同样先看 `grab`。

测试钉住：超长剪贴板粘最长前缀、空剪贴板 / 零空间隐藏、选区释放空间与汉字三字节边界；正文拖动在有选区时仍滚 20 px 且保留；手柄慢放保留范围不滚动、快放不步进不滑行；原地轻点清选区、按住不动重选词；`field::resolve` 把 `Swipe` 认成 `Tap`；搜索框按住选中手指下的词。

## 第十轮：输入框的插入点

- **触摸移动不了插入点**：`keyboard::Text` 的 `cursor` 早已参与键入 / 退格 / 粘贴，但 `Field::handle_event` 的 `Press` / `Drag` 只在已有选区时接；没有选区时按在值上什么都不发生。
- **光标只是个文本字符**：`TextField` / `SearchField` 把 `|` 接在值末尾绘制，真实 `cursor` 不参与画面；在中间插入时仍画在末尾。

现在聚焦后按在值上即把插入点落到最近的 UTF-8 字符边界（`caret_bar = false`，`mode()` 仍是 `Typing`，键盘不收起），按下后拖动从落点扩出一段；有选区时按在端点 12 px 内仍抓手柄，按别处收成插入点、抬手回键盘。长按落在空字段或无词处仍留折叠光标并保住动作条（`caret_bar = true`）。光标改画在值行内，1 px × `panel::LINE`，由 `handle_x` 定位，不占字符宽度；多击循环回退插入点前刚打的字符（`pop_char`），不再砍字段末尾。

测试钉住：无选区按下后键入插入中间；选区中按在中间收成插入点、抬手回键盘后仍在原处插入；汉字中间只落在字符边界；无词长按仍 `Selecting`、抬手回 `Typing`；多击循环保留尾部；字段 Press→Drag 扩选；`Widgets` 的 1 px 光标画在 `FIELD_PAD + advance("ab")`，搜索框再加 `search_field::lead()`。

## 第十一轮：四层组件补齐

- **一个声明只有 10 个 painter 槽**：`PAINTS = 10`，每个 `paint` 叶子占一格，超出即 `declare.rs` 的 `debug_assert`。把折线、面积、扇区、波形、频谱、罗盘、信号、电池、电平、时钟、树表、二维码全塞进 `Data` 一页会直接把槽用光。新增样例因此按画廊分摊：`Data` 只留行表 / 级联 / 代码块 / 网格，图表与音频图在 `Extended`，小仪表与折线在 `Feedback`，动效与码在 `Widgets`；单页保持 ≤10。
- **`shared/ui` 不能伸手拿页面层常量**：`candidates.rs` 一直从 `crate::shared::page` 取 `CONTENT_W`，而 `the_ui_stays_below_frame_data` 只允许 `shared/ui` 依赖到 `shared/ui/layout`。改成 `shared::ui::layout::page::CONTENT_W` 后 44 条边界测试全过。
- **`QrCode` / `Barcode` 只画位**：没有编码器；配网分享要等生成侧，这一层只把调用方给的模块 / 位序列画进盒子。
- **`Markdown` 是行级子集**：标题 / 列表 / 引用 / 围栏代码 / 段落，复用 `Text` / `Blockquote` / `CodeBlock`，不做行内解析。
- **动效只吃单帧状态**：`Shimmer` / `Typewriter` / `Collapse` / `Slide` / `Fade` / `Scale` / `Ripple` 都只读页面给的 `percent` / `dx` / `visible`，不自己走时钟；`tick` 归页面。页面转场与 `Hero` 要渲染层的透明度 / 位移变换，仍留在可选表。
- **`Grid` 只收同构子项**：闭包按标签造同一类型，声明层不存异构 `Widget` 列表。

测试钉住：新增 41 条组件测试（图表归一与空样本、码面模块边界、树表 `row_at` 跳过表头、动效两端与中值、Markdown 各类行、分组 / 分页 / 验证码 / 密码 / 范围滑块的边界）；`services::` 305 条页面测试与黄金表全过。

## 第十二轮：图表页与画廊重组

- **图表单独一页**：`PageId::Chart` 加 `chart` 路由，`ALL` 到 21 页；`Chart` 收柱 / 表盘 / 环形进度 / 走势 / 折线 / 面积 / 扇区 / 波形 / 频谱 / 图例 / 罗盘 / 信号 / 电池 / 电平 / 时钟，按「图表 / 音频 / 仪表」三节排。柱与表盘共用页面选取值（点柱同时转表盘），折线与面积各留所选列（`role::CHART` + `selected`），其余只读。
- **同类放一起**：`Widgets` 加按钮组 / 分裂按钮 / 浮动按钮 / 切换组与进度环；`Extended` 收全部输入（区间、密码、验证码、多行、组合框）；`Advanced` 只留导航与组合，分页条可点（上一页 / 页码 / 下一页）；`Data` 收表格、级联、代码块、Markdown 与浮层；`Feedback` 只留通知，`AudioLevel` / `Clock` 移入图表页。
- **`PAINTS` 10 → 16、`MAX_TAGS` 24 → 32**：图表页一屏十多个 painter；`Widgets` 的 24 个可点控件和 `Menu` 的 24 个按钮已顶到旧上限。`MAX_NODES` 仍为 128——`Widgets` 重排后 126 个盒子，把重复的 Markdown 移回 `Data` 才留出余量（试过 160，最终退回）。
- **浮层与树表各有命中盒**：`ContextMenu` 原先按 `MENU` 解析会落到下拉菜单，卡片不是自己的命中盒；新增 `role::CONTEXT_MENU = 25`，卡片按快照锚点立在按下处，遮罩收点外关闭。树表原先整表一个 tag，新增 `role::TREE_ROW = 24` 走 `tables::resolve_tree`，行与表头分开。
- **黄金图**：新增 `Chart` 两条；`Widgets` / `Data` 因首屏变化重算，其余页面新内容都在首屏以下，指纹不变。

测试钉住：`services::` 316 条（chart 5、data 20、extended 16、widgets 33、advanced 16、feedback 9），host 全量 923 条 0 failed；路由的页表 / 顺序 / 循环三条测试随 21 页更新。

## 第十三轮：选中行把字盖进自己的底色

- **现象**：`Data` 页的 `Table` / `DataTable` 点第 2、4 行（0-based 1、3）后整行变成一条灰带、原来的字看不见；`TreeTable` 的行名还在，右列数值同样消失。
- **根因不在绘制顺序**：三个表都是先铺 `theme.selection` 再写字。`FrameDamage` 的文档写着「disjoint」，但 `add()` 只追加不合并；`Data` 的 4 个关闭态 overlay 仍是 `UNKNOWN_PAINT` 的全屏 paint 叶子，任一帧变动就各记一整块全屏 damage。一次选中的 diff 帧 damage 实测为 `(10,47,306,128) + (10,191,306,37) + (0,0,320,228) ×3`，`Canvas::for_windows` 对每个相交矩形各画一次：白色 `selection`（`0x30` alpha）叠 4 次 ≈ `0x8C71`，恰好与 0-based 奇数行的 `muted`（`0x8C51`）同色。
- **修法**：`FrameDamage::add` 把新矩形与所有相交矩形取并集，直到互不相交；只剩「不相交超过 7 块」时退回 `FULL`。不透明笔画本来幂等，只有半透明填充与 `set_color(None)` 的反色会被重复叠；修好后选中底回到单次混合 `0x3186`，`muted` 字可见，其余页面的同类过绘一并消失。
- **顺带的 64 位掩码**：`draw_all` 的 `covered` 用 `u64` 记 cover 节点，而树最多 128 个节点；`u64::MAX << (index + 1)` 在 debug 下 index 63 即 panic，release 下移位量被截断。改成 `u128` + `checked_shl`，越界即视为没有 later 节点。原有金标走 full paint，像素不变。

测试钉住：`FrameDamage::add` 的重叠 / 重复 / 链式合并、仅共边不合并、超过 7 块退回 `FULL`；新增 host 回归「diff 重绘逐字节等于 full 重绘」，对 `Table` / `DataTable` / `TreeTable` 的每一行都跑（去掉合并即失败）。

## 当前实测

| 项 | 结果 |
| --- | --- |
| host 测试 | `cargo test -p iot-core` 596 + 10 `aec_erle`；`cargo test -p iot-app --lib --no-default-features --features host` 924，0 failed |
| 像素回归 | `diff` 重绘 == `full` 重绘：`Data` 三张表每行各一次（第十三轮新增） |
| 工具测试 | `cargo test -p iot-tool --tests`：62 passed（`module_boundaries` 44，`pinyin` 4） |
| 黄金图 | 第十二轮：新增 `Chart` 两条；`Widgets` / `Data` 首屏变化重算；其余不变 |
| 镜像 | 第十二轮：S3 2,264,800 / 6,291,456 B（36.00%）；C6 2,035,584 / 6,291,456 B（32.35%） |
| S3 主栈 | 第十二轮 `main stack 83960 B`（跨度 83,960，下限 57,344，余 26,616）；Menu / `Chart` 峰值 26,392，`Widgets` 页峰值 30,072；第二核 `core 1 peak 3008 B of 12288 B` |
| 烧录 | 第十二轮 S3（watchdog 复位）/ C6（hard 复位）各烧一次，两边都印 `this boot is healthy` |
