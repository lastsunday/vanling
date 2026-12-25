+++
title = "远程屏协议与多屏模型"
weight = 25
+++

# 远程屏协议与多屏模型

设备屏幕不再只有“把像素发出去”一种形态。判据是**谁算显示、传什么、谁拥有状态与命中**；四种形态各自独立成 feature、页面、通道、会话与协议，不复用一个 `RemotePage` 模式开关。

## 四形态边界

| 形态 | 设备 feature / 页面 / 通道 | 谁算显示 | 线上传什么 | 状态、Layout、命中 |
| --- | --- | --- | --- | --- |
| 1 现有 WebUI | 现有 `/ws`、`WebState`、`Service::apply` | 浏览器原生控制台 | 语义事实（页面、链路、灯、音频、播放、媒体、`describe`/`manifest`） | 设备拥有状态与业务，浏览器只发动作 |
| 2 像素镜像 | `remote-mirror` / `RemoteMirrorPage` / `/ws/mirror` | 设备逐像素绘制 | 首帧/整屏 JPEG 关键帧与小损伤 RAW RGB565 patch | 设备拥有全部；浏览器只缩放显示、回传触点 |
| 3 语义快照 | `remote-semantic` / `RemoteSemanticPage` / `/ws/semantic` | 浏览器按设备几何画原生控件，不自由重排 | 版本化语义快照与控件几何/焦点 | 设备拥有状态、业务、Layout 与命中；浏览器发焦点/IME/指针 |
| 4 场景/分布式 | `remote-scene` / `RemoteScenePage` / `/ws/scene` | 浏览器按 display list 渲染；复杂叶子回退设备位图 | 稳定节点 ID、run/glyph 引用、资源哈希、增量与位图回退 | 设备拥有状态、Layout 与命中；浏览器只渲染与回传输入 |

形态 1 的行为、`WebState`、`/ws` 帧与旧页面状态机保持不变。形态 2/3/4 不读 `WebState` 的页面私有字段，也看不到 `PageDescriptor` / `PageSnapshot` 的设备内概念（如口令草稿）。可选“混合语义控制树”（形态 3 里嵌形态 4 子树）仅预留，不在 v1 启用。

## 公共保留字段与帧头

ready、输入与 ACK 都带同一组版本字段；v1 单屏也保留（首条 `hello` 仅带 `screen_id`/`key`/`caps`，版本由 `ready` 权威下发）：

- `screen_id`：稳定屏标识（`u8`；物理屏固定 `0`，虚拟屏 `1..`）。
- `topology_gen`：拓扑每次增删/重排递增。
- `viewport_gen`：该屏可见像素尺寸、方向或显式虚拟 resize 变化时递增。
- `layout_gen`：该屏布局重建后递增（按需出现，也随 `viewport_gen` 递增）。
- `state_epoch`：页面/业务状态投影版本，状态变化递增。

新通道不把设备 key 放进 URL，也不经 HTTP 取票。浏览器直接打开 `/ws/<form>` WebSocket，在连接后的第一条 `hello`（`{"t":"hello","screen_id":...,"key":"...","caps":...}`）中带设备 key；设备按与现有 `/ws` 相同的模型用当前 `watch.key()` 校验，成功后绑定该屏/会话并在 `ready` 里返回权威 generation 与 session。每个窗口/标签页各自建立一条 WebSocket，无需 SharedWorker，也不依赖 Window Management API（`getScreenDetails` 只在可选摆放增强里，需用户手势/权限，保留手动多窗口）。旧的 `POST /api/v1/screen/ticket` 路由、ticket 存储与 query ticket 已移除，不添加 CORS。

所有新通道的二进制帧头为 24 字节：

```
[0] version=1   [1] kind   [2] screen_id   [3] flags
[4..6] seq      [6..8] reserved
[8..12] topology_gen  [12..16] viewport_gen
[16..20] layout_gen   [20..24] state_epoch
```

文本控制帧（`ready`/ACK/输入/错误）为 JSON 对象，必须带对应版本字段；首条 `hello` 仅鉴权与声明能力。设备只接受与当前屏 generation 一致的输入；过期输入丢弃并回 `err/stale`。

## Screen 与 Topology

`iot_core::ui::topology` 是唯一权威模型（设备维护、浏览器只读）：

- `Screen { id, kind: Physical|Virtual, rect: {x,y,w,h}, width, height, rotation, scale_pct, viewport_gen, layout_gen, active }`。
- `Topology { screens: [Option<Screen>; MAX_SCREENS], topology_gen, state_epoch }`，提供 `add_virtual`/`remove`/`resize_virtual`/`set_rect`、`presentation(id)` 与 generation 查询。
- `Presentation { screen_id, topology_gen, viewport_gen, layout_gen, state_epoch, width, height, footer_rows }` 给每屏渲染与投影使用。物理屏默认 `320×240`、`CONTENT_BOTTOM=228`、`FOOTER_ROWS=12`；虚拟屏不固定 4:3 或 320×240，页面的动态 viewport/约束从 `Ui::viewport()` 读取。

失效规则：

1. 拓扑变化（增删、重排、显式虚拟 resize）递增 `topology_gen`，受影响屏 `viewport_gen`/`layout_gen` 递增；所有会话取消按住触点、丢弃旧 generation 的输入。
2. 受影响屏发完整基线（全量 scene/semantic/关键帧），增量停在 generation 边界。
3. 被移除的屏给其视图发送 detach（`{"t":"detach","screen_id":...,"reason":"removed"}`）并关闭会话；不做静默重绑到别的屏。
4. 浏览器本地窗口缩放、换显示器只做本地 CSS/Canvas 缩放，不触发设备拓扑变化。
5. 物理屏 resize 被拒绝（`err/readonly`）；虚拟屏 resize 由设备侧去抖后显式提交并递增 generation。

v1 多屏先共享同一页面状态与页栈（同一份 `Ui` 投影到多个屏的 `Presentation`）；独立 per-screen 页面栈只预留 trait/字段，不在 v1 实现。跨虚拟屏 span/wall 仅预留；物理屏不参与跨屏拆分。

## 每屏流控、多视图与共享

- 每个屏拥有独立发送状态：编码帧缓存、`inflight`（单在途序号）、`pending`（latest-wins，只有最新待发帧）与有界队列深度。一个慢客户端只阻塞自己的视图/屏，不影响其它屏。
- 同屏多视图：设备只编码一次，按屏缓存，服务端扇出到每个视图各自的 ACK/发送窗口；每视图 outbox 有界（`MAX_OUTBOX = 8`）。视图共享**会话级单 controller lease**（v1 单控制者，per-screen lease 延后）：带合法 generation 的指针/焦点/IME 申领并把 lease 交给该视图；另一视图接管时取消前持有者按住的远程触点并置位远程取消，视图 detach 或所在屏移除时清掉失效持有者。新输入带最新 `seq`；物理输入始终优先并抢占/取消远程按住。
- 形态 2：`FrameDamage` 驱动。非首帧、非全屏且各损伤矩形像素总字节 ≤ `RAW_PATCH_MAX_BYTES`（16 KiB）时发 RAW RGB565 patch（`MRW1` + 矩形位置/尺寸/像素），首帧、全屏、空损伤或更大损伤发 JPEG 关键帧：`encode_jpeg565` 依次试质量 65/55/45/35，直到长度 ≤ `KEYFRAME_MAX_BYTES`（40 KiB）。单在途 ACK + latest-wins；发送预算与队列深度按屏配置；无 `WANT_MIRROR` 需求时停止捕获，零捕获成本；编码失败按无帧处理，不入队也不递增编码计数。
- 形态 4：稳定节点 ID 来自声明路径；增量 diff 按节点内容哈希，按 `SCENE_CHUNK_NODES = 16` 节点分块，资源/glyph/image 按哈希缓存（`MAX_SCENE_RESOURCE_BYTES = 512 KiB`，超限淘汰最旧项）；ACK 带序号与 generation，作为 roundtrip fence；资源帧为 4 字节小端哈希 + 像素字节，每视图独立在途、ACK 与超时重传。断线重连先发完整基线。resize 后完整重建 scene 与 Layout，本地视图缩放只做客户端缩放。
- 形态 3：`state_epoch`/`viewport_gen` 校验；版本 1 语义快照（`VSM1`）带控件几何、焦点与代际；焦点与 IME 显式消息（IME 文本 ≤ 512 字节）；resize 后下发完整布局基线。所有输入仍由设备 `Pointers`/`Services::on_input` 命中，不把 Layout/hit 权威下放。

## 场景、混合降级与保真

`iot_core::ui::scene` 定义同一 `Ui` 的场景/display-list 投影：

- `SceneNode` 带稳定 `node_id`、父节点、矩形/裁剪、样式、内容哈希与类型：分组、文本 run、矢量/display-list 节点、位图叶子。
- 文本保留 run 与 glyph 引用（字形按字体面与字符哈希成资源），不是只发位图；资源（glyph/image/bitmap）按内容哈希寻址缓存。
- 混合分布式渲染：不支持的控件或设备判定昂贵的子树/叶子可回退为**设备预栅格位图**（位图资源 + 矩形）。切换发生在帧边界，靠能力握手 + 资源哈希 + ACK generation 与迟滞避免来回抖动：节点数 > `SCENE_HEAVY_NODES = 96` 连续 `FALLBACK_HYSTERESIS = 2` 帧切换到设备位图并重发完整基线；恢复矢量类需连续 `RECOVER_HYSTERESIS = 4` 帧轻盈帧后切回并重建基线。
- 不做：同一帧 2D UI 像素跨设备/浏览器拆分；不把状态/业务/Layout/hit 下放到浏览器；物理镜像不做 render offload。

保真契约：形态 2 逐像素一致（浏览器只缩放）；形态 4 允许浏览器渲染器的抗锯齿/字形差异，除非该节点走设备位图或字形确定性路径。字体/atlas 策略按实测 bytes/CPU 决定，不静默回退系统字体。

设备端页面不新增可导航的 `LightPage`/`LocalPage`；每个远程形态自己的 `Remote*Page` 只负责把当前页投影到对应通道，旧 `PageId` 顺序与页面行为不变。

## v1 与延后

v1：四形态独立通道与页面；`Screen`/`Topology` 与 generation；动态 viewport；同屏多视图镜像（编码一次、扇出、共享 lease）；多虚拟屏共享页面状态；每屏独立流控与公平调度；独立 WS + 首条 `hello` 鉴权的多窗口；混合位图回退；Host 与无屏 S3 可验证。

延后（仅 seam/字段预留）：独立 per-screen 页面栈；跨虚拟屏 span/wall；每屏独立 controller lease；Window Management API 自动摆放；可选混合语义控制树。
