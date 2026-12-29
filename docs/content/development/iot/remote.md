+++
title = "远程屏协议与多屏模型"
weight = 25
+++

# 远程屏协议与多屏模型

设备屏幕不再只有“把像素发出去”一种形态。判据是**谁算显示、传什么、谁拥有状态与命中**。当前保留三种显示模式：现有 WebUI 按设备状态与业务命令渲染，远程屏运行时提供像素镜像与共享场景两种通道，共享单一 `remote` 运行时 feature，页面、通道、会话与协议仍各自独立，不复用一个 `RemotePage` 模式开关。`remote` 在 `lckfb-szpi-esp32s3`、host 与 `esp32c6-devkitc-1` 开启；S3 为镜像+场景全栈，C6 只开场景投影（无 `raster`/`panel`/`localpage`，不提供 `/ws/mirror` 且 manifest 不发 `remote-mirror`）；关闭态没有远程路由与输入仲裁，`RemoteHub` 由同签名 stub 接管。

## 显示模式边界

| 模式 | 设备 feature / 页面 / 通道 | 谁算显示 | 线上传什么 | 状态、Layout、命中 |
| --- | --- | --- | --- | --- |
| 现有 WebUI（原生 UI） | 现有 `/ws`、`WebState`、`Service::apply` | 浏览器原生控制台，按状态渲染并通过业务命令写入 | 语义事实（页面、链路、灯、音频、播放、媒体、`describe`/`manifest`） | 设备拥有状态与业务，浏览器只发动作 |
| 像素镜像（原形态 2） | `remote` + `raster` / `RemoteMirrorPage` / `/ws/mirror` | 设备逐像素绘制 | 首帧/整屏 JPEG 关键帧与小损伤 RAW RGB565 patch；可协商画质与最大帧率；每视图独立损伤基线与 ACK 重传 | 设备拥有全部；浏览器只缩放显示、回传触点与按键 |
| 共享场景（原形态 4） | `remote` / `RemoteScenePage` / `/ws/scene` | 浏览器 WASM 运行与设备相同的共享 Rust UI 框架和渲染器，Canvas 只显示最终像素 | 共享 snapshot 基线/增量分块与真实图像资源（RGB565/RGB888）；协商 `CAP_SCENE_TILES` 后相机资源按 ≤32×32 变更 tile 更新 | 设备拥有状态、Layout 与命中；浏览器只渲染与回传输入 |

C6 启用 `remote` → `page-model` 并关闭 `raster`/`panel`/`localpage`：只有共享场景通道，manifest 只发 `remote-scene`；场景快照、Layout 与命中由设备计算，像素只在浏览器 WASM 生成。

原语义快照形态（`RemoteSemanticPage`、`/ws/semantic`、VSM1/VSM2/VSMD、`CAP_SEMANTIC*`、语义控件树与焦点/IME/通用语义操作）已移除：不提供通用语义控件树或通用远程 UI 动作协议，也不保留旧客户端回退。远程渲染以设备/page state → 渲染器的快照为主路径，写入只走服务/业务 intent；Android 原生客户端延后，不在本轮实现。

现有 WebUI 的行为、`WebState`、`/ws` 帧与旧页面状态机保持不变。远程通道不读 `WebState` 的页面私有字段，也看不到 `PageDescriptor` / `PageSnapshot` 的设备内概念（如口令草稿）。

## 显示策略与输出 sink

逻辑屏 `0` 由投影/栅格模型拥有，物理面板只是可在运行时挂接或摘除的输出 sink。编译支持、运行时可发现性和物理面板存在是三件独立的事：

- 编译能力分层：`iot-ui-core` 提供 `page-model`（模型/页面声明/snapshot 编解码）、`raster = ["page-model"]`（共享栅格器与 WASM 桥）与 `localpage = ["page-model","raster"]`；`iot-app` 提供 `page-model`、`raster`、`panel = ["raster"]`、`remote = ["page-model"]`、`localpage = ["page-model","raster","panel"]`。镜像像素路径还需要 `raster`；C6 启用 `remote`（经 `page-model` 投影场景与命中）但不启用 `raster`/`panel`/`localpage`，manifest 不含 `remote-mirror`。
- `DisplayState { policy: Sync|RemoteOnly, panel_present }` 是设备权威且仅存 RAM，默认 `Sync`、重启后不保留 `RemoteOnly`。`DisplayIntent::SetPolicy` 是配置动作；`RemoteIdle`（最后一个活动远程视图断开）与 `Wake`（仅物理按键）不是动作，只在 `RemoteOnly` 下恢复 `Sync`。Web 动作 `{"op":"display","action":"policy","policy":"sync"|"remoteOnly"}` 走同一 intent；`WebState` 广播 `display: {policy, panelPresent}`（字段 mask `1 << 18`）。屏幕角色的 manifest `display` 模块声明 `fields=["page","roles","display","backlight","glow"]`、`groups=["display"]`、`actions=["page","display","lighting","glow"]`，只在真实 `SurfaceRole::Screen` 时发出；灯角色的 `lights` 模块只声明 `roles`/`lights` 与 `light`/`lamp` 动作。前端在无 `ROLE_SCREEN` 时隐藏显示策略和屏幕灯光控件，远程入口按编译支持 + 运行时可用性显示，不依赖 `panelPresent`。显示页把设备级策略呈现为单个开关（`远程查看时熄灭本机屏幕`，`panelPresent=false` 时禁用并说明本机面板未连接）；镜像与场景的共享 `RemoteScreenShell`（含卡片内嵌和独立窗口）在真实 `ROLE_SCREEN` + manifest `display` 视图存在时复用同一开关并发送同一 `display.policy` 动作，独立窗口经共享 `DeviceSession` 读取状态和发送动作。
- `ScreenRenderer` 根据 `DisplayState::outputs(local, remote)` 解析两个输出 sink：`PanelSink` 独立控制背光上限、背光写入与 flush；`RemoteOutput` 持有捕获注册、scene 快照/像素与 mirror offer，painter 本身不感知远程 sink。`RemoteOnly` 只关闭面板 sink，远程视图继续；面板挂接/摘除不替换逻辑屏、不递增 `topology_gen`、不断开远程视图，只有逻辑屏移除/虚拟屏 resize 才改变拓扑。无面板时使用按需分配并在无消费者时释放的 `OffscreenSurface`；无任何本地/远程消费者时零重绘、零捕获、零编码。无 `raster` 的构建没有 `ScreenRenderer`：`SnapshotRenderer` 只在远程需求存在时计算真实 `Layout` 并发布命中，不分配像素缓冲；物理面板存在与页面模型可用分开判断（`has_panel()` vs `Services::PAGES`）。

## 共享 UI 框架与场景渲染

`apps/iot/crates/ui-core`（crate `iot-ui-core`）是目标无关的共享层：UI 类型、字体与字形、图片解码、裁剪、颜色转换/量化与取整、共享页面声明/注册表、snapshot 编解码和最终像素渲染器都在这里。设备侧以原生 Rust 编译同一份代码（不引入 WASM 运行时）；浏览器把同一 crate 编译为 `wasm32-unknown-unknown`，`sceneWasm.ts` 只搬入 snapshot/资源字节并取回共享渲染器生成的 RGBA 像素，页面只用 `putImageData` 显示，不调用 `fillText`、Canvas 绘制/抗锯齿或平台浮点来计算规范像素。

`page-model` feature 控制页面声明、快照与页面层的编译（`services/mod.rs` 的 `mod localpage` 声明处二选一）：S3 产品与 Web 宿主经 `localpage` 聚合启用；C6 经 `remote = ["page-model"]` 启用页面模型但不启用 `raster`/`panel`/`localpage`，页面可落地、翻页并投影场景；无 `page-model` 的构建由 `localpage_off.rs` 提供空页面层，仍能编译共享类型和业务层。`iot-core` / `iot-app` 通过 re-export 保持原有模块路径；共享 `Service` trait 位于非 feature 门控的 `shared::service`，页面层另有 `LocalPage` 等 trait。

场景通道不再发送/渲染旧 TS display-list，也不提供旧客户端或能力不足时的位图回退：`CAP_SCENE` 与协议版本不匹配时直接返回明确错误。设备从同一 `FrameSnapshot` 编码 VSF1 场景基线与 VSD1 增量，分块发送；真实图像内容（如相机帧）作为 RGB565/RGB888 资源按哈希发送并由共享渲染器处理。设备原生、host 与 WASM 用同一 fixture 做输出字节对比，验证字体、字形、裁剪、颜色量化和栅格化一致。无 `raster` 时场景投影走 `SnapshotRenderer`：仅在远程需求存在时通过 `surface::measure_into` 计算与光栅绘制同一几何的 `Layout` 并发布命中，不分配像素缓冲；`SceneScreen` 在最后一个视图摘除时清空 baseline、generation 与资源缓存，重连按新视图重新请求基线，以适配 C6 无 PSRAM 的堆预算。场景快照统一使用有效 `debug=true`、`fps_source=Remote` 与按实际 offer 节奏计算的场景 FPS（VSF1/VSD1 版本 4 起帧携带 `fps_source`）：500 ms 窗口经 `windowed_rate` 计量，活跃窗口期间时间驱动步进发布新值、空闲归零后停车，摘除需求时重置；仅当前页实际绘制的字段（`PageSnapshot::draws_eq` 与 `scroll`）及页脚参与 patch 判定，未显示页面的易变记录不会触发重绘或抬高 FPS。

## 公共保留字段、配置与物理按键

ready、输入与 ACK 都带同一组版本字段；v1 单屏也保留（首条 `hello` 仅带 `screen_id`/`key`/`caps`，版本由 `ready` 权威下发）：

- `screen_id`：稳定屏标识（`u8`；物理屏固定 `0`，虚拟屏 `1..`）。
- `topology_gen`：拓扑每次增删/重排递增。
- `viewport_gen`：该屏可见像素尺寸、方向或显式虚拟 resize 变化时递增。
- `layout_gen`：该屏布局重建后递增（按需出现，也随 `viewport_gen` 递增）。
- `state_epoch`：页面/业务状态投影版本，状态变化递增。

远程通道不把设备 key 放进 URL，也不经 HTTP 取票。浏览器直接打开 `/ws/mirror` 或 `/ws/scene` WebSocket，在连接后的第一条 `hello`（`{"t":"hello","screen_id":...,"key":"...","caps":...}`）中带设备 key；设备按与现有 `/ws` 相同的模型用当前 `watch.key()` 校验，成功后绑定该屏/会话并在 `ready` 里返回权威 generation、session、协商 capabilities 与设备物理按键清单 `buttons: [{id,label}]`（S3/C6 当前为单个 Boot 键）。每个窗口/标签页各自建立一条 WebSocket，无需 SharedWorker，也不依赖 Window Management API（`getScreenDetails` 只在可选摆放增强里，需用户手势/权限，保留手动多窗口）。旧的 `POST /api/v1/screen/ticket` 路由、ticket 存储与 query ticket 已移除，不添加 CORS。

远程通道的二进制帧头为 24 字节：

```
[0] version=1   [1] kind   [2] screen_id   [3] flags
[4..6] seq      [6..8] reserved
[8..12] topology_gen  [12..16] viewport_gen
[16..20] layout_gen   [20..24] state_epoch
```

文本控制帧（`ready`/ACK/输入/配置/错误）为 JSON 对象，必须带对应版本字段；首条 `hello` 仅鉴权与声明能力。设备只接受与当前屏 generation 一致的输入；过期输入丢弃并回 `err/stale`，不关闭连接；其它版本/能力错误显式报错。按住期间的连续性按结构性 generation（`screen_id`/`topology_gen`/`viewport_gen`/`layout_gen`）判断：以当前代际按下的触点/按键，其后续 move/up 可携带按下时的旧 `state_epoch` 完成；新的 Down 仍必须携带当前 `state_epoch`，不匹配即 `err/stale`。Hub 按视图记录已按住的指针/按键 id，并在该视图结构 generation 变化、移除或会话接管时清除/取消；仅 `state_epoch` 变化不打断按住。`LightingIntent::Press`/`LetGo` 是本地握持状态而非动作，不推进 `state_epoch` 也不计动作，`Slide`/`Tap`/`Configure` 仍为动作。滚动宿主仅在拖动确实被滚动盒接管（`scroll.tracked(id)`）时抑制页面 Drag，因此从滑块开始的纵向滚动不改滑块值，横向滑块拖动与未被接管的拖动仍到达页面控件。物理按键按下/松开使用独立 JSON 输入 `{t:"button", generations..., id, seq, phase:"down"|"up"}`，与指针共享每视图输入序号；设备校验能力、按键清单、generation 与序号，并通过 `RemoteArbiter` 认领 controller lease。浏览器只传按下/松开，点击/长按/双击的识别在设备端完成，复用与物理按键相同的 `ButtonRecognizer`、`LONG_PRESS_MS` 和 `ClickAggregator::default()`；物理按键优先并可抢占远程按住，强制取消会丢弃已按下的按键而不产生动作。

形态 2 的画质/帧率配置通过 `CAP_MIRROR_CONFIG = 8` 协商：`config` JSON `{t:"config", quality, max_fps}` 既是请求也是设备有效配置回复（画质 20..95，默认 65；最大帧率 1..30，默认 15；设备逐项夹紧）。旧客户端只声明 `CAP_RAW565|CAP_JPEG` 时省略这两个字段，保持不节流（有效 `max_fps=0`），不发送 config 消息且不可重新配置；共享编码器对所有已配置视图取最保守的画质/帧率，跳过帧的损伤累积到下一个捕获槽，关键帧在 40 KiB 上限内按请求画质起步并每次递减 10 收缩。

## Screen 与 Topology

`iot_core::ui::topology` 是唯一权威模型（设备维护、浏览器只读）：

- `Screen { id, kind: Physical|Virtual, rect: {x,y,w,h}, width, height, rotation, scale_pct, viewport_gen, layout_gen, active }`。
- `Topology { screens: [Option<Screen>; MAX_SCREENS], topology_gen, state_epoch }`，提供 `add_virtual`/`remove`/`resize_virtual`/`set_rect`、`presentation(id)` 与 generation 查询。
- `Presentation { screen_id, topology_gen, viewport_gen, layout_gen, state_epoch, width, height, footer_rows }` 给每屏渲染与投影使用。物理屏默认 `320×240`、`CONTENT_BOTTOM=228`、`FOOTER_ROWS=12`；虚拟屏不固定 4:3 或 320×240，页面的动态 viewport/约束从 `Ui::viewport()` 读取。

失效规则：

1. 拓扑变化（增删、重排、显式虚拟 resize）递增 `topology_gen`，受影响屏 `viewport_gen`/`layout_gen` 递增；所有会话取消按住触点、丢弃旧 generation 的输入。
2. 受影响屏发完整基线（全量 snapshot/关键帧），增量停在 generation 边界。
3. 被移除的屏给其视图发送 detach（`{"t":"detach","screen_id":...,"reason":"removed"}`）并关闭会话；不做静默重绑到别的屏。
4. 浏览器本地窗口缩放、换显示器只做本地 CSS/Canvas 缩放，不触发设备拓扑变化。
5. 物理屏 resize 被拒绝（`err/readonly`）；虚拟屏 resize 由设备侧去抖后显式提交并递增 generation。

v1 多屏先共享同一页面状态与页栈（同一份 `Ui` 投影到多个屏的 `Presentation`）；独立 per-screen 页面栈只预留 trait/字段，不在 v1 实现。跨虚拟屏 span/wall 仅预留；物理屏不参与跨屏拆分。

## 每屏流控、多视图与共享

- 每个屏拥有独立发送状态：编码帧缓存、`inflight`（单在途序号）、`pending`（latest-wins，只有最新待发帧）与有界队列深度。一个慢客户端只阻塞自己的视图/屏，不影响其它屏。
- 同屏多视图：设备只编码一次，按屏缓存，服务端扇出到每个视图各自的 ACK/发送窗口；每视图 outbox 有界（`MAX_OUTBOX = 8`）。视图共享**会话级单 controller lease**（v1 单控制者，per-screen lease 延后）：带合法 generation 的指针/按键输入申领并把 lease 交给该视图；另一视图接管时取消前持有者按住的远程触点/按键并置位远程取消，视图 detach 或所在屏移除时清掉失效持有者。新输入带最新 `seq`；物理输入始终优先并抢占/取消远程按住。
- 形态 2：`FrameDamage` 驱动，损伤与基线按视图维护。每个视图在节流等待或单在途 ACK 期间继续累积待发损伤；空闲视图之间仅当 `(needs_keyframe, pending_damage)` 相同才共享一次编码，无待发损伤的视图跳过。非首帧、非全屏且各损伤矩形像素总字节 ≤ `RAW_PATCH_MAX_BYTES`（16 KiB）时发 RAW RGB565 patch（`MRW1` + 矩形位置/尺寸/像素），首帧、全屏、空损伤或更大损伤发 JPEG 关键帧：`encode_jpeg565` 按有效配置画质起步并逐步减 10，直到长度 ≤ `KEYFRAME_MAX_BYTES`（40 KiB）。单在途 ACK + latest-wins；发送预算与队列深度按屏配置；无 `WANT_MIRROR` 需求时停止捕获，零捕获成本；编码失败按无帧处理，不入队也不递增编码计数。旧客户端未协商 `CAP_MIRROR_CONFIG` 时有效帧率上限为 0（不节流）。
- 场景通道：设备发送共享 snapshot 的基线/增量分块（块大小 1 KiB）与真实图像资源分块（4 KiB），每视图独立在途、ACK、资源基线与超时重传；资源按哈希去重缓存，重连先补发基线整图与所需资源。资源整图 chunk 为 `[hash u32][kind=2 u8][width u16][height u16][index u16][count u16][RGB565…]`。协商 `CAP_SCENE_TILES = 16` 的视图在已有同尺寸资源基线且整图 digest 变化时，只发送 tick 摘要变化的 tile：kind 4，chunk 头追加 `[x u16][y u16][w u16][h u16]`，载荷为 ≤32×32 的 RGB565 行数据，单个 tile 不超过 4 KiB 资源块；未协商能力的旧视图继续收完整 kind 2 分块。设备与 WASM 从同一 snapshot 构建布局并栅格化，WASM `scene_resource_tile` 只修改对应矩形；无位图回退、无第二套浏览器绘制路径。resize 或 generation 变化后完整重建并重发基线；本地视图缩放只影响浏览器显示尺寸，不改变设备逻辑几何与命中。最后一个视图摘除后该屏清空场景 baseline、generation 与资源缓存，重连按新视图重新请求基线。
## 浏览器远程区域与设备卡片

`RemoteViewport` 为镜像与场景两种远程页提供共享滚动区域、本地显示宽高、适应与恢复控制；设置按设备+形态存入 localStorage `vanling.remote-viewport.<entryId>.<form>`（宽高夹紧 1..8192，适应保持设备自然宽高比，“恢复”删除存储项）。适应同时受容器宽度与滚动区计算 `max-height`（整页 `min(72vh, 900px)`、卡片 `360px`，扣除边框）约束，取两轴最小缩放并保持设备自然宽高比，舞台不超出滚动区，避免只按宽度缩放造成的纵向滚动条/裁切。画布保持设备逻辑尺寸，仅缩放舞台 CSS 尺寸；指针坐标仍用相对 `getBoundingClientRect()` 映射回设备逻辑尺寸。触摸滚动开关会停止发送指针并把 `touch-action` 切到平移，方便小屏浏览高页面。

设备详情页的“新窗口打开”在用户手势内同步调用 `window.open`，打开独立页面 `#/remote/<entryId>/<form>`（不渲染控制台 AppShell）；窗口按 4:3 画面加工具栏估算尺寸，并在当前屏幕可用区域内居中/夹紧，`getScreenDetails` 仅作为打开后的可选摆放增强。独立窗口只保留状态、重连、分离、关闭与“设置”弹出面板，画面占满剩余区域并通过 `ResizeObserver`/窗口尺寸变化自动适应；设置面板收纳显示宽高、适应/恢复、触摸滚动及镜像画质/帧率。弹窗被浏览器拦截时原页面显示提示与直接打开链接。URL 不含设备 key，key 仍在 WebSocket 首条 `hello` 中校验。

设备卡片按 `resolved.views` 把镜像/场景并入普通分区（`SectionId` 为 `mirror`/`scene`），图标位于 `.card-section-bar`，文案复用分区标题。点击与其它分区一致：临时展开该分区；长按图标固定后进入固定区头部，具备拖动柄、图标、名称、折叠、上移、下移与取消固定。展开内容在 `.card-section-body` 内以 `compact` 模式渲染对应远程页（隐藏页头/操作/页脚，复用同一渲染器、通道与按钮复刻），不再有独立预览头部、关闭按钮或“打开完整页面”按钮；切换、折叠、隐藏或卸载分区都会卸载远程页，关闭通道并释放按住的远程按键。

## 保真契约与限制

- 镜像通道逐像素一致（浏览器只缩放）；设备编码的关键帧受 40 KiB 上限与画质/帧率有效配置约束。
- 场景通道的设备原生、host 与 WASM 输出在同一 fixture 上字节一致；浏览器只显示共享渲染器返回的 RGBA，不用 Canvas 文本/路径/抗锯齿或平台浮点生成规范像素。真实图像资源由共享渲染器解码/绘制。
- 不做：同一帧 2D UI 像素跨设备/浏览器拆分；把状态/业务/Layout/hit 下放到浏览器；物理镜像 render offload；旧客户端位图回退；通用语义控件树或通用远程 UI 动作协议。

设备端页面不新增可导航的 `LightPage`/`LocalPage`；每个远程通道自己的 `Remote*Page` 只负责把当前页投影到对应通道，旧 `PageId` 顺序与页面行为不变。

## v1 与延后

v1：镜像/场景双通道独立页面与通道；`Screen`/`Topology` 与 generation；动态 viewport；同屏多视图（编码一次、扇出、共享 lease）；多虚拟屏共享页面状态；每屏独立流控与公平调度；独立 WS + 首条 `hello` 鉴权的多窗口；镜像画质/帧率配置与旧客户端兼容；物理按键复刻与设备端识别；共享 UI 框架/WASM 场景渲染与原生/设备一致性验证；远程滚动/本地尺寸与卡片远程分区；Host、S3（镜像+场景）、C6（仅场景投影）可验证。原语义快照通道与通用远程 UI 动作协议于 2026-12-28 移除。

延后（仅 seam/字段预留）：独立 per-screen 页面栈；跨虚拟屏 span/wall；每屏独立 controller lease；Window Management API 自动摆放；Android 原生客户端。
