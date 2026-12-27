+++
title = "远程屏协议与多屏模型"
weight = 25
+++

# 远程屏协议与多屏模型

设备屏幕不再只有“把像素发出去”一种形态。判据是**谁算显示、传什么、谁拥有状态与命中**；四种形态共享单一 `remote` 运行时 feature，页面、通道、会话与协议仍各自独立，不复用一个 `RemotePage` 模式开关。`remote` 在 `lckfb-szpi-esp32s3` 与 host 开启、C6 不启；关闭态没有远程路由与输入仲裁，`RemoteHub` 由同签名 stub 接管。

## 四形态边界

| 形态 | 设备 feature / 页面 / 通道 | 谁算显示 | 线上传什么 | 状态、Layout、命中 |
| --- | --- | --- | --- | --- |
| 1 现有 WebUI | 现有 `/ws`、`WebState`、`Service::apply` | 浏览器原生控制台 | 语义事实（页面、链路、灯、音频、播放、媒体、`describe`/`manifest`） | 设备拥有状态与业务，浏览器只发动作 |
| 2 像素镜像 | `remote` / `RemoteMirrorPage` / `/ws/mirror` | 设备逐像素绘制 | 首帧/整屏 JPEG 关键帧与小损伤 RAW RGB565 patch；可协商画质与最大帧率 | 设备拥有全部；浏览器只缩放显示、回传触点与按键 |
| 3 语义快照 | `remote` / `RemoteSemanticPage` / `/ws/semantic` | 浏览器按设备几何画原生控件，不自由重排 | 版本化语义快照（VSM2，兼容 VSM1）与控件几何/焦点/值 | 设备拥有状态、业务、Layout 与命中；浏览器发焦点/IME/指针/语义操作 |
| 4 场景/分布式 | `remote` / `RemoteScenePage` / `/ws/scene` | 浏览器 WASM 运行与设备相同的共享 Rust UI 框架和渲染器，Canvas 只显示最终像素 | 共享 snapshot 基线/增量分块与真实图像资源（RGB565/RGB888） | 设备拥有状态、Layout 与命中；浏览器只渲染与回传输入 |

形态 1 的行为、`WebState`、`/ws` 帧与旧页面状态机保持不变。形态 2/3/4 不读 `WebState` 的页面私有字段，也看不到 `PageDescriptor` / `PageSnapshot` 的设备内概念（如口令草稿）。可选“混合语义控制树”（形态 3 里嵌形态 4 子树）仅预留，不在 v1 启用。

## 共享 UI 框架与形态 4 渲染

`apps/iot/crates/ui-core`（crate `iot-ui-core`）是目标无关的共享层：UI 类型、字体与字形、图片解码、裁剪、颜色转换/量化与取整、共享页面声明/注册表、snapshot 编解码和最终像素渲染器都在这里。设备侧以原生 Rust 编译同一份代码（不引入 WASM 运行时）；浏览器把同一 crate 编译为 `wasm32-unknown-unknown`，`sceneWasm.ts` 只搬入 snapshot/资源字节并取回共享渲染器生成的 RGBA 像素，页面只用 `putImageData` 显示，不调用 `fillText`、Canvas 绘制/抗锯齿或平台浮点来计算规范像素。

`localpage` feature 控制页面声明与渲染的编译：S3 产品与 Web 宿主启用；C6 的无页构建关闭它但仍能编译共享类型和业务层。`iot-core` / `iot-app` 通过 re-export 保持原有模块路径；共享 `Service` trait 位于非 feature 门控的 `shared::service`，页面层另有 `LocalPage` 等 trait。

形态 4 不再发送/渲染旧 TS display-list，也不提供旧客户端或能力不足时的位图回退：`CAP_SCENE` 与协议版本不匹配时直接返回明确错误。设备从同一 `FrameSnapshot` 编码 VSM2 场景基线/增量，分块发送；真实图像内容（如相机帧）作为 RGB565/RGB888 资源按哈希发送并由共享渲染器处理。设备原生、host 与 WASM 用同一 fixture 做输出字节对比，验证字体、字形、裁剪、颜色量化和栅格化一致。

## 公共保留字段、配置与物理按键

ready、输入与 ACK 都带同一组版本字段；v1 单屏也保留（首条 `hello` 仅带 `screen_id`/`key`/`caps`，版本由 `ready` 权威下发）：

- `screen_id`：稳定屏标识（`u8`；物理屏固定 `0`，虚拟屏 `1..`）。
- `topology_gen`：拓扑每次增删/重排递增。
- `viewport_gen`：该屏可见像素尺寸、方向或显式虚拟 resize 变化时递增。
- `layout_gen`：该屏布局重建后递增（按需出现，也随 `viewport_gen` 递增）。
- `state_epoch`：页面/业务状态投影版本，状态变化递增。

新通道不把设备 key 放进 URL，也不经 HTTP 取票。浏览器直接打开 `/ws/<form>` WebSocket，在连接后的第一条 `hello`（`{"t":"hello","screen_id":...,"key":"...","caps":...}`）中带设备 key；设备按与现有 `/ws` 相同的模型用当前 `watch.key()` 校验，成功后绑定该屏/会话并在 `ready` 里返回权威 generation、session、协商 capabilities 与设备物理按键清单 `buttons: [{id,label}]`（S3/C6 当前为单个 Boot 键）。每个窗口/标签页各自建立一条 WebSocket，无需 SharedWorker，也不依赖 Window Management API（`getScreenDetails` 只在可选摆放增强里，需用户手势/权限，保留手动多窗口）。旧的 `POST /api/v1/screen/ticket` 路由、ticket 存储与 query ticket 已移除，不添加 CORS。

所有新通道的二进制帧头为 24 字节：

```
[0] version=1   [1] kind   [2] screen_id   [3] flags
[4..6] seq      [6..8] reserved
[8..12] topology_gen  [12..16] viewport_gen
[16..20] layout_gen   [20..24] state_epoch
```

文本控制帧（`ready`/ACK/输入/配置/错误）为 JSON 对象，必须带对应版本字段；首条 `hello` 仅鉴权与声明能力。设备只接受与当前屏 generation 一致的输入；过期输入丢弃并回 `err/stale`，不关闭连接；其它版本/能力错误显式报错。物理按键按下/松开使用独立 JSON 输入 `{t:"button", generations..., id, seq, phase:"down"|"up"}`，与指针共享每视图输入序号；设备校验能力、按键清单、generation 与序号，并通过 `RemoteArbiter` 认领 controller lease。浏览器只传按下/松开，点击/长按/双击的识别在设备端完成，复用与物理按键相同的 `ButtonRecognizer`、`LONG_PRESS_MS` 和 `ClickAggregator::default()`；物理按键优先并可抢占远程按住，强制取消会丢弃已按下的按键而不产生动作。

形态 2 的画质/帧率配置通过 `CAP_MIRROR_CONFIG = 8` 协商：`config` JSON `{t:"config", quality, max_fps}` 既是请求也是设备有效配置回复（画质 20..95，默认 65；最大帧率 1..30，默认 15；设备逐项夹紧）。旧客户端只声明 `CAP_RAW565|CAP_JPEG` 时省略这两个字段，保持不节流（有效 `max_fps=0`），不发送 config 消息且不可重新配置；共享编码器对所有已配置视图取最保守的画质/帧率，跳过帧的损伤累积到下一个捕获槽，关键帧在 40 KiB 上限内按请求画质起步并每次递减 10 收缩。

## Screen 与 Topology

`iot_core::ui::topology` 是唯一权威模型（设备维护、浏览器只读）：

- `Screen { id, kind: Physical|Virtual, rect: {x,y,w,h}, width, height, rotation, scale_pct, viewport_gen, layout_gen, active }`。
- `Topology { screens: [Option<Screen>; MAX_SCREENS], topology_gen, state_epoch }`，提供 `add_virtual`/`remove`/`resize_virtual`/`set_rect`、`presentation(id)` 与 generation 查询。
- `Presentation { screen_id, topology_gen, viewport_gen, layout_gen, state_epoch, width, height, footer_rows }` 给每屏渲染与投影使用。物理屏默认 `320×240`、`CONTENT_BOTTOM=228`、`FOOTER_ROWS=12`；虚拟屏不固定 4:3 或 320×240，页面的动态 viewport/约束从 `Ui::viewport()` 读取。

失效规则：

1. 拓扑变化（增删、重排、显式虚拟 resize）递增 `topology_gen`，受影响屏 `viewport_gen`/`layout_gen` 递增；所有会话取消按住触点、丢弃旧 generation 的输入。
2. 受影响屏发完整基线（全量 snapshot/semantic/关键帧），增量停在 generation 边界。
3. 被移除的屏给其视图发送 detach（`{"t":"detach","screen_id":...,"reason":"removed"}`）并关闭会话；不做静默重绑到别的屏。
4. 浏览器本地窗口缩放、换显示器只做本地 CSS/Canvas 缩放，不触发设备拓扑变化。
5. 物理屏 resize 被拒绝（`err/readonly`）；虚拟屏 resize 由设备侧去抖后显式提交并递增 generation。

v1 多屏先共享同一页面状态与页栈（同一份 `Ui` 投影到多个屏的 `Presentation`）；独立 per-screen 页面栈只预留 trait/字段，不在 v1 实现。跨虚拟屏 span/wall 仅预留；物理屏不参与跨屏拆分。

## 每屏流控、多视图与共享

- 每个屏拥有独立发送状态：编码帧缓存、`inflight`（单在途序号）、`pending`（latest-wins，只有最新待发帧）与有界队列深度。一个慢客户端只阻塞自己的视图/屏，不影响其它屏。
- 同屏多视图：设备只编码一次，按屏缓存，服务端扇出到每个视图各自的 ACK/发送窗口；每视图 outbox 有界（`MAX_OUTBOX = 8`）。视图共享**会话级单 controller lease**（v1 单控制者，per-screen lease 延后）：带合法 generation 的指针/按键/焦点/IME/语义操作申领并把 lease 交给该视图；另一视图接管时取消前持有者按住的远程触点/按键并置位远程取消，视图 detach 或所在屏移除时清掉失效持有者。新输入带最新 `seq`；物理输入始终优先并抢占/取消远程按住。
- 形态 2：`FrameDamage` 驱动。非首帧、非全屏且各损伤矩形像素总字节 ≤ `RAW_PATCH_MAX_BYTES`（16 KiB）时发 RAW RGB565 patch（`MRW1` + 矩形位置/尺寸/像素），首帧、全屏、空损伤或更大损伤发 JPEG 关键帧：`encode_jpeg565` 按有效配置画质起步并逐步减 10，直到长度 ≤ `KEYFRAME_MAX_BYTES`（40 KiB）。单在途 ACK + latest-wins；发送预算与队列深度按屏配置；无 `WANT_MIRROR` 需求时停止捕获，零捕获成本；编码失败按无帧处理，不入队也不递增编码计数。旧客户端未协商 `CAP_MIRROR_CONFIG` 时有效帧率上限为 0（不节流）。
- 形态 4：设备发送共享 snapshot 的基线/增量分块（块大小 1 KiB）与真实图像资源分块（4 KiB），每视图独立在途、ACK 与超时重传；资源按哈希去重缓存，重连先补发所需基线与资源。设备与 WASM 从同一 snapshot 构建布局并栅格化；无位图回退、无第二套浏览器绘制路径。resize 或 generation 变化后完整重建并重发基线；本地视图缩放只影响浏览器显示尺寸，不改变设备逻辑几何与命中。
- 形态 3：`state_epoch`/`viewport_gen` 校验；VSM2 快照带嵌套语义树、裁剪矩形、节点种类（按钮、开关、复选、单选、滑杆、文本输入、选择、切换组、分段、Chip、ListTile、自定义等）、标签/值、焦点/选中/按下/禁用状态与代际；旧 VSM1 仍可解码并用默认值补齐新字段。设备校验语义操作 `{t:"op", generations..., tag, seq, op:"activate"|"set-value"|"text-commit", value?, text?}`：检查 generation、附加页、序号单调、tag/kind、禁用状态、滑杆值域、输入框焦点与文本长度（≤64 字节），再路由到页面/业务；焦点与 IME 也是显式消息（IME 文本 ≤ 512 字节，提交文本 ≤ 64 字节）。浏览器按设备树渲染树/裁剪与原生控件，聚合去重后代标签，处理键盘焦点、IME、滚动/缩放，状态以设备回复为准；命中与 Layout 权威仍在设备。

## 浏览器远程区域与设备卡片

`RemoteViewport` 为三种远程页提供共享滚动区域、本地显示宽高、适应与恢复控制；设置按设备+形态存入 localStorage `vanling.remote-viewport.<entryId>.<form>`（宽高夹紧 1..8192，适应保持设备自然宽高比，“恢复”删除存储项）。画布/语义表面保持设备逻辑尺寸，仅缩放舞台 CSS 尺寸；指针坐标仍用相对 `getBoundingClientRect()` 映射回设备逻辑尺寸。触摸滚动开关会停止发送指针并把 `touch-action` 切到平移，方便小屏浏览高页面。

设备卡片 `device-card-head` 下按 `resolved.views` 显示镜像/语义/场景三个图标按钮（`data-remote-view`、`aria-expanded`、复用 `nav.<form>` 文案）；点击在卡片内展开对应预览，一次只展开一个，切换/收起会卸载预览以关闭通道并释放按住的远程按键，同时提供打开完整页面的入口。三个远程页和 `RemoteScreenShell` 支持 `compact` 模式，隐藏页头/操作/页脚，复用与完整页相同的渲染器、通道与按钮复刻。

## 保真契约与限制

- 形态 2 逐像素一致（浏览器只缩放）；设备编码的关键帧受 40 KiB 上限与画质/帧率有效配置约束。
- 形态 4 的设备原生、host 与 WASM 输出在同一 fixture 上字节一致；浏览器只显示共享渲染器返回的 RGBA，不用 Canvas 文本/路径/抗锯齿或平台浮点生成规范像素。真实图像资源由共享渲染器解码/绘制。
- 形态 3 的控件几何与状态以设备快照为准；浏览器只做原生控件呈现和输入提交，不自行决定命中或业务状态。
- 不做：同一帧 2D UI 像素跨设备/浏览器拆分；把状态/业务/Layout/hit 下放到浏览器；物理镜像 render offload；旧客户端位图回退。

设备端页面不新增可导航的 `LightPage`/`LocalPage`；每个远程形态自己的 `Remote*Page` 只负责把当前页投影到对应通道，旧 `PageId` 顺序与页面行为不变。

## v1 与延后

v1：四形态独立通道与页面；`Screen`/`Topology` 与 generation；动态 viewport；同屏多视图（编码一次、扇出、共享 lease）；多虚拟屏共享页面状态；每屏独立流控与公平调度；独立 WS + 首条 `hello` 鉴权的多窗口；镜像画质/帧率配置与旧客户端兼容；物理按键复刻与设备端识别；共享 UI 框架/WASM 场景渲染与原生/设备一致性验证；VSM2 语义控件与旧 VSM1 回退；远程滚动/本地尺寸与卡片内嵌预览；Host、S3、C6 可验证。

延后（仅 seam/字段预留）：独立 per-screen 页面栈；跨虚拟屏 span/wall；每屏独立 controller lease；Window Management API 自动摆放；可选混合语义控制树。
