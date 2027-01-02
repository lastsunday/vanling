+++
title = "架构"
weight = 10
+++

# 架构

## 概览

以意图(Intent)为触发点、按帧推进的状态机

### 流程

1. 初始化芯片获取外围设备(总线和引脚),日志,堆(射频，其他),堆剩余容量调用钩子
1. 根据总线和引脚进行接线创建板子,获取板子对象,定时源,软中断
   1. 获取持久化仓库
1. 根据定时源，软中断创建和启动RTOS
1. 合并产品运行和网络运行到同一任务里
   1. 产品运行
      1. 从板子获取输出表面列表
      1. 从板子获取输入事件列表
      1. 从板子获取姿态传感事件,开启状态,能力
      1. 从板子获取声音事件,开启状态
      1. 记录各个特性的需求
      1. 从板子获取喇叭对象,开启状态
      1. 从板子获取摄像头对象,开启状态
      1. 创建渲染器
      1. 遍历表面,按角色建灯渲染器或屏幕渲染器,把摄像头交给屏幕
      1. 创建设备管理器,将各个特性和需求,参数,覆盖参数传入设备管理器
      1. 创建配置器,喇叭共享对象,需求共享对象
      1. 根据喇叭共享对象，需求共享对象来启动主流程
         1. 有喇叭共享对象和软中断
            1. 定时运转的声音播放引擎
            1. 输入事件引擎
            1. 渲染引擎
         1. 有喇叭共享对象,没有软中断
         1. 没有喇叭共享对象
   1. 网络运行

## 分层

`iot-core(纯逻辑、驱动接缝与像素/字形) → iot-chip-esp(esp 家族运行时) → iot-bsp-esp(每板接线) → iot-app(产品页面与状态机)`

- **接线只出现在 `bsp/` 板模块**：`Board::new(Peripherals)` 内固定引脚；业务代码禁止出现引脚号
- **bsp-esp 内部分两层元件**：`components/` 是实际元件（芯片驱动，参数化总线与引脚，不认板）；`virtual_components/` 是抽象元件（由实际元件组装而成的虚拟器件，如 `Screen` 把 ST7789 面板、背光与内部 SRAM 条带组装成 `ScreenSurface`）。板模块只做选引脚与装配，元件本身跨板通用；S3 面板用 320×24 条带（`PANEL_STRIP` 15,360 B，10 带/帧），相机 DVP ring 是独立的 `FRAME_ARENA`（160×120×2 = 38,400 B），两者不共用帧缓冲
- **`core::ui` 只认像素与字形**：`Canvas` 持有面板尺寸、ground 与当前条带/整帧像素切片，不关心整屏缓冲是否存在；`font` 只做字模，`typeset` 做禁则与换行，`layout` 是 Flutter 词汇的盒模型（flex/wrap/stack/scroll），`panel` 是从字面推出的面板度量。它不认页面、快照、网络、产品或芯片；页面壳（`shared::surface::Panel`）与版式（`shared::page`）、页面视图与网络几何都在 `iot-app`，因此仍可在宿主机测试而不依赖屏幕
- **bsp 只送去画，不认页面**：`bsp-esp` 持有面板条带、DMA、面板与相机采样，经 `core` 的 `ScreenPainter` 接缝把 `ScreenTarget`（带当前 `band_top`）/`ScreenContext` 交给 app；页面状态与重绘门控在 app，bsp 不知道 `FrameSnapshot` 或任何页面类型
- **元件独立 feature**：每个元件一个 feature，在 `components/` 的 `mod` 处门控一次，off 即文件不存在；板 feature = 元件聚合清单（见 [features.md](@/development/iot/features.md) 模块轴）
- **iot-chip-esp**：芯片初始化、日志、RTOS、panic 定义；应用层入口宏 `#[esp_rtos::main]` 留在 app 的 bin 入口（`main.rs`、`bin/*.rs`）
- **iot-bsp-esp**：板差异收敛在 `type Board` 别名、`HEAP_BYTES`/`SETUP_HOST` 常量与每芯片的 `start_executors`（feed 落点 `Feed::Interrupt`/`Inline`），前者每板一个 `#[cfg(feature)]`、后者每芯片一个；开机流程本身共用且不含 `#[cfg]`
- **iot-app**：应用层，产品名 `vanling`；业务零芯片依赖；flash 与 RAM 容量走链接与分区，不进类型系统
- **命名约定**：板层用板名、应用层用产品名，不重复
- **纯逻辑但只有 bsp 内部用的模块留在 bsp**：`hardware.rs`（启动清单）不认板也不认芯片，宿主机可测。声音目录（哪个 `Sound` 是哪个 `.mid`、以及它怎么变成一帧）在 `iot-app`：板子的 `Speaker::play` 收的是 `Box<dyn SampleSource>`，帧而不是名字。字模、排版与布局在 `iot-core::ui`；页面壳、视图层与网络词在 `iot-app`。`core` 里留下 `geometry`/`light`（含 RGB565 打包与反色），因为页面与 `intent` 两边都要读；键盘属于 Network 页，术语在 `app::shared::intent`、几何在 `app::services::network::shape`
- **main 入口**：产品二进制入口（`bin/*-probe.rs` 是各自的探针入口）；芯片 init、堆、执行器与 `Wiring` 都在 `main.rs`，芯片族分支留在 `start_executors`。产品与面板 bench 共用这条启动路径，`panel-bench` feature 只决定最后调 `lib::run` 还是 `bench::run`
- **iot-tool 在这条链之外**：唯一不属于设备的 crate，生成固件资产（`font`、`midi`、`pinyin`），也替宿主编排板子（`flash`、`reset`、`log`）与镜像查询（`elf stack|ram|symbol|addr|disasm`），只调 `espflash`、`nm` 和 `scripts/iot-xtensa.sh --image` 里的工具链。**零依赖**——固件一改不该把生成固件资产、烧板子的那个东西改坏。裸金属的 `--workspace` 只剩 `lefthook.yml` 里那一条，已 `--exclude iot-tool`；`moon` 各任务都显式带 `-p`，本来就不碰它。入口是 `moon run iot:tool -- <命令>`、`iot:test-tool` 与 `iot:gen-midi-assets`

### 状态词汇：四道问题，各归一处

一次启动里「还好吗」有四种问法，存活期不同；混用会把持久事实当成运行期结论。

| 问题 | 类型 | 归属 | 存活期 |
| --- | --- | --- | --- |
| 这块板焊出来了吗 | `Backed` | `app::shared::model` | 组合点一次决定，运行期不变 |
| 启动时这个件答了吗 | `Presence` / `Evidence` | `bsp-esp::hardware` | 启动一次 |
| 这次启动算数吗（跨复位） | `ResetRecord` / `BootMode` | 规则 `core::boot`，寄存器 `chip-esp::boot` | RTC，跨复位 |
| 这次启动证明过自己吗 | `Readiness` | `core::boot` | RAM，复位即失 |
| 现在这个件答不答 | `Health` | `app::shared::model` | 运行期 |

`Readiness` 是 RAM 里那半边：首帧在每块有线屏上 `flush` 完、网络栈就绪（或这个构建本来没有 radio）两半都到，喂狗任务才调一次 `mark_healthy()` 清掉计数——时间不是证据。

命名跟着做的事走：一次性上报用 `*_reported`（`first_frame_reported`、`health_reported`、`chain_reported`），收下一个事实用 `note_*`，发出去用 `report_*`，盖持久标记用 `mark_*`。页面发布的数据叫 `*Snapshot`；活状态里那半份画出来的数据叫 `*ViewData`（`WheelViewData` / `PickerViewData` / `TimeViewData` / `ScrollAreaViewData`），与状态类型成对（`WheelState` ↔ `WheelViewData`）；`MonthDay` / `TimeOfDay` 是日期与时刻值，不做视图后缀。

## iot-app 内部分区

`app/src/` 按垂直切片组织：页面各自成片（小页一个文件，大页一个目录），跨页真相与词汇收在 `shared/`，组合根与表示层各自独立，接线只发生在组合根。

页面是设备当前的目的地，不是屏幕上的画面：`Route.needs` 只看板子接了什么能力；页面模型是否可用由 `Services::PAGES` 回答，物理面板是否存在由 `DeviceState::has_panel()`（`SurfaceRole::Screen`）单独回答。无面板但有 `page-model` 的构建（C6 远程场景）照样有真实落地页与按钮翻页，`Headless` 只属于没有 `page-model` 的构建；灯带、demand、服务器自动恢复与网络 setup 等物理/输出语义仍各自读取面板或能力。

| 路径 | 职责 |
| --- | --- |
| `lib.rs` | 组合根：取剩余能力、建 `DeviceManager`、启动全部应用工作者、等待协调者；`run` 是产品入口，`run_with` 多收一个由调用方装箱的系统，只有 `bench::run` 用它 |
| `main.rs` | 产品入口：芯片初始化、堆、执行器与 `Wiring`，最后按 `panel-bench` 选 `lib::run` / `bench::run` |
| `services/` | 产品服务（页面与设备自己的 `nav`/`light`/`settings`），一个服务一个垂直切片：页面是 `services/<page>/mod.rs`，输入契约在同目录的 `tests.rs`（布局、点击与声明预算共用 `services/testkit.rs`）；没有手势的小页（`env`/`input`/`splash`）仍是单文件，大页再按 `model` / `controller` / `shape` / `view` 拆。页面层是独立的一层：`services/mod.rs` 只在 `mod localpage` 声明处按 `page-model` feature 选 `localpage.rs` 或 `localpage_off.rs`，纯页面模块统一在 `localpage.rs` 内用 `#[path]` 声明、经 `pub use` 重导出，业务文件里不再出现页面门控；开启时 `Pages` 持全部页面字段与 `Pointers`，`get`/`get_mut`/`on_input`/`snapshot` 与生命周期都在 `localpage.rs`，各服务的页面半边放在同目录 `localpage.rs`；关闭时对应 `localpage_off.rs` 给同签名空实现，`headless::buttons` 接管按钮。这一层只有两种模块：Page（`impl LocalPage`，滚动页再由 `ScrollPage<B, N>` 托管滚动，拥有版式与手势翻译；有状态组件的原始输入留在组件内，页面只消费它给出的事件）与 Service（`impl Service`，拥有业务），两者互不调用，跨页只走 `BusinessIntent`；页面之间没有共用的输入骨架——顺序由帧自己给出：每个控件在声明处写一个不透明的交互角色（`Style::interact(role, a, b)`），`services/gesture.rs` 的 `gesture::claim` 沿 `Target::path(x, y)` 从最上层往下取第一个带 tag 的命中并按角色换算，持有中的手指由 `Pointers` 记着落点，页面只消费换算后的 `GestureIntent`，被页面放弃的输入才轮到 `Scroll::feed`。`mod.rs` 定义各平台共用的 `Service`（`apply` 收 `(&BusinessIntent, &mut DeviceState)`，不碰版式；Menu 的 `SectionUi` 示例页在 `claim`/`handle_event` 里消费自己的动词，`apply` 为空，页面私有的记录留在页模块，只有多页会读的状态才进 `DeviceState`；跨页意图只由分派表解开）、持有全部服务的 `Services` 与它那一张分派表（私有 `ServiceId`：`Page(PageId)` 或设备自己的 `Navigation`/`Light`/`Settings`）；`localpage.rs` 定义本地平台面的 `LocalPage: Service`（只有 `root` 必填，`on_input`/`on_target` 是输入阶段，`publish`/`controllers`/`on_action`/`handle_event`/`on_tick`/`frame`/`remeasure`/`descriptor`/`tick`/`on_enter`/`on_leave` 都有默认；滚动宿主只写滚动那半）与 `PageId → PageDescriptor` 的唯一映射。页面字段收在 `Pages` 里；关闭时 `Pages` 为空，`snapshot` 给空 `PageSnapshot`，`Services::on_input` 只问 `headless`。`Services::on_input` 是输入边界：瞬态页直接问页；否则按钮单击与长按都先交导航（单击翻页、长按回 Menu），页拿不到；手势只问页；`Headless` 页跳过翻页，单击仍由页接（换灯效）；无面板但有页面模型的构建（C6 场景投影）正常翻页；页自己的输入契约在它的 `tests.rs`，跨页的黄金像素表在 `services/tests.rs` |
| `services/{menu,attitude,camera,text,widgets,scroll,lighting}/{mod,tests}.rs`、`services/{input,env,splash}.rs`、`services/headless/{mod,localpage}.rs` | 只有一块画布的单文件页：页面类型上的 `root` 直接声明整页；`text` 另持两段独立滚动区，`scroll` 是滚动条演示页（`Off`/`Auto`/`On` 三态运行时切换），`menu`/`widgets`/`lighting` 用框架发布的 `Layout` 反查命中；`headless` 的 `root` 返回 `()`，只绑按钮与灯珠。这些页面的 `LocalPage`/`root` 只在 `page-model` 下存在；`headless` 的按钮绑定在 `buttons` 里，始终编译 |
| `services/settings/{mod,tests}.rs` | 设备自己的记录：面板语言 `DeviceState.lang` 与调色板 `DeviceState.theme`，只有页面报 `SettingsIntent` 能写 |
| `services/audio/{mod,tests}.rs`、`services/speaker/{mod,tests}.rs` | `mod.rs` 只有业务 `Service`（`AudioIntent` / `PlaybackAction`），页面翻译与绘制在同目录的 `localpage.rs`；`AudioState`/`PlaybackState` 这类被多个消费者读的记录留在 `shared/model` |
| `services/network/` | `mod.rs` 是业务 `Service`：`LinkIntent` 永远处理，`NetworkIntent` 在守门时落到草稿；页面半边（手势翻译、动作条与命中）在 `localpage.rs`，关闭时同目录 `localpage_off.rs` 给同签名空方法；`controller/`/`shape.rs`/`view/` 也随 `page-model` 门控；`shape.rs` 是列表、键格、动作条与对话框共用的唯一几何（绘制与命中同读它）；`view/` 按带拆（`header` / `content` / `overlay`，词在 `text/`），带之间的层序由 `shape::Band` 决定；`NetworkView` 在 `shared/model/network_view/`（快照要能命名它） |
| `shared/` | 跨页真相与词汇：只放一个以上页面会读的东西，是模块图里的叶子 |
| `shared/model/` | 工作者写入、渲染循环读取的记录，一域一文件；`device.rs` 是聚合体 `DeviceState`，`time.rs` 是 `MonthDay` / `TimeOfDay` 值类型与 `WallClock`，`status.rs` 管页脚瞬时提示、触摸/按键/远程标记、3 秒线性淡化、分钟边界与麦克风/扬声器波形 500 ms 活跃期限，`network_view/` 是 Network 页的视图（页面拥有、快照复制、链路不读；随 `page-model` 门控），`NetworkState` 的页面查询（`index_of`/`is_saved`/`len`/`setup_host`）也在这里实现 |
| `shared/route/{mod,nav}.rs` | 路由表与 `Navigator`：`PageId` 是目的地，`route()` 是穷尽 `match`，`ALL` 是唯一次序（按钮也照它走） |
| `shared/intent/` | 入站消息：`InputIntent`/`BusinessIntent` 与各页问句，含跨页的 `Confirm`；灯光动词 `LightAction` 与 `BusinessIntent::Light { instance, action }` 在这里定义；`keyboard.rs` 是 Network 页敲字用的键位词汇（`Key`/`Layer`/`Cycling`、多击窗口、每层候选字符表） |
| `services/gesture.rs` | 手势层：`gesture::claim` 沿 `Layout::path` 按帧的堆叠序取最上层带 tag 的命中，按节点上的角色换成采样，页面没认领的输入由页面的 `Scroll::feed` 兜底；角色常量在 `shared/ui/foundation/role.rs`，含义只在这里解开 |
| `shared/model/light/mod.rs` | 灯光记录：模式、时间类效果表与调色板；`LightState::apply` 把 `LightAction` 落到新模式，`can` 说明该模式认不认这个动词；`Effect`（`Steady` / `Breath` / `Cycle` / `Aurora` / `Candle` / `Pulse` / `Heartbeat` / `Lightning` / `Sparkle` / `Strobe` / `Police` / `Sos`）由 `iot-core::light` 的同一个采样器画，`Glow { scope, breath }` 定呼吸能铺到哪些页、怎么呼吸，`Backlight` 是屏幕背光的唯一来源（实现拆在 `light/{state,tables,actions,breath,notice}.rs`，根文件只做 `pub use`） |
| `shared/snapshot/{mod,page,none}.rs` | 产品快照：`mod.rs` 融合每个子系统的状态（含音频/播放快照与 `FrameSnapshot.status: StatusSnapshot`）；页脚状态带只搬 `Copy` 字段（录音/相机/播放/静音/上传下载活动、链路状态、输入/网络瞬时提示及 alpha、时钟、姿态、`mic_live`/`speaker_live` 与播放和录音各 32 列波形），录音波形在麦克风活跃窗口内取 `AudioEnvelope::recent_scope`、播放波形在扬声器活跃窗口内取混音器峰值环，文件播放归入播放态；`page.rs` 持页面发布的记录、`PageSnapshot`/`PageContext` 与页面专用的 `PageSnapshot::animating(page)`，关闭 `page-model` 时由 `none.rs` 顶替，只留空 `PageSnapshot` |
| `shared/i18n/` | 面板文案：`Lang`、`Msg` 与不翻译的固定词；叶子，只依赖 `core` |
| `shared/ui/` | 组件与交互词汇：`foundation/` 放 `State`/`Theme`/`Slot` 与角色、tag，`layout/` 放页面版式（值组件，加 `reading` / `band` 绘制），`widgets/` 放全部可复用组件（平铺、一文件一个，大组件 `keyboard/` 按 `grid`/`text`/`typing`/`selection`/`field`/`render` 拆），`interaction/` 放 controller、滚动（`scroll/` 按 `state`/`drag`/`controller`/`sample` 拆）、`grip.rs`、`target.rs`、`pointer.rs` 与手势识别；`draw.rs` 是自绘画布共用的方框与文字图元；不读快照 |
| `shared/page.rs` | 页面骨架：`Scroller`、`Scaffold`（标题加一个滚动区的 gallery 页壳），以及 `typing`、`theme`；纯版式从 `shared/ui/layout` 重导出；随 `page-model` 门控 |
| `shared/surface.rs` | 落墨面 `Panel`：声明 → 布局 → 绘制的调度；只认快照；页脚 12 行是常驻状态带（`surface/status.rs`）：左侧画 UTC `HH:MM`（无 RTC/SNTP 时隐藏）与 3 秒线性淡出的触摸/按键/远程/网络相位提示（远程标记带 8 px 图标与短词，超出固定槽位前按字符截断），右侧固定槽位从右到左为两位 debug `FPS`、紧贴其左的服务器槽（`SERVER_W = 13`，服务中画服务器图标，TLS 开启时同槽叠加 4 列锁图标，纯 HTTP `info`、TLS `success`，未服务留空）、常驻下载/上传箭头（灰底，活跃分别 `info`/`success`）、链路图标、10×10 姿态水平仪（外框/中心基准加随 roll/pitch 在 ±3 px 内移动的 2×2 重力点，忽略 yaw）、`CAM`、`MUTE`、合并活动图标（仅麦克风响应 `REC`、仅扬声器响应 `PLAY`、同时响应独立合并图标，状态-only）与 64 px 双通道波形（视觉从左到右即波形、紧贴其右的活动图标、`MUTE`、`CAM`……、服务器槽、`FPS`）（每列左播放右录音，两路按 500 ms 活跃窗口各自门控并可同时绘制），1bpp 单色图标用主题语义角色；持续标记只在活跃期间显示，录音/播放/任一波形活跃窗口让状态带动画，瞬时提示按 50 ms 淡化步进与到期/分钟边界唤醒，状态带变化与主题切换单独算 `footer_damage`/`footer_changed` 并进入重绘判据；相机流式输出（`WANT_VIDEO`）时经 `ScreenPainter::paint_footer` 只在当前面板条带的底部 12 行重画并只传 `footer_damage()`，相机 ring 与面板条带相互独立，仍只在 `CapturePass::Gated` 拍绘制（见 `@/records/iot/camera.md`），随 `page-model` 门控 |
| `state/manager/mod.rs` | 读侧：`DeviceState` 的所有权与构造（`Boot`、`DeviceManager::boot`）、持有 `Services`、按页派生的 `DemandPolicy`，以及协调者与渲染循环读的口 |
| `state/manager/write.rs` | 写侧：总线意图、worker 上报与时钟 tick 的每一次写入；记录只在这里移动 |
| `state/env.rs` | 构建期配置（`IOT_BOOT_PAGE`、`IOT_LANG`、`IOT_THEME` 与覆盖项） |
| `render/engine/` | 与 surface 无关：`Differ` 决定*显示什么*（`differ.rs`），状态→外观在 `projection.rs`，`appearance.rs` 定义 `Topic`/`Appearance`，`color.rs` 步进颜色，`set.rs` 把外观交给认领它的 renderer |
| `render/screen/` | 屏幕（`SurfaceRole::Screen`）：`ScreenRenderer`（`mod.rs`）、`painter.rs` 调 `services::paint`、`repaint.rs`（帧漂移与重绘步长）；随 `raster` 门控。无 `raster` 但启用 `page-model` 时由 `render/snapshot.rs` 的 `SnapshotRenderer` 顶替：只在远程需求存在时计算并发布真实 `Layout`，不分配像素 |
| `render/lamp/` | 灯带（`SurfaceRole::Lamp`）：`LampRenderer`，只有一个颜色，没有屏幕会叠上去的东西 |
| `render/wire.rs` | 接线：`wire()` 把板子的 surface 变成 `render::screen::build`/`LampRenderer`，`RenderSet` 就是这一层交出去的句柄；`wire` 本身无门控，无 `panel` 时 `wire_screen` 丢弃屏幕 surface 并记一条 warn；没有物理屏时登记逻辑屏：`raster` 用 `ScreenRenderer`，否则 `page-model` 用 `SnapshotRenderer` |
| `runtime/` | 模型旁边的任务：协调者、`feature/` 里的功能工作者，以及它们共享的 `workers/` 句柄 |
| `runtime/system.rs` | `System` 契约：`tick` 收 `&mut DeviceManager` 与时钟，`intent` 只读意图已写入的状态；worker 句柄由系统自己持有 |
| `runtime/coordinator/{mod,pacing}.rs`、`coordinator/systems/*.rs` | 协调者 `run_loop`：一帧四段（取意图 → 走系统 → 呈现 → 等待）；`pacing.rs` 持帧时间与下一帧截止点 |
| `runtime/workers/{mod,inbox,input,playback,network,http,http_lane,media,cell}.rs` | 协调者 ↔ 工作者的全部句柄与协议；`http_lane` 是 `wifi`/测试才编译的请求循环；`media` 持本地媒体命令队列与文本页共享槽，`cell` 是协作式工作者的可步进单元；`mod.rs` 只有再导出，句柄唯一的家是 `runtime/mod.rs` 的 `Runtime`；网络命令词汇表在 `shared/model/network.rs` |
| `runtime/feature/{mod,input}.rs` | 功能工作者；`mod.rs` 是唯一的 `wifi` 门控点。输入工作者：轮询、demand 调度；板层只装 `PassThrough` 上报接触，`shared/ui/interaction/recognize/mod.rs` 的 `TouchGestures` 被工作者装箱一次，把接触折成 Tap/Drag/Swipe |
| `runtime/feature/playback/{mod,sounds/}` | 播放工作者与声音目录；状态→命令在 `coordinator/systems/playback.rs` |
| `runtime/feature/files/mod.rs` | `FilesHub`：经 `HasStorage::supports_files()` 注入的文件系统接口，负责可见路径校验、按需容量缓存、分页排序列表、上传 `.part`/`.part.bak` 暂存、递归删除与跨路径重命名，并拒绝删除/重命名活动录音路径、进行中的上传目标/暂存或经 `protect_writer` 保护的写入者路径（系统日志与本地媒体会话）；设备 Files 页点击行时目录、`recordings/*.vlr` 维持既有进入/录音动作，`.txt`/音乐/视频扩展名（大小写不敏感）分别经 `MediaIntent` 打开文本、播放/停止音乐与播放视频，其余文件不动作，正在阅读/播放的路径在返回 Files 页后继续高亮且删除/重命名返回 `busy`；全局 ≤1 上传 + 1 下载，所有存储调用走 `SharedStorage` 的自旋锁且不跨音频 feed 持有 |
| `runtime/feature/system_log/mod.rs` | `SystemLogWriter`：协调器 tick 有界排空芯片日志环到 `logs/system-YYYYMMDD.log`（无本地时钟时 `logs/system-uptime.log`），只在完整行边界写入；4 KiB 或可配置间隔（默认 30 s）刷盘、WARN/ERROR 完整行立即刷盘、默认 512 KiB 分段、默认 30 天/2 MiB 保留，只处理 `logs/system-*.log`；活动文件经 `FilesHub::protect_writer` 保护，配置变更先 flush 关闭再重开；关闭文件日志时丢弃残行并排空行环、保留已有文件，重新开启从新行开始 |
| `runtime/feature/media/`、`runtime/workers/{media,cell}.rs`、`runtime/coordinator/systems/media.rs`、`services/media.rs`、`services/video/` | 本地媒体会话（文本/音乐/视频）：`MediaIntent` 经 `MediaService` 校验存储与路径（无存储/不存在/目录/不支持返回对应 `LocalMediaError`），`MediaSystem` 把命令交给 media 工作者，并在每 tick 检查录音/录音回放占用与视频期间的浏览器画面需求（`WANT_VIDEO`/`WANT_REMOTE`/`WANT_MIRROR`、镜像/场景 demand），命中即发 `MediaIntent::Stop` 并回 Files；`StoredCodec` 通过 `MediaReader` 分块读（文本每步最多 8×64 B，音乐 256 样本输出/4 KiB 输入块，视频 4 KiB 块、`MjpegScanner` 跨块扫描 SOI→EOI、整帧 ≤ `REMOTE_JPEG_MAX` 256 KiB、`zune-jpeg` 解码 320×240 RGB888 后转双槽 RGB565），`MediaEngine` 把每步合成一个 `MediaIntent` 回报，`DeviceSink` 写 `LocalMediaState`（含 `paused`）、文本共享槽、音乐 `MixHandle` 与视频双缓冲；文本页目标约 384 B、最多 12 个逻辑行，优先按换行切否则按 UTF-8 字符边界切，超过 64 KiB 只多探 1 字节并置 `limited`，最后页保持 `Active` 直到停止以保护文件；音乐 `begin` 设 4800 样本（300 ms）预填充门控、自然播完排空后关闭淡出；视频按固定 100 ms（10 fps 上限）截止点步进，`pause`/`resume` 停/启步进，离开页面、停止或失败即关闭 sink 释放缓冲；worker `serve` 只在会话 `wants_step()` 且 `MediaEngine::output_ready()` 为真时步进（视频问 `video_ready()`：被 painter pin 的不是前槽才阻塞），未就绪时只消费命令不预解码；`PageId::Video` 仅 `supports_files()` 且有面板时存在（C6 无此页），声明全屏帧区与返回 Files/暂停继续两个触摸控件；读卡不进入渲染帧或中断 feed 循环 |
| `runtime/feature/network/{mod,link,setup,provision,scan,store,watch,http,web,sntp}.rs` | `#[cfg(feature = "wifi")]`：网络工作者，协议栈、链路、面板侧 setup、AP 服务、扫描、凭据；`web.rs` 是 AP 与 STA 共用的页面服务（`serve<const N>`），`http.rs` 是外发请求的客户端，`sntp.rs` 通过 UDP 取 UTC 时间并上报 `SetTime`；`limits.rs` 集中按芯片区分的 socket 与缓冲大小；TLS 只在 `tls.rs`/`tls_off.rs` 的 `mod` 声明处二选一（无 TLS 构建 `effective_web` 强制 `HTTP_ONLY`），消费者无 `tls` 门控 |
| `web/` | 设备网页的路由：SPA 静态文件与回退、`/api/v1/*`（含仅 setup 的 `GET/POST /api/v1/web` 读写 STA 访问配置）；动作只翻译成 `BusinessIntent`/`NetworkCommand`，不直接写状态；`/ws` 认证后支持 `describe`（设备身份 + 编译期 manifest）/`manifest`（只回 manifest），模块由 `roles`/`backed` 与板卡 feature 生成：`display` 只在真实 `SurfaceRole::Screen` 时发出（`page/roles/display/backlight/glow` 与 `lighting`/`glow` 动作），`lights` 只在 `SurfaceRole::Lamp` 时发出（`roles/lights` 与 `light`/`lamp` 动作），编译期 `page-model` 不再给无角色板子补屏或灯模块；`backed` 第 6 位（`64`）只在支持文件系统的板上打开 `files` 模块（`fields:["backed","sensors","local_media"]`、`groups:["files"]`、`actions:["files"]`），`local_media` 投影当前本地媒体 kind/phase/error/path，`sensors` 状态另带 `log_enabled` 与四项日志数值、`log-config` 动作要求四项数值齐全并接受可选 `enabled`（缺省 true），经 `SystemIntent` 校验夹紧保存；消息上限 `MANIFEST_MSG_BYTES = 1536`，装不下回 `err`；同一 `/ws` 控制连接还承载 `files` JSON verbs（`openText` 校验路径且非目录发 `MediaIntent::OpenText`；`playMedia` 仅音乐/视频扩展名校验存在且非目录发 `MediaIntent::Play`；`pauseMedia`/`resumeMedia`/`stopMedia` 对活动本地会话发对应 `MediaIntent`；`local_media` 快照含 `paused`）与 lane `0x18`/`0x19` 二进制分帧（2 KiB 块、8 KiB ack 窗口、会话断开清理） |
| `assets/` | 设置侧自己的字节：`vanling-` 热点前缀；SPA 在 `apps/iot-ui/dist`，由 `build.rs` 编进固件（协议在 `core`） |
| `../iot-ui/` | 多设备控制台 SPA（React + Mantine，独立 moon 项目）：内置中英文，hash 路由 `#/device/<address>/<selection>`；设备清单（地址 + key）存浏览器本地，任意设备都可手动加入；远程设备的状态、动作、媒体、`describe`/`manifest` 全部走 `/ws`（按视图 `sub` 字段名列表、首帧全量、之后 `diff.d` 浅合并），本地 Setup/KeyGate/Scan/Cert 仍用同源 REST；远程直连按地址空间做 Local Network Access 门控（`local-network`/`loopback-network`，不查询旧名），dev 下可用 `VITE_DEVICE_ADDRESS` 连真机而不靠 Vite proxy 绕 CORS；manifest 驱动模块导航，未知类型或版本不匹配降级为通用面板；`backed` files 能力打开文件页（`FilesPanel`），经 `FileClient` 走同一 `/ws` 收发 JSON 与二进制帧，多标签下由 leader 直连、follower 经 `BroadcastChannel` 转发，提供列表/网格、多选、上传/下载（`.vlr` 原件与 `.opus` 转换可选）、预览、浏览器侧 ZIP 归档（可保留原件或转换录音，分页递归、进度/取消与 ZIP32 限制）与乐观更新，`.txt`/音乐/视频行提供「在设备阅读/在设备播放」入口（按扩展名与 `backed.files` 显示，离线或无存储时禁用），按 `local_media` 显示阅读/播放/暂停/停止状态与错误并提供暂停/继续/停止，浏览器预览入口另以预览文案区分，系统日志开关与四项设置在 System 面板的 `LogSettings`（Switch + 四个 NumberInput）；图表（Sparkline/TimeSeries）与 6 轴 CSS 3D 姿态自写、不引新依赖；页面按需懒加载 chunk；`dist/` 只由固件构建读取，不单独发布 |
| `bench/{probe,replay}/`、`bin/` | bench 专用驱动与入口：`probe/` 只被 `bin/*-probe.rs` 引用；`replay/` 是面板回放与把文本敲进键盘的 tap 脚本（`point.rs` 只放落点坐标），只被 `main.rs` 在 `panel-bench` feature 下经 `bench::run` 引用，宿主测试也编译它。产品入口与帧循环都不认识 `bench`；`IOT_PANEL_BENCH` 与构建凭据的取舍在 `state::env` |

方向由 `iot-tool/tests/module_boundaries.rs` 的几条诚实规则守着（编译器不查 crate 内模块环），不是逐条边的地图：

分层是 `lib → runtime → {render, state} → services → shared`；`assets` 是 `services`/`runtime` 共用的叶子。

```
lib               → { render, state, runtime }
services/<page>   → { assets, shared::{i18n, intent, model, page, route, snapshot, surface, ui} }
services          → { services::<page>::controller, shared::{i18n, intent, model, page, route, snapshot, surface, ui} }
state             → { services::Services, shared::{intent, model, route} }
render            → { services::{descriptor, paint}, shared::{model, route, snapshot, surface} }
runtime::coordinator → { render, state, runtime::{feature::input, system, workers} }
runtime::system       → { state, runtime::feature::input }
runtime::feature::input    → { shared::{intent, model}, runtime::workers }
runtime::feature::network  → { assets, shared::intent, state, runtime::{feature::input, workers} }
runtime::feature::playback → { shared::model, runtime::{feature::input, workers} }
runtime::workers           → { shared::model }
bench             → { lib::run_with, services::network::{controller, shape}, shared::{intent, model}, state, runtime::{feature::{input, playback}, system} }
```

- **页面之间不互相 import**：页面只读 `shared`（含 `DeviceState`）；页面需要另一页的东西时，那份东西就属于 `shared`
- **`services` 是唯一认识所有服务的模块**：每页一个具体类型（`AudioService`、`NetworkService`…），业务 `Service` 始终编译，页面半边由 `page-model` 在开/关时二选一（`localpage.rs` / `localpage_off.rs`）；`Services::apply` 是唯一的业务分派表，一条 `BusinessIntent` 组一条臂；`state` 只经 `Services::on_input`/`apply`/`snapshot`/`enter`/`leave` 提问，`render` 只经 `services::paint` 与 `services::descriptor(page)` 上的读取取答案（关闭时这两者不存在，`render` 只走灯或 `SnapshotRenderer` 场景投影）；页面只读 `shared`（含 `DeviceState`、`FrameSnapshot`），不认识 `state`/`render`，`PageId` 等词汇来自 `shared::route`
- **`shared/ui` 与 `shared/page` 不认页面**：`surface::Panel` 把页面的声明布局成盒子再落墨，`shared/page.rs` 是读帧数据的骨架（`Scroller`/`Scaffold`，以及 `typing`/`theme`），纯版式与组件在 `shared/ui`，`ui` 只认组件状态；哪个页面声明什么由 `services::descriptor(page).view` 决定，叶子自己的像素由声明处的 painter 决定。页面专用的 `shared/{page,surface}` 与 `shared/ui/{layout,widgets,draw}` 只在 `page-model` 下存在，`shared/ui/foundation` 与手势识别始终编译
- `shared` 是叶子：不依赖 `state`/`services`/`render`/`runtime`。`DeviceState`、`PageSnapshot` 与 `NetworkView` 放在这里，就是为了让页面、快照和渲染都只朝下看
- `shared` 八个桶各有一个变更理由：`model`（记录）/`route`（目的地）/`intent`（入站消息）/`i18n`（文案，叶子）/`ui`（组件与交互）/`page`（页面版式）/`surface`（落墨面）/`snapshot`（帧与页面视图）；`every_shared_bucket_has_two_product_readers` 守着“只有一个读者就不是共享”，`the_shared_buckets_are_the_eight_the_taxonomy_names` 守着桶的集合
- **测试跟着断言对象走**：一个测试放在它断言的模块自己的 `tests.rs`；`state/tests/` 是唯一按主题分文件的测试树，夹具只有一份，在 `state/tests/support.rs`（`state::test_support` 只是它的再导出）。测试不算模块图的一条边，`module_boundaries.rs` 因此不扫 `tests/`、`tests.rs` 与 `test_support.rs`
- `runtime::workers` 不带 `wifi` 门控：host 构建照样持有 `Network`，只是没人应答
- `runtime::workers` 不反向依赖任何工作者：它只认识 `core` 的类型，这样 `playback`/`network`/`input` 才能单向引用它
- `runtime::feature::network` 不依赖 `services`/`render`/`runtime::coordinator`：网络工作者读 `workers` 的页面与命令，不读设备状态

### 页面模型

每个页面是一个具体类型，分两层回答。`Service` 是各操作平台共用的一面：`apply(&mut self, &BusinessIntent, &mut DeviceState) -> (Option<Command>, Effects)`——自己那条记录先落地，返回设备还欠的事与要出核心的命令，一条意图恰好调到它的一个所有者。`apply` 不碰版式：画里来的值已经写进意图，页面要的盒子随意图到达（滚动宿主仍由 `LocalPage::remeasure` 收下）；Menu 的 `SectionUi` 示例页在 `claim`/`handle_event` 里消费自己的动词、`apply` 为空；只有跨页意图才进分派表。`LocalPage: Service` 是本地平台面，也是页面唯一要实现的 trait：`root` 必填，其余都有默认——`on_input`/`on_target` 把本地手势译成业务意图（`Option`，含义什么都没有时是 `None`），`controllers` 交出页面自己的控件，`on_action` 收控制器没认领的 tag 与线值，`handle_event` 默认先问 `controllers()`、认领即止，没认领的 `Tap` 才进 `on_action`，`on_tick` 推进控件之外的页面时钟，`tick` 是运行时时钟（默认空，自持滚动的页面在这里推进），`remeasure` 收下框架刚布局出的 `Layout`——滚动宿主在这里刷新自己的图形区，其余控件的盒子随意图到达，`publish` 把页面私有的本地 UI 状态交给帧快照（口令草稿、键位、确认框，远程平台看不到），`frame` 交出当前页的滚动区（默认空），`root` 收 `&PageContext`（`snapshot` / `screen` / `ground` / `frame`）并返回 `impl Children`，`focus` 给出本帧首个焦点 tag（默认 `0`），`descriptor` 描述它怎么占屏（默认 `PageDescriptor::new(Self::view)`），`on_enter`/`on_leave` 默认空实现。滚动页仍是 `impl Service` + `impl LocalPage` 的具体页，再由 `ScrollPage<B, N>` 持 `B` 与 `Scroll<N>` 托管滚动：它把 `root`/`view`/`focus`/`publish`/`controllers`/`on_action`/`on_tick`/`on_enter`/`on_leave` 转给 body，自己写 `on_input`（构造 `Target` 后走 `on_target`）、`on_target`（`gesture::claim` → `Scroll::feed` → `handle_event`）、`frame`、`remeasure`、`descriptor`（`scrolling`）与 `tick`（先 `scroll.tick`，再控制器，再 `on_tick`）；`on_leave` 先归零滚动、重置控制器再转给 body，页面别名保留原名（`pub type FeedbackPage = ScrollPage<FeedbackBody, 1>;`）。页面不列来源：`ScrollPage::on_target` 把输入交给 `services::gesture::claim`，后者沿 `Target::path` 取最上层带 tag 的命中、按节点上的角色换算；控件在自己的 `build` 里声明角色（`wheel::HourWheel`、`picker::Dialog`），页面自绘的画布在 `view` 声明时同样标角色。浮层不再由来源自报：页面给节点 `.z_index(n)`，`Layout::path` 从 `(z_index, 声明序)` 最大处往下走；无 tag 的高 z 节点是背板，框外的点落到它上面即 `None`，它下面的滚动区也不许认领这只手（`Layout::blocked`）。绘制按声明序自底向上，所以 z 只决定命中，不重排画面。几何随意图走：`GestureIntent` 的 `Tap` / `Press` / `Slide` / `SlideEnd` / `Drag` 带 `rect`，`Wheel` / `WheelEnd` / `Key` / `Pad` 带 `tag`，控制器与共享浮层状态自己取需要的盒子，页面的 `on_action` 只收 tag 与线值。`root` 与 `descriptor` 的 `where Self: Sized` 让 `&dyn LocalPage` 仍是本地手势表要的 trait 对象。

`PageDescriptor` 是一页的面板答案：声明函数指针、底色、是否相机帧、重绘步长、触发条件与纯滚动判据。构建器默认「无底色、非相机帧、`REPAINT_FLOOR_MS`、`Never`、不认滚动」，各页只写自己那条差异。重绘判据是 `Repaint::{Never, Always, Overlay, When(fn), WhenOrOverlay(fn)}` 之一，而不是一段带空形参的函数。

渲染答案分两层：`LocalPage::root` 收 `&PageContext`，用 `Children` 值树声明整页——元组是兄弟，`Option`/`Either` 是条件，`Each` 是循环，`Column`/`Row`/`Stack`/`Wrap`/`ScrollView` 与 `Text`/`Node`/`Spacer` 只是对 `Ui` 同名方法的薄包装，读数行是 `Row` + `Text` 的值，自绘叶子是 `Paint`；`view` 是 `PageDescriptor` 存的函数指针，默认实现先 `PageContext::capture` 读一次画布（底色与相机帧指纹），把 `LocalPage::focus` 交给 `Ui::focus`，再 `root(&ctx).build(ui)`。叶子和容器仍落到 `ui.row`/`ui.column`/`ui.stack`/`ui.wrap`/`ui.scroll`/`ui.text`/`ui.custom`，`services::paint` 取 `descriptor(page).view` 交给 `Panel`（布局一次，画字、盒子与叶子自带的 painter），最后盖角标；其余五个答案都是 `descriptor(page)` 上的读取（`ground()`/`camera_frames()`/`repaint_step_ms()`/`repaints_on()`/`scroll_shift()`）。

滚动页的 `ScrollPage<B, N>` 组合一只 `shared::ui::interaction::scroll::Scroll<N>`：它持 N 个滚动区（`ScrollId::new(i+1)`，默认一区是 `page::AREA`），构造时 `scroll_of(B::view)` 用页面自己的声明跑一次 headless 布局量出首帧区域，此后 `remeasure` 用画布刚布局出的 `Layout` 刷新矩形与可滚动距离（保留偏移与惯性），`tick` 推进滑行，`on_leave` 里 `reset()` 归零。`ScrollPage::on_target` 把每个输入交给唯一的 `Scroll::feed(op, layout, claimed)`：盒子已经认领的手指先归盒子，否则页面来源的 `claimed` 优先，再落到盒子按 tag 与区域自取；滑行中的按下先 `stop(id)` 并记住这只手——手指没再移动时，抬手仍按按下帧的坐标算一次点击，收到 `Drag` 就只算滚动。拖动、侧滑、抬手都由盒子内部消化，只有 `Slide`/`SlideEnd` 回给页面（滑块这类页面自有的横向控件）。`shared::ui::interaction::scroll::ScrollState<N>` 仍持每区偏移、速度、按住标志，以及回弹、滚动条模式与下拉阈值；`ScrollBarMode` 是 `Off`/`Auto`/`On`（默认 `Auto`），`Auto` 在拖动、滑行或回弹期间显示，停下后先保持 `BAR_HOLD_MS = 600` 毫秒，再用 `BAR_FADE_MS = 300` 毫秒把 alpha 线性淡到 0；每区一份计时，`tick` 只为该区在动或按住续上这段时长。`bar_alpha(区, mode)` 把三态收成一个不透明度（`On` 恒 255、`Off` 恒 0）；越界时 `thumb()` 还会把长度缩到最多一半（地板 4 px）并贴边。`ScrollFrame` 另带 `mode` 与 `bar_active`；任一区的 `Auto` 保持/淡出让 `bar_active` 为真，`FrameSnapshot::animating()` 因此只为「迟早要淡出的那一帧」保持 `TimeDriven`，`On`/`Off` 不因条而空转。手指按下后 `GestureEvent::Drag` 每移动 2 px 报一次，盒子用 `drag` 直接改偏移（越界半程阻尼），抬手用 `fling` 接手：速度带符号、阈值以下只回弹。被按住的区 `tick` 不弹回，其他区照常滑行；布局从不夹偏移，边界只在滚动宿主里。`Scroll<N>` 的拖动槽是一指一份（`[Option<Drag>; MAX_LEASES]`）：一区被按住后归它的手指，另一根手指可以同时拖另一区，`text` 的两区因此走同一只 `Scroll<2>`，不再自持状态机。滚动页的重绘判据是 `PageDescriptor::with_scroll()` 给出的 `Repaint::PageOrOverlay`，`FrameSnapshot::animating()` 为真时渲染器保持 `TimeDriven`；`PageSystem` 在 `schedule.tick` 里把墙钟增量（首帧 0，夹到 `MAX_CATCH_UP_MS`）交给 `DeviceManager::tick_pages`，偏移因此与快照同帧，也不会因某帧光栅化慢而按固定步长少走。

一帧还有一个焦点槽：`LocalPage::focus` 返回本帧首个焦点 tag，`view` 的默认实现把它交给 `Ui::focus(tag)`，控件用 `Ui::is_focused(tag)` 决定要不要画聚焦态，`field`/`search_field` 不再各存一个 `focused: bool`。`Style::focusable()` 标记可聚焦的盒子；`Style::disabled()` 的盒子不进命中表，所以 `Layout::at` 不会把它当成可点的目标。

指针归属在 `Services::on_input` 里先于页面决定：`shared::ui::interaction::pointer::Pointers` 留住每根手指按下时的帧，换页撤销旧租约，未知 id 的拖动以首次出现的帧接管；滚动框已认领的手指（拖动、侧滑、或刚停住滑行的那一指）在 `Scroll::feed` 里直接归盒子，页面来源的 `claimed` 读不到这只手。滑行中的按下也在 `feed` 里先 `stop(id)`：手指不再移动时，抬手仍按按下帧（`Pointers` 留住的那一帧）的坐标交给页面当点击，按在哪个控件上就点哪个；一旦收到 `Drag`，这一指就只算滚动，抬手不会点中滑过的那一行。指针表同时供出帧状态：按住的租约给出 `PRESSED`（`Pointers::pressed`），越过 slop 的租约给出 `DRAGGED`（`Pointers::dragged`），页面从快照读，不再自己记 `pressed`。

`text` 页正文是一个 1024 B 固定窗口（`TEXT_WINDOW_BYTES`），构造时装入默认样张；阅读模式的窗口字段由 worker 分页填充（上限 64 KiB，超过后页面带 `LIMIT` 提示），窗口内按换行与 UTF-8 字符边界断行（`typeset::wrap` 的每行按字节范围与宽度存进快照，声明时各是一个 `nowrap` + 显式宽度的文本节点，`layout_text` 对 nowrap 且宽度已定的节点跳过 `max_content`）；滚动到底且还有下一页时页面请求 `TextNext`，最后页仍保持活动直到停止。`\n`、`\r`、`\r\n` 都按硬换行处理；读入仅支持 UTF-8（非法字节替换为 U+FFFD、仅流首 BOM 去除、不转 GBK/GB18030），缺字计数按当前窗口计算，阅读模式声明返回 Files 的按钮并在离开时恢复默认样张。

文字只有一张面：12 px 点阵 Fusion Pixel（`Face`），GB2312 + Big5 共 15,466 字形；`Metrics` 只按整倍放大给步进与行高，字号因此只有 12 / 24 / 36 三档，`13..=24` 取 24。`text` 页正文、页标题与按钮标签用 24 px，其余用 12 px，缺字画 □（`MISSING`）。`Style::font_size(Length)` 定尺寸：`Px` 精确、`Dp` 是 5/4 px（2.0" 320×240 = 200 dpi 的 DPR）、`Rem` 是根字号 12 px 的百分之一；字重、装饰线与斜体压在 `Style::text_flags` 的一个 `u16` 里。颜色是 ARGB32：`Style`/`RunStyle` 存 16 槽调色板的 `ColorId`（声明期去重），`Canvas` 按覆盖率把字墨 src-over 混合到 RGB565；`Ui::span` 最多 8 条，只改颜色、装饰线与底色，不改行度量。`every_word_the_panel_prints_has_a_bitmap_glyph` 把 `Msg::ALL` × `Lang::ALL` 的每个字钉在 `Face::has` 上；新文案缺字先重跑 `iot-tool font --merge <bdf> --chars <list>`。

页面可以用 `PageId::steady()` 声明稳态：`FrameSnapshot::steady` 让灯带停在声明颜色的相位 0 不再呼吸；屏幕背光不再跟着它走，只取 `Backlight` 的设置。页面自己的滚动仍按 `animating()` 保持 `TimeDriven`。今天的稳态集只有 `text`，`only_the_reading_page_holds_the_light_still` 钉住这一点。

`Lighting` 页只编辑屏幕灯光：`Glow { scope, breath }` 存在 `DeviceState.glow`，投影成 `FrameSnapshot.glow`；`GlowScope { Off, Page, Everywhere }`（默认 `Page`）定范围，效果 `Effect { Steady, Breath, Cycle, Aurora, Candle, Pulse, Heartbeat, Lightning, Sparkle, Strobe, Police, Sos }` 与参数来自同一个 `Glow.breath`，屏幕光效走 `Breath::sample` 采样。`Off` 不铺，`Page` 只在 `Lighting` 页铺，`Everywhere` 在所有页铺。`Backlight { pct }`（默认 100）独立于辉光，`level() = pct` 是屏幕背光的唯一来源，0 即全黑。RGB 灯走独立的 `LightService` / `LightAction` 与 `DeviceState.lights`，入口是 `PageId::Rgb`，按 `SurfaceRole::Lamp` 槽位编辑模式、亮度、颜色与效果；`FrameSnapshot` 同时携带 `surface_roles` 与每槽灯记录。两条路径只在 `iot-core::light` 共享底层采样算法与效果词汇，设备状态与控制路径不互相驱动——`Glow` 不写入 `lights`，灯动作也不改 `glow`。路由的 `Route` 带 `Option<SurfaceRole>`，`PageId::is_available(backed, roles)` 同时检查板子能力与真实 `SurfaceRole`（`is_backed` 只查接线），菜单与按钮不会给没有屏幕或灯珠的板子显示对应入口。没有 `page-model` 的构建落在 `PageId::Headless`：单击换灯效（12 档后接关）、长按调亮度（30/50/70/90/100% 后接关，暗灯长按回到首档）、双击换颜色、三击加亮度（多击默认关闭，运行时用 `SettingsIntent::SetClicks` 开启），开机时按住越过 splash 请求配网；它不进 `PageId::ALL`、不进菜单，只把按钮与灯珠接起来；有页面模型时请求 `Headless` 退回 `Input`（C6 经 `remote` → `page-model` 走真实页面与远程场景）。屏幕与灯珠的默认开机效果是 `Aurora`。`PageId::from_code` 仍认它的 wire code，供开机与宿主机走查使用。

### 渲染管线：声明一次，布局一次，落墨一次

页面不持有控件树，也不自己算坐标：`root` 跑完就留下一份声明，`Ui` 把它布局成整数矩形，然后画字与盒子。命中测试用同一份声明跑 `Ui::headless`，不建画布。

| 层 | 做什么 | 词汇 |
| --- | --- | --- |
| `ui::layout` | 1/64 px 定点布局；测量自上而下，容器把去掉内边距后的约束交给子节点；最终边按像素取整，相邻盒子的共享边落在同一像素 | `BoxConstraints`、`Length`（px / dp / rem / %）、`Style`、`Flow`、`Flex`（grow/shrink/basis）、`Wrap` 多 run、`Stack` 绝对定位、`Scroll` 裁剪、`Align`/`Justify`/`TextAlign` |
| `ui::declare` | `Ui` 的声明构建器与落墨驱动：`root` 期间攒树，结束后布局一次，再画字、盒子与叶子自带的 painter | `Ui::{row, column, stack, wrap, scroll, text, span, custom, paint, headless, rects}` |
| `ui::paint` | 每个已布局节点的墨：文字 run（按 span 换色与装饰线）、自绘叶子的 painter、底色与裁剪；单行不换行的 run 直接画 | `NodeKind`、`RunStyle`、`draw_text` |
| `ui::typeset` | UAX #14 子集 + CLReq 禁则：行首不落 `。`、行尾不留 `「`；测量与绘制共用同一个断行器，`…` 截断 | `Paragraph { lines, count, truncated }`、`wrap`、`next_char` |
| `ui::font` | 12 px 点阵 Fusion Pixel，GB2312 + Big5（15,466 字形），整倍放大到 24 / 36 px。`Metrics` 按字号给行高与步进；ASCII 步进 6 px、汉字 12 px，升部 10 行 | `Face`、`Metrics` |
| `ui::panel` | 从字面推出的面板度量：320×240、页脚 12 行、行距 13、触控最小 44 px、左右边距 | `PANEL_COLUMNS`、`CONTENT_BOTTOM`、`LINE`、`ROW_PITCH`、`TOUCH_MIN` |
| `ui::canvas` | 像素、裁剪与填充/描边；ARGB32 按覆盖率 src-over 到 RGB565，点阵按整倍放大落墨，重墨与左移一列合并后只落一次；RGB565 打包与反色也在这里 | `Canvas::{fill_rect, stroke_rect, draw_char_at, draw_char_heavy_at, draw_text_at, push_clip}` |

页面组合有两条硬规矩：读数行一律是 `Row::new(page::FIELD, (Text::new(label, page::RUN), Text::new(value, page::RUN)))`（84 px 定宽、值槽 66 px、标签在左、值右对齐，行长恒定），列的宽度写死而不靠 `grow`——flex 的起点是内容宽，位数一变就重新分配，整块文本跟着跳；自绘叶子用 `Paint` 放进 `stack`，用 `absolute().right/bottom` 贴边，声明在文字之后（z 序在上）。

自绘叶子（波形、刻度盘、网络带）在声明处交出 painter：`Ui::custom(style, painter)` 把闭包存进 `Ui` 的侧表，`Ui::paint` 布局后按节点调用。页面与组件走 `widgets::paint` / `paint_state`（`Ui::custom` 的调色板版本，`Theme::of` 只查一次）与 `page::theme`，painter 收到 `&Theme` 而不是 `Screen`。页面的 `root` 与 painter 都不认识帧缓冲以外的世界，`Panel` 只认识一块 `Canvas` 与它属于哪块屏幕；条带目标上 `Canvas::band` 只映射当前 24 行的像素切片，整屏目标仍是整帧切片。

布局是纯函数，但一帧里同一节点会被问很多次：flex 先测量再摆放，`grow` 级联还会换一组约束再问。`Tree` 因此在每个节点上记 `measured_at`（`enforce` 之后的四条约束压进一个 `u64`）与对应的 `measured`，同约束第二次问直接返回，约束变了才重测（高度单独变化也算）；新声明拿 `Node::default()` 的哨兵键，上一帧的尺寸不会冒充这一帧。像素层按「一次求边界、整段写」组织：glyph 按行取位图、空字节跳过八个像素，`fill_rect` 每行只求一次裁剪交集，`Start` 且单行的 `draw_text` 不跑断行器，`Screen::fill` 一次写两个像素。这些只改路径不改画面，整页黄金哈希守着。

滚动帧不重画整页：页面用 `PageDescriptor::with_scroll` 交出纯滚动判据——`PageSnapshot.scroll` 里的 `ScrollFrame` 比较各区偏移（其余字段必须相同），`AppPainter` 留上一帧快照，命中后把已有像素原地 `memmove` 上移或下移，然后给出两份 `FrameDamage`（各最多 7 块，含底部状态带）。**落墨集**只含进入视口的窄条、头部读数与 thumb，`Canvas` 按它裁剪落墨；**上屏集**含整个滚动框与 header、thumb，`St7789` 用 `CASET`/`RASET` 把这些交给面板——GRAM 不会自己搬像素，只写窄条会让框里其余行停在拖动开始时的内容上。底色改变、换页与相机帧退回整帧；overlay 只把底部 320×12 状态带加进两份集合，不再让整页重绘；任何页面上状态带自身变化（`footer_changed`，或 debug 开关）也把该带加进 damage 并触发重绘，即使页面本身没有重绘判据。`ScreenPainter::reset` 负责让画布忘掉上一帧。面板用条带缓冲时 `AppPainter` **不做 `scroll_blit`**：每带从 ground 整带重绘，`source` 取 `Source::Diff`，但 `damage` 仍用 `scroll_damage` 的上屏集合并逐带决定发送区域；整屏 host/offscreen 目标保留原 `scroll_blit` 路径。

重绘地板挡住的那一帧不会再出现：`Differ` 对一次变化只报一次，所以 `ScreenRenderer` 另存「玻璃上真正有的那一帧」（`shown`），每次拿它跟最新帧比，地板到点就把欠下的那一帧补画；`owed()` 让循环保持 `TimeDriven`，不会在玻璃还欠一帧时 park。

`Services` 持有业务服务与页面层：开启 `page-model` 时页面字段全在 `Pages` 里，外加设备自己的三件事——`NavService`（页栈）、`LightService`（灯）与 `SettingsService`（面板语言）；关闭时 `Pages` 为空，`Services::on_input` 只问 `headless`。物理面板是否存在只看 `DeviceState::has_panel()`，不再决定落地页或翻页。公开 `on_input`/`apply`/`snapshot`/`enter`/`leave`，没有按页取字段的访问器。扫描落地后，列表先写进记录，再由 `LinkIntent::Scan` 走同一条分派表让 Network 页把草稿夹进新列表——没有专门的扫描钩子。`Services::apply` 是唯一的业务分派表：一个 `BusinessIntent` 组一条臂：`Link` 写 `NetworkState`、`Network` 写 `NetworkView`，两条记录同属 `NetworkService`，所以合成一条，其余各组各归一个；表是穷尽 `match`，加一组不编译。新增页面＝建 `services/<page>/`、在 `Pages` 加一个字段、在 `get`/`get_mut` 与 `descriptor(page)` 的 `match` 里各加一条臂，再写 `on_input` 与 `descriptor`（认领意图的页再写 `apply`）；漏一条编译不过，`iot-tool/tests/page_table.rs` 守着这条模板。新增一个不是页面的服务＝加字段、写 `apply`，再让 `Services::apply` 指向它。

生命周期由 `state/manager/write.rs` 在一次业务意图落完状态后比较 `state.page()`：变了就先 `leave(旧页)` 再 `enter(新页)`，启动时 `Splash` 也算一次 `enter`。钩子与 `has_panel()` 无关（无面板但有页面模型的板子照样收到），但只能读写页面自己的字段。Network 页在 `on_leave` 里收起键盘与确认框，保留用户选中的行与草稿，所以离开再回来不会重新弹出键盘。

`PageSnapshot` 是页面对外唯一的视图（`shared/snapshot/page.rs`；关闭 `page-model` 时 `shared/snapshot/mod.rs` 给一个空的单元结构，渲染层无需 cfg），渲染层只拿它，不认 `crate::services`；`NetworkView` 因此也放在 `shared/model/network_view/`。当前页的滚动区只有一份：`Services::snapshot(page)` 调当前页的 `LocalPage::frame()` 写进 `PageSnapshot.scroll: ScrollFrame`，各页记录不再各存 `area`/`moving`；`ScrollPage` 的默认实现用 `ScrollFrame::of(&Scroll<N>)`，`text` 与 `list` 各自实现 `frame()` 以补上自己的 header/gutter 与无滚动条；页可另用 `LocalPage::scroll_bar()` 在宿主 config 之上覆盖模式，滚动条演示页靠它把 `Off`/`Auto`/`On` 切在运行时，`ScrollFrame::of_with` 收下这个覆盖。

- `bench` 是入口/夹具，不是层：`probe` 只被 `bin/*-probe.rs` 引用，`replay` 只被 `main.rs` 在 `panel-bench` feature 下经 `bench::run` 引用（宿主测试另编译 `replay`）；`lib` 与 `runtime` 都不认 `bench`，`module_boundaries.rs` 的 `the_bench_is_reached_only_by_its_own_entry` 守着。构建期开关 `BENCH`/`build_credentials` 在 `state::env`，网络工作者取凭据因此不会反向指向 harness
- `core` 不认识 `iot_app`

`main` 是产品二进制 crate 根（`bin/*-probe.rs` 各有自己的根），经 `iot_app::` 取 `lib::run` / `bench::run` 与 `runtime::feature::network` 的入口，不在这张模块图内；板级 bring-up 就在 `main.rs`，芯片族入口在这里把 `second_core_peak` 这类能力注入 `Wiring`，库内不再出现 `#[cfg(feature = "esp32*")]`。

### 远程屏四形态与多屏模型

“把界面放到别处”按**谁算显示、传什么、谁拥有状态/Layout/命中**保留三种显示模式：现有 WebUI 按状态与业务命令渲染，远程屏运行时提供镜像与共享场景两个通道，共享单一 `remote` 运行时 feature（S3 与 host 开全栈，C6 开仅场景投影：经 `page-model` 提供快照/Layout/命中、无 `raster`/`panel`/`localpage`、不提供镜像；无 `remote` 的构建由 stub 接管），页面、通道、会话与协议仍各自独立，不复用一个 `RemotePage` 模式开关，详见[远程屏协议与多屏模型](@/development/iot/remote.md)：

| 模式 | feature / 页面 / 通道 | 谁算显示 | 线上传什么 |
| --- | --- | --- | --- |
| 现有 WebUI（原生 UI） | 现有 `/ws`、`WebState`、`Service::apply` | 浏览器原生控制台，按状态渲染并通过业务命令写入 | 语义事实（页面、链路、灯、音频、播放、媒体、`describe`/`manifest`） |
| 像素镜像 | `remote` + `raster` / `RemoteMirrorPage` / `/ws/mirror` | 设备逐像素 | 关键帧 JPEG 与小损伤 RAW RGB565 patch；浏览器只缩放；C6 无 `raster` 不提供 |
| 共享场景 | `remote` / `RemoteScenePage` / `/ws/scene` | 浏览器 WASM 运行共享 Rust UI 框架与渲染器，Canvas 只显示最终像素 | 共享 snapshot 基线/增量分块与真实图像资源（RGB565/RGB888）；C6 设备侧仅算 Layout 与命中，零像素缓冲 |

原语义快照形态（`RemoteSemanticPage` / `/ws/semantic` 与通用语义操作）已于 2026-12-28 移除，不再提供通用语义控件树或通用远程 UI 动作协议；写入只走服务/业务 intent，Android 原生客户端延后。现有 WebUI 的页面、`WebState`、`/ws` 帧与页面状态机保持不变；远程通道不读 `WebState` 私有字段或设备内 `PageDescriptor`/`PageSnapshot`。设备以 `Screen`/`Topology` 为多屏权威（稳定 `screen_id`、`topology_gen`/`viewport_gen`/`layout_gen`/`state_epoch` 保留在帧与输入中），v1 先同屏多视图镜像与多虚拟屏共享页面状态，独立 per-screen 页栈、跨虚拟屏 span/wall、每屏 lease、自动窗口摆放与 Android 客户端仅预留/延后。

WebUI 的传输是适配层：语义 API（资源 + 动作）定一次，传输按代价爬阶梯 REST + JSON → 长轮询 → SSE → WebSocket → BLE / NFC → ESP-NOW → MQTT，够用就停。当前控制台已到 WebSocket 一级：现有 WebUI 的状态、动作、媒体与 `describe`/`manifest` 走 `/ws` 与 `/ws/video`（首帧全量、之后 `diff.d` 浅合并、按 `sub` 字段名列表订阅）；远程通道走 `/ws/mirror`、`/ws/scene`，在连接后的第一条 `hello` 里按与 `/ws` 相同的模型带设备 key 校验，设备 key 不入 URL，也不再有 HTTP ticket 路由。同源 REST 只留给设备自带页面与本地 Setup/KeyGate/Scan/Cert（`/api/v1/session`、`/key`、`/web`、`/scan`、`/cert`、`/action`），没有通配 CORS，也不用 Vite proxy 绕 CORS（proxy 只服务 `web-sim`）。BLE / NFC 是配网与配对通道（浏览器侧只有 Chromium 可达），ESP-NOW 是设备间链路、浏览器永远到不了，MQTT 适合上行遥测。

设备上的实现分四块：

- **`core::web`** 是传输：`http`（请求/响应、`Accept-Encoding`、常量时间 key 比较在 `key.rs`）、`wire`（有界 sink）、`json`（手写序列化与最小对象解析）、`asset`（路径查找、gzip 选择、`406`）与 `WebConfig`（`http`/`https`/`redirect` 的位编码与 `resolve` 合法组合校验，默认全开，`HTTP_ONLY` 供无 TLS 构建）。`provision` 只留配网自己的 DNS、扫描与 MAC 文本，并重新导出这层词汇。
- **`app::web::route`** 决定一个请求是什么：`/` 与未知路径回 SPA 入口（hash 路由），`/assets/*` 查资源表，`/api/v1/*` 是 API（含 setup host + key 的 `GET/POST /api/v1/web`），`/favicon.ico` 答 `204`；构建里没有 SPA（`WEB = None`）时页面路径答 `503`，产品构建（`IOT_WEB_REQUIRED=1`）缺 `dist/` 直接编译失败。
- **`runtime/feature/network/web.rs`** 是唯一的服务循环：AP 与 STA 的 socket 数与 `setup` 真假不同，STA 还按 `WebConfig` 分配端口/TLS（最多两个监听，跳转模式 80 只跑轻量跳转器并放行明文 `/ca.der`），`/ca.der` 直接返回 CA DER，`/ws`、`/ws/video` 升级后交会话处理；STA 的服务 future 在 `link::hold` 里随关联存活，被 `Box::pin` 到堆上。
- **`shared/snapshot/web/mod.rs`** 把页面/链路/灯/背光/音频/播放/server 压成 `WebState`，`WebSystem` 只在变化时发布；`STATE_BYTES = 1_920` 界住文档（最坏测试 1,826 B），HTTP 每个请求序列化进 `SCRATCH_BYTES = STATE_BYTES`，装不下就 `503`，不截断；`/ws` 控制 lane 用自算的 `FRAME_HEAD + max(STATE_MSG_BYTES, MANIFEST_MSG_BYTES)` 暂存完整状态与 diff。

设备 key 是 8 个 base32 字符，持久保存在 `creds`（单版本 `VERSION = 1`，同记录存 1 字节 `WebConfig` 位与 CA 私钥）。启动先读 `creds` 的 key；若记录里没有 key（包括旧固件留下的零 key 记录），立即由硬件 RNG 生成一把并写回 `creds`，写入成功打 `[WEB] first boot key stored for future boots`，失败只告警并让该 key 本次启动有效；已有 key 永不被开机流程覆盖，串口始终打印 `[WEB] device key …`。配网页仍可用 `POST /api/v1/key` 改成自选 8 位（A–Z / 2–7），ELF 固件更新沿用存下的 key，整片 `merged.bin` 写 `0x0` 清空 `creds` 后下次启动重新生成并保存。setup AP 上 `POST /api/v1/session` 免 key 发放、`POST /api/v1/key` 换 key（要带当前 key）、`GET/POST /api/v1/web` 读写访问配置（同样要 key），LAN 上所有 `/api`（除 `hello`）都要 `X-Device-Key`；静态资源不校验。

`IOT_WEB_ENCODING` 决定固件里放哪份静态资源：`gzip`（默认，单份 gzip）、`both`（调试对照）、`none`（未压缩）。只带 gzip 时，不送 `Accept-Encoding: gzip` 的客户端得到 `406`，而不是一份不可用的页面。

## 组合（三轴正交）

硬件（板 feature）⊥ 模块（模块 feature）⊥ 能力（`iot-core` trait）。模块只见能力、板只供能力。

- **组合点 = bin 板清单**：能力 move 注入、对能力泛型、同能力板共享一份；启用缺能力的模块 = 编译错，不静默
- **产品档 = feature 别名**：档定模块集、板定支持集，交点编译期裁剪校验
- **模块可配置** = feature 开关 + const 参数
- **渲染层运行时可插拔**：app 里一个零分配的中央 `Differ` 做 diff（闭包回调；先按 topic 选出各自该显示什么，只对选中项变化的 topic 通知，最后一次性写回快照），以及一个堆上的 `RenderSet` 注册表（`embedded-alloc` 堆：S3 512 KiB PSRAM，C6 184 KiB 内部 DRAM）。renderer 在启动时随各自 surface 注册，之后一起进入 render task；没有跨任务总线。每个 renderer 只声明它认领的 `Topic`（`Surface(instance)` / `Frame` / `Demand`），灯带因此从不接触约 2 KB 的帧；`Appearance` 借用帧，只有屏幕留副本
- **稳态页的光不参与呼吸**：`FrameSnapshot::steady` 来自 `PageId::steady()`（见上文），`LampRenderer` 因此在相位 0 答 `Idle`，页面自己的动画仍由 `animating()` 驱动 `TimeDriven`

## 需求模型（要什么 / 多频繁 / 多敏感）

当前固件是**板级接入验证**，不是产品；结构要能容纳后续应用把任一元件提升为主要交互或运算，且那条路径允许开到该元件的最大能力。

一个需求是三句独立的话，必须分开表达：

| 维度       | 问的问题   | 类型                                                  | 决定什么                               |
| ---------- | ---------- | ----------------------------------------------------- | -------------------------------------- |
| **模式**   | 产不产     | `Mode`：`Off` / `OnChange` / `Continuous`             | 轮询是否发生、是否按时钟产             |
| **节奏**   | 多频繁     | `Claim::period_ms`（0 = 板级节奏）                    | 轮询周期的下限                         |
| **优先级** | 谁在问     | `Priority`：`Primary` / `Secondary` / `Background`      | 本板不据此改节奏（见下），只在快照与日志里标明 |

而「怎么取」——寄存器组、FIFO、片上引擎、传输——是采集配置（`MotionConfig` 等），由驱动选定，页面永远不点名。

这条分离让「低保真 + 高成本」不可表达：页面根本没有办法要求一个更差的画面来省资源。

把两者合成一个「档位」序数，等于同时编码「要什么」和「怎么取」。降档既像降保真、又像省资源，而降档并不等于省资源。

`Priority` 在本板改不动任何节奏，这是硬件决定的。Android 的 `max_report_latency` 前提是事件按时钟采集、只在上报前压在 FIFO 里，所以「采得勤、报得晚」是两句独立的话。本板 IMU 没有 FIFO，报得晚只能换成采得稀，而那正是 `period_ms` 已经说出口的话。

所以「priority → 毫秒」那层查表在本板不可兑现：它只会把 `period_ms` 乘一个系数再取 max。

Android 那一侧给的两条形状照抄过来：

- 每个传感器的 `minDelay` 对 on-change 必须是 0、one-shot 必须是 −1。「多频繁」不是每种上报模式都问得到的。

  运动设备在本板虽然名字像 on-change，实际是持续轮询加器件内的 No-Motion 引擎产出变化事件：`Mode::OnChange` 与 `Mode::Continuous` 由 `MotionConfig::for_mode` 映射到同一个 `PolledRegisters`。

  这不是把两个模式并成一个——消费者要的东西在时间上确实不同（一个只要变化、一个按时钟），只是产出它们的接线相同。「怎么取」是器件的答案，不是需求的字段。

  `WakeDetector` 仍在配置集合里，但那是驱动按器件能力明确拒绝的一档，不是 `OnChange` 的落点。别的元件要先问一句上报模式。

- `power` 几乎总高于器件手册，且「多传感器同时开启的功耗增量不超过各自之和」是可加性假设。本板没有电流表，这条无法验证——所以固件里不带任何功耗数字，只报执行器占用。

### 仲裁取最大值，不取优先级

多个消费者声明同一个元件时，最大需求胜出，不是各自决定。

这是 Android sensor stack 的规则（"If one application requests one sensor with a maximum reporting latency of 0, all applications will receive the events from this sensor in continuous mode"），也是 ESP-IDF 的 PM lock 形状。

优先级仲裁是例外场景才需要的复杂度，不做。

### 换配置必须无损，且有独立 flush

Android 的硬约束："A sensor must be able to be reconfigured at any time using `batch()` without the loss of sensor data"。

落在本仓库：`ACCEL_LSB_PER_G` 与 `GYRO_LSB_PER_DPS` 是 `const`，全量程或 ODR 一变，core 侧换算就错，所以它们必须转运行期值。

切换瞬间「新 scale + 旧样本」的那一拍必须作废，而不是折算。

换配置前还需 `flush()` 把已积累的数据排空，否则丢掉的是有效样本。

non-wake-up 语义下允许丢样本（Android："The non wake-up sensors need to overwrite their FIFOs when they're full till the AP wakes up"），但必须有界且报出来，不能静默。

### 需求与已有的 phase 是三件事

`AudioPhase`（`Idle`/`Recording`/`Stopped`）与 `PlaybackPhase`（`Idle`/`Playing`）是 UI 语义。`AudioPhase` 的注释说它决定 "which envelope the panel draws"。

它们不是模式也不是节奏：同一模式可以有不同 UI 语义，同一 UI 语义可以有不同模式。三者用注释互相指认，不合并。

## 需求的更改与传输

### 更改：复用现有意图路径

`apply_intent` 是状态变化的唯一公开入口（输入先写进记录再翻译），内部仍只经 `apply_business` 落状态；worker 上报另走 `apply_scan`/`apply_capture`，时钟走 `tick_notice`，三个入口各自带着无法装进意图的大载荷。`apply_input` 与 `apply_business` 是流水线两半，crate 内可见——外部不能只写记录不翻译；手势改页只有 `BusinessIntent::Navigation(NavigationIntent::NextPage)`，`SplashOver` 只在启动页结束时落到 build 的页。

新增场景 = 新增一个 `BusinessIntent` 变体；运行期换节奏 = 再一个变体。`apply_business` 之后由 `settle_demand()` 重新求 `EffectiveDemand`。不新造机制。

需要规则的能力（多步转移、不变量、跨字段边沿）放自己的模块。`BusinessIntent` 按它写的记录分组为 `Navigation`/`Link`/`Network`/`Audio`/`Playback`/`Light`，`Services::apply` 是唯一的索引表；每个所有者在自己的模块里穷尽 `match` 本组变体，新增变体只在那里加一条臂，漏接是编译错。跨域动作（响一声、灯上报一句）由所有者返回 `Effects`、门面执行，所有者之间不互相调用。

一条链，五个词：`Event → Intent → Action → State → Hardware` —— `Event` 是设备听到的事（手指、按钮、worker 的回报、启动的决定），`Intent` 是设备被告知了什么，`Action` 是它决定做什么（记录自己的动作表；动词只有一个的域，意图本身就是那张表），`State` 是它现在是什么样（RAM），`Hardware` 是它的身体（屏、灯、射频、喇叭、存储）。

**硬件只由 State 驱动，State 只由 Action 改，Action 只由 Intent 触发，Intent 只由 Event 产生。**

`shared/model/` 的文件布局见上表；这里只补一条硬规矩：领域文件显式 import，禁止 `use super::*`（测试除外），预导入会让新增符号静默穿过模块边界。`DeviceManager` 与手势→意图的分派在 `state/`，`DeviceManager::apply_intent` 定义在 `state/manager/write.rs`，按当前页走 `Services::on_input`，先写记录再翻译。

业务状态与页面状态分开放，且**谁写的就归谁**：`NetworkState` 只装射频报上来的东西（`link`/`mac`/`aps`/`outage_announced`），只有 `LinkIntent` 写它；`NetworkView` 只装页面正在做的事（选中的行、草稿、按键、确认框、列表滚动位置），由 `NetworkService::apply` 响应手指的 `NetworkIntent` 与扫描落地的 `LinkIntent::Scan` 写它，不在 `DeviceState` 里。页面读 `&NetworkState`，链路从不读写页面字段，于是「工作者的报告落进页面字段」和「页面编辑改掉射频读数」都不再可能。其余领域保留 `view` 子记录（`AudioView`、`PlaybackView`、`TouchView`），语义相同：只装页面正在做的事，通知与渲染只读它。链路自身的形状也收成值：`LinkStatus.mode` 是 `NetworkMode`（`Link`/`Browsing`/`Setup { host, cancellable }`），不再用四个并列 bool 表示「页面在做什么」。

命令的出处也随这条边界走：页面域的 `apply` 直接返回 `Option<NetworkCommand>`，`Effects` 只装设备内的回声与提示，不留发件箱——从意图到工作者只有一条路径。

跨边界的写法按语义选，两个方向各两种：

- **回报**：可能引出命令的（`Link(Status)`、`Playback(Finished)`、`SplashOver`）走总线意图；纯闩锁（扫描列表、采集窗口）在系统的 `tick` 里直接写。
- **请求**：在状态里推不出来的（重复 `ScanNow`、「要删」而非「已删」、`SplashOver{setup}`）走 `Command`；能由状态边沿推出来的（静音、播放相位）在 `tick` 里 diff。

### 传输：协调者与工作者

`run_loop` 是**协调者**：它只做不阻塞的事，一帧四段——取意图、让系统各走一步、呈现、等下一帧。任何会等驱动、等 I2C、等协议栈的工作都属于**工作者**：

| 工作者         | 拥有的东西                        | executor                          | 句柄 |
| -------------- | --------------------------------- | --------------------------------- | ---- |
| 渲染层 / 摄像头 | surface、camera                   | 协作                              | `Render` / `FrameSnapshot` |
| `input_task`   | 输入器件与音频采集                | 协作（S3：第二个核）              | `Input { to, from }` |
| `control_loop` | 编解码器、DMA                     | 协作（S3：第二个核）              | `Speaker { to }`（完成回报走 intent 总线） |
| `network::serve`   | 协议栈、链路、AP 服务             | 协作（core 0 上的任务）           | `Network { commands, page, scan }` |
| `feed_task`    | 麦克风时钟                        | **Priority2 中断，独立 executor** | ⚠️ **故意无依赖，不能加** |
| `panel_service` | 面板总线（帧传输）                | **第二个 APP core**                | 无句柄：`Screen` 只持通道（`Panel::write`） |

`panel_service` 与驱动半边（`input_task`、`control_loop`）跑在第二个核上：帧传输是阻塞 DMA，采集折叠每 20 ms 忙等 7 ms，两者都会整段占住所在执行器。协调者把画完的帧投成票据等回执；驱动半边整体交给 `IoPlacement::Elsewhere` 的槽位，由核上的 `run_io_from` 取走。只有核上确实起了第二个执行器时才走这条路——没起（单核 C6、S3 无面板）时是 `IoPlacement::Inline`，同一份任务照旧跑在协调者的执行器上，所以 placement 由 `start_executors` 决定，那是有没有第二个核这件事唯一的知情处。`esp_rtos::start_second_core` 固定用 `FROM_CPU_INTR1`，因此 `feed_task` 用 `FROM_CPU_INTR2`。

**codec 不进第二核。** Opus 编码链要 ~20 KiB 栈，而第二核线程只有 8 KiB 静态栈、内部堆又要不到（`ThreadSpawner::try_new` 返回 `None`，`.stack` 被 esp-hal 的 57,344 B 主栈下限卡住），所以 `VoiceSystem` 是协调者的一个 system，和落墨、相机编码同挤 core 0；代价与读数见 `records/iot/playback.md`。

**工作者由拥有其驱动的组合点启动。** 驱动半边由 `run` 用 `Wiring.spawner` 起（`IoPlacement::Inline`）或交给第二核（`Elsewhere`）。网络工作者的驱动类型只有入口认识，所以入口把 station 与 store 取走后就地建出 `Wifi::Worker(NetworkWorker)`——一个只接收 `Spawner` 的闭包；`run` 在 `run_loop` 之前执行它，既不认识射频，也不持有 worker 清单。加一个工作者仍是组合点的一行闭包，而不是多一种交给 `run` 的形状。`main` 因此不 `join` 任何工作者，`run_loop` 是它唯一 `await` 的协调者。`feed_task` 与 `panel_service` 仍由 `start_executors` 起——只有那里知道中断执行器与第二个核。`network::serve` 用本地 `Spawner` 起成任务，future 不必 `Send`：它留在 core 0 的执行器上，跨核的只有 `Io` 束。

句柄由各自的系统持有，组合根在 `register` 时交给它：一个工作者一个系统，加第二个协议只加一个文件与一行 `register`，不改共享结构体。方向名只用角色（`to` 给工作者、`from` 给协调者），peer 名留在 peer 结构体里。停帧时等三条就绪线（意图环、采集窗口、扫描列表），谁发布了谁自然叫醒循环，主循环因此不点名任何 worker。

**句柄只从入口流下去，不从模块路径摸上来。** 组合根有一份 `static RUNTIME: Runtime`（`runtime/mod.rs`），里面是跨层要用的全部存储：意图环、采集窗口、网络与播放的队列、喂数唤醒、`Readiness`。往下传的永远是具体句柄或一个内聚的旁值，不传整个 `Runtime`：`Io` 是驱动半边跨核要带走的那一束，网络工作者拿到的是 `NetCtx { bus, network, readiness, heap_free }`（`readiness` 与堆读数只有组合点知道）。意图环自己数它拒掉的意图（`IntentBus::dropped_count()`），所以那个计数没有第二根句柄。函数签名因此就是它的输入清单，测试可以自己造一份而不用抢全局单例。

旁值只在边界上产生：组合根（`Wiring`、`NetCtx`）、板层（`ScreenContext`）、任务/会话起点（`BootFacts`）。协调者、渲染、页面、状态不得就地拼包——那是被删掉的 `Frame` 的形状。判据与两条栅栏见 `records/iot/widgets.md` 的「旁值何时合法」。

`Playback`、`Network`、`CaptureWindow` 都自己拥有通道（`const fn new()`），不再是「static 通道 + 指向它的句柄」：跨核锁只在确有必要时出现，`LinkWatch` 的「上次报告」与「未送出的 MAC」因此在任务自己的栈上，用普通 `Cell`。

三种形状按语义选，不按方便选：

- **命令**走 `Inbox`（`Network.commands`）：每个工作者一条入场队列。不等的发布者用 `publish`，满时让最旧的一条让位——协调者每帧只能走这条；不能丢的发布者用 `send().await`，等到有空位才入队（手机侧那条 `Join` 就是这样，它发完就停在自己的页面上）。队列深度取一帧最大的命令数（8 条意图），所以正常路径一条不丢，丢只发生在工作者落后一整帧以上。
- **保留值**走 `PageWatch`/`Retained`（`Network.page`、`Scan` 的列表）：写入替换旧值，读走之后仍然在，所以面板与手机页面读的是同一份。启动页的结论不是保留值而是**一次性命令**：它走 `NetworkCommand::SplashOver { setup }`，与面板的其余请求同一条队列，工作者不必再看页面演进到哪一步。
- **最新窗口**走 `Input.from`：1.7 KB 的采集样本只留最新一份，覆盖而不是排队。

输入侧每个 tick 把该源本轮产生的事件全部取走（`PollEntry::poll_all` → `EventAggregator::drain`），每拍最多投递 `EVENT_BATCH = 5` 条：一次采样里两根手指同时移动会产出两个 `Drag`，只放行一个会让另一根手指永远落后一帧。`Press`/`Tap`/`Swipe`/`LongPress` 这类离散意图仍走 `send().await` 等空位，`Drag`/`Touch` 可被拒、下一次采样补上。

`NetworkCommand` 的词汇表留在 `app/src/shared/model/network.rs`，句柄只负责搬运。命令由 `DeviceManager::apply_intent()`（定义在 `state/manager/write.rs`）作为 `Command` 返回，`Schedule::process_intents` 按 `Command::type_id()` 查注册表，交给声明了 `System::takes` 的那个系统，`NetworkSystem` 取走 `Command::Network` 那一支后 `publish`，不逐个变体翻译、也不在状态里留发件箱；队列满时让最旧的一条让位，所以协调者不会为一条命令停一帧。setup 类命令带上发出时的 `SetupHost`，工作者据此丢弃上一轮留下的请求。

**每帧逻辑按边界拆成系统。** `coordinator/systems/*.rs` 一个文件一个 `System`，它持有自己那条边界的 worker 句柄与跨帧记忆（上一条播报状态、上一页、governor），共享状态与时钟由 `tick` 的参数交给它；系统之间不互相调用。共享协作者不超过两个时用显式参数，达到三个或集合在编译期说不清时才收成一个 `Context`；bus 由循环持有，每帧显式传给 `process_intents`。加一个特性 = 加一个文件 + 在组合根 `Schedule::register` 一行（句柄在那里交给系统），注册顺序就是执行顺序，改顺序就是改语义。意图那一侧也走 `System`：每条意图应用后，模型留下的 `Command` 按类型查注册表，交给声明了 `System::takes` 的那个系统；同一帧的两条命令不会合并，没人取走则在 release 里打一条 `[COORD]` 错误日志（调试构建另有断言）。

**渲染层零成本**：`FrameSnapshot` 已经是「融合所有子系统状态的单快照」，含 `page`/`motion`/`audio`/`playback`；`Appearance::Frame` 就是「状态进消费者」的通道。摄像头那条链已端到端跑通：

```
DeviceState.page → frame_snapshot() → Appearance::Frame
  → Differ::diff → ScreenRenderer::on_appearance
  → surface.release_camera()
```

所以 `Demand` 只需长在同一快照上，display 与 camera 部分零新增。

**需求是共享状态，不是消息。** 需求是幂等的聚合状态而非事件，只有最新那一份有意义。用通道装它，就得补上一格深队列、写方变化检测与失败重试——三套机制都只为「通道存不住一个值」而存在。

共享槽的形状跟着这个约束来：embassy 的 blocking mutex 是共享只读的（`RawMutex::lock(f)` 的闭包拿不到 `&mut`），所以槽内还要一层 `RefCell`。

`Intent` 是相反的情形——事件——所以仍走总线。

采集窗口是第三种形状：它是**窗口**不是事件（只有最新一份有意义），但也不是共享状态（不是谁去改公共槽，而是板子在 poll 里把驱动刚折好的一帧交出来）。于是它走一条单槽通道：`HasAudio::take_audio(&'static dyn CaptureSink)` 把目的地交给板子，`input_task` 的 poll 往里发布，`run_loop` 在 intent 之后取走。

第二个理由是宽度：`Channel<T, N>` 的每个槽按 `size_of::<T>()` 分配，槽宽由最宽的事件变体决定 —— 带 envelope 的采集事件（1.76 KB）会把 8 槽的意图环（`Runtime.bus`）定成 14,184 B 内部 DRAM，而面板每次只读最新那一帧。变体删掉之后意图环是 896 B，窗口自己 1,824 B（记在 [Wi-Fi 实现记录](@/records/iot/wifi.md)）。

顺序是顺带的：`input_task` 按接线序 poll，采集排最后，所以同一个 tick 里按下录制键闩住的是上一帧画过的那一张。

句柄由组合点造并注入（复用 `playback::share()` 的形状），满足 `input.rs` 的约定：句柄传进去，没有消费者按名字摸全局。

### feed_task 是时钟声明方，不是需求消费者

这条最容易搞反。

麦克风的 BCLK 与 WS 由 I2S TX 单元产生，RX 从属它（板模块里 RX 不接 BCLK 与 WS）。feed 的存在本身就是麦克风时钟的来源——silence 也是一种 voice，ring 永远被喂满。

所以 `feed_task` 持有一个永不释放的时钟 claim，需求不流向它。

需求只决定采集侧折叠的节奏，而折叠在 `input_task` 里。麦克风时钟因此永远在，折叠可按需降频，不需要动时钟拓扑。

代价与耦合：ring 是 `BYTES_PER_POLL * 3`（约 60 ms），最多约 60 ms 不 drain 就开始丢样本。

更要紧的是 drain 不只影响丢样本：环满之后 I2S 引擎自行停机。于是 poll 变稀不是「读数变旧」而是「时钟停摆」。

实测把 capture 批到 30 s 之后，环在 60 ms 内撞满、`capture ring 10842 B deep` 报警，90 s 里 `CaptureWatchdog` 只在第 91 秒才通过 `restart` 把链接回来一次。

所以采集路径不接受任何慢于板级 cadence 的 poll：`Es7210Rx::accepts_slower_poll()` 答 `false`。

`CaptureWatchdog` 靠「有没有进度」判停滞这件事因此不是问题——它根本没有机会看到一次故意的长间隔，间隔不存在。

### 时序

`run_loop` 写槽 → `input_task` 下一个 `INPUT_BASE_MS` tick 读到。「场景切换 → 需求生效」是一个 tick 加上 `run_loop` 被持有的时间。

#### 上限是单次最长持有，不是百分比

Liu & Layland、CFS、RT group 的利用率界约束的都是抢占式调度器跑任务的时间份额。

协作式执行器不在这个模型里：每次 poll 公平，没有任务被份额饿死。它不能做的是打断。

一次不让步的 poll 会占住整个最坏执行时间。所以要界定的是单次持有。

界定对象是整个 tick，不是其中最大的那个源。input tick 里所有源跑在同一个不让步的循环里，面板写不在其中。

实测（S3，8 个 5 秒窗口）单次 tick 17–25 ms。`MAX_SINGLE_HOLD_MS = 30`，留一个 poll 周期的余量。`[INPUT]` 每窗口打印 `worst single hold N ms (bound 30 ms)`，越界直接可见。

这组 17–25 ms 是在 **80 MHz** 下测的。产品 S3 现在由 `chip_init_for_product()` 以 240 MHz 启动（`chip_init_at(CpuClock::_240MHz)`），`chip_init()` 仍是 80 MHz 的探针入口；这组 tick 没有在 240 MHz 下重跑，240 下只会更短，但上面的数字仍应按 80 MHz 的量级读。240 MHz 的验证与代价见 [运行期改 CPU 频率](@/records/iot/clock.md)。

总量不是风险项：Input 花掉 94.8% 且一切正常。一次 25 ms 的阻塞才是。播放喂数跑在独立的高优先级 executor 上、由 DMA 驱动，碰不到这种阻塞。

#### 两种配置拒绝实现，返回 `UnsupportedConfig` 而不是写一个像样的字节

| 配置           | 缺什么                                                                                                                                 |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `WakeDetector` | 单加速度计同时改变 CTRL7 功耗域和「用哪张 ODR 表」；datasheet 给了两张表的频率但没给各自索引，引擎窗口按该索引换算，猜错就正好错这么多 |
| `Fifo`         | FIFO 寄存器从 `0x0B` 起，与本驱动写运动标定的地址重叠——重叠正是 CTRL9 命令协议存在的原因，所以这不是一次寄存器写而是排序问题           |

每一条都是「打开寄存器表补一个编码」的可达路径。

`Off` 不是配置而是模式，由消费者不轮询兑现。

驱动的具体接线与寄存器细节在 [motion.md](@/development/iot/motion.md)。

#### 配置器、仲裁与接线

配置器是模式与寄存器之间唯一的一道翻译。`Configurator::configuration_for` 把需求变成各器件「必须被配置成什么」，映射在 core 的 `MotionConfig::for_mode`，器件能力由板子在装配点交给 `Configurator::new`。

分工是硬的：哪个模式要哪个配置是产品的话，这块硅片上有什么是板子的话。

拒绝是返回类型的一部分。走不进去时返回 `Unreachable { key, mode, config }`，三者齐全，调用方拿不到「悄悄降级」的选项。

拒绝会被写进需求：被点名的设备从「设备承诺」里去掉（`EffectiveDemand::without`），下游读到的需求不再声称一件器件做不到的事。

`Off` 不在此列，它由「不采集」兑现，返回 `None` 而非 `Err`。交互通道永不受影响。

图上 Logic 分别调 Render 与 Configurator。但器件在 `input_task` 里，`run_loop` 够不着，所以配置器也放在持有器件的一侧：它要板子声明的能力来翻译模式，拒绝也该对着真正拒绝的那个器件报告。

配置器随需求一起兑现，`[DEMAND]` 报的是这次排程的结果。

需求按设备索引，不按字段枚举。`EffectiveDemand` 是 `BTreeMap<DemandKey, Claim>`，键是「器件类型 + 第几个」，所以 `claim` 与 `Override::apply` 全是查表，新增一个传感器不需要改动需求机械的任何一行。

两个同型号器件可以分开提需求（`DemandKey::instance(Audio, 0)` 与 `…, 1`）。

设备清单由板子给。`PageId::demand(&self, keys)` 遍历板子声明的设备表调 `claim_for`。这个 match 是穷尽的，所以页面不可能漏掉一个设备然后继承一份没人选过的需求。

板子没声明的设备不出现在需求里，读作 `Off`，不需要再用四个布尔开关夹一次。

需求状态是被持有的，不是现算的。`DeviceManager` 持有一份 `EffectiveDemand`，与它来自的页一起放在 `DemandPolicy` 里。派生的唯一出处是 `DemandPolicy::settle`（`apply_business` 末尾经 `settle_demand()` 调用）：缓存键只有页，`keys` 与 `overrides` 自 boot 起不再变，所以页没换就不重算。

下游读的始终是这份提案。输入任务遇到某个器件无法兑现时只记一条告警，并让该器件停在原来的配置；提案本身不回写。当前树里 `MotionConfig::for_mode` 只返回 `PolledRegisters`，所有接线动件的驱动都支持它，所以这条告警路径不可达。

仲裁由 `resolve_speed` 在采集设备上取最高要求，测试断言它按设备取最高速，而不是整表一个常量。

接线：

| 消费者        | 怎么拿到需求                                                                                                  |
| ------------- | ------------------------------------------------------------------------------------------------------------- |
| `input_task`  | 共享需求，每个 tick 在临界区内借用一次，按 `PollEntry.key()` 排程（cadence 还要问驱动 `accepts_slower_poll`） |
| `run_loop` | 写入方。页面就是产品的声明，所以写在这里而不是让每个消费者各自推导                                            |
| 摄像头        | `Appearance::Frame`（已有通道），门控条件从「页面变了」改成「需求不再要求画面」                                 |
| `feed_task`   | 刻意不注入。它的存在本身供给麦克风时钟，所以它是音频路径时钟的来源而不是它需求的消费者                        |

轮询节奏只向外走：板级 cadence 是抖动窗口的量度下限，需求没有资格改短。地板与当前节奏分两个字段（`board_cadence_ms` 与 `cadence_ms`），否则一次拉长就再也收不回来。

有些源连向外都不许。`accepts_slower_poll()` 默认 `true`，`Es7210Rx` 答 `false`。采集环只有 `sample()` 会排空，被批到 30 s 就是环撞满、I2S 引擎停机。把这个判断交给驱动，而不是让 core 猜哪个外设需要它。

audio 的 codec 那一半仍未接。`Off` 在消费端已接（`set_collecting` 把 I2S 链 park 掉），但 ES7210 的寄存器级模拟电源关闭位没有落进代码。板上没有引脚级 mic 电源控制，而只关 ADC 不降低折叠成本（DMA 照跑，折叠零串与真数据同价），那只会造出「低保真 + 高成本」这个象限。

#### 探针报什么、不报什么

`aec-probe` 是唯一不接外设的探针：回声消除是两路数据的算术，bring-up 只会往测量里加噪声。它报的是「CPU 代价只与抽头数和时钟有关」，因而可以先把时间预留进预算再接线。报首/均/最坏 tick、占 20 ms 的比例，以及延迟搜索、滤波、计量器分开计时——三者的代价不同，能换的东西也不同：延迟搜索是一个常数换精度，抽头是精度同时换另外两者。

它的 tick 是连续跑的而不是按 20 ms 调度，所以读到的是**下限**而不是带载值。房间缓冲区放在堆上：10 KB 的局部量会占掉 main 任务的栈，而栈正是本文记账的那份共享资源。

`echo-probe` 正好是它的对照：**唯一接外设的 AEC 探针**，因为它要回答的恰恰是 `aec-probe` 答不了的那件事——接线对不对。扬声器在放、麦克风在听、取消器喂两路，走产品自己的喂入与采集轮询。报 ERLE、delay、抽头峰值、配对数、参考日志深度与最坏持有时间。

**这些数字必须捆在一起读**：配对数为零时 ERLE 恒为 0（日志不动就不测量），而参考日志 lap 过时 ERLE 可以看着正常。两者输出的是同一个零。`EchoReport` 把它们捆在一起就是为了不让调用方拆开读。

它还报一条 `aec-probe` 结构上不可能报的东西：**延迟锁在哪**。板上的延迟搜索曾在一个 64 样本窗口里乱跳（`None → 16 → 50 → 6`），而滤波器被拖着每 256 ms 换一次窗，64 个抽头没有一次朝同一个房间收敛。加上锁之后两次实测 delay 全程只动一次。至于消除量本身，`aec-probe` 和 `echo-probe` 都还没有在板上出过数——见[回声消除实现记录](@/records/iot/aec.md)。

#### 回声消除这一层的接线

`Canceller` 是两路进一路出，而把这两路配成「同一个瞬间」不是它的问题。两个 DMA 共用一个时钟、各自按自己的节奏排空，参考信号还要被发射环的跑道拖住。所以配对这一层是独立的：

| 类型           | 归哪 | 是什么                                                                               |
| -------------- | ---- | ------------------------------------------------------------------------------------ |
| `ReferenceLog` | core | 按放音游标而不是写入指针保存参考样本，并报 lap —— 配对读到的必须是已经播出去的那一段 |
| `Decimator`    | core | 抽取器带**相位**，两路各自报自己的，供配对方对齐而不是各猜各的                       |
| `EchoStage`    | core | 采集 × 参考的配对与抵消，产出 `EchoOutcome`                                          |

相位是这套里唯一会静默错一抽的东西：发端比收端先 arm 时两边取 0，**换一块先 arm 麦克风的板子必须同时把偏移报给两边**，差的部分由延迟搜索兜，那不是自动的。

`demand-probe` 遍历运动设备的（配置 × 节奏）矩阵，每个格子先 settle 再测量，报三个数：驱动自己计数器给出的总线事务/秒、窗口内 poll 的执行器占用墙钟占比、以及测量的 poll 数（好让前两个互相校验）。

它报不了电流——那需要板子上接表，别人的数据手册数字不是对这块板的测量。所以固件里不报电流。

驱动没有寄存器编码的格子按「不可达」打印而不是跳过，日志对「没测到的」和「测到的」一样响。

配套两件事：`SUPPORTED_CONFIGS` 只列驱动能把芯片配成的样子（有测试断言它与 `config_for` 一致）；`Board::new_motion_only()` 提供隔离 bring-up——一个在别的设备还在跑的格子里测出来的东西是关于错的东西的证据。

各设备的实测数字与它们的口径限制，在[实现记录索引](@/records/iot/_index.md)。

#### 执行器占用的数字不可相加

同一批协作执行器，谁醒着谁拿时间：把 motion 批到 30 s 后 input 侧从 49.5% 降到 35.5%，面板侧同时从 45.3% 升到 58.5%。

面板那一侧是残差不是增量。把它和被轮询设备的数字相加，等于把同一批微秒数数两遍，加出来会超过一个核的 100%。

同理，设备独自在板上跑测到的数（探针）与两个整机构建相减测到的数不是同一个口径。混在一起相加得到的和是下界不是总量（三个设备隔离相加读作 43.2%，同一构建实测 51.0%）。

要贵的那一侧：设备的代价随旁侧运行的东西上升，便宜的读数正是最先失效的那个。

由此有一条测量方法上的硬规矩：**要问节流对最坏阻塞的作用，测法是只改节奏不动模式。** 两者同时改时，省下的部分可能来自关掉整个设备而不是来自节流。

## 页面：路由表 + 导航栈

`app/src/shared/route/mod.rs` 只写一份路由表：枚举 `PageId` 是目的地，每个目的地一个 `static <PAGE>: Route`（名字、能力、claim、是否可启动、生存期），`route()` 是穷尽 `match`——新增变体没有路由就编译不过。`ALL` 是全部的次序（wire code 就是它的下标），按钮也照它走：从本页之后取第一个本板支持、又不是瞬态的页，走到末尾回绕，于是「表里有」与「按得出来」不会成为两份会漂移的清单。页面自己的答案在另一处、也只有一处：`app/src/services/mod.rs` 里 `Services::apply` 的业务分派表，以及 `app/src/services/localpage.rs` 的 `descriptor(page)` 表（画法、底色、是否出帧、重绘节奏），业务在 `Service`，本地手势/视图/画/生命周期在 `LocalPage`。`crates/tool/tests/page_table.rs` 守着 `ALL` 漏页，以及每个页面的类型、分派分支与 `app/src/services/<path>` 下的视图模块（`match` 本身由编译器穷尽检查）。

`app/src/shared/route/nav.rs` 的 `Navigator` 是页面位置的唯一来源：固定容量（`MAX_DEPTH`）的栈，`current`/`root`/`entries` 读它，`go` 原地换页（按钮的循环是 tab，不堆历史），`push` 把瞬态压在当前页之上，`pop` 弹掉栈顶且根永远保留。`DeviceState::page()` 就是 `nav.current()`，所以「当前页」只有一处可写。启动时根是 `Boot::boot_page` 判过能力的落地页，`Services::PAGES` 为假时先夹到 `PageId::Headless`，为真时只按板子能力回落（物理面板不在场不再强制 `Headless`）；splash 以 `push` 压上去；`SplashOver` 弹栈，按住请求过 setup 则 `go(Network)`。`next_page` 从本页之后按 `ALL` 走一圈、跳过瞬态、取第一个本板能力支持的页、走到末尾回绕；瞬态停在原页直到 `timeout_ms` 到期（`input.rs` 的定时器直接读这条路由属性）。

能力判定是每条路由自己的一列（`Route::needs`，`is_backed` 只做查表），问的是同一个 `Backed` 记录——运动、音频、回放、相机、链路五项接线事实在组合点一次写进 `Boot` 的 `backed` 字段。前四个来自板子的 `take_*`，链路来自入口点（station 要在调度器起来之后才启动，`run` 拿到板子时射频已经被取走）——所以入口交进来的是 `Wifi`（`Absent` / `Unattended` / `Worker`），`run` 在组合 `Backed` 时用 `wifi.wired()` 落成那个 `bool`：是**接线事实的参数**，不是 `run` 里回头去问板子。表面同理：`HasSurface::take_surfaces()` 交出的每个 `WiredSurface` 自带角色（`Pages` 或 `Lamp`），入口点取出后连同 `clock`/`feed`/`wifi` 一起交给 `run`，`render::wire` 在同一趟里既建 renderer 又落下 `surface_roles`——没有哪个表面会被回头问「你画不画页面」，空槽位也不在句柄里出现，渲染器数超过槽位数只有那一处断言。

这条规约是修一个缺陷写下来的。

`next_page` 曾是 18 个手写跳转分支，`Camera` 的离开分支返回「第一个本板能显示的页」（`Attitude`）而非起点，于是 `Input` 被永久跳过：实测全能力下走一圈是 `[Attitude, Attitude, Audio, Speaker, Camera]`，`Input` 消失、`Attitude` 出现两次。

跳着写会漏掉闭环的那一页，走一张表再回绕不会。

`iot-app` 里有一条测试遍历能力组合 × 起点断言这一点（`every_page_the_board_can_back_is_shown_on_the_way_round`），把旧的 `Camera → Attitude` 放回去它会失败并打出上面那串。

### 页面缺席 = 没接线；件坏了 = 页面在

`Backed` 回答的是**板子有没有把这件东西焊出来**，在组合点一次决定、运行期不变：S3 的 `take_*` 总是交出扬声器、麦克风和相机的驱动对象（探针失败也给），C6 没有这条产品路径就不交。于是页面消失只有一种解释：这块板没接这件东西。

器件答不答是另一回事，归**运行期健康**：回放/采集的 `Health::Down(reason)`、相机的 `FrameSource::fault()` 都落在页面上，写成 `NO OUT` / `NO IN` / `NO CAM` 加一行原因；页面不消失，指纹与计数只是停更。

恢复发生在**用它的地方**，不在启动循环里：扬声器在第一次轻点时 `ensure_started()`（两个地址都试、记住应答的那个），麦克风在轮询里最多每 1 s 重试并丢弃旧样本，相机在页面打开期间每 5 s 重试 `receive` 与传感器 bring-up。重试有界、有间隔，失败只把原因写进健康，不阻塞面板，也不复位。

## 日志

只用 `log` façade（`log::info!` 等）；输出通道由家族 `iot-chip-esp` 初始化（esp 为 `esp_println::logger`）；业务代码禁止 `println!` / `esp_println::println!`

一个日志行要能被相信的前提是它报的是**正在运行的那个配置**，不是被请求的那一个。`[DISPLAY]` 的 `asked` 曾报页面自己的需求而非 override 生效后的，因为快照从 state 取需求而 override 挂在 manager 上。一个报出无人运行之配置的日志比没有日志更糟。

## 新增板

1. `bsp-esp/` 增板模块（Board + HasXxx traits）+ feature 门控；选框上的芯片先在 `components/` 建实际元件（已有则直接复用，并为新元件声明独立 feature），板 feature 聚合元件清单，板模块内装配
2. 板模块导出该板的 `SETUP_HOST`（芯片内存不同再加 `HEAP_BYTES`）；`app/src/main.rs` 按芯片分支读取，feed 落点已按芯片分好
3. app feature 透传 `iot-bsp-esp/<board>`
4. `reusable-iot-build.yml` 的 `platforms` 默认 JSON 与 `iot-dev-release.yml` 的 `platforms` 输入里加该板（xtensa 板需标 `use-xtensa-toolchain: true`，经 `build-s3` 任务构建：CI/发布用 espup 原生 `esp` 1.100.0.0 工具链，macOS Intel 本地用同版本 Docker 镜像）
5. 验证：`cargo build -p iot-app --bin vanling --target riscv32imac-unknown-none-elf --no-default-features --features <board>`

## 新增芯片家族

esp 家族仓固定为 `iot-chip-esp`/`iot-bsp-esp`；新增非 esp 家族：

1. 新增 `iot-chip-<family>`/`iot-bsp-<family>` crate
2. app 家族别名 feature 门控该家族 entry deps；`app/src/main.rs` 的 `start_executors` 加该家族的板级 bring-up 分支（`#[cfg(feature)]`）
3. 工具链目标 + `rust-toolchain.toml` + `reusable-iot-build.yml` 的 `platforms`（`target`/`use-xtensa-toolchain`）与 `iot-dev-release.yml` 的 `platforms` 输入
4. `moon`/`lefthook` 的 `--workspace --target` 改按固件作用域；工具链目标经 `CARGO_ESP_TARGET` 传入 moon 任务（`.envrc`/CI env 与 workflow inputs 提供，moon 任务以 `- '$CARGO_ESP_TARGET'` 收入 inputs 保证跨芯片缓存隔离）
