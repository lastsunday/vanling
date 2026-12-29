+++
title = "UI 组件"
weight = 80
+++

# UI 组件

面板的组件词汇：三种形态、状态与主题、圆角、基础组件、Cell 绘制、多语言与预算。

> 状态：基础组件与高级组件已落地，由 `Widgets` 基础页与 `Advanced` / `Feedback` / `Extended` / `Chart` / `Data` / `Planner` / `Records` 七个画廊演示；`Feed` 一个组件同时提供下拉刷新与上拉加载；文本输入支持拼音单字与选择 / 复制 / 剪切 / 粘贴。可选组件只剩 `RichTextEditor`、页面转场 / `Hero` 与几类刻意不做的。

## 三种形态

Flutter 的组件树每行一个 Widget，这里不行：`Ui` 在栈上，一帧只有 64 个节点，`ListView` 十行就吃掉一半。组件因此分三种：

| 形态 | 是什么 | 适合 | 节点成本 |
| --- | --- | --- | --- |
| **Widget** | `Ui` 声明节点，布局与绘制走同一棵树 | 页头、表单、对话框、少量行 | 1~5 |
| **Cell** | `Canvas` 直接画，叶子自持 painter | 长列表、键格、图表、仪表盘、滚动条 | 0 |
| **Controller** | 持手指和一份视图状态，节点上的角色把它接回页面 | 滚轮、取色盘、翻页条、键盘焦点 | 0 |

判据是“行数是否随数据增长”。固定几行用 Widget；一到 N 行用 Cell。Cell 的 API 仍照 Flutter 的槽位设计（`ListTile` 的 `leading`/`title`/`subtitle`/`trailing`），只是落墨在 `Canvas`。

Controller 是第三种：它只知道自己那块盒子、手指和视图值（`wheel::Wheel`、`color_picker::Touch`、`feed::Host`、`picker::Dialog`、`PagerState` / `CarouselState` / `ReorderState<N>` / `keyboard::Field<N>` / `slider::SliderState` / `keypad::KeypadState` / `overlay::State`），不读 `DeviceState`、不拿页面记录、不声明别人的版式。几何随意图进来：`GestureIntent` 的 `Tap` / `Press` / `Slide` / `SlideEnd` / `Drag` 带 `rect`，`Wheel` / `WheelEnd` / `Key` / `Pad` 带 `tag`；controller 在 `handle_event` 里认领自己的事件并回 `EventResult::{Handled, Ignored}`，页面只实现 `controllers()` 把它们按顺序组合，`tick` 与 `on_leave` 的默认转发已经替页面调用 `tick` / `reset`。放哪由“需要知道什么”决定：

| 它需要知道 | 去处 |
| --- | --- |
| 几何 + 一个视图值 | `shared/ui` 的 Widget / Cell |
| 手指 + 自己的局部状态，不读页面记录 | `shared/ui` 的 Controller |
| 读写页面记录，或组合多个控件 | 页面或其子模块 |

第三种形态是补判据，不是补抽象：controller 不进注册表，只实现一个 `Controller`（`handle_event` / `tick` / `reset`），`handle_event` 只回答 `Handled` / `Ignored`；它认领的标签由自己的 `TAG` / `CARD` 常量给出，页面不再把同一段 `match` 写第二遍。

绘制归属在叶子：`Widget::build` 用 `Ui::custom_state(style, state, painter)` 把 painter 随声明存进 `Ui` 的侧表，布局后框架按树序调用。页面不 `match slot`，也不导出 `PAINT_SLOT` / `SLOT` / `COLUMN`；`PAINTS = 16` 是每页自绘叶子的上限，编号由框架内部递增，与几何无关。

## 声明层：值树

`Widget` 只描述一个节点；页面里的组合交给 `Children`：一个 `Widget` 是它自己，元组是兄弟，`()` 是空，`Option<W>` 是无 `else` 的 `if`，`Either<A, B>` 是 `if`/`else` 与 `match`，`Each` 是 `for`。

```rust
pub trait Children {
    fn build(self, ui: &mut Ui<'_, '_>);
}

impl LocalPage for DataPage {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let w = &snapshot.pages.data;
        Scaffold::new(
            t(Msg::DataTitle),
            snapshot.pages.scroll.first(),
            (
                Caption::new(t(Msg::CapTable)),
                Table::new(CELLS, ROWS).selected(w.table).width(CONTENT_W),
                Each::new(rows, move |row| ListTile::new(row.label)),
                Either::new(w.dialog, Dialog::new(..), Button::new(..)),
                w.busy.then(|| LoadingOverlay::new(t(Msg::Busy))),
            ),
        )
    }
}
```

容器的名字按 Flutter / SwiftUI 对齐：`Column` / `Row` / `Stack` / `Wrap` / `ScrollView` 是 `Widget`，`Text` / `Node` / `Spacer` 是叶子。它们只把参数转给原有的 `ui.column` / `ui.row` / `ui.stack` / `ui.wrap` / `ui.scroll` / `ui.text` / `ui.node`，节点数与闭包写法逐项相同；闭包 API 保留为引擎和逃生口。返回 `impl Children` 的函数就是函数组件，`Section`、`Scaffold`、`Body` 都是这样来的。

页面的作者接口是 `LocalPage::root`：它收 `&PageContext`，返回 `impl Children`。`PageContext` 把一帧能读的画布信息一起给出——`snapshot`、`screen`、`ground` 与相机帧指纹 `frame`——页面不必为了 `ui.screen()` 或 `canvas.ground()` 去借 `Ui`。`view` 仍是 `PageDescriptor` 存的那个函数指针：默认实现先 `PageContext::capture`，把 `LocalPage::focus` 交给 `Ui::focus`，再 `root(&ctx).build(ui)`；页面只写 `root`，运行期入口不变。`focus` 默认 `0`，只有 `widgets` / `extended` 这类要点名首字的页面覆盖。

几条边界是有意的：

- **没有 key**：每帧整棵树重建，持续状态在 `WidgetSnapshot`、页面记录或 Controller 里，不在节点身份上。`Each` 只因数据变化重排，不靠 key 对齐。
- **没有 `Visibility`**：用 `Option` 让不画的子树根本不声明，节点预算按实际屏幕内容算。
- **没有 `InheritedWidget` / Environment**：快照显式传给页面；主题由 `Ui` 的 `Screen` 提供，组件需要覆盖时才 `.theme(..)`。
- **没有懒列表**：`Each` 只适合固定或受预算约束的行；随数据增长的长列表仍是 Cell（见上一节）。

读数行就是值树，不另设行组件：`Row::new(page::FIELD, (Text::new(label, page::RUN), Text::new(value, page::RUN)))`。`FIELD` 是 84 px 定宽（14 个 ASCII 格）+ 两端对齐，值槽 `VALUE` 66 px（11 格）右对齐，`RUN` 不换行；三列读数共 252 px，仍放得进 306 px 的内容宽。值由 `format_u16` / `format_i32` 这类格式化函数直接返回拥有型的 `Fmt<N>`，调用点不再准备栈缓冲，所以整行能作为值留在树里。

需要画布而不是节点的自绘叶子用 `Paint::new(style, |canvas, rect, screen| ..)`；`page::band` 返回的就是它，页面不再用闭包把 `Ui` 传进子层。

## 硬约束

| 常量 | 值 | 出处 |
| --- | --- | --- |
| 物理屏默认 / 虚拟屏动态 | 320×240，内容底 228 | `ui::panel` |
| 节点 | `MAX_NODES = 128` | `ui::layout` |
| 文本 | `TEXT_BYTES = 2048` | `ui::declare` |
| 颜色 | `MAX_COLORS = 16` / 声明 | `ui::color` |
| 自绘叶子 | `PAINTS = 16` | `ui::layout` |
| 每帧 tag | `MAX_TAGS = 32` | `ui::layout` |
| 滚动区 | `MAX_SCROLL_AREAS = 4` | `ui::layout` |
| 触控下限 | `TOUCH_MIN = 44` | `ui::panel` |
| 读数行 / 值槽 | 84 / 66 px | `shared::ui::layout::page` |
| 行高 / 行距 | `LINE = 12` / `ROW_PITCH = 13` | `ui::panel` |
| 边距 | `MARGIN = 10` | `ui::panel` |

组件规范里两条硬线：单实例不超过 5 个节点；`Theme` 的颜色控制在 6~8 个，组件不各自 intern 新色。

## 尺寸与触摸目标

页面和交互控件的关键尺寸从 `ui::panel` 的 `LINE` / `GLYPH` / `TOUCH_MIN` / `MARGIN` 派生，凡与面板或字面绑定的值不再另抄一个像素（纯装饰性的局部间距仍可就地写）：读数行 `FIELD_W = 14 * GLYPH`、值槽 `VALUE_W = 11 * GLYPH`，菜单按钮 `(CONTENT_W - 2 * GAP) / 3`，表盘 `8 * LINE`，灯效行宽 `page::CONTENT_W`（标签与值槽各 `6 * GLYPH`，滑杆吃掉剩下的 222）；每个派生常量旁用 `const assert!` 钉住当前面板下的结果（例如 `FIELD_W == 84`、灯效三段的 `== CONTENT_W`），改字号或面板时先撞断言再改版面。需要百分比、dp 或 rem 的地方用 `Style` 的 `width_len` / `height_len` / `size_len` / `min_width_len` / `max_width_len` / `basis_len`，它们与像素 setter 只差单位。

可点的盒子至少 `TOUCH_MIN = 44`：`Switch` / `Checkbox` / `Radio` 的命中区是 44×44（视觉尺寸不变，居中原位），`Slider` 高 44（轨道与滑块仍画在中间），`TreeView` 行高 44，键盘键高 44，`Accordion` 头 44，日历单元格高度 44，`Wheel` 最小行高 44。日历七列的宽度可以小于 44，因为高度已经给出 44 的瞄准带；交互节点的矩形由测试直接断言，不靠肉眼。

## 分层

| 位置 | 内容 |
| --- | --- |
| `core::ui::widget` | `Widget`、`Children`、容器与 `Each` / `Option` / `Either`；通用词汇，不认页面 |
| `app::shared::i18n` | `Lang` / `Msg` 与固定词；只出字，不认像素 |
| `app::shared::ui::foundation` | `State` 位集、`Theme`、`Slot`、角色与 tag：不声明节点 |
| `app::shared::ui::layout` | 页面版式的值：`Body` / `Title` / `Caption` / `Section`，以及读数行的 `FIELD` / `RUN` 与 `band` 的绘制 |
| `app::shared::ui::widgets` | 所有可复用组件，平铺一文件一个 |
| `app::shared::ui::draw` | 自绘画布共用的方框与居中文字图元 |
| `app::shared::ui::interaction` | Controller、滚动、指针与手势识别：不画像素 |
| `app::shared::page` | 需要帧数据的页面骨架：`Scroller` / `Scaffold`，以及 `theme` |
| `app::shared::surface` | `Panel`：把声明布局成盒子并落墨 |
| `services/<page>` | 组合组件，绑定意图；`LocalPage::root` 返回整页值树 |

组件只收 props，不读 `DeviceState`，不拿回调，不内置用户可见文案。页面把快照里的状态翻译成 `State` 和 `&[u8]` 再传进来。

## 状态

`State` 是一位集，取值来自页面每帧派生的快照：

| 位 | 含义 | 来源 |
| --- | --- | --- |
| `PRESSED` | 手指正按着 | 手势 |
| `SELECTED` | 选中 / 开关打开 | 页面状态 |
| `DISABLED` | 不可用 | 页面状态 |
| `ERROR` | 校验失败 | 页面状态 |
| `DRAGGED` | 滑杆拖动中 | 手势 |
| `FOCUSED` | 键盘焦点 | 按钮 / 键盘导航 |
| `SCROLLED_UNDER` | 被滚动内容压住 | 滚动偏移 |

对应 Flutter 的 `WidgetState`，去掉 `hovered`（没有鼠标）。Widget 与 Cell 不存状态，状态每帧重新传；`SELECTED` 之类的持续态放在页面或快照里。Controller 例外，它自己持有手指和视图状态。

状态层用半透明覆盖：`Color::rgba(..., 0x40)` 交给 `Canvas` 做 source-over，不引入主题引擎。

不做双向绑定（Slint/QML 的 `<=>`）。Flutter 的 `TextEditingController` 也是 controller 加重建，不是绑定；这里快照是 `Copy`、`root` 是纯函数，加监听器会把“重绘由快照 diff 决定”变成“谁 notify 谁重绘”。需要编辑态的地方用 controller：`interaction::scroll::ScrollState`、`widgets::keyboard::{Text, Field}`、`widgets::{PagerState, CarouselState, ReorderState, Reveal, slider::SliderState, keypad::KeypadState}`；`widgets` 这几项都实现 `Controller`，页面的 `controllers()` 直接收它们。

## 主题与调色板

`Theme` 存 `Color`（ARGB32），不存 `ColorId`。`ColorId` 是“这一次声明”的调色板索引，由 `Ui::color` 现场 intern；跨帧保存会指向另一帧的槽。

```rust
pub struct Theme {
    pub ground: Color,
    pub foreground: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_pressed: Color,
    pub on_accent: Color,
    pub danger: Color,
    pub success: Color,
    pub warning: Color,
    pub info: Color,
    pub recording: Color,
    pub playing: Color,
    pub outline: Color,
    pub on_surface: Color,
    pub series: [Color; 4],
    pub selection: Color,
    pub overlay: Color,
    pub surface: Color,
    pub gap: i16,
}

impl Theme {
    pub const PANEL: Self = Self { /* 深色，开机默认 */ };
    pub const LIGHT: Self = Self { /* Solarized Light */ };
    pub const fn of(id: ThemeId) -> &'static Self { /* ... */ }
}
```

`ThemeId { Dark, Light }` 放在 `iot-core::ui::Screen`，由 `DeviceState.theme` 经 `FrameSnapshot.theme` 投影到绘制层；组件与页面版式（`Caption` / `Section`）默认 `Theme::of(ui.screen().theme)`，自绘页面用 `page::theme(snapshot)`。`.theme(&Theme)` 仍可给单个组件覆盖。切换只换常量调色板，不生成颜色：浅色页由 `ScreenRenderer::present` 用 `ground` 铺纸，屏幕背光只取 `Backlight` 的设置（0 即全黑），`Network` / `Camera` 仍用各自的黑底，`Lighting` 与玻璃呼吸期间强制深色。主题和语言一样是运行时状态，不落盘；构建期可用 `IOT_THEME=light` 改开机值。

语义角色收敛到 `Theme`：`info` 给遥测与链路标记，`recording` / `playing` 区分录制、播放这类“活着”的状态，`outline` 是分隔线与边框（非文本标记），`on_surface` 是 `surface` 上的文字，`series[4]` 是图表与热力图的数据序列色。色相选择器与热力图保留直接 RGB 的数据色，只把前景、刻度与底纸走主题角色。`every_theme_holds_text_and_marks_above_wcag_after_rgb565` 先把每个角色量化成 RGB565（面板实际写出的格式）再测对比度：正文/语义文字在所有纸面上 ≥ 4.5:1，`outline`、图标、`series` 等标记 ≥ 3:1；`on_accent` 在 `accent` 与 `accent_pressed` 上都 ≥ 4.5:1。

### 页脚状态带

物理屏默认底部 12 行是常驻状态带，不是页面内容：`Panel` 在页面声明之后直接调 `surface/status.rs`，用 `plot_pixel`/`draw_text` 落墨（`fill_rect` 会被 `CONTENT_BOTTOM` 截断），每帧只读 `Copy` 的 `StatusSnapshot`（录音、相机、播放、静音、上传/下载活动、链路图标、输入与网络瞬时提示及 alpha、时钟、姿态、`mic_live`/`speaker_live` 活跃窗口，以及播放与录音两路各 32 列波形），零分配。左侧常驻 `HH:MM`（UTC；RTC 优先，联网 SNTP 兜底，都没有则隐藏），其后是整段 3 秒内线性淡出的瞬时提示：触摸手势名（`TAP` / `HOLD` / `SWIPE …`）、物理按键事件（`BTN CLICK` / `BTN 2X` / `BTN 3X` / `BTN HOLD`）与远程浏览器动作（8 px 远程图标加 `PAGE` / `LIGHT` / `AUDIO` / `PLAY` / `MUTE` / `REC` / `NET` / `REBOOT` / `SET`；只有来自 WebSocket/REST 的 `Intent::Remote` 才打标，本地输入与 worker 上报不标）共用最新输入槽位，新事件覆盖并重置计时；网络相位变化（`NET OFF` / `NET JOIN` / `NET UP` / `NET FAIL`）独立追加，空间不足时按字符截断到右侧固定槽位之前。右侧是固定槽位，从右到左依次为 debug 帧率槽（24 px：8×8 来源图标 `PANEL`/`REMOTE` 加 4 px 间距和固定两位 `00`–`99`；速率是设备逻辑屏输出帧率，来源图标区分本地面板输出与远程输出：面板路径用面板实际发帧率、显示 `PANEL` 并用 `success`，离屏/远程路径用 500 ms 窗口实测输出帧率、空闲归零、显示 `REMOTE` 并用 `info`，数字保持前景色）、服务器槽（`SERVER_W = 13`：紧贴帧率槽左侧，服务中画服务器图标，TLS 开启时同槽叠加 4 列锁图标，纯 HTTP 用 `info`、TLS 用 `success`，未服务留空）、下载箭头 `↓`、上传箭头 `↑`、链路图标、10×10 姿态水平仪、`CAM`、`MUTE`、合并活动图标与 64 px 双通道波形（视觉从左到右即波形、活动图标、`MUTE`、`CAM`、姿态……、下载/上传箭头、服务器槽、帧率槽）；每个槽位常驻，所以帧率位数或状态增减都不移动邻居。`MUTE` 用带斜杠的扬声器图形（与 `PLAY` 三角区分），仅在 `muted` 锁存时以 `warning` 绘制。合并活动图标是纯状态、无触摸动作：仅麦克风响应（`mic_live`）画 `REC` 用 `recording`，仅扬声器响应（`speaker_live`）画 `PLAY` 用 `playing`，两者同时响应画独立合并图标用 `info`，都无响应留空；按 500 ms 活跃窗口跟随真实采样/输出，不依赖当前页或录音/播放阶段。两支流量箭头始终显示，平时用 `muted` 灰色，上传活跃变 `success`、下载活跃变 `info`；网络任务按 250 ms 采样驱动层收发计数，只在活动状态变化时发 `LinkIntent::Traffic`，空闲窗口或链路断开/失败即熄灭。`CAM` 在本地 Camera 页预览采集或远程视频流 `WANT_VIDEO` 时亮起，仅 `WANT_REMOTE` 不亮。波形是一张 32 列图，每列 2 px：左像素为播放峰值，右像素为麦克风包络；两路可同时显示并按各自最近活跃窗口独立门控（`WAVE_LIVE_MS = 500`），不随当前页或录音/播放阶段变化。麦克风采样由 `apply_capture` 记 `note_mic`，包络取 `AudioEnvelope::recent_scope::<32>()`（线性峰值比例，最旧到最新）；播放峰值在混音器 `output_active` 时由 `PlaybackSystem` 记 `observe_playback_peaks`（`note_speaker`），停止时立即 `clear_playback_peaks` 清零并清活跃位，数据来自混音器在 `fill` 每块 `MIX_FRAME` 写入的 32 列峰值环；过期后 `tick` 清活跃位，快照输出零数组。两路活跃时同一列并排显示两根柱，颜色分别取 `playing` / `recording`。柱高按线性峰值占满刻度的比例（`wave_level` 的 0–255 向上取整）等比例映射到 7 px：任一非零列至少 1 px、满刻度 7 px，平常 -3 dBFS 的播放峰值约 5 px，不再顶格；本地录音离页时 `DemandSystem` 仍把 `DemandKey::AUDIO` 提到 `Continuous`，`run_loop` 在本地录音或任一波形活跃窗口开启时保持唤醒。姿态槽用 `MotionSample.tilt_deg_x10` 的 roll/pitch 驱动 10×10 水平仪：1 px 外框与中心基准点用 `outline`，2×2 重力点用 `info`；roll 控横向、pitch 控纵向，忽略积分 yaw，±45° 量程按 15° 量化到框内 ±3 px（中心死区约 ±7.5°），仅有效样本时绘制，不加入 `animating()`；状态带动画判据包括录音、播放与两路波形活跃窗口。瞬时提示每 50 ms 推进一次 alpha，`status_wake_ms` 同时覆盖淡化步进、到期、分钟切换与麦克风/扬声器活跃到期，park 时按需唤醒而不连续满帧。相机向浏览器流式输出（`WANT_VIDEO`）时不画整页，只通过 `ScreenPainter::paint_footer` 在相机占用的帧缓冲上重画底部 12 行并只下发该条 `footer_damage()`；且只在传感器时钟已门控（`CapturePass::Gated`）的拍绘制，DMA 活跃的 `Running` 拍不写共享缓冲，避免 footer 被编进 JPEG（见 `@/records/iot/camera.md`）。`AppPainter` 用 `FooterPrint`（`status`/`theme`/`overlay`/`fps`/`fps_source`/`ground`）比较，门控时传感器写入过的缓冲即使状态未变也由 `overwritten` 强制恢复状态带，`CAM`/活动/波形因此持续更新，本地面板内容区仍停在用户页。`footer_damage()` 把整条宽×12 带算进 damage，`footer_changed()` 比较前后完整 `StatusSnapshot` 与主题，painter/repaint 因此无论当前页有没有自己的重绘判据，都会在状态带变化、主题切换或 debug 开关翻转时重画这一条。

同一颜色重复 intern 是幂等的；`MAX_COLORS = 16` 是整页共享的上限。新增组件先问“能不能用现有 token”，不能才加色。

## 圆角

`Style::radius(u8)` 给节点自己的底与描边切角，`0` 是方角；半径按短边折半、并以 `MAX_RADIUS = 16` 封顶，所以 24×24 的 `Avatar` 直接写 `12` 就是个圆。绘制走整数判据 `(2r-2c-1)² + (2r-2k-1)² <= 4r²`，按行填格，不建表、不画弧、不分配。

只切节点自己的纸：背景、描边；子节点与文字不被裁。圆角半径不跨节点继承，容器要圆就把半径写在容器上。

| 组件 | 半径 |
| --- | --- |
| `Button` / `Chip` / `TextField` / `Select` | `theme::CORNER = 4` |
| `Badge` | 3 |
| `Avatar` | 12（24 px 方框，即半边长） |
| `Indicator` 的标记 | 点 4（`DOT = 8`）/ 数字 7（`PILL = 14`） |

## API

```rust
pub trait Widget {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId;
}

pub trait Children {
    fn build(self, ui: &mut Ui<'_, '_>);
}

impl Ui<'_, '_> {
    pub fn add<W: Widget>(&mut self, widget: W) -> NodeId { widget.build(self) }
}
```

约定：

- 组件是值类型，props 用 `Copy` 字段；文本用 `&[u8]`，不持有 `String`。
- builder 方法 `const fn`，`#[must_use]`。
- 容器收 `Children`：`Column::new(style, (child, ..))`；叶子实现 `Widget`，单个子元素直接就是 `Children`。
- 元组最多 24 个兄弟；更长的循环用 `Each`，条件用 `Option` / `Either`，不要在调用点铺开 `match`。
- `leading` / `trailing` 用 `Slot`，不用 `Option<Box<dyn Widget>>`。
- 返回 `NodeId`，不接 `onTap`；页面用 `Style::tag` 或 `shape` 把命中翻成意图。

Flutter 到这里的映射：

| Flutter | 这里 | 原因 |
| --- | --- | --- |
| `Widget` / `BuildContext` | `Widget` / `&mut Ui` | 同构 |
| `StatefulWidget` | 状态留在页面 / 快照；交互控件用 Controller | 每帧重建，不重建控件状态 |
| `WidgetState` | `State(u8)` | 去掉 hover |
| `WidgetStateProperty<T>` | `fn(&Theme, State) -> T` | 不做属性对象 |
| `ButtonStyle` | `Theme` 的 `button(...)` | 常量调色板，无样式对象 |
| `ThemeData` | `const Theme` + `ThemeId` | 切换换常量，不建主题树 |
| `child` / `children` | `W` / 元组 / `Either` / `Each` | 值树无分配、无 key |
| `leading: Widget?` | `Slot` | 避免装箱 |
| `onTap` | `NodeId` + 页面 `on_input` | 输入独立管线 |
| `ListView.builder` | Cell + `list_window` | 节点预算 |
| `showDialog` | `stack` 覆盖层 | 声明式 |
| `InheritedWidget` | 显式 `&Theme` / 快照 | 无隐式树 |
| `Visibility` | `Option<W>` | 不声明就不占节点 |
| `ForEach` / `ListView.builder` | `Each`（受预算约束）/ Cell + `list_window` | 每帧重建，不存 key |
| `MediaQuery` / `Semantics` | 不做 | 固定面板、无读屏 |

## 基础组件

已落地，全部在 `shared/ui/widgets`：

| 组件 | 形态 | 节点 | 说明 |
| --- | --- | --- | --- |
| `Divider` | W | 1 | 一条 1 px 线 |
| `Badge` | W | 1 | 小字块；`Filled` / `Light` / `Outline` 三变体，`Tone` 另管颜色 |
| `Chip` | W | 2 | 圆角标签，可带选中态 |
| `Button` | W | 2 | filled / outlined / text |
| `IconButton` | W | 2 | 暂用 12 px 字模里的符号，无图标集 |
| `Indicator` | W | 2 | 叠在子元素右上角的角标：默认圆点，`label` 时带数字 |
| `ProgressBar` | W | 3 | 轨道 + 进度；`percent()` 在轨道上方右对齐印百分比 |
| `ProgressRing` | C | 0 | 32 段圆弧 + 中心读数 |
| `Spinner` | W | 1 | `\|` `/` `-` `\` 四帧，由页面给相位 |
| `Switch` | W | 2 | 轨道 + 滑块 |
| `Checkbox` | W | 2~3 | 方框 + 勾 |
| `Radio` | W | 2~3 | 圆圈 + 点 |
| `Slider` | W | 3 | 轨道 + 滑块，值由页面给 |
| `TextField` | W | 2 | 值 + 光标 + 选区；聚焦后整页交给 `widgets::keyboard` |
| `Select` | W | 2 | 值 + 箭头 |
| `Tooltip` | W | 2 | 锚点 + 浮层 |
| `Avatar` | W | 1 | 首字母或短标记，圆形底 |
| `ListTile` | C | 0 | 列表行，四段文字 + 选中底 |
| `Marquee` | C | 0 | 一行放不下时按字符画两份、按页面给的偏移滚动，`Clip` 裁剪；盒子本身是触摸目标 |
| `Scrollbar` | C | 0 | 已有 `interaction::scroll` |
| `Image` | C | 0 | 相机帧、RGB565 资源，走自绘叶子 |

`Text` / `RichText` 不需要包装：`ui.text` 与 `ui.span` 就是词汇本身。

字号只有点阵的整倍档：页标题、按钮标签与 `Text` 页正文 24 px（`Title`），其余读数 12 px。`Metrics::at(13..=24)` 整档跳到 24 px，没有 14 / 20 px；24 px 是两倍字面，`ATTITUDE` 这类 8 字标签占 96 px，98 px 的按钮内宽装得下。缺字画 □，没有整段回退；`every_word_the_panel_prints_has_a_bitmap_glyph` 把 `Msg::ALL` × `Lang::ALL` 的每个字钉在 `Face::has` 上，新文案缺字先重跑 `iot-tool font --merge <bdf> --chars <list>`。

文本能撑大布局，但只撑得开没写死尺寸的节点：不写 `width` 时文本节点取整段前进宽度、高度取 `line_height`（字高 + 行距），于是列跟着变高、行跟着变宽；写了 `width` 的 `nowrap` 段按给定宽度裁切，`Button` 的 98×44 不会因为标签变大而长个，换字号就得同时改布局常量。物理屏默认 320×240；虚拟屏按 `Screen`/`Topology` 的动态 viewport 与约束布局，撑出来的空间先从 `grow` 节点里扣，扣完就溢出面板，不会整体缩放。

`Style::overflow(Overflow)` 只管 `nowrap` 段超出盒子时的处理，对应 Flutter `TextOverflow` 里这一档能用的部分：`Clip`（默认）在盒边切断，`Ellipsis` 切断并以 `…` 收尾；盒子本身不因此变大。`.ellipsis()` 是 `nowrap + Ellipsis` 的简写，`Banner` / `Button` / `EmptyState` / `FilterChips` / `Segmented` / `Stepper` 用它保证一行放不下的标签不出格。多行段不参与，仍按 `max_lines` 截。

`ListTile` 的字段照 Flutter：`title`、`subtitle`、`leading`、`trailing`、`state`、`dense`。`leading` / `trailing` 是 `Slot`：

```rust
pub enum Slot<'a> {
    None,
    Text(&'a [u8]),
    Badge(&'a [u8]),
    Mark(&'a [u8]),
    Glyph(char),
}
```

## 页面

| 页 | 作用 |
| --- | --- |
| `Menu` | 按设备 / 界面 / 灯光分组的 3 列按钮网格，列出全部页面；板子撑不起的页灰掉、点击无效；有屏时是默认启动页 |
| `Widgets` | 基础组件画廊：五个分区（操作 / 选择 / 输入 / 显示 / 行）各一行标题，整页滚动；能切换的控件可点，包含按钮组 / 分裂按钮 / 浮动按钮 / 切换组 / 进度环，末尾演示跑马灯、二维码 / 条码与动效 |
| `Advanced` | 导航 / 组合画廊：`AppBar` / `NavigationBar` / `Tabs` / `PageIndicator` / `Pager` / `Carousel`、`Accordion` / `Segmented` / `Stepper` / `Breadcrumb` / `Pagination` / `AvatarGroup`，整页滚动；分页条的上一页、页码与下一页都可点 |
| `Planner` | 规划画廊：`MonthGrid` / `Wheel` / `Rating` / `ColorPicker` 与 `DatePicker` / `TimePicker` 两个弹窗，整页滚动；滚轮可拖可点，日期/时间按钮拉起弹窗 |
| `Records` | 记录画廊：`TreeView` / `Timeline` / `Heatmap` / `ReorderableList`，整页滚动；拖右侧手柄换行 |
| `Feedback` | 反馈画廊：`Banner` / `Toast` / `Skeleton` / `LoadingOverlay`，从横幅拉起排队提示，占位条换成内容 |
| `Extended` | 输入画廊：`SearchField` / `FilterChips` / `FormField` / `NumberField` / `Keypad` / `RangeSlider` / `PasswordField` / `OtpInput` / `TextArea` / `Combobox`；搜索框聚焦后整页换成键盘 |
| `Chart` | 图表画廊：`Chart` / `Gauge` / `Sparkline` / `LineChart` / `AreaChart` / `PieChart` / `Waveform` / `Spectrum` / `Legend` / `Compass` / `SignalBars` / `BatteryIndicator` / `AudioLevel` / `Clock` / `ProgressRing`；点柱、点表盘、点折线或面积图都会留下选择 |
| `Data` | 数据 / 浮层画廊：`Table` / `DataTable` / `TreeTable` / `Cascader` / `Grid` / `CodeBlock` / `Markdown` / `SwipeAction` / `EmptyState` / `Card` / `Descriptions`、`Dialog` / `PopupMenu` / `Sheet` / `ContextMenu`；点行、点格、点菜单都共用页面状态 |
| `List` | `Feed` 演示：下拉刷新、上拉加载、左滑删除、空态 |
| `Lighting` | 灯效页：范围三选一（关闭 / 本页 / 所有页）、样式三行四格（常亮 / 呼吸 / 变色 / 极光；烛光 / 脉冲 / 心跳 / 闪电；星光 / 频闪 / 警灯 / 求救）、周期 / 色相 / 最亮三个滑块，另有一行独立背光（0 即全黑）；页底说明随样式换，常亮时周期禁用。整页强制深色 |
| `Headless` | 无屏板（C6）的落地页：没有画布，只有灯珠与按钮；单击换灯效（12 档后接关）、长按调亮度（30/50/70/90/100% 后接关，暗灯长按回到首档）、双击换颜色、三击加亮度（多击默认关闭，运行时开启才生效），开机时按住越过 splash 进配网；不进菜单，也不占 `PageId::ALL` |

十个 `SectionUi` 示例页（`Advanced` / `Planner` / `Records` / `Feedback` / `Extended` / `Chart` / `Data` / `Widgets` / `List` / `Text`）是纯 UI 例子：页面在自己的 `claim`/`handle_event` 里消费动词、把记录留在页模块，`impl Service` 为空，`apply` 不接页面手势。七个画廊的每个样例都带一行说明（`Caption`）：名字加这个样例怎么动，例如 `TABLE / TAP A ROW`，中英各一份 `Msg`。`Advanced` / `Extended` 原先的分区词因此删掉——说明行已经报了名字；`Data` 的浮层一带仍用 `Section`（一条线加名字）隔开。说明行是 muted 的 `nowrap`，不带 tag，点了不动。

`Menu` 的按钮区放进 `Scroller`：按钮 98×44、间距 6，三列正好占满内容宽。每个按钮带 `PageId::code() + 1` 的 tag；tag 与矩形由框架发布的 `Layout` 给出，点击按 `layout.at` 反查，再上报 `MenuIntent::Choose { page }`，由 `Services::apply` 转成导航。命中不重算网格常量，也不自己加滚动偏移。一次点击在线上是 `Press` 后跟 `Tap`：按钮区只在 `Drag` 才认领拖动，`Press` 只停住滑行，否则点击会被当成拖动、导航丢掉。板子不支持的页仍列出，只是 `State::DISABLED`，点击不导航。无屏的板子启动落在 `Headless`；有屏时请求 `Headless` 退回 `Input`，`DeviceState::landed_on` 用 `surface_roles` 里的 `Screen` 判。标题行高 `TOUCH_MIN`、下面留一个 `GAP` 的空白，右侧是 `EN` / `中文` / `DARK` / `LIGHT` 四个 44×44 chip（`the_settings_chips_are_touch_sized` 钉住），前两个改 `DeviceState.lang`，后两个改 `DeviceState.theme`；按钮区因此下移一整行。21 个入口按 设备 / 界面 / 灯光 分三组，每组一条分隔线加 muted 标题；组内仍是三列，合计八行，最后一组要滚动才见得到，命中仍按 `layout.at` 反查。

`Widgets` 页的交互值存在页面自己（`WidgetsSnapshot`）：按钮与 chip 锁定选中、switch / checkbox / radio 切换、slider 点击与拖动、select 循环、icon button 开关 spinner、list tile 选中、跑马灯开关，另有按钮组 / 分裂按钮 / 浮动按钮 / 切换组；`Badge` 显示 switch 状态，`ProgressBar` 与 `ProgressRing` 跟随 slider，进度条在上方印百分比，末尾的 `Marquee` 默认就在走（`on_tick` 每 30 ms 推 1 px），点一下停下、再点继续，`Divider` 分隔五个分区。分区标题写的是动作而不是名词（`TAP TO LATCH`、`PICK OR TOGGLE`、`DRAG AND TYPE`、`LIVE STATE`、`ROW`），`LIVE STATE` 一行按顺序是 spinner、带 `Indicator` 数字角标的头像、icon button 和三个 `Badge` 变体，下面一行 `SPINNER AVATAR ICON BADGE` 点出这四个名字——光靠图形认不出哪个是哪个。徽章的字随 switch 在 `ON` / `OFF` 之间换，`Filled` / `Light` / `Outline` 是同一 `Tone` 的三种纸。输入框印 `WidgetsSnapshot::text`，只有空着时才显示 `VALUE` 当占位；列表行的副标题是 `SUBTITLE`，讲的是行的结构，不是动作。控件根节点带 `WidgetsAction::tag()`，同一个枚举给出 `ALL` / `from_tag`（枚举住在 `services/widgets`，只有这一页用），`match` 穷尽所以漏一个 handler 编译不过；`every_action_is_drawn_once` 保证每个控件恰好画一次。tag 与矩形由框架发布的 `Layout` 给出，点击直接 `layout.at`；布局跨语言与取值不变，由 `the_tags_stay_put_across_languages_and_values` 钉住。整页一次声明仍受 `the_whole_page_fits_one_declaration` 的 `MAX_NODES` / 2048 字节预算约束。

`TextField` 聚焦后页面换成 4×4 键盘（`widgets::keyboard`，Canvas，0 节点）：`Text` 持有 24 字节、多击循环、shift/layer、光标、选区与拼音组合状态，`OK` 键收起键盘。键位、绘制与命中都读同一张 `CELLS` 表。四层轮转（字母 / 数字 / 符号 / 更多）合起来能打出 `0x20..=0x7E` 全部可打印 ASCII：字母层带大小写与空格，符号层放 `. , : ; ? ! - _ @ #`，更多层补齐剩下 22 个标点；层键面按下一层提示（`12` / `#` / `&` / `ab`）。

右下角空位是 `中/EN` 键，字母层打开后十枚字母键先组合拼音。拼音是前缀查找而不是 T9：`shared/intent/ime` 读 `assets/pinyin.bin`（`iot-tool pinyin` 从 `mozillazg/pinyin-data` 生成，只收字模画得出的 CJK，14,530 字 / 406 音节 / 75,724 B；VLP3 带简/繁两条候选轨，11,912 + 12,212 字，另有 OpenCC 的 2,340 对简→繁与 2,694 对繁→简单字映射）。候选条是一枚 `.slide()` 节点：左端钉住组合字母，右侧窗口跟手指按像素走，松手吸到最近格；没有惯性，点一格提交它的绝对序号。长按 `中/EN` 切简繁（仅中文开启时），键面依次是 `EN` / `中` / `繁`；切换把整个输入框逐字 1:1 转换，BMP 字 UTF-8 长度不变，光标与选区偏移因此不用重算。选择用 UTF-8 字节锚点 + 焦点：长按选中手指下的词（CJK 一字、ASCII 连续字母数字下划线、其余单字符），两端各有手柄，拖动一边只动这一边，越过另一端按较小/较大取段；在值上轻点把插入点落到手指最近的 UTF-8 字符边界并回到键盘，按下后拖动则从按下点扩选；选中段用 `theme.selection` 作背景，光标隐藏。光标是值行内 1 px × `LINE` 的竖线，不占字符宽度，键入、退格、粘贴都按它插入或删除；空字段的光标落在占位符左缘，多击循环只回退插入点前刚打下的字符。键盘带换成两行三列的动作条（复制 / 剪切 / 粘贴 / 全选 / 取消），剪贴板空时粘贴禁用。剪贴板是 `DeviceState.clipboard`（192 字节，只在 RAM，`Debug` 只印长度），经 `BusinessIntent::Clipboard` 交给 Settings；`FrameSnapshot.clipboard` 让页面判断粘贴是否可用。退格按 UTF-8 字符回退，不再 `len -= 1`。输入框之外也能选：`Text` 页的段落和 18 行 GLYPHS 都能选：GLYPHS 把 18 行用 `\n` 连成一份 `GLYPH_DOC`，`GLYPH_BASES` 记每行首字节，跨行选中的复制内容带换行；`TextSnapshot.active` 标出选区属于哪一区，按到另一区先清旧选区再换 owner。拖动选区停在区域上下边 12 px 内会每 48 ms 滚一行，目标偏移夹在 `[0, max]`，最后一行停在底不回弹。选区交互已经收进 `foundation/select.rs` 的 `SelectSession`（`begin` / `press` / `drag` / `lift` / `edge_step`），页面只提供 `doc` / `offset_at` / `point_of` / `line_px` 四个几何函数；剪贴板写入走 `intent::copy_intent`，手柄是共享的 `SelectionHandles`。粘贴按钮按剪贴板的首个 UTF-8 字符是否放得下决定出现（不可用的按钮 `tag = 0`，连命中都不参与），粘贴插入放得下的最长前缀并在字符边界截断，整段再长也不会被拒之门外。未聚焦的输入框一次长按就直接聚焦并选词；动作条整条垫 `theme.surface`，只读页复制后收起选区与条，点按钮之间 3 px 的缝也不清空。候选条只画窗口里真实存在的格，槽尾的 0 不再按缺字画成豆腐块。GLYPHS 与段落上按住 `LONG_PRESS_MS` 即开词，不必等抬手：计时在页面 `tick` 里走，`DRAG_SLOP` 内的漂移不喂滚动，到点先让区域 `let_go`（丢手指、清 `held`，不甩不步）再选词，同一手势继续拖动就是扩选；该手指的抬手由 `live` 吸收，不会被 `LongPress` 重选或在 `Swipe` 里滚一屏。手柄按到绘制线段的距离取更近一端（横向 12 px、纵向上下各 8 px 对称），不再左端优先。选区在场时只有两端手柄能改边界，按在正文其他位置就是滚动：松手时没行程的轻点清选区，按住不动则重选手指下的词；慢慢拖完手柄松手只放开手柄、保留选区，快速拖完也不算翻页（输入框里从值上开始的 `Swipe` 同样由字段自己收下）。搜索框的值从 `?` 标记后起算，`search_field::lead()` 同时给行距、手柄基线与字段的按压解析，按在字上不再偏约 10 px。空字段或空白处按住落一个折叠光标，动作条照常出现；没有字节时复制 / 剪切禁用且 `tag = 0`，粘贴仍按剪贴板与容量。

## 高级组件

导航、组合、规划、记录、反馈、输入、数据、浮层八类，都在 `shared/ui/widgets`，一文件一个。演示分七页：`Advanced` 放导航与组合，`Planner` 放规划，`Records` 放记录，`Feedback` 放反馈，`Extended` 放输入，`Chart` 放图表与仪表，`Data` 放数据与浮层。

### 导航

| 组件 | 形态 | 说明 |
| --- | --- | --- |
| `AppBar` | W | 标题 + 右端动作，动作带 tag |
| `NavigationBar` | W | 三格底部导航：`surface` 条上内嵌选中胶囊 |
| `Tabs` | W | 三页签，选中格整格换成 accent 纸 |
| `PageIndicator` | C | 轮播点，`dot_at` 在点中心给出 `TOUCH_MIN` 宽的命中区，`fit` 收起放不下的点 |
| `Pager` | W | 横向卡片条：`card_width` / `pitch` 从 `rect` 推，`turn` 把拖动距离换成索引，`page_at` 给点按；索引、拖动与量到的条带归 `PagerState` |
| `Carousel` | C | `Pager` 的布局 + 底部驻留条：`progress` 说下一张还剩多少，`running` 由页面的开关给；本页默认不自动播放；驻留与自动播放归 `CarouselState` |
| `Breadcrumb` | W | 斜杠分隔的路径；末段高亮，其余 muted，`current` 给末段序号 |
| `Pagination` | W | 上一页 / 页码 / 下一页；越界端 `tag = 0`，每格至少 `TOUCH_MIN` 高 |

### 组合

| 组件 | 形态 | 说明 |
| --- | --- | --- |
| `Accordion` | W | 标题 + 展开体（同一张纸内），`open` 由页面给 |
| `Segmented` | W | 三段互斥选择 |
| `Stepper` | W | 三步行进器，`current` 高亮 |
| `ButtonGroup` | W | 把相邻按钮的圆角拼成一组，框线仍由各按钮自己画 |
| `SplitButton` | W | 主按钮 + 右端动作格，两半各带自己的 tag |
| `Fab` | W | 圆形强调按钮，直径至少 `TOUCH_MIN` |
| `AvatarGroup` | W | 叠放头像，露出 `visible` 个，末尾写出剩余数 |
| `Kbd` | W | 键帽：surface 纸、muted 边、等宽短标签 |
| `Stat` | W | 大数字 + 小标签 + `Trend::{Up, Down, Flat}` 箭头 |
| `ToggleGroup` | W | 横向互斥/多选格，选中项整格换 accent 纸 |

### 规划

| 组件 | 形态 | 说明 |
| --- | --- | --- |
| `Wheel` | C | 通用单列滚轮：`Labels::Fixed` 任意文案或 `Labels::Numbers { min, max, step, pad }`；拖动跟手、松手动量（投影 `v²/2a`）、吸附、端点回弹、可选循环；选中带（上下两条线）固定在中间行，不随滚动移动；可见行 3~7、行高 28~44，全从 `rect` 推；`Grab` 收按下 / 逐样本 / 抬手（复用 `scroll::Drag`），`Columns` 让单轮与多列轮共用一套按列拖动，`Wheel` 把 `WheelState` 与当前 `Grab` 收成一个值 |
| `MonthGrid`（`calendar`） | C | 7×6 月格，格宽/格高从 `rect` 推、上限 48；`fits` 判断父层是否够大，`day_at` 与绘制共用 `Metrics`；上一月 / 下一月是父层自己的 tag |
| `DatePicker` | C | 日期弹窗：body 够大时月格 + 上/下月，否则年/月/日三滚轮；年 1970–2100 不循环，月/日循环，月长变化把日夹回当月；三列实现 `Columns`，状态归 `picker::Dialog` |
| `TimePicker` | C | 2~3 列时/分/秒滚轮，列间画 `:`；`column_at` 与绘制共用列几何，秒列可选；三列同样实现 `Columns` |
| `Rating` | C | 五个 44×44 槽，整星输入 0–5；半星只做只读填充，星形用 12 行横向 span 表画 |
| `ColorPicker` | C | 132×132 饱和/明度方（12×12 块）+ 16 px 色相条 + 44 px 色块；点与拖共用 `point_at`，色相走 `iot_core::light::hsv_to_rgb` |

### 记录

| 组件 | 形态 | 说明 |
| --- | --- | --- |
| `TreeView` | C | 44 px 行，10 px 缩进，展开箭头；`count` 只画前 n 行，`row_at` 给可见行，展开位图归页面 |
| `Timeline` | C | 40 px 行，左轨 + 圆点，时间与标题两列 |
| `Heatmap` | C | 53×7 格（4 px 格 + 1 px 缝），档位由种子确定性推出，`cell_at` 与绘制同源 |
| `ReorderableList` | C | 32 px 行；绘制体与右侧 44×44 手柄是两个节点，标签侧拖动归滚动，手柄独占换行；换位是 `remove(old)` → `insert(clamped)`，抬手落位；顺序、提起行与落点归 `ReorderState<N>` |

### 反馈

| 组件 | 形态 | 说明 |
| --- | --- | --- |
| `Banner` | W | 消息 + 动作 |
| `Toast` | W | 底部浮层提示：`surface` 纸 + `Tone` 色描边，可选动作；`ToastHost` 负责排队、计时与点按关闭 |
| `Skeleton` | W | 三条 12 px 灰条加 4 px 间距，正好填满一个 44 px 触摸目标 |
| `LoadingOverlay` | W | 半透明遮罩 + 文案，`on` 控制显隐 |

### 输入

| 组件 | 形态 | 说明 |
| --- | --- | --- |
| `SearchField` | W | 放大镜槽 + 值/占位；点一下把整页交给 `widgets::keyboard`，选中后同 `TextField` |
| `FilterChips` | W | 三枚可多选 chip，选中项是位集 |
| `FormField` | W | 标签 + 值 + 提示；`State::ERROR` 画错误边 |
| `NumberField` | W | 数值 + 减/加两个 44 px 热区 |
| `Keypad` | C | 4×3 电话键盘，`key_at` 与 `draw` 共用 `KEYS` |
| `RangeSlider` | W | 一根轨道两个旋钮；滑动时较近的一端跟手，两端不交叉；`RangeState` 持有值 |
| `PasswordField` | W | 掩码值按 `masked` 数画星号，`reveal` 还原原文 |
| `OtpInput` | W | 一格一位的验证码，`focus` 标出当前格 |
| `TextArea` | W | 多行字段，按 `\n` 分行、`rows` 补空行，整框是一张带边的纸 |
| `Combobox` | W | 输入框 + 可展开的选项表；`open` / `selected` 由页面给 |

### 数据

| 组件 | 形态 | 说明 |
| --- | --- | --- |
| `Table` | C | 表头 + 四行固定格，列宽均分；行高 `LINE × 2 + 4 = 28` |
| `Chart` | C | 柱状条，值 0~100 |
| `Gauge` | C | 半圆表盘 + 指针 |
| `SwipeAction` | C | 行左滑露出动作带，内容随位移滑出盒子，`REVEAL_MAX` 封顶；选中态只表示被挑选，页面不应把 `reveal` 映射成 `selected` |
| `Sparkline` | C | 折线走势 + 基线 + 末点；值按 `min`/`max` 归一 |
| `Card` | W | 抬起的面：surface 纸、一圈边、可选标题 |
| `Descriptions` | W | 固定 N 行键值，左标签右读数 |
| `EmptyState` | W | `Tone::{Empty, Error, Success, Warning}` 四态的标题 + 提示 + 可选动作 |
| `CodeBlock` | W | 固定宽度多行代码纸，按行 `nowrap` |
| `Grid` | W | 固定列数的等宽格，子组件由闭包按标签造；只支持同构子项 |
| `DataTable` | C | 三列表头 + 任意行，`row_at` 跳过表头 |
| `TreeTable` | C | `(depth, name, value)` 行：深度缩进名称，值靠右 |
| `Cascader` | W | 多列级联选择，每列选中项高亮 |
| `Legend` | C | 色块 + 文案横排，颜色由调用方给 |
| `LineChart` / `AreaChart` | C | 0~100 折线；`area` 把线下填成 `selection` 纸 |
| `PieChart` | C | 权重扇区，五色循环；`donut()` 留空中心 |
| `Waveform` | C | 有符号采样绕中线画竖线 |
| `Spectrum` | C | 每频段一根从基线升起的实心柱 |
| `Compass` | C | 航向表盘：四向刻度 + accent 指针 |
| `SignalBars` | C | 逐级升高的信号柱，前 `level` 根点亮 |
| `BatteryIndicator` | C | 电池壳 + 百分比填充 + 充电标记；低于 20% 转 danger |
| `AudioLevel` | C | 水平电平条，65% / 85% 以上转 warning / danger |
| `Clock` | C | 静态表盘，时 / 分 / 秒三针 |

### 文字与动效

| 组件 | 形态 | 说明 |
| --- | --- | --- |
| `Mark` | W | 高亮一段字节区间 |
| `Blockquote` | W | 左侧 accent 竖线 + muted 引文 |
| `Icon` | W | 单个字形，尺寸可给 |
| `QrCode` / `Barcode` | C | 只画调用方给的模块 / 位序列，不内置编码器 |
| `Markdown` | W | 行级子集：标题 / 列表 / 引用 / 围栏代码 / 段落 |
| `Shimmer` | C | `percent` 扫光带；值由页面驱动 |
| `Typewriter` | W | 只显示前 `visible` 字节，可选光标 |
| `Collapse` | W | 高度按 `percent` 开合，内容裁剪 |
| `Slide` | W | 子项按 `dx` 右移，起步态由页面给 |
| `Fade` | C | 按 `percent` 画前景色透明度 |
| `Scale` | W | 按 `percent` 缩放盒子，子项尺寸不变 |
| `Ripple` | C | 扩张的圆环，随 `percent` 变淡 |

### 浮层

| 组件 | 形态 | 说明 |
| --- | --- | --- |
| `Dialog` | C | 不透明遮罩 + 居中卡片，`action_at` 分确定/取消 |
| `PopupMenu` | C | 不透明遮罩 + 挂在触发按钮下的三行菜单，`item_at` 分行，选中行高亮 |
| `Sheet` | C | 不透明遮罩 + 贴边抽屉（`Edge::Bottom` / `Edge::Left`），`row_at` 分行，演示用底部 |
| `ContextMenu` | C | 在按下点附近立菜单，`resolve` 把行号或 dismiss 翻成意图；卡片夹在面板内 |
| `Picker`（弹窗框） | C | scrim + 居中卡片 + 标题 + body + Cancel/OK；卡片 `min(rect − 2×8, 360×480)`，动作带 32~44，`action_at` 分确定 / 取消 / 点遮罩；scrim 只铺卡片四周的条带与四个角，卡片 body 重绘不产生混合。`Dialog` 还持有 open、年/月/日滚轮、月格与时/分/秒，`hit` 分 OK / Cancel / 上/下月 / 日格，`column_at` / `step` / `end` 自己管滚轮手势，页面只传 overlay 矩形与语言 |

所有可点控件都报 tag：Widget 用 `Style::tag`，Canvas 叶子（Dialog、Keypad、Table、Chart、Gauge、SwipeAction）在声明时给节点本身带 tag；示例页的 `claim`/`handle_event` 消费自己的采样后回 `None`；只有 Menu / Lighting 这类产品页回 `BusinessIntent::{Menu,Lighting}`，跨页动作才进分派表。tag 与“坐标 → `(tag, value)`”的算法都归组件：`table::{TAG,row_at}`、`chart::{TAG,column_at}`、`gauge::TAG`、`heatmap::{TAG,cell_at}`、`pager::{TAG,CARD,page_at}`、`carousel::{TAG,CARD}`、`reorderable_list::{TAG,HANDLE_TAG,handle_at}`、`keypad::TAG` 各自导出常量与命中函数，页面不再为每个族写一个 `Action` 变体，也不再做 `tag - 基数` 的反解。浮层项（菜单三行、抽屉两行）不是声明节点，`popup_menu::tap` / `sheet::tap` / `dialog::tap` 用同一套几何给出 `(tag, value)`；页面只把结果落到自己的记录上。

`Data` 的 Dialog、PopupMenu、Sheet、ContextMenu 都是声明在 `Scaffold` 之后的根节点：`absolute`、`320 × 228`，各占一个自绘叶子、常驻声明、按开合绘制，盖住标题与整页内容，所以既不随列表滚走，也不靠半透明遮罩透出底下的控件。菜单锚在触发按钮下边缘（快照里发布 `menu_anchor`，绘制时夹在内容区内），抽屉从内容区底边升起，上下文菜单在按下点附近的快照锚点立卡片；浮层打开时 `claim` 先收 Tap，点项选中并关闭，点遮罩或外部关闭。

`Pager` 与 `PageIndicator` 在 `Advanced` 里共用同一个索引（`PagerState` / `CarouselState` 持有）：卡片能拖、能点，圆点能点，三种输入都落到同一张卡片上。卡宽与步距从滚动条带宽度推导，不写死像素。

### 点击矩阵

| 页 | 可点 | 纯装饰 |
| --- | --- | --- |
| `Advanced` | `AppBar` 动作、三个导航格、三个页签、每个圆点、两张卡片条各自的每张卡片、`Auto` 开关、`Accordion` 头、三段选择、分页条的上一页 / 页码 / 下一页、`Stepper` | 当前页签、导航胶囊与驻留条的高亮本身 |
| `Planner` | 上一月 / 下一月、每一天、小时滚轮（拖动或点行）、`DATE` / `TIME` 两个按钮、弹窗里的年/月/日滚轮、月格日与上/下月、Cancel/OK、五颗星、色相条与色方 | 月格里的空格、星期头、滚轮两侧的 `:` |
| `Records` | 六行树、四条时间线、每个热力格、每行的 44 px 手柄 | 时间线左轨、热力图月份标签 |
| `Feedback` | 横幅动作、toast、占位切换按钮、遮罩文案 | `Skeleton` 灰条、`Divider` |
| `Extended` | 搜索框、三枚 chip、表单、数值加减、12 个键格、区间两端、密码显示、四格验证码、组合框与展开项 | — |
| `Chart` | 每根柱、表盘、折线列、面积图列 | 图例、电平、时钟与环形进度 |
| `Data` | 四行表格、数据表格行、树表格行、级联格、滑动行、空态、对话框两项、菜单/抽屉/上下文菜单的触发按钮与打开后的项 | 表格底纹 |

判据是“有没有动作”：装饰组件不带 tag，点了不动；带 tag 的控件根节点本身就是热区，页面不需要再猜内部布局。按下与拖动由 `shared/ui/interaction/scroll/mod.rs` 的 `Scroller` 仲裁：先记按下点与 tag，位移不超过 `DRAG_SLOP` 就是 Tap，超过就由纵向拖动认领滚动区，横向拖动在 `Style::slide()` 标过的控件上转成 `Slide`。这个能力随 tag 一起由 `Layout` 发布（`layout.slides(x, y)`），页面不再给 `Scroller` 传判断闭包；首个认领者独占本次手势。Canvas 叶子（表格、图表、表盘、键格）也必须带 tag——不带时按下点的 tag 为 0，滚动区直接把这次手势认领成拖动，抬手的 Tap 被当成 `Release` 吃掉，叶子里的行、柱、盘、格就全点不动。拖动后的抬手在线上仍是一枚 `Tap`，所以页面的 Tap 分支要先问 `Scroller::dragging()`：`Advanced` 的卡片、`Extended` 的键格、`Chart` 的柱与列、`Data` 的行与格都在拖动抬手时什么都不选，下一次拖动照常滚。

### 尺寸自适应

- 可点元素的下限是 `TOUCH_MIN = 44`：`Tabs` / `Segmented` / `Stepper` / `NavigationBar` 行高、`Accordion` 头、`Banner` 动作、`NumberField` 加减、`Keypad` 单格都按它取。
- `Scroller` 的滚动体是 `stretch` 的：一行拿到内容宽，所以 `grow(1) + basis(0)` 的分格能真分到宽度；不拉伸时这类行只按子节点的自然宽度算，`basis(0)` 让整行塌成 0。
- Canvas 组件从 `rect` 与文字度量推尺寸：`Table` 表头 `LINE + 4`、行高 `LINE × 2 + 4 = 28`（`TABLE_H = 128`）；`Dialog` 动作带 `TOUCH_MIN`，卡片高由动作带、标题/正文行与 `MARGIN` 相加；`Chart` / `Gauge` / `Keypad` 随 `rect` 缩放；`SwipeAction` 的露出宽度仍以 `REVEAL_MAX` 封顶。
- 页面自绘叶子的高度用 `page::TOUCH` 的整数倍，例如表盘/图表两行、键格四行，不写示例魔法数。
- 日期/时间组件不读面板常量，也不写死 306 / 42 / 32：`Wheel` 的可见行由 `rect.h / 28` 取 3~7 的奇数、行高 `rect.h / 可见行` 封顶 44；`MonthGrid` 的格宽 `(rect.w − 6×1) / 7`、格高 `(rect.h − 12) / 6`，都封顶 48；`Picker` 卡片 `min(rect − 2×8, 360×480)` 居中。320×228、480×320、800×600、240×180 四组尺寸各有一条测试。
- 父层按 `fits` 选形态：`MonthGrid::fits` 要求 28 px 格，320×228 的弹窗 body 只有 140 px，所以 `DatePicker::kind` 自动选三滚轮；480×320 以上才出月格。小屏不把月格压到 21 px。

### 重绘范围

页面不指定重绘矩形：布局后框架按节点指纹（`Style` + 文本 + 自绘叶子的 `state`）自己推导 damage，结构变了才整帧。自绘叶子用 `Ui::custom_state(style, state, painter)` 声明一个覆盖其绘制的 `u32`；`Ui::custom(style, painter)` 表示不描述像素（快照一动就重画）。这个 `u32` 由视图自己的 `Hash` 决定：视图 `#[derive(Hash)]`，会动但不出现在画面上的字段（如滚轮的 `moving`）手写 `impl` 排除，再用 `ui::hash_of(&view)` 取值——框架与页面共用同一份 FNV-1a（`ui::layout::hash`），不再各算一套。叶子的整块矩形都由自己上色时加 `Style::cover()`，框架才会跳过被它盖住的节点。partial 帧先把 damage 铺回底色，再按树序重画相交节点，后画的卡片和 scrim 会盖回去。实测与数字见 `records/iot/panel-buffering.md`。

## List

`shared/ui/widgets/list.rs` 一个组件做三件事：列表、下拉刷新、上拉加载。两种边缘手势共用一个滚动区，拆成两个组件只会重复 offset 与拖动状态。

| 项 | 约定 |
| --- | --- |
| 行 | `ROW_H = TOUCH_MIN` 起，行由 `ListSource` 提供；`SwipeAction` 只画动作带，行内容交给 `ListTile` |
| 内容高 | `content(rows) = rows * ROW_H + FOOTER_H`，页脚始终在内容里，`max` 不跳 |
| 下拉 | `ScrollConfig.pull > 0` 才允许顶端过拉；松手时过 `PULL_MIN = 28 px` 就刷新 |
| 上拉 | 距底 `LOAD_AHEAD = 24 px` 内松手、且行数与上次请求不同，才请求下一页 |
| 页脚 | `More::{Idle, Running, End, Failed}` 四态，失败后允许再拉 |
| 回答 | 页面处理完数据后调 `loaded(rows, end)`；失败调 `failed()` |
| 删除 | 行左滑露出的动作带由页面自己管，`ListState` 只收 `reveal: Option<(row, px)>` |

`ListState` 不碰数据：`ListViewData` 收 `ListSource`、`ListWords`、offset、pull 和两个边缘状态，`draw` 一次画完可见行与页脚。`asked_at` 记住上次请求时的行数，同一行数不会连发；`reset()` 清掉拖动、边缘和请求记录。

`List` 页是演示：34 行、每页 8 行、每次 600 ms 假工作；下拉把列表重置回第一页，上拉续页直到 `End`，左滑再点动作带删行，点行本身选中。没有行时居中显示 `EMPTY`，下拉指示器浮在顶端。

## 可选组件

| 组件 | 判断 |
| --- | --- |
| `RichTextEditor` | 选区与撤销成本高 |
| 页面转场 / `Hero` | 需要渲染层的不透明度与位移变换；`Slide` / `Fade` / `Scale` 只做构建期的单帧状态 |
| `SplitView` / `Masonry` | 桌面或多列，不适合本面板 |

已落地：`Wheel` / `MonthGrid` / `DatePicker` / `TimePicker` / `Rating` / `ColorPicker` 在 `Planner`，`TreeView` / `Timeline` / `Heatmap` / `ReorderableList` 在 `Records`，`Carousel` 在 `Advanced`。`PageView` 不单独做：`Pager` + `PageIndicator` 已经覆盖翻页与定位。`QrCode` / `Barcode` 只负责画位，编码器不在这一层。

明确不做：`Map`、`Video`、`Lottie`/`Rive`、`Hover`、`Mouse`、`Semantics`、`RTL`、`MediaQuery`。不是能力不够，是没有输入设备、读屏或多尺寸。

## 多语言

两层：文档本身中英双语；面板文案由 `shared::i18n` 提供。

词汇是枚举 + 穷尽匹配，漏翻即编译错；每种语言一个 catalog 文件（`i18n/en.rs` / `zh_hans.rs` / `zh_hant.rs`），`msg.rs` 只留枚举与分发：

```rust
pub enum Lang { En, ZhHans, ZhHant }

pub enum Msg { CameraTitle, NoCam, /* ... */ }

impl Msg {
    pub const fn bytes(self, lang: Lang) -> &'static [u8] { /* ... */ }
}
```

页面在 `root` / `declare` 顶部取一次 `lang`，再建局部闭包 `let t = move |msg: Msg| msg.bytes(lang);`，静态词写 `t(Msg::X)`；`format_*`、`const fn` 与 helper 仍显式收 `lang`。

| 层 | 入口 | 说明 |
| --- | --- | --- |
| 构建期 | `IOT_LANG=en\|zh\|zh-hant` | 与 `IOT_BOOT_PAGE` 同一套 `option_env!` + 解析；`zh-tw` / `zh-hk` / `zh-mo` 是繁体别名 |
| 运行期 | `SettingsIntent::SetLang` | `Menu` 的 `EN` / `中文` / `繁體` chip；`services::settings` 写 `DeviceState.lang` |
| 快照 | `FrameSnapshot.lang` | 页面只读快照 |
| 组件 | 只收 `&[u8]` | 翻译在页面完成 |

所有页面共用一条重绘判据 `Repaint::Page`：页戳、`lang`、`theme`、`backed`、`glow`、`backlight` 或本页快照任一变化就重绘，页面只声明 `Repaint::Page`（浮层页用 `PageOrOverlay`），不再各写一枚 `*_moved`。纯滚动也只剩一个入口：`PageSnapshot.scroll` 的 `ScrollFrame` 由 `Services::snapshot(page)` 从当前页的宿主取一次，`settled()` 清掉各区偏移与 `moving`；`PageDescriptor::with_scroll()` 只是开关；两个只靠滚动动的页（`Text` / `List`）用 `PageDescriptor::scrolling(view)` 一次写完这组声明，`*_shift` 不再逐页复制。

默认 `en`，与现有面板文案一致；`IOT_LANG=zh` 构建简体面板，`IOT_LANG=zh-hant`（或 `zh-tw` / `zh-hk` / `zh-mo`）构建繁体面板。

版面约束：

- 读数行定宽 `page::FIELD_W = 84 px`（14 个 ASCII 格），值槽 `page::VALUE_W = 66 px`（11 格）右对齐；值超宽保留自身宽度而不截断，所以标签用短键。
- 长文案走 `Title`（整行）或 `EmptyState` 的两行。
- `text::fit` 的 `~` 是兜底，不是设计；每条读数标签都要有宽度测试。
- 点阵 `ui12.bin` 覆盖 GB2312 + Big5；缺字画 □。新文案要重跑 `iot-tool font --merge <bdf> --chars <list>`，并让 `every_word_the_panel_prints_has_a_bitmap_glyph` 通过。
- SSID、MAC、IP、日志是数据，不翻。

不做：RTL、ICU 复数/性别/插值、locale 数字格式。

## Cell 绘制

`ListTile` 是最小样板：

```rust
pub fn draw(&self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
    // 选中底 + 四段文字，0 个节点
}
```

列表只排可见行：

```rust
for (band, index) in list_window(top, rows, total).enumerate() {
    let row = Rect::new(area.x, area.y + (band * ROW_H) as i32, area.w, ROW_H as i32);
    tile(index).draw(canvas, row, theme);
}
```

`Chart`、`Gauge`、`Keypad`、`Scrollbar` 与 `Feed` 同样走 `Ui::custom(painter)`，每片叶子一个 painter；`PAINTS = 16` 是整页上限。`Feed` 只排可见行，行数不换成节点。绘制与命中共用同一份几何：页面的 `shape` 模块仍是唯一来源。

## 几何发布

`on_input` 不缓存几何：`Ui` 布局完一帧后，框架把每个带 tag 的节点收进 `ui::layout::Layout`，一条 `Hit { tag, slide, z_index, rect, interaction }` 就是一次命中，随输入一起交给页面。`on_input(op, state, layout)` 用 `layout.hit(x, y)` 取最上层命中（`at` 只要 tag、`slides` 只要横向拖动能力）、`layout.rect(tag)` 取自己画的那块、`layout.scroll(area)` 取滚动框；矩形里的滚动偏移已经应用，命中不再自己加 offset。命中取**最上层**：同一坐标上后声明的盒子盖住先声明的，`hit` / `at` / `rect` 都从后往前找，和绘制顺序一致。被滚动框裁掉的那部分不参与命中：`hit` 不只问盒子的矩形，还问它落在所属滚动框里的那一段，滚到标题底下或屏外的控件不会接住手指；`rect` 仍报完整盒子，滑杆与菜单锚点要的是整块几何。`Layout` 带页戳：与 `state.page()` 不符时框架给 `Layout::EMPTY`，上一页的矩形不会落到这一页的点击上。

框架在输入边界把 `Layout` 包成 `shared::ui::interaction::target::Target`：`Press` / `Tap` 带点，`Target::path(x, y)` 按堆叠序给出该点下的整条命中链；`Drag` / `Swipe` 只带手指。持有中的手指由 `Pointers` 记着落点，`Services::on_input` 在 `observe` 吃掉租约之前先读 `Pointers::tag`，`Target::with_held` 让后续事件回到同一控件，页面不必自己配对。

控件把角色写在声明处：`wheel::HourWheel`、`color_picker::Swatch` 在自己的 `build` 里，`picker::PickerViewData::declare` 在自己的声明里 `.interact(role, a, b)`；页面自绘的画布（表格、图表、树、时间线、热力图、翻页条、圆点、轮播）在 `root` 声明时同样标角色。`services/gesture.rs` 的 `claim` 沿 `Target::path` 取第一个带 tag 的命中，按角色用 `day_at` / `star_at` / `row_at` 换成 `Tap` 的 `value`，或把盒子与坐标写进 `Wheel` / `WheelEnd` / `Point`——`GestureIntent` 自己带 `rect`/`tag`，页面与 controller 都不必预先收盒子。角色只是不透明数字，常量在 `shared/ui/foundation/role.rs`，含义只在 `services/gesture.rs` 一处解开；无 tag 的高 z 节点是背板，`claim` 走到它即 `None`。

页面在 `apply` 里要用的盒子（滚动宿主、滑轨、翻页条、列表、菜单锚点）不再逐帧量：滚动宿主仍由 `LocalPage::remeasure` 收下 `Scroll` 的矩形，其余控件的盒子随 `GestureIntent` 到达，`apply` 不碰 `Layout`，`apply_never_reads_the_layout` 钉住这一点；从画里读出的量（滑杆行程 `pct`）直接写进意图，不把坐标带进 `apply`。`PAINTS = 16` 是每页自绘叶子上限，`MAX_TAGS = 32` 是每帧能报的 tag 数（`Menu` / `Widgets` 的 24 个按钮最宽），`every_page_reports_all_its_tags` 钉住不静默截断。

tag 编号分两处：页面自己的控件用 fieldless `#[repr(u16)] enum Action`（`tag()` 是判别值、`ALL` 列出每个变体、默认 `from_tag` 线性扫 `ALL`），组件族的 tag 由组件模块自己的 `TAG` / `CARD` / `ROW` / `ITEM` 常量给出——`table`、`chart`、`gauge`、`heatmap`、`pager`、`carousel`、`dots`、`reorderable_list`、`keypad`、`keyboard`、`picker`、`dialog`、`popup_menu`、`sheet`、`tree_view`、`timeline` 各占一段编号。页面的 `Action` 因此只剩它自己画的按钮；跨页重号无妨（`Layout` 带页戳），同页重号由每页那份显式 `tags()` 清单的测试拦住。子格（日历的一天、一颗星、弹窗月格的日、表格的行、图表的柱、热力图的格、列表行）不再合成 tag：它们共用族基础，下标走 `GestureIntent::Tap { tag, value }` 的 `value`，页面一次 `match` 就分完。组件自己声明尺寸、tag 与指纹：`ui.add(calendar::Calendar::new(tag, year, month, day).width(w))`、`wheel::HourWheel::new(tag, view, labels)`、`rating::Stars::new(tag, count, whole)`、`color_picker::Swatch::new(tag, picker)` 各自把 painter 交给 `Ui`，页面只给数据和 tag；`PickerViewData::declare(ui, overlay, lang)` 自己声明卡片与 0..3 列，页面不再分配槽位。

## 命中与事件

### 页面的处理顺序

一帧的手势只走一条链：`ScrollPage::on_target` 先 `gesture::claim` 沿命中链给出 `GestureIntent`，滚动宿主 `Scroll::feed` 拿走自己那份，剩下的先问页面 `on_target`（给自己翻译原始手势的 body），再交给 `handle_event`。盒子的回答决定抬手：页面认领的 Tap 与滑杆的 `SlideEnd` 仍到 body，只结束滚动的抬手不到 body，否则一甩就会选中起点那格。默认顺序只有两步：先问 `controllers()`，任一 `Handled` 就到此为止；没被认领的 `Tap` 才落到 `on_action(tag, value, state)`，其余手势到页面即止。`on_action` 是页面唯一的事件入口：滑轨、键格、揭示动画、浮层开合与弹窗导航都由控制器收掉，只有需要页面改记录或给业务意图的 tag 才到这里。浮层共用 `shared/ui/interaction/overlay::State`（trigger / dismiss tag、open、anchor）：触发控件的 `rect.bottom()` 直接成为锚点，页面不再拿 `rect`。滚动宿主的 `on_leave` 先归零滚动、重置控制器，再转给页面；自持滚动的页面在 `tick` 里推进自己的盒子。

- 顺序只写一遍：`services/gesture.rs` 的 `claim` 沿 `Target::path` 从最上层往下取第一个带 tag 的命中，按节点上的角色换成 `GestureIntent`；页面没认领的输入才落到 `Scroll::feed`，被控件捕获的手指不落到滚动，所以拖动中的抬手不会同时被当成滚动。`GestureIntent` 不出页：页面只实现 `on_action` 与 `controllers`，默认的 `handle_event` 把控制器之后剩下的 `Tap` 解成 tag 与线值，示例页随后 `apply` 为空。浮层的开合只看节点上的 `.z_index()` 与 tag，页面不再列来源，也不实现统一 trait。
- Widget：可点的组件带 `Style::tag`（横向拖动能力再加 `Style::slide()`），几何由框架的 `Layout` 发布，`layout.hit(x, y)` 得意图编号与能力、`layout.at(x, y)` 只要编号。
- 手势：`GestureIntent` 是页面内采样词汇，tag / `rect` / `value` 留在这一层；跨页只有产品意图（`Menu` / `Lighting` / 导航 / 网络 / 音频 / 播放 / 设置）经 `BusinessIntent`。
- 滚轮：`GestureIntent::{Wheel, WheelEnd}` 不带轮组编号，带 `rect`（本帧的轮子盒子）；只由 Planner 的 `claim` 消费，直接交给 `picker::Dialog` 或页面的 `wheel::Wheel`，不进业务层。
- Cell：页面 `shape` 常量算矩形，和绘制共用。
- `NodeId` 只在一次声明内有效，不跨帧保存；要稳定标识用 `tag`。
- 浮层用 `absolute` 子节点声明；flex / wrap / scroll 的盒子都会摆它的出流子节点，根节点上只挂一个 `absolute` 也能量到尺寸。`Toast` 是根部兄弟节点：`bottom` + `z_index` 压在页面上，关闭时页面不声明它；其余浮层仍放在 `stack` 里，可见性由页面决定。
- 组件不认 `InputEvent`；`on_input` 把 `InputIntent` 翻成页面自己的动词（示例页）或产品意图（Menu / Lighting）。
- 按住状态是页面自己的 latch（滑块记在页面快照的 `pressed`），每次手势收尾（`Release`、抬手、按住没变成滑动）都要清零：latch 留着时 2 px 的位移就会被判成拖拽，下一次点按永远变不成 `Tap`。

## 预算与测试

| 项 | 手段 |
| --- | --- |
| 节点 | `ui.node_count()` |
| 文本 | `ui.text_bytes()` |
| 颜色 | 整页 `MAX_COLORS` |
| 黄金图 | 页面表一条一页一态；`Advanced` / `Planner` / `Records` / `Feedback` / `Extended` / `Chart` / `Data` / `List` 各两条 |
| 命中 | 绘制矩形与 headless 矩形一致 |

改完跑：

```sh
cargo test -p iot-app --lib --no-default-features --features host
moon run iot:check-s3
moon run iot:check-c6
moon run iot:check-host
```

## 新增组件

1. 定形态：行数随数据增长就 Cell；要持手指和局部状态就 Controller；否则 Widget。
2. props 全 `Copy`，文本 `&[u8]`，可选槽用 `Slot`。
3. 只用 `Theme` 现有 token；要新色先改 `Theme`。
4. 实现 `Widget` 或 `Cell::draw`，单实例 ≤5 节点。
5. 写黄金图 + 命中测试；更新本文清单。
6. 不新增 Cargo feature；未引用的模块由链接器丢弃。

## 参考

Flutter 的 [Widget 目录](https://api.flutter.dev/flutter/widgets/widgets-library.html)、[`ListTile`](https://api.flutter.dev/flutter/material/ListTile-class.html)、[`WidgetState`](https://api.flutter.dev/flutter/widgets/WidgetState.html)、[`ButtonStyle`](https://api.flutter.dev/flutter/material/ButtonStyle-class.html)；MUI 的组件分类；shadcn/ui 的组件表与 `data-state`；LVGL 的 parts/states；Rust 生态的 embedded-gui 与 Guillotine 只作 API 对照，不引入依赖。
