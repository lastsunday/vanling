+++
title = "远程屏实现与测量记录"
weight = 84
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 远程屏实现与测量记录

远程屏镜像/场景双通道、动态 viewport/多屏模型、同屏多视图共享与 Host 测量的当前证据。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。历史四形态与语义控件测量条目保留为当时记录；语义快照通道、语义控件树与通用远程 UI 动作协议已于 2026-12-28 移除。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有可复现的测量并附语境，**`[据称]`** 未复现、仅留痕。

> 2026-12-25 的 Host/S3/浏览器/RTT 与旧覆盖条目是上一轮基线（其中 display-list/位图回退路径已在本轮删除）；2026-12-26 的远程界面增强见下文同名新节与新的最终门禁行。2026-12-28 移除语义快照形态并把 `projection` 软 feature 重命名为 `page-model`、`ProjectionRenderer` 重命名为 `SnapshotRenderer`，同日 C6 开启 scene-only `remote`；当前契约见文末「2026-12-28 移除语义控件与 page-model 重命名」「2026-12-28 C6 远程场景（scene-only）支持」及开发文档。

## 远程屏模式与隔离边界

- 现有 WebUI 保持 `/ws`、`WebState`、`Service::apply` 与旧页面状态机不动，按状态渲染、通过业务命令写入。
- 镜像/场景双通道共享单一 `remote` 运行时 feature（S3、host 与 C6 开启；C6 仅场景投影，无 `raster`/`panel`/`localpage`，不挂载 `/ws/mirror` 且 manifest 不发 `remote-mirror`）；两者的页面、通道、会话、版本字段、ACK/队列与指针状态仍各自独立（manifest 模块类型名为 `remote-mirror`/`remote-scene`，通道为 `/ws/mirror`、`/ws/scene`），不经过共享的 `RemotePage` 模式开关，也不读 `WebState` 的页面私有字段。原语义快照形态（`remote-semantic`、`/ws/semantic`、`RemoteSemanticPage`、VSM1/VSM2/VSMD、语义控件树与通用远程 UI 动作）已移除。
- 设备侧权威模型在 `iot-core::ui::topology`、`ui::scene` 与 `drivers::capture` / `drivers::input::remote`；运行时组合在 `crates/app/src/runtime/feature/remote/`，路由在 `web/route` 的独立 lane 上。C6 启用 `remote` 但不启用 `raster`/`panel`/`localpage`，以 `page-model` 落地真实页面并投影场景；未新增 `LightPage`/`LocalPage` 远程页，物理屏默认 `320×240` 不变，虚拟屏不固定 4:3。页面模型软 feature 名为 `page-model`（原 `projection`），`remote = ["page-model"]`。
- 同屏多视图共享**会话级单 controller lease**（`Hub::controller_lease`）：合法 generation 的最新指针或按键视图取得 lease，另一视图接管时取消前一持有者按住的远程触点；视图 detach 或屏移除会清理失效持有者。物理输入仍优先并抢占远程按住。按屏独立 lease、独立 per-screen 页面栈、跨屏 span/wall、自动窗口摆放与 Android 原生客户端延后，仅在 seam/协议字段预留。
- 远程通道认证与现有 WebUI 同型但在各远程通道内完成：浏览器直连 `/ws/mirror` 或 `/ws/scene`，首条 `hello` 带 `screen_id`/`key`/`caps`，设备以当前 `watch.key()` 校验后在 `ready` 返回权威 generations、协商 `caps` 与 `session`。设备 key 不入 URL；`POST /api/v1/screen/ticket` 路由、ticket 存储与 query ticket 均已移除，不添加 CORS。

## 验证覆盖与门禁

`[测试]` IoT Rust 新增/覆盖的关键用例包括：

- `iot-core`：拓扑增删/重排、物理屏拒绝 resize、generation 递增；`FrameDamage` 与 `capture::wanted` 按屏需求；`RemoteArbiter` 的远程触点偏移、物理抢占、generation 失效、旧输入丢弃和单视图 detach；scene 稳定节点 ID、增量 diff、资源哈希去重、wire patch 往返。
- `iot-app`：`wire` 握手（key/screen/caps 与缺 key 拒绝）/能力交集/单在途窗口；`hub` 的 stale generation 拒绝、镜像编码一次扇出、独立 ACK 窗口、队列上界、编码失败回退、无需求零编码、场景基线与共享 lease 转移/取消、拓扑变化清理屏状态；`mirror` 关键帧/RAW patch/超时/无视图停捕；`scene` 分块、ACK 重传、resize 全量重建、资源缓存淘汰、bitmap 回退与迟滞；相机页远程投影捕获/快照（`render::screen::painter` 测试覆盖 `paint_camera`）；`DeviceManager::apply_business` 不因 worker 报告推进 `state_epoch`（仅动作/翻页推进）；`SceneScreen` 在仅 `state_epoch` 变化且 scene diff 为空时重发基线（`an_epoch_change_without_a_scene_delta_resends_a_baseline`）。
- `web/route`：`POST /api/v1/screen/ticket` 已移除（无 key 为 401、带合法 key 为 404），`/ws/semantic` 已移除，manifest 的远程模块 `actions` 为空（不再提供 ticket 动作），manifest 不再包含 `remote-semantic`。
- `remote::simulation` 的 host 可运行脚本由 `host-smoke` 启动时调用（`run_host_simulations`）：场景分块/缓存/resize/能力协商、重页回退与迟滞、镜像 ACK/重传/失败/无需求停捕、拓扑移除屏 detach；同一组脚本还作为 `#[test]` 单独运行。语义脚本已移除。
- 前端 `iot-ui`：`remoteProtocol`、`remoteChannel`、`remoteClient`、`remotePages` 覆盖镜像/场景协议编解码、key `hello`/窗口 URL、RAW patch/JPEG/场景解码与页面交互；`remoteChannel` 测试确认连接不发 HTTP `fetch`、直连 `/ws/<form>` 并在 `hello` 带 key，`ready` 后使用设备返回的 generations。`moon run iot-ui:typecheck`、`moon run iot-ui:test`、`moon run server-ui:typecheck`、`moon run server-ui:test` 均通过，无遗留 `console.log`。

`[实测]` 最终门禁与烧录结果见下节；构建与目标检查命令包含 `moon run iot:check-s3`、`moon run iot:check-c6`、`moon run iot:check-host`、`moon run iot:check-host-nopage`、`moon run iot:check-features`、`moon run iot:smoke-host`、`moon run iot:test`、`moon run iot:test-nopage`、`moon run iot:lint`、`moon run iot:lint-host`、`moon run iot:lint-smoke`，以及 Rust `cargo fmt --check`。

## Host 测量

`[实测]` 测量命令（在 `apps/iot` 下，host debug）：

```sh
IOT_REMOTE_MEASURE=1 cargo test -p iot-app --lib \
  --no-default-features --features host,localpage \
  remote::simulation::host_measurements_for_records -- --nocapture
```

测量语境：x86_64 宿主机、`rustc 1.100.1 (20ddd0175 2026-11-25)`、HEAD `dc5f4b397e705f8edcc5cb4bd65e59f30cf8b516`、日期 `2026-12-25T08:26:45Z`；单测试线程、单视图、无 TLS、无真实网络、无浏览器渲染、无 RTT 采样；这是 debug 构建的一次宿主侧微基准，不是 S3 目标运行时间，也不能与历史相机 JPEG 读数直接对比。

| 页面 | 节点数 | scene 字节 | 分块 | build µs | encode µs | 语义字节 | 语义 encode µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Menu | 76 | 5123 | 5 | 752 | 109 | 3092 | 63 |
| Input | 1 | 42 | 1 | 51 | 3 | 69 | 2 |
| Attitude | 6 | 485 | 1 | 137 | 12 | 274 | 10 |
| Audio | 16 | 1231 | 1 | 214 | 31 | 685 | 13 |
| Speaker | 39 | 2514 | 3 | 291 | 68 | 1584 | 26 |
| Camera | 18 | 1192 | 2 | 271 | 24 | 745 | 13 |
| Network | 5 | 239 | 1 | 59 | 5 | 221 | 8 |
| Http | 24 | 1344 | 2 | 162 | 26 | 968 | 16 |
| Server | 45 | 2690 | 3 | 308 | 51 | 1803 | 30 |
| Splash | 5 | 496 | 1 | 61 | 11 | 242 | 5 |
| Env | 3 | 186 | 1 | 25 | 5 | 148 | 3 |
| System | 28 | 2825 | 2 | 261 | 54 | 1225 | 23 |
| Text | 31 | 6644 | 2 | 842 | 139 | 1907 | 22 |
| Widgets | 126 | 10710 | 8 | 1023 | 203 | 5267 | 82 |
| Advanced | 71 | 7025 | 5 | 584 | 134 | 3051 | 49 |
| Feedback | 25 | 2913 | 2 | 299 | 56 | 1131 | 17 |
| Extended | 56 | 6093 | 4 | 517 | 108 | 2457 | 33 |
| Chart | 42 | 4512 | 3 | 304 | 79 | 1831 | 26 |
| Data | 101 | 9855 | 7 | 980 | 176 | 4319 | 62 |
| Planner | 32 | 3373 | 2 | 281 | 59 | 1407 | 20 |
| Records | 16 | 1931 | 1 | 163 | 34 | 737 | 11 |
| List | 4 | 252 | 1 | 36 | 5 | 187 | 4 |
| Scroll | 31 | 3459 | 2 | 287 | 186 | 1376 | 20 |
| Lighting | 60 | 4724 | 4 | 315 | 83 | 2493 | 36 |

汇总：24 页共 `79,858` B，平均 `3,327` B，最大 `10,710` B（`Widgets`，126 节点 / 8 块）；build 合计 `8,223 µs`，分块 encode 合计 `1,661 µs`；语义最大 `5,267` B，语义 encode 最大 `82 µs`。`build_us` 包含 headless surface 构建、scene 投影和语义投影；`encode_us` 是分块 scene patch 编码；`semantic_us` 是语义快照编码。

同次测量给出形态 2 对比基线与输入路径：

| 项目 | 结果 | 说明 |
| --- | --- | --- |
| 320×240 全屏 JPEG 关键帧 | `22,087` B / `23,391 µs` | 当前 `encode_jpeg565` 关键帧路径；≤40 KiB 上限 |
| 16×16 RAW RGB565 patch | `525` B / `21 µs` | 小损伤路径 |
| 1000 次输入路径 | 合计 `533,064 µs`，`533.064 µs/次` | `Hub::pointer` 校验 + `next_remote` 出队 + `RemoteArbiter::accept`，不是端到端 UI 渲染延迟 |

## 测量给出的取舍

- 24 页的 host scene 均低于 `KEYFRAME_MAX_BYTES = 40 KiB`：最大 `10,710 B`，语义快照最大 `5,267 B`；最终 S3、浏览器与输入实测也没有出现超过 40 KiB 的页面或分块，本轮不调整分块、资源、`SCENE_HEAVY_NODES`、bitmap 回退/迟滞或相关阈值常量。
- 节点数超过 `SCENE_HEAVY_NODES = 96` 的页面是 `Widgets`（126）和 `Data`（101）；回退切换、连续迟滞（2 帧降级 / 4 帧恢复）和 512 KiB 资源缓存上界由 `scene` 单测及 `host-smoke` 仿真覆盖，最终 S3 实测也对这些页做了采样（见下节）。
- 形态 2/3/4 的最终固件对比见下节：23 页浏览器总字节 scene `670,947 B`、semantic `49,817 B`、mirror `2,236,269 B`；交互 `tx→response` 中位延迟 scene `74.15 ms`、semantic `81.75 ms`、mirror `266.85 ms`。数字来自各自链路和当前网络，不能当作跨网络基准；不据此改阈值或形态契约。

## S3 板端、浏览器与 RTT 实测

`[实测]` S3 板端插桩测量：在 `lckfb-szpi-esp32s3` 产品镜像上临时加入 `[BENCH]` 串口日志，在 Menu/Input/Widgets/Data/Attitude/Audio/Network/Http 八页同时打开 scene/mirror/semantic 视图驱动采样；完成后移除插桩并重建最终镜像（最终 ELF 中 `[BENCH]` 字符串数量为 0）。插桩构建基于提交 `0688e201` 加相机页投影与 `write.rs` epoch 修复，不含随后加入的 `SceneScreen` 仅 epoch 变化重发基线分支；该分支不改变 build/encode 路径。测量语境：单块 S3、Wi-Fi LAN 直连、无 TLS、无浏览器并发（Node 探针并发打开三形态视图），日期 `2026-12-25`（插桩串口日志本地时间 18:54），日志无 panic/watchdog/复位。

- scene 快照 324 条：`build_us` 中位 `3,507.5 µs`（min `1,213`，p95 `10,517`，max `10,561`）；`scene_update_us` 中位 `2,198.5 µs`（p95 `37,678`，max `76,079`，Data 页最大）；`scene_proj_us` 中位 `4,427.5 µs`；`sem_proj_us` 中位 `743 µs`；`sem_pub_us` 中位 `500 µs`。各页 `build_us` 中位：Menu `3,497`、Input `1,313`、Widgets `7,996.5`、Data `7,352`、Attitude `10,532`、Audio `8,560`、Network `1,678.5`、Http `2,720 µs`。
- 增量 scene 最大字节/分块：Menu `991 B`、Widgets `1,751 B`、Data `1,549 B`、Attitude `1,557 B`、Audio `1,594 B`、Input `42 B`、Network `239 B`、Http `905 B`；各页插桩增量场景分块最大均为 1（完整基线分块见 host 表与浏览器页数据）。语义快照最大字节：Widgets `5,271 B`、Audio `5,143 B`、Data `4,319 B`、Menu `3,092 B`；其余页均小于 1 KiB。
- 堆：插桩快照 `heap_end` 最低 `4,306,708 B`，`heap_before` 最低 `4,331,236 B`；单次采样中间读数最低 `4,263,072 B`（Attitude 的 `heap_sem` 采样点）。这是插桩构建的采样下界，不等同于最终固件全局堆最小 token；最终浏览器负载下设备健康接口读到的 `heapMin` 为 `3,801,796 B`，见下表。
- 镜像插桩 396 条采样（54 条实际发帧，342 条 `frames=0`）：发帧 `39` 个 keyframe + `15` 个 RAW patch，字节 `7,693–15,903 B`，中位 `9,910 B`；发帧 keyframe `encode_us` 39 条中位 `111,264 µs`（min `110,483`，p95 `113,719`，max `113,880`），RAW 15 条中位 `638 µs`（min `632`，max `684`）；全部 keyframe 编码尝试（180 条，含未发帧采样）中位 `112,209 µs`。相机页持续预览会持续产生镜像帧，这是捕获需求驱动的预览流量，不是连接泄漏。

`[实测]` 浏览器端到端：Chromium `156.0.8078.4`，viewport `1200×900`、dpr `1`，HTTP/WS 无 TLS，直连 `/ws/<form>` 且 `hello` 首帧带 key（无 HTTP ticket）；每形态一个全新 Chromium context/tab 顺序运行（页面自身另开旧 `/ws` 状态通道），启动时间 `2026-12-25T12:40:27Z`；S3 为最终工作区镜像（HEAD `0688e201` + IoT 修改，`git diff -- apps/iot | shasum -a 256` 为 `6aa72218104ddbd3e6c4c9fd3bb560184c7d57a6cd69d5601400dae6df686846`，`2026-12-25T12:38Z` 烧录；随后仅 host 仿真测试调整后重建，S3/C6 ELF 与 merged.bin 的 SHA-256 均与已烧录镜像一致）。23/23 页均收到首帧；总字节/分块包含每页基线、增量与资源帧。

| 形态 | 首帧握手 ready / first frame | 23 页总量（分块 / 字节） | ACK 合计 / canvas 合计 | 1.5 s 后台 | 负载后 heapFree / heapMin |
| --- | ---: | ---: | ---: | ---: | ---: |
| scene | `35.3 / 39.0 ms` | 230 块 / `670,947 B` | `137.7 / 60.0 ms` | 0 帧 | `4,745,880 / 3,801,796 B` |
| mirror | `146.8 / 175.8 ms` | 274 块 / `2,236,269 B` | `347.4 / 21.4 ms` | 28 帧 / `216,076 B`（kind13，间隔中位 `50.1 ms`） | `4,689,072 / 3,801,796 B` |
| semantic | `46.6 / 54.3 ms` | 24 块 / `49,817 B` | `2.9 / 0.0 ms` | 0 帧 | `4,700,508 / 3,801,796 B` |

三个阶段 `wsSessions` 均为 2、`crashedBoots` 为 0。相机页在浏览器页子集为 scene `1,240 B` / 2 块、mirror `25,631 B` / 3 块、semantic `771 B` / 1 块；独立相机探针（切到 camera 页 4 s 窗口）为 scene 7 帧 / `5,357 B`（2 baseline + 5 patch）、mirror 9 帧 / `80,868 B`（3 keyframe + 6 RAW）、semantic 2 帧 / `6,264 B`，错误均为 0。

`[实测]` 输入延迟（同一 Chromium/最终 S3，重新复位后在 Menu 用 Playwright 真实鼠标点击切换语言，每形态 12 次测量；无 TLS、直连 `/ws/<form>`，0 stale、12/12 接受并改变状态）：

| 形态 | down→tx 中位 | tx→response 中位（min / p95 / max） | down→ACK 中位 | response→rAF 中位 | response→ACK canvas 中位 | 平均块 / 字节 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| scene | `0.1 ms` | `74.15 ms`（`55.3 / 94.2 / 112.5`） | `74.9 ms` | `9.75 ms` | `0.25 ms` | `1.92 / 2,490.83 B` |
| mirror | `0.2 ms` | `266.85 ms`（`191.2 / 312.3 / 525.7`） | `272.6 ms` | `8.1 ms` | `0.4 ms` | `6.08 / 53,671.25 B` |
| semantic | `0.2 ms` | `81.75 ms`（`51.4 / 95.7 / 1108.5`，1 个约 1.1 s 离群） | `82.4 ms` | `11.5 ms` | `0.0 ms` | `1.08 / 3,383.67 B` |

输入负载期间设备健康读数：`heapFree` 约 `5.21–5.26 MB`，`heapMin` `5,186,276 B`，`crashedBoots` 0。最终探针未出现 stale 拒绝；协议仍保留 generation 不匹配时拒绝旧输入、不静默应用的规则。

`[实测]` RTT（最终固件、空闲 S3 停在 Menu、无 TLS、LAN 直连且关闭代理，日期 `2026-12-25`）：ICMP 120 包 / 0.1 s 间隔，收到 119 包（`0.8%` 丢包），min/p50/p90/p95/p99/max/avg `2.596/5.873/14.277/23.102/220.994/402.244/15.779 ms`，stddev `50.989 ms`，其中 4 个样本 >100 ms（`114.8/221.0/326.9/402.2 ms`）。HTTP `GET /api/v1/hello` 顺序 100 次、每样本新建 TCP（`Connection: close`）、间隔 30 ms：min/p50/p90/p95/p99/max/avg `27.555/35.082/51.064/55.338/74.067/77.584/38.845 ms`。本组未测 TLS；这些数字描述当前 Wi-Fi 台架，不写成跨网络保证。

`[实测]` 已知保真/布局限制：scene 画布在 `1200×900` 视口下按 CSS 宽 `878 px` 缩放（backing width 320），多数页面高度超出视口（Menu `878×1432`、Audio `878×1558`、Widgets `878×3301`、Input `878×626`）；本轮只记录该现象，不改生产行为，也未做与设备帧的像素级差异对比。

## 2026-12-26 远程界面增强

`[测试]` 本轮（外部 TODO 1–7）实现与回归覆盖：

- **共享 UI 框架与 WASM**：新增目标无关的 `apps/iot/crates/ui-core`（crate `iot-ui-core`，`no_std` + `alloc`，仅用 workspace `libm`），集中 UI/模型/值类型、字体/字形、图片解码、裁剪、颜色转换/量化/取整、共享页面/注册表、snapshot 编解码与最终像素渲染器；`iot-core`/`iot-app` 保留原模块路径的 re-export。`localpage` feature 门控页面声明与渲染（C6 仅启用 `page-model`，关闭 `raster`/`panel`/`localpage` 后仍编译页面、共享类型与业务，`Service` 位于非门控的 `shared::service`）；`rust-toolchain.toml` 增加 `wasm32-unknown-unknown`。设备以原生 Rust 编译同一 crate，浏览器将同一 crate 编译为 WASM，`sceneWasm.ts` 只搬入 snapshot/资源字节并取回共享渲染器产生的 RGBA，Canvas 只 `putImageData`，不使用 `fillText`、Canvas 路径/抗锯齿或平台浮点生成规范像素。形态 4 删除旧 TS display-list/scene codec 与位图回退，协议 v2 协商 `CAP_SCENE`，版本/能力不匹配显式报错；非 stale 服务端错误使通道进入 `error`。WASM 构建使用 `opt-level=z`/LTO/单 codegen unit/abort/strip，`IOT_WASM_BUDGET` 默认 512 KiB 与非 WASM 预算分离；`scene-parity.mjs` 用同一 fixture 比较设备原生/host/WASM 输出字节（`render::tests::scene_parity_fixture_matches_native_render`）。当前构建产物 `962,911 B` raw / `447,974 B` gzip（`dist/` 的 level-9 gzip 大小）。
- **镜像翻页与配置**：设备错误返回当前权威代际；stale 只拒绝输入且不关闭连接；浏览器从帧/错误更新代际，代际变化取消旧按压与未发输入，stale 自动恢复且不显示粘滞连接错误。`CAP_MIRROR_CONFIG = 8` 协商画质/最大帧率（画质 20..95 默认 65，最大帧率 1..30 默认 15；请求与回复 `config` 逐项夹紧）；旧客户端省略字段时保持不节流（有效 `max_fps=0`）且不可配置；共享编码器取各视图最保守配置，跳过帧的损伤累积到下一捕获槽，关键帧自请求画质每次递减 10 直至 ≤40 KiB，仅在有效配置变化时广播，未变化请求仍回复。浏览器持久化 key `vanling.remote-mirror-config.<entryId>`，无能力时禁用并显示有效配置、FPS、帧字节与总字节。
- **物理按键复刻**：`ready` 上报 `buttons:[{id,label}]`（S3/C6 为单个 Boot 键）；`{t:"button", generations..., id, seq, phase:"down"|"up"}` 与指针共享每视图输入序号；设备校验能力、按键清单、代际与序号并认领 controller lease。浏览器只传按下/松开边沿，设备复用 `ButtonRecognizer`、`LONG_PRESS_MS` 与 `ClickAggregator::default()` 识别；物理按键优先并抢占，强制取消丢弃按住不产生动作；断线或代际变化释放本地按住且不发送 stale up。
- **本地显示与滚动**：`RemoteViewport` 按设备+形态持久化 `vanling.remote-viewport.<entryId>.<form>`（宽高夹紧 1..8192，默认设备自然尺寸，Fit 保持宽高比，Reset 删除存储）；画布/语义表面保持设备逻辑尺寸，指针经 `getBoundingClientRect()` 映射回设备像素；触摸滚动停止发送指针并切换 `touch-action: pan`。
- **设备卡片内嵌预览**（2026-12-27 起入口迁入功能区域栏；2026-12-28 起改为统一分区，见末节）：按 `resolved.views` 显示镜像/语义/场景图标（`data-remote-view`、`aria-expanded`、复用 `nav.<form>` 文案）；卡片内一次只展开一个预览并提供打开完整页面入口，切换/收起卸载预览以关闭通道并释放按住的远程按键；三种远程页与 `RemoteScreenShell` 支持 `compact`，隐藏页头/操作/页脚但保留按钮与主体。
- **语义控件 VSM2**：`Style` 保持 84 B，`Ui` 以稀疏 side table 保存最多 48 个 `SemanticMark`；`SemanticKind`/`SemanticNode` 覆盖组、文本、按钮、开关、复选、单选、滑杆、文本输入、选择、切换组、分段、Chip、ListTile、自定义，携带裁剪、focusable/disabled/focused/selected/pressed/clipped、文本/值/数字；投影用稳定路径键并聚合/折叠/去重后代标签。设备校验 `{t:"op", generations..., tag, seq, op:"activate"|"set-value"|"text-commit", value?, text?}` 的代际、附加页、序号单调、tag/kind、禁用、滑杆值域、输入焦点与文本 ≤64 字节，经 `Intent::Semantic` → `DeviceManager::apply_intent` → `services.on_semantic` 路由；`InputEvent::Ime` 携带 tag。浏览器按设备树/裁剪渲染原生控件，聚合去重标签、设置 `aria-label`/状态属性，键盘焦点/IME/Enter 提交、滑杆/开关/选择发值、按钮发 activate，状态以设备快照为准；VSM1 仍可解码并补默认值，畸形角色/种类/尾随字节拒绝。

`[实测]` 2026-12-26 Host 镜像画质/体积对比（在 `apps/iot` 下，host debug，同一 `IOT_REMOTE_MEASURE=1 ... remote::simulation::host_measurements_for_records -- --nocapture`；单测试线程、单张 320×240 RGB565 合成 `ui_frame`、无 TLS/网络/浏览器；对解码回 RGB888 的帧计算误差与阈值比例）：

| 质量 | JPEG 字节 | 编码耗时 (µs) | PSNR (dB) | 超阈值像素比例 |
| ---: | ---: | ---: | ---: | ---: |
| 20 | 4,427 | 24,450 | 31.58 | 0.01707 |
| 35 | 5,142 | 23,669 | 35.59 | 0.00393 |
| 50 | 5,776 | 22,933 | 37.64 | 0.00113 |
| 65（默认） | 6,273 | 23,418 | 39.74 | 0.00047 |
| 80 | 7,335 | 22,891 | 41.24 | 0.00007 |
| 95 | 11,134 | 25,963 | 44.83 | 0.00000 |

本轮默认有效配置为画质 65、最大帧率 15；默认画质单帧编码 23,418 µs（约 42.7 FPS 的 host debug 估算，非 S3 实测）；16×16 RAW patch 525 B / 38 µs，重建与源 RGB565 字节一致。上述为 host debug 单帧微基准，不是 S3/浏览器端到端对比；最终默认值仅据此与实现上界确定，本轮未重跑旧节 2026-12-25 的 S3 浏览器端到端、输入延迟与 RTT，也未做新固件浏览器画面与设备帧的像素级比对（共享渲染器一致性由 fixture 字节测试约束）。旧节的 S3/浏览器/RTT 数字只代表上一轮镜像。

## 2026-12-27 录制栈溢出、场景相机与卡片入口修复

`[测试]` 本轮修复与覆盖：

- **录制重启（S3 主栈溢出）**：崩溃根因是主任务栈向下溢出越过 `_stack_end`，覆盖紧邻的 Wi-Fi `.bss`，导致设备重启；符号布局中 `g_pm`/`s_fragment`/`gWpaSm` 位于栈底下方，旧失败日志 `encode base 34680 B` 与当前布局推算编码链还需约 36.8 KiB。修复将 `Runtime` 改为堆分配（`Box::leak`），主栈扩到 `68,728 B`；拆分 `Encvr::start`/`encode_frame`，并对 `RenderSet::tick`、`Schedule::process_intents`、`Schedule::tick`、`render::wire::wire`、`render::screen::build` 加 `#[inline(never)]`。最新 S3 ELF 中主 poll 栈帧由 `entry a1, 0x75f0`（`30,192 B`）降到 `0x6df0`（`28,144 B`），本轮加 `inline(never)` 后为 `0x6ba0`（`27,552 B`）；`[VOICE] encode base` 从旧镜像 `34,680 B` 降到 `29,600 B`，最新镜像为 `29,008 B`（可用约 `39.7 KiB`）。风险：相对历史编码链估算余量约 3 KiB，未做超过 30 s 的长录制 soak。
- **场景帧版本 2 与 FPS/调试覆盖**：`FrameSnapshot` 增加 `fps`/`debug`，`FRAME_VERSION`/`DELTA_VERSION` 升为 2，旧版本显式拒绝；新增 `FrameOverrides`/`encode_frame_overrides`/`apply_overrides`，native painter 传入真实 fps/debug/相机覆盖，WASM 两分支从快照读取 fps/debug，Camera 分支显式调用 `CameraPage::view_frame`。`[测试]` `paint_overrides_round_trip_and_old_versions_are_rejected` 通过；WASM `963,116 B`，5 个 scene fixture 的 native/WASM 输出像素逐字节一致。
- **Camera 页场景画面**：`AppPainter::paint_camera` 在绘制页面 ink 前以原始 `target.frame` 发布 `ScenePixels`，覆盖携带新鲜 `CameraSnapshot`/fps/debug/黑底；`RemoteSink::offer_snapshot_with_pixels` 同时带 overrides。scene 资源按内容 digest 跟踪，`SceneView` 仅在最后一个资源分块 ACK 后更新 `delivered_resource`，新视图重连或资源变化时重发完整资源块。`[测试]` `camera_scene_snapshot_carries_readout_overrides_and_resends_resources_on_reconnect`、`camera_paint_offers_raw_frame_and_real_readout_before_page_ink` 通过。
- **卡片远程入口并入功能区域**（2026-12-28 已改为统一分区，见末节）：三个远程图标移入 `DeviceCardSections` 的 `.card-section-bar`，沿用 `.card-section-icon` 的尺寸、悬停和 `.active` 高亮；保留 `data-remote-view`/`aria-label`/`aria-expanded`/`aria-controls`/`title`。预览区显示在功能栏下方；隐藏全部功能区（眼睛按钮）时预览一起隐藏并关闭通道，隐藏状态下点击远程图标先恢复功能区再展开预览；不参与功能区的长按固定/拖拽排序。`[测试]` `deviceCardRemote.spec.tsx` 4 项更新通过（含图标位于功能栏、与功能区一起隐藏及点击图标恢复）。

`[实测]` 2026-12-27 最新镜像与真机复测（S3 产品目标，显式 `IOT_PORT` 烧录，Wi-Fi 台架直连 HTTP，无 TLS）：`moon run iot:image` 产出 S3 应用 `5,752,736/6,291,456 B`（91.44%）、C6 应用 `3,834,976/6,291,456 B`（60.96%）。烧录 S3 后串口启动日志 `[DISPLAY] ... main stack 68728 B`，复位原因 `CoreUsbUart`、`0 crashed boot(s) in a row`、无 panic。通过 `POST /api/v1/action` 触发录制：同一启动内两次录制分别为 `2,880 ms / 9,272 B` 与 `29,920 ms / 96,176 B`，`start`/`stop` 均返回 `{"ok":true}` 并记录 `[REC] stopped recording ...`，无 PANIC/重启；最新镜像 `[VOICE] encode base 29008 B of 68728 B`。仍未验证：浏览器 Camera 页的场景画面真机目视/像素检查（需浏览器侧配合），以及超过 30 s 的长录制 soak。

`[实测]` 2026-12-27 最终门禁：根 `cargo fmt --check && cargo clippy -- -D warnings`、`apps/iot` `cargo fmt --check`、`moon run iot:check-host`、`moon run iot:check-c6`、`moon run iot:check-s3`、`moon run iot-ui:typecheck`、`moon run iot-ui:test`（56 文件 / 503 通过）、`moon run server-ui:typecheck`、`pnpm --dir apps/iot-ui run test:parity`（WASM `963,116 B`，5 场景一致）均通过。

## 2026-12-27 远程 feature 收口、代码与 UI 去重

- **feature 收口**：`remote-mirror`/`remote-semantic`/`remote-scene` 合并为单一 `remote` 软 feature（现为 `remote = ["page-model"]`），S3 与 host 聚合开启；C6 于 2026-12-28 开启 scene-only `remote`，不启用 `raster`/`panel`/`localpage`；形态 2/3/4 的页面、通道、会话与协议保持独立，manifest 类型名与 `/ws/*` 路径不变。无远程构建由 `runtime/feature/remote/off.rs` 同签名 `RemoteHub` stub、`network/remote_off.rs` 不挂载远程路由及 `input/remote_off.rs` 空仲裁接管，传输/渲染/输入消费者不再写 feature `cfg`。
- **Rust 与 UI 精简**：remote hub、输入仲裁、网络路由与 painter/render 去重；UI 抽出共享指针 hook（`useRemotePointer`）、localStorage JSON 帮助（`remoteStorage`）、通用分块组装、代际键/窗口请求与协议表/指针夹紧帮助，三个远程页与 `RemoteViewport`/`RemoteButtons` 复用，不改变 wire 协议、路径、view 名与 localStorage key。
- **文档**：`development/iot/{features,remote,architecture}` 与本文同步单一 `remote` feature、无远程 stub 路径与共享 UI 帮助。
- **测试隔离**：`remote::capture_test_lock` 串行化触碰全局 capture demand 的 hub/painter/simulation 镜像测试，避免并行测试的 `capture::wanted` 读到别条测试临时持有的需求。

`[实测]` 收口后门禁：根与 `apps/iot` 的 `cargo fmt --check`、根 `cargo clippy --workspace -- -D warnings`、`moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `test` / `test-nopage`、`moon run iot-ui:typecheck` / `test`（56 文件 / 503 通过）/ `build`（wasm `964,212 B` raw / `448,779 B` gzip，除 wasm 外 21 个 gzip 文件 `365,132 B`，首屏 `288,321 B` gzip）、`moon run server-ui:typecheck`、`moon run docs:check-translation`（74 页）与 `moon run docs:build`（120 页）通过。测试计数：`iot:test` 为 `166 + 10 + 790` 通过，`iot:test-nopage` 204 通过。

`[实测]` 2026-12-27 烧录与启动读回：先用 `espflash board-info` 按 `Chip type` 认板（S3 16 MB、C6 8 MB），再以显式 `IOT_PORT` 烧录：S3 走 `moon run iot:flash-s3`（`App/part. size: 5,751,200/6,291,456 bytes, 91.41%`，watchdog reset），C6 走 `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`（`3,835,488/6,291,456 bytes, 60.96%`）；两板均报 `Flashing has completed!`。`moon run iot:tool -- log ... --until "this boot is healthy"` 读回无 panic：S3 报 `boot page is Menu`、3.9 s healthy，C6 报 `boot page is Headless`、2.8 s healthy（均 `0 crashed boot(s) in a row`）。

## 最终门禁、镜像与烧录

`[实测]` 2026-12-25 最终门禁：`cargo fmt --check`（根与 `apps/iot`）、根 `cargo clippy --workspace -- -D warnings`、`moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `lint-host` / `lint-smoke` 通过；`moon run --force iot:smoke-host` 实跑并调用五组 remote 仿真；直接运行的测试结果：`iot-core` 713 + 10 通过，`iot-app` `host,localpage` 1245 通过，`host`（无 page）350 通过；`server-ui:typecheck` 与 `server-ui:test`（1 通过）、`iot-ui:typecheck` 与 `iot-ui:test`（54 文件 / 478 通过）通过；`moon run docs:check-translation` 74 页通过、`moon run docs:build` 120 页通过；改动源文件中无遗留 `console.log`。

`[实测]` `moon run iot:image`：S3 应用 `5,302,192/6,291,456 B`（84.28%），C6 应用 `3,394,112/6,291,456 B`（53.95%）。先以 `espflash board-info` 只读芯片/Flash 大小认板，再以显式 `IOT_PORT` 烧录：S3 走 `moon run iot:flash-s3`，C6 走 `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`；两板均报告 `Flashing has completed!`，应用大小与镜像一致。烧录后串口复位读回均无 panic：S3 为 `[IOT] boot page is Menu`、`[WATCHDOG] ... this boot is healthy`，页面服务挂载前 `6,176,948 B` 堆空闲，显示栈峰值 `22,992/64,176 B`、core 1 栈峰值 `3,004/8,192 B`；C6 为 `[BOOT] reset reason Some(CoreUsbUart) (6); 0 crashed boot(s) in a row; Normal start`、`Headless`、`160 MHz`、`[WATCHDOG] ... this boot is healthy`，页面服务挂载前 `148,964 B` 堆空闲。两块板均关联网络并走到页面服务挂载；该堆读数是启动时读数，运行期浏览器负载下 S3 `heapMin` 见上节。

`[实测]` 2026-12-26 最终门禁（在 2026-12-25 基线后、修复主任务栈溢出与清理 no-page 警告后的最终工作区）：`cargo fmt --check`（根与 `apps/iot`）、根 `cargo clippy --workspace -- -D warnings`、`moon run --force iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `lint-host` / `lint-smoke` / `smoke-host` 全部通过；直接测试结果：`iot:test` 为 `166 + 10 + 787` 通过，`iot:test-nopage` 204 通过，`iot:test-tool` 全部通过（30/2/6/1/1/44/4/1），`iot-ui:typecheck`、`iot-ui:test`（56 文件 / 501 通过）、`iot-ui:build`（21 个 gzip 文件，除 wasm 外 `365,409 B`，首屏 `288,283 B`，wasm gzip `447,974 B`）、`server-ui:typecheck`、`server-ui:test`（1 通过）通过；`moon run docs:check-translation` 与 `moon run docs:build` 通过。改动源文件中无遗留 `console.log`。

`[实测]` 2026-12-26 修复与镜像：修复 S3 主任务栈溢出：`Tree::init_in_place` 的 `[Node; MAX_NODES]` 栈临时（`Ui::boxed_with_viewport` 原 `entry a1, 0x5450` = `21,584 B`）改为逐节点原位写入，`Ui::boxed_with_viewport` 帧降至 `64 B`；同时移除 `AppPainter::paint`/`paint_camera` 与 `Hub::offer_snapshot_with_pixels` 的 `FrameSnapshot` 栈拷贝（改传 `ground` 参数）。旧镜像在 S3 上主任务栈溢出并由 guard 检出；修复后最终镜像构建版本 `0.1.0-dev.0.20261226.13d50b1`，S3 应用 `5,746,928/6,291,456 B`（91.34%，`merged.bin` 16 MiB），C6 应用 `3,841,024/6,291,456 B`（61.05%，`merged.bin` 8 MiB）。以 `espflash board-info` 只读认板后以显式 `IOT_PORT` 烧录（S3 走 `moon run iot:flash-s3`，C6 走 `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`），两板均报 `Flashing has completed!` 且应用大小与镜像一致。烧录后串口复位读回均无 panic：S3 为 `Normal start`、`boot page is Menu`、`this boot is healthy`（3.8 s），显示栈峰值 `34,176/61,456 B`、core 1 栈峰值 `3,196/8,192 B`，页面服务挂载前 `6,176,624 B` 堆空闲；C6 为 `Normal start`、`Headless`、`160 MHz`、`this boot is healthy`（2.8 s），页面服务挂载前 `148,896 B` 堆空闲。两板均已关联已保存网络并走到页面服务挂载；完整串口日志不写入仓库，避免泄漏网络标识。

## 无屏 S3 路径与未完成项

- `[实测]` `moon run iot:check-s3` 以产品 feature `lckfb-szpi-esp32s3`（含当时的 `remote-mirror`、`remote-semantic`、`remote-scene` 与 `localpage`；三个远程 feature 已于 2026-12-27 收口为单一 `remote`）编译通过，确认 scene/语义/镜像协议与运行时模块在 S3 目标可编译；`moon run iot:check-c6` 确认 C6 目标可编译（2026-12-28 起为 scene-only `remote` + `page-model`，无 `raster`/`panel`/`localpage`），`check-features` 还保留 `c6 page-less, remote off` 分支。Host 仿真不依赖物理屏幕或浏览器，`host-smoke` 已实际执行五组脚本。S3/C6 烧录与开机读回结果见上节。
- `[实测]` 无屏 S3 路径与 scene 后端/协议已在最终镜像验证：S3 启动到页面服务挂载前 `6,176,948 B` 堆空闲，显示栈峰值 `22,992/64,176 B`、core 1 `3,004/8,192 B`；运行期浏览器负载下 `heapMin` `3,801,796 B`、`crashedBoots` 0；host 24 页、S3 8 个代表页与浏览器 23 页的构建/编码/渲染/输入数据见上。未测项：TLS（本机 HTTP/WS 直连）、浏览器渲染与设备帧的像素级对比、S3 全 24 页逐页采集（S3 为 8 个代表页，浏览器覆盖 23 页）。这些保留为后续证据，不阻塞 v1 的编译、运行路径与协议验证。
- `[实测]` 2026-12-26 最终镜像验证了编译路径、host 仿真、两板烧录健康启动与最终构建产物大小（见「最终门禁、镜像与烧录」）；未在 2026-12-26 镜像上重跑浏览器端到端、输入延迟、RTT、S3 全 24 页采集或浏览器画面与设备帧的像素级比对，也未测 TLS；2026-12-25 的 S3/浏览器/RTT 数字仅保留为旧镜像基线，不能作为新镜像读数。
- 延后项（未在 v1 实现）：独立 per-screen 页面栈、跨虚拟屏 span/wall、每屏独立 controller lease 与更细权限、Window Management API 自动摆放、可选混合语义控制树。它们仅保留协议/模型 seam，具体范围见开发文档 `docs/content/development/iot/remote.md` 的 v1 与延后说明。

## 2026-12-27 显示解耦、输出 sink 与远程资源缩减

`[测试]` 显示模型与编译分层：

- **逻辑屏 / 输出 sink / 策略**：`DisplayState { policy: Sync|RemoteOnly, panel_present }` 是设备权威且仅存 RAM，默认 `Sync`；`DisplayService` 只把 `SetPolicy` 当动作，`RemoteIdle`（最后一个活动远程视图离开，由 hub 一次性事件触发）与 `Wake`（仅物理按键路径）在 `RemoteOnly` 下恢复 `Sync`、不产生动作标记。`ScreenRenderer` 通过 `DisplayState::outputs/raster_mode` 解析 `PanelSink`（背光上限、背光、flush 独立门控）与 `RemoteOutput`（capture registry、scene 像素/快照、mirror offer）；`RemoteOnly` 只关面板 sink；无面板/无消费者时使用按需分配并可释放的 `OffscreenSurface`，无输出时零重绘/捕获/编码；面板挂接/摘除不递增 `topology_gen`、不断开远程视图或使会话失效，仅逻辑屏移除/虚拟屏 resize 才改变拓扑。
- **编译支持与运行时可用性**：`iot-ui-core` feature 为 `page-model` / `raster = ["page-model"]` / `localpage = ["page-model","raster"]`；`iot-app` 为 `page-model` / `raster` / `panel = ["raster"]` / `remote = ["page-model"]` / `localpage = ["page-model","raster","panel"]`。`DISPLAY=Off` 或无面板时投影/栅格/远程像素路径仍可工作；mirror 需要 `raster`，C6 启用 `remote`/`page-model` 但关闭 `raster`/`panel`/`localpage`，只提供场景通道而不挂载 `/ws/mirror`。
- **状态与前端**：`WebState` 增加 `display: {policy, panelPresent}`（字段 mask `1 << 18`，JSON 与按字段 diff），`{"op":"display","action":"policy","policy":"sync"|"remoteOnly"}` 路由到 `DisplayIntent::SetPolicy`；manifest display 模块包含 `display` 字段/组与 `display` 动作，远程模块按编译能力与运行时可发现视图暴露，不因无物理面板消失。前端 `displaySchema`/action、`DisplayPanel`/`DeviceOverview` 状态与策略控件、i18n 与测试同步；`RemoteSemanticPage`/`RemoteScenePage` 分别声明 `CAP_SEMANTIC_DELTA`/`CAP_SCENE_TILES`。
- **远程资源缩减**：每个 semantic/scene/mirror 视图持有独立 ACK 基线。语义新增 `CAP_SEMANTIC_DELTA = 64` 与 `VSMD` v1 节点 delta；旧视图/旧客户端保持 VSM2 快照。场景新增 `CAP_SCENE_TILES = 16`，相机资源在已有同尺寸基线时只发变更的 ≤32×32 RGB565 tile（`RESOURCE_KIND_RGB565_TILE = 4`，13 B 资源头 + 8 B tile 矩形 + 载荷；单个 tile chunk 21 + 2×32×32 = 2069 B ≤ 4096 B），旧视图继续收完整 kind 2；前端 `decodeResourceChunk`/`decodeSemanticDelta`/`applySemanticDelta`/`decodeSemanticUpdate`、`sceneWasm` 的 `scene_resource_tile`/`ResourceImage::patch_rgb565_tile` 与页面 tile/delta 路径同步。镜像 `MirrorView` 按视图保存 `pending_damage` 与 `needs_keyframe`，节流与单在途 ACK 期间继续累积损伤；空闲视图按 `(needs_keyframe, pending_damage)` 分组共享一次编码，无待发损伤跳过，待发状态清空仅在该视图成功提交后发生。
- **测试覆盖**：Rust 覆盖 `DisplayState` 输出/栅格决策与代码值、`DisplayService` 恢复/动作判据、`ScreenRenderer` 的 Sync/RemoteOnly/无面板/无消费者/按键唤醒/相机释放、feature 组合检查与拓扑不变量；`remote::wire` 能力交集（delta/tile）；`remote::semantic::node_delta_uses_per_view_acked_baseline_and_legacy_views_keep_vsm2`；`remote::simulation::tiled_camera_scene_resources_send_only_changed_tiles_and_legacy_views_get_full_frames`；`remote::mirror` 的每视图基线/损伤累积/超时重传；`ui-core::render::resource_tile_patch_updates_only_inside_its_bounds`；`web/tests` 的 `display` 字段/差异测试。TS 覆盖 `remoteProtocol` 的 VSMD/VSMD 错误拒绝与 RGB565 tile chunk 几何校验、`remotePages` 的语义 delta 基线/重连清空与场景 tile patch/失败恢复、`remoteProtocol` 的协议测试与 `deviceCardRemote` 能力位更新。

`[实测]` 2026-12-27（本工作区最终改动、未提交）执行的检查与结果：

- `cargo fmt --all -- --check`（根与 `apps/iot`）通过；`cargo clippy -p iot-core --all-targets -- -D warnings`、`cargo clippy -p iot-ui-core --features localpage --lib -- -D warnings`、`cargo clippy -p iot-app --lib --no-default-features --features host,localpage -- -D warnings`、`cargo clippy -p iot-app --bin host-smoke --bin web-sim --no-default-features --features host,localpage -- -D warnings`、`moon run iot:lint-host`、`moon run iot:lint-smoke`、`moon run iot:lint` 均通过（零警告）。
- `cargo test -p iot-app --lib --no-default-features --features host,localpage runtime::feature::remote`：47 通过；`cargo test -p iot-ui-core --features localpage resource_tile_patch`：1 通过。
- `moon run iot:check-s3`、`moon run iot:check-c6`、`moon run iot:check-host`、`moon run iot:check-host-nopage`、`moon run iot:check-features` 通过。
- `moon run iot-ui:typecheck`、`moon run iot-ui:test`（56 文件 / 511 通过）、`moon run iot-ui:build`（WASM `964,841 B` raw / `449,106 B` gzip；21 个 gzip 文件除 wasm 外 `366,308 B`；首屏 `288,555 B` gzip）通过；`moon run server-ui:typecheck` 通过。

`[实测]` 2026-12-27 镜像与烧录：`moon run iot:image` 产物 S3 应用 `5,801,392/6,291,456 B`（92.21%）、C6 应用 `3,843,632/6,291,456 B`（61.09%）。先用 `espflash board-info` 只读认板（`/dev/cu.usbmodem1442301` 为 S3 16 MB，`/dev/cu.usbmodem14201` 为 C6 8 MB），再以显式 `IOT_PORT=` 烧录：S3 走 `IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3`，C6 走 `IOT_PORT=/dev/cu.usbmodem14201 moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`；两板均报告 `Flashing has completed!` 且应用大小与镜像一致。复位后 `iot:tool -- log ... --until "this boot is healthy"` 读回无 panic：S3 为 `Normal start`、`boot page is Menu`、显示需求 `Continuous@Primary`、面板 present，3.9 s 到 healthy；C6 为 `Normal start`、`Headless`、`160 MHz`，2.8 s 到 healthy；两板均为 `0 crashed boot(s) in a row`。

## 2026-12-27 S3 主任务栈溢出修复（Menu 首帧）

`[实测]` 症状与根因：S3 启动约 3.4 s 后、首次从 Splash 进入 Menu 并完成首次布局/绘制时 panic 重启；串口为 `esp-rtos-0.5.0/src/task/mod.rs:367:9` `Stack overflow detected in 0x3fc98920`，`left: 384`、`right: 3740121773`，发生在 `switch_context`，复位原因 `RTC_SW_SYS_RST`，主任务栈 guard word `0x3fcd981c` 从 `0xDEEDBAAD` 变成 `0x180`。旧 ELF 栈链显示 `RenderSet::tick` 10,960 B、`ScreenRenderer::on_appearance` 5,264 B、`paint_due` 10,512 B、`AppPainter::paint` 5,296 B、`MenuBody::view` 576 B，布局前已占约 60,560 B / 65,328 B；叠加 `Tree::layout_node` 896 B/层与 `layout_flex` 192 B/层的 Menu 递归，真实主任务栈溢出在首次 Menu 绘制路径，不是显示/远程逻辑回归。

`[实测]` 修复与静态栈帧（最新 S3 release ELF）：

- 渲染/投影状态不再整份按值搬运：`ScreenRenderer` 复用 `last_snapshot` 引用并共享 `settle_frame`；`Differ` 使用堆上可复用 `MaybeUninit<Baseline>` scratch（`frame_snapshot_into` 原地写全部字段）；`AppPainter::last` 改为 `Option<Box<FrameSnapshot>>` 并做堆到堆复制；`Ui::geometry_into`/`Panel::view_measured` 把布局几何写入调用方 `&mut Layout`，避免约 1 KB 返回临时；`PageSnapshot::settled_eq` 避免整份快照拷贝。主任务栈未扩大（栈顶紧邻 ROM PRO 引导栈预留，不能靠加深主栈解决）。
- 旧 → 新栈帧：`RenderSet::tick` `7,584 → 496 B`，`ScreenRenderer::on_appearance` `5,264 → 80 B`、`step` 160 B、`present` 80 B，`paint_due` `10,512 → 48 B`、`owed` 48 B；`AppPainter::paint` `5,296 → 1,760 B`（`paint_camera` 2,592 B、`paint_footer` 672 B），`RemoteOutput::paint` 176 B、`OffscreenSurface::repaint` 128 B、BSP `Screen::repaint` 160 B、`Ui::draw_all` 1,200 B、`Tree::layout_node` 896 B、`layout_flex` 192 B、`MenuBody::view` 576 B；主 poll 仍约 27.6 KB，静态绘制路径估算约 38–40 KB，低于 65,328 B 主栈。
- 栈探针：`PaintScreen.probe` 在 `Ui::draw_all`、`Ui::draw`、`Tree::layout_node`、`Tree::layout_flex` 调用，`ScreenContext.stack_probe` 接 `note_stack_high_water`，串口每上升 1,024 B 打一次 `[DISPLAY] stack peak N B of M B`，覆盖递归布局与绘制。`ScreenContext::offscreen` 把虚拟屏的中性上下文收回到声明处，离屏目标不再另拼一份。

`[实测]` 最终 S3 产品镜像（`moon run iot:build-s3`，显式 `IOT_PORT=/dev/cu.usbmodem1442301` 烧录）启动 3.4 s 后不再重启；通过 `POST /api/v1/action` 遍历全部 23 个可见页（Menu/Input/Attitude/Audio/Speaker/Camera/Network/Env/System/Text/Widgets/Advanced/Feedback/Extended/Chart/Data/Planner/Records/List/Scroll/Lighting/Http/Server，并回到 Menu/Input/Audio/Camera/Menu），串口无 panic/重启。最高栈水位为 Planner 页导航时的 `[DISPLAY] stack peak 39853 B of 65520 B`（余量 25,667 B）；Menu 首帧 37,677 B，Audio 38,765 B。C6 最终镜像（显式 `IOT_PORT=/dev/cu.usbmodem14201` 烧录）启动到 `[WATCHDOG] ... this boot is healthy`（约 2.2 s，`boot page is Headless`），无 panic。

`[实测]` 2026-12-27 最终门禁：根 `cargo fmt --check`、根 `cargo clippy -- -D warnings`、`apps/iot` `cargo fmt --check`、`moon run iot:test`（`iot-core` 166 + 10 doc、`iot-app` 807 通过）、`moon run iot:test-nopage`（218 通过）、`moon run iot:test-bsp`（112 通过）、`moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `lint-host` / `lint-smoke` / `test-tool`、`moon run iot-ui:typecheck` / `test`（56 文件 / 511 通过）、`moon run server-ui:typecheck`、`moon run docs:check-translation`（74 页）与 `moon run docs:build`（120 页）均通过。修复 `capture::tests::no_view_means_no_sink_call` 的 sink 断言（screen 3），更新 `differ`/`painter` 单测以匹配堆上 `Baseline`/`last`，并更新 `a_bundle_is_built_where_it_is_owned` 允许的 `ScreenContext` 构建点（新增声明的 `surface.rs` 中性构造）。未测项：其他历史记录中提到的长录制 soak、浏览器 Camera 场景真机目视/像素比对等仍保持未测，不因本轮栈修复改变。

## 2026-12-28 远程视图并入统一分区

`[测试]` 卡片内镜像/语义/场景不再走独立 `remotePreview` 状态与自定义预览头部：`sections.ts` 将 `mirror`/`semantic`/`scene` 纳入 `SectionId`、分区标题映射、`availableSections`（仍按 `resolved.views` 门控）与 `selectionForSection`。`DeviceCardSections` 使用统一 `SectionIconButton` 点击临时展开、长按固定；固定后复用通用分区头部的拖动柄、图标、名称、折叠、上移、下移、取消固定，远程页在 `.card-section-body` 内以 `compact` 模式渲染。删除 `DeviceCard` 的 `remotePreview` 状态、`REMOTE_FORMS`、自定义预览节点及预览头部的“打开完整页面”/“收起预览”按钮；删除 `.device-card-remote-preview*`、`.device-card-remote-loading` 与未使用的 `closePreview`/`remoteViews` 文案，视口高度限制迁到 `.card-section-body .remote-viewport-*`。切换、折叠、隐藏或卸载分区仍卸载远程页，关闭通道并释放按住的远程按键。`[测试]` `deviceCardRemote.spec.tsx` 5 项改为覆盖标准分区图标、临时切换、固定后的拖动/折叠/排序/取消固定、卸载释放按键与隐藏恢复；`sections.spec.ts` 增加远程分区可用性与路由映射用例。门禁：`moon run iot-ui:typecheck`、`moon run iot-ui:test`（56 文件 / 513 通过）、`moon run docs:check-translation`（74 页）与 `moon run docs:build`（120 页）通过。

## 2026-12-28 移除语义控件树与 page-model 重命名

`[测试]` 远程屏保持三种显示模式（现有 WebUI、像素镜像 `/ws/mirror`、共享场景 `/ws/scene`），移除原语义快照形态：删除设备侧语义运行时（`remote/semantic.rs` 及 `wire`/`hub`/`network`/`input`/`simulation`/业务层挂钩）、`/ws/semantic` 路由、`ui-core` 语义控件树与 `mark_semantic` 及通用远程 UI 动作（`Activate`/`SetValue`/`TextCommit`/焦点与 IME），并从协议枚举移除 `FrameKind::Focus`/`FrameKind::Ime`；`iot-ui` 删除 `RemoteSemanticPage`、语义协议/通道/分区/manifest 项/图标/i18n/样式与相关测试，保留镜像与场景页面、`on_action`、`BusinessIntent`、`FrameSnapshot`/VSF1/VSD1、布局/光栅化/命中测试与场景资源。页面模型软 feature 由 `projection` 重命名为 `page-model`，`ProjectionRenderer` 重命名为 `SnapshotRenderer`（`render/projection.rs` → `render/snapshot.rs`）；内部 `ScreenProjection` 与 `render/engine/projection` 保留。`web/route` 测试继续断言 `/ws/semantic` 不存在，原语义 hub 覆盖迁移为场景共享行为测试。中文/英文开发文档与记录（`development/iot/{remote,features,architecture,flashing}`、`records/iot/{remote,_index}`）同步为三模式/双通道与 `page-model` 命名。

`[实测]` 2026-12-28 最终门禁：根与 `apps/iot` 的 `cargo fmt --all -- --check`、根 `cargo clippy --workspace -- -D warnings`、`cargo clippy -p iot-core --all-targets -- -D warnings`、`cargo clippy -p iot-ui-core --features localpage --lib -- -D warnings`、`cargo clippy -p iot-app --lib --no-default-features --features host,localpage -- -D warnings`、`moon run iot:lint` / `lint-host` / `lint-smoke`、`moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features`、`moon run iot:test`（`iot-core` 166 + 10 doc、`iot-app` 795 通过）、`moon run iot:test-nopage`（207 通过）、`moon run iot:smoke-host`、`moon run iot-ui:typecheck`、`moon run iot-ui:test`（56 文件 / 503 通过）、`moon run iot-ui:build`、`moon run server-ui:typecheck`、`moon run docs:check-translation`（74 页）与 `moon run docs:build`（120 页）均通过。未测项保持历史记录所列（长录制 soak、浏览器 Camera 场景真机目视/像素比对等）。

`[实测]` 2026-12-28 镜像与烧录：`moon run iot:image` 产物 S3 应用 `5,755,552/6,291,456 B`（91.48%）、C6 应用 `3,827,520/6,291,456 B`（60.84%）。烧录前用 `espflash board-info` 只读认板：`/dev/cu.usbmodem1442301` 为 ESP32-S3 16 MB，`/dev/cu.usbmodem14201` 为 ESP32-C6 8 MB。以显式 `IOT_PORT=` 烧录：S3 走 `IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3`，C6 走 `IOT_PORT=/dev/cu.usbmodem14201 moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`；两板均报告 `Flashing has completed!` 且应用大小与镜像一致。复位后 `iot:tool -- log ... --until "this boot is healthy"` 读回无 panic：S3 为 `Normal start`、`boot page is Menu`，3.9 s 到 healthy；C6 为 `Normal start`、`boot page is Headless`，2.8 s 到 healthy；两板均为 `0 crashed boot(s) in a row`。

## 2026-12-28 远程窗口独立页与适应修正

`[测试]` “适应”同时受滚动区宽度与计算 `max-height`（整页 `min(72vh, 900px)`、卡片 `360px`，扣边框）约束，按两轴最小缩放保持自然宽高比并让舞台不超出容器，修复只按宽度缩放导致的纵向滚动/裁切。`RemoteViewport` 独立模式默认自动适应并监听 `ResizeObserver`/窗口尺寸变化；设备详情页“新窗口打开”同步 `window.open` 打开 `#/remote/<entryId>/<form>` 独立页面（不渲染 AppShell），按 4:3 画面加工具栏在当前屏幕可用区居中/夹紧，打开后 `getScreenDetails` 仅作可选摆放增强；独立窗口只保留状态、重连、分离、关闭与设置弹出面板（显示宽高、适应/恢复、触摸滚动、镜像画质/帧率），弹窗被拦截时原页显示提示与直接链接。URL 不含设备 key，仍由首条 `hello` 校验。`[测试]` 更新 `remoteClient.spec.ts`、`remoteViewport.spec.tsx`、`remotePages.spec.tsx` 覆盖 URL/hash、窗口尺寸/阻塞反馈、两轴适应、独立页自动适应与设置面板。门禁：`moon run iot-ui:typecheck`、`moon run iot-ui:test`（56 文件 / 510 通过）、`moon run iot-ui:build`、`moon run docs:check-translation`（74 页）与 `moon run docs:build`（120 页）通过；未做真机浏览器目视复测。

## 2026-12-28 C6 远程场景（scene-only）支持

`[测试]` C6 板级 feature `esp32c6-devkitc-1` 启用 `remote`（经 `remote = ["page-model"]` 拉入页面模型）并保持 `raster`/`panel`/`localpage` 关闭：manifest 暴露 `remote-scene`、`display`、`lights`，不暴露 `remote-mirror`；`/ws/mirror` 在不含 `raster` 的构建中由 `network/remote.rs` 拒绝挂载（`remote_form` 仅在 `raster` 下匹配），S3/host 全栈行为不变。页面与物理面板解耦：`DeviceState::has_screen()` 重命名为 `has_panel()`（只反映物理 `panel_present`），页面落地、启动与导航改用 `Services::PAGES`/`page-model`，无面板页面构建落在真实页面（`Input` 默认，长按从 `Input` 回 `Menu`），服务端自动恢复与仅物理屏动作仍用 `has_panel()`。场景投影的 `Layout` 是显式渲染契约：无 `raster` 时 `SnapshotRenderer` 仅在远程需求存在时通过共享 `surface::measure_into` 计算并发布与光栅绘制一致的命中几何，不分配像素缓冲；`SceneScreen` 在最后一个视图摘除时清空 baseline、generation、资源与缓存分块计数，重连请求新基线。相应更新了无面板落地/导航测试（`state/tests/pages.rs`、boot/light_lamp）、场景布局/输入与相机资源 ACK 测试（`render/snapshot.rs`、`render/screen/painter/tests.rs`）、缓存摘除/重连测试（`runtime/feature/remote/{scene,hub}.rs`）、C6 形态 manifest/状态前端测试（`deviceCardRemote.spec.tsx`、`sections.spec.ts`）及 feature 矩阵（`scripts/iot-feature-check.sh` 新增 `iot-app (page-model)` 与 `c6 page-less, remote off` 分支）。

`[实测]` 2026-12-28 最终门禁（未提交工作区）：根与 `apps/iot` 的 `cargo fmt --check`、根 `cargo clippy -- -D warnings`（仅有既有 manifest unused-dependency 警告）、`moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features`、`moon run iot:test`（`iot-app` 796 通过，0 失败）、`moon run iot:test-nopage`（212 通过）、`moon run iot:smoke-host`、`moon run iot:lint` / `lint-host` / `lint-smoke`、`moon run iot-ui:typecheck`、`moon run iot-ui:test`（56 文件 / 512 通过）、`moon run server-ui:typecheck`、`moon run docs:check-translation` 与 `moon run docs:build` 全部通过。

`[实测]` 2026-12-28 最终镜像、烧录与启动（LAN Wi-Fi 直连 HTTP，无 TLS，显式 `IOT_PORT=` 顺序操作）：`moon run iot:image` 产出 C6 应用 `5,201,680/6,291,456 B`（82.68%）、S3 应用 `5,741,344/6,291,456 B`（91.26%）。C6 以 `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`、S3 以 `moon run iot:flash-s3` 烧录，两板均报告 `Flashing has completed!` 且应用大小与镜像一致。串口读回无 panic、`0 crashed boot(s) in a row`、`Normal start`：S3 报 `boot page is Menu`，在 3.1 s 达到 `this boot is healthy`，显示栈峰值 `37,693/65,648 B`，页面服务挂载前堆空闲 `6,163,976 B`；C6 报 `boot page is Menu`，在 2.5 s 达到 `this boot is healthy`，页面服务挂载前堆空闲 `123,112 B`，挂载后 `GET /api/v1/hello` 报 `heap = 59,768 B`（探针前后均 `59,768 B`）。C6 探针读回 manifest 模块为 `system/network/display/lights/remote-scene`（无 `remote-mirror`），`/ws/mirror` WebSocket 升级失败（`opened=false, error`），`/ws/scene` 握手 `ready`（`caps=20` 即 `CAP_SCENE=4|CAP_SCENE_TILES=16`，`buttons=[Boot]`），首帧为 4 个基线分块共 `3,674 B`，`Boot` 按键输入使 `state_epoch` 从 `2` 推进到 `3` 并触发新场景帧；S3 探针读回 manifest 同时含 `remote-mirror` 与 `remote-scene`，`/ws/mirror` 握手 `ready`，`/ws/scene` 首帧为 4 个基线分块共 `3,779 B`。两板探针期间未出现 panic/重启。

## 2026-12-29 场景渲染/输入修复与最终验证

`[测试]` 场景与远程输入修复：

- **场景基线与更新**：协调器媒体唤醒此前只在 park 分支消费，活动循环中渲染器收不到首次基线需求；改为每次循环开头执行 `take_media_wake(media_wake, &mut renderers)`（回归测试 `runtime::coordinator::tests::a_media_wake_reaches_the_renderer_while_the_loop_is_not_parked`）。`SnapshotRenderer` 复用持久化 `surface::Measure`（仅在远程需求期间持有，无需求释放），通过 `visible_changed` 按当前页描述符重绘需求和页脚可见字段过滤 offer；`StatusSnapshot::footer_eq`/`footer_changed` 忽略秒级时钟（页脚只画 `HH:MM`），Server 页与 Attitude 页仅比较各自绘制字段；`frame_snapshot_into` 固定 `fps=0`、`debug=false`，滚动控件按 `Repaint::PageOrOverlay`、Input/Env 按 `Repaint::Overlay` 重绘；`report_traffic` 在 `RemoteHub::has_scene_demand()` 时抑制页脚上传/下载活动切换，避免 patch/ACK 自激循环。相机场景先发 `FrameKind::Resource` 分块再发 snapshot 基线；场景输出共享 `Arc<Vec<u8>>` 基线与 delta，以 `scene::Payload` 传递零拷贝快照块，`SceneChunk` 直接持有，`encode_delta_within` 先按 `delta_shape` 计量再分配；`MAX_PATCH_BYTES = SCENE_CHUNK_BYTES`，超限回退完整基线。`codec::encode_frame_overrides_into` 复用基线缓冲，保留至多一个 `MAX_POOLED_BASELINE_BYTES = 8 KiB` 的备用缓冲；`ws::send_frame_parts`/`send_split_parts` 不复制帧体，`network/remote.rs` 把 24 B 远程头与分块前缀合并到栈缓冲。
- **拥塞与唤醒**：所有场景视图忙时 `SceneScreen.pending` 合并待发 offer，`needs_snapshot()` 仅在有待发且存在空闲视图时成立；`Hub::ack` 触发快照请求，`network/remote.rs` 的 ACK 调用 `watch.wake_render()`；`SceneScreen` 的 `ack`/`timeout`/`replay` 返回 `Option<SceneSend>`。无头 `Ui::custom_state` 在无 canvas 时跳过 `FnPaint` 分配。
- **S3 远程按键时间戳**：输入任务此前对远程输入也使用按 `INPUT_BASE_MS = 5 ms` 递增的合成 `now_ms`；输入任务被阻塞时一次 `RemoteInputs::tick` 排空同一按键的 down/up 两个边沿会得到相同时间戳，`ButtonRecognizer` 判为 duration 0 的 Click 而非 LongPress，设备提前翻页且代际推进，后续仍持旧代际的指针输入被报 `stale`（表现为探针间歇性 stale，并非代际比较错误）。修复为 `input_task` 用真实 `embassy_time::Instant::now().as_millis()` 作为远程输入时钟，`shape_button_edge` 以 `RemoteButtonInput.at_ms` 设备接收时间喂给 `ButtonRecognizer::press/release`；新增回归测试 `runtime::feature::input::remote::tests::queued_button_edges_keep_their_receipt_time_across_one_input_tick`（1,000 ms 按下、1,900 ms 松开在同一 tick 排空仍产生 LongPress）。

`[实测]` 2026-12-29 最终门禁（未提交工作区）：根与 `apps/iot` 的 `cargo fmt --all -- --check`，根 `cargo clippy -- -D warnings`（仅有既有 manifest unused-dependency 警告），`moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features`，`moon run iot:test`（`iot-core` 166 + 10 doc，`iot-app` 800 通过，0 失败），`moon run iot:test-nopage`（217 通过），`moon run iot:lint` / `lint-host` / `lint-smoke`，`moon run iot-ui:typecheck`、`moon run iot-ui:test`（56 文件 / 512 通过）与 `moon run server-ui:typecheck` 均通过，`moon run docs:check-translation`（74 页）与 `moon run docs:build`（120 页）也通过（`iot:check-s3`/`check-host` 与前端任务命中缓存，缓存键对应本轮工作区）。

`[实测]` 2026-12-29 最新镜像、烧录与探针（LAN Wi-Fi 直连 HTTP，无 TLS，显式 `IOT_PORT=` 顺序操作）：`moon run iot:image-s3` / `iot:image-c6` 产出 S3 应用 `5,754,320/6,291,456 B`（91.46%）、C6 应用 `5,220,832/6,291,456 B`（82.98%）。烧录后串口读回均无 panic、`0 crashed boot(s) in a row`、`Normal start`、`boot page is Menu`：S3 在 3.16 s 达到 `this boot is healthy`，页面服务挂载前堆空闲 `6,163,976 B`；C6 在 2.53 s 达到 `this boot is healthy`，页面服务挂载前堆空闲 `123,116 B`。C6 探针：manifest 无 `remote-mirror`，`/ws/mirror` 打开失败（`opened=false`，不超时），`/ws/scene` `ready` `caps=20`、`buttons=[Boot]`；3 轮导航生成从 `2:2` 推进到 `8:9`，`frames=612 baselineChunks=44 patch=568 resource=0 errors=0`，detach 后 closed 且 idle 帧数不再增长（612），挂载后首次探针堆 `59,772 → 56,268 B`。S3 探针：manifest 同时含 `remote-mirror`/`remote-scene`，`/ws/mirror` 打开成功，`/ws/scene` `ready` `caps=20`；3 轮导航生成 `71:79 → 77:86`，`frames=467 baselineChunks=40 patch=427 resource=0 errors=0`，detach 后 closed 且 idle 帧数不变（467），堆 `5,428,648 → 5,428,896 B`；修复后连续 6 轮诊断探针（含 home 长按/翻页/点击）均 `errors=0`（`frames=272–386`，`baseline=36–52`，`patch=186–296`，`resource=0–118`），不再把长按折成 Click 或触发 `stale`。

## 2026-12-29 C6 并发 HTTPS 场景与最终验证

`[测试]` C6 场景并发修复：

- **监听与堆缓冲**：`STA_PAGE_SOCKETS` 升到 4 并加编译期下界断言；混合 HTTP+HTTPS 非跳转池按监听协议拆成 2 条 HTTPS + 2 条 HTTP，`PageBuffers::station(web)` 按 `Site::buffer` 分配异构缓冲（C6 HTTPS 4,096/6,144 B，HTTP 1,460/1,460 B；S3 仍 16 条统一 12/24 KiB），单测 `a_mixed_station_pool_splits_evenly_and_keeps_two_listeners_per_protocol` 钉住拆分。C6 TLS 出站片段/入站与明文记录降至 2 KiB / `2,304 B`，控制 WS RX 降至 `2,048 B`（`limits.rs` 编译期断言）；每连接 `serve_connection` 先 `Box::pin`，控制/场景/视频升级前释放请求缓冲；`ws::serve` 的 `voice::Packet` 仅在 `WANT_MIC` 时按需 `Box` 分配。`network/remote.rs` 拒绝无 `raster` 的 `/ws/mirror` 时先回 JSON `err` 再发 1002/1008 close，`remote_off.rs` 同步。
- **前端通道**：`useRemoteChannel` 用 0 ms 定时器延迟首个 socket，避免 React StrictMode setup-cleanup-setup 同步重复开连接；建立前失败最多重试 2 次（200/400 ms）；已收到协议 `err`/`bad-message`/`bad-frame` 后不再被 `onerror`/`onclose` 覆盖成 `connection-error`，`detach()` 后不重连。`tests/remoteChannel.spec.ts` 覆盖 StrictMode 单连接、协议错误保留与失败重试，该文件 11 通过。

`[实测]` 2026-12-29 最终门禁与镜像（未提交工作区）：根与 `apps/iot` 的 `cargo fmt --all -- --check`、根 `cargo clippy -- -D warnings`、`moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features`、`moon run iot:test`（`iot-core` 166 + doc 10、`iot-app` 800 通过，0 失败）、`moon run iot:test-nopage`（217 通过）、`moon run iot:lint` / `lint-host` / `lint-smoke`、`moon run iot:smoke-host`、`moon run iot-ui:typecheck`、`moon run iot-ui:test`（56 文件 / 515 通过）、`moon run server-ui:typecheck` 均通过；`moon run docs:check-translation`（74 页）与 `moon run docs:build`（120 页）通过。`moon run iot:image` 产出 C6 应用 `5,227,792/6,291,456 B`（83.09%）与 S3 应用 `5,751,904/6,291,456 B`（91.42%）。均以显式 `IOT_PORT=` 烧录并读回无 panic：C6 为 `boot page is Menu`，1.310 s 落地、2.536 s `this boot is healthy`，页面服务挂载前堆 `122,764 B`；S3 为 `CoreUsbUart`、`0 crashed boot(s) in a row`、`Normal start`、`boot page is Menu`，1.860 s 落地、3.158 s healthy，页面服务挂载前堆 `6,163,976 B`。

`[实测]` C6 并发控制与场景（release 镜像，混合 HTTP+HTTPS 非跳转）：修复前两条 HTTPS 会话后只剩约 14 KiB，再发一个 HTTP 健康请求就 `memory allocation of 6960 bytes failed` 复位。修复后 HTTPS 并发探针：空闲 `/api/v1/hello` 堆 `81,128 B`；控制就绪 `60,828 B`；场景 `ready` `caps=20`，健康查询 `heapFree=24,408 B / heapMin=13,192 B`；首帧 `frames=5 baseline=4 patch=1 bytes=3,987 errors=0 gen=2:2`；并发健康查询 `heapFree=heapMin=9,192 B`、`wsSessions=2`、`crashedBoots=0`、`page=menu`；`detach` 关闭码 `1000`，场景关闭后堆 `59,172 B`，两路关闭后 `78,824 B`、`wsSessions=0`，串口无 panic/复位。HTTP 并发探针：`/ws/mirror` `opened=false timeout=false`；控制+场景 `frames=4 baseline=4 patch=0 bytes=3,770 errors=0`，detach 后关闭，两路关闭后堆 `80,168 B`、`wsSessions=0`、无 panic（两条 HTTP 监听都被会话占用时第三个 HTTP 健康查询等待，不断会话不重启）。Playwright 无头 Chromium 经 Vite 页面、隔离本地存储与合成设备条目在 HTTP 和 HTTPS 下均 `live=true error=false alerts=[] badges=["Live"] canvas=320×240`，网络事件含 `/ws` 控制与 `/ws/scene`，无 console error、无重连、无 panic（自签设备证书仅在测试启动参数中放行）。明文 HTTP 单连接资源抓取在 1,460 B socket 缓冲下仍可用，数值与 RTT 语境见 `https-ws.md` 同一日期小节。

`[实测]` S3 最终镜像同型探针：`/ws/mirror` 打开成功，`/ws/scene` `ready` `caps=20`；初始堆 `5,557,148 B`，控制就绪 `5,374,000 B`，场景就绪 `5,368,604 B`；首帧 `frames=7 baseline=4 patch=3 bytes=4,310 errors=0 gen=2:2`；并发阶段 `frames=11 baseline=4 patch=7 bytes=5,006 heap=5,364,584`、`wsSessions=2`；detach 后关闭，两路关闭后堆 `5,424,796 B`、`wsSessions=0`，串口无 panic。

## 2026-12-29 C6 场景输入、FPS 与按住手势修复

`[测试]` C6 场景与输入修复：

- **场景 debug 与 FPS**：无 `raster` 的 `SnapshotRenderer` 测量与场景快照统一使用有效 `debug=true`，INPUT 页正文与调试页脚因此可见；场景 FPS 以实际 offer 节奏在 500 ms 窗口内经 `windowed_rate` 计算，活跃窗口期间返回 `Drive::TimeDriven` 定时步进发布，空闲归零后停车，摘除需求时清零；`visible_changed` 与 `Repaint::Page`/`PageOrOverlay` 改用 `PageSnapshot::draws_eq(page, ...)`，仅比较当前页实际绘制的记录与 `scroll`，未显示页面的易变记录不再触发 patch 或抬高 FPS。回归测试：`render::snapshot::tests::scene_only_input_page_measures_and_publishes_the_debug_overlay`、`scene_only_fps_tracks_snapshot_updates_and_settles_to_zero`、`scene_only_fresh_demand_starts_at_zero_fps`、`scene_only_ignores_volatile_records_of_pages_not_drawn`。
- **滑块上的纵向滚动**：`ScrollPage::on_target` 仅在 `scroll.tracked(id)` 确实接管该手指拖动时抑制页面 Drag；滑动条（`slide`）与未被接管的拖动继续到达页面控件。回归测试：`services::lighting::tests::a_scroll_started_on_a_slider_scrolls_without_moving_it`、`a_drag_through_the_scroll_host_moves_the_period_slider`、`a_scroll_started_on_a_pattern_cell_does_not_pick_that_pattern`。
- **按住跨状态 epoch 与结构失效**：`LightingIntent::Press`/`LetGo` 是本地握持手势，不推进 `state_epoch`、不递增动作计数，`Slide`/`Tap`/`Configure` 仍为动作（`shared::intent::tests::lighting_grip_gestures_are_not_actions`，动作计数测试更新为 13）。`RemoteArbiter` 仅在结构性 generation（`screen_id`/`topology_gen`/`viewport_gen`/`layout_gen`）变化时释放按住触点/按键；已按住的远程指针/按键可用按下时的旧 `state_epoch` 完成后续 move/up，新 Down 仍要求当前 `state_epoch`。Hub 按视图记录按住 id，并在该视图结构 generation 变化、移除或会话接管时清除/取消。回归测试：`drivers::input::remote::tests::state_epoch_keeps_held_contacts_but_not_new_ones`、`runtime::feature::remote::hub::tests::held_pointer_and_button_survive_state_epoch_but_not_layout_changes`、`shared_controller_lease_transfers_and_cancels_the_previous_held_contact`。

`[实测]` 2026-12-29 最终镜像与探针（release 镜像，LAN Wi-Fi 直连 HTTP、无 TLS，显式 `IOT_PORT=` 烧录）：`moon run iot:image-c6` 产出 C6 应用 `5,232,240/6,291,456 B`（83.16%），`moon run iot:image-s3` 产出 S3 应用 `5,746,336/6,291,456 B`（91.34%）。C6 烧录并读回 `boot page is Menu`、`this boot is healthy`、`crashedBoots=0`；S3 读回 `CoreUsbUart`、`0 crashed boot(s) in a row`、`Normal start`、`boot page is Menu`、`this boot is healthy`（3.152 s）。C6 聚焦探针连续两次通过：INPUT 场景基线 `page=1 debug=true fps=0`、`320×240`、约 3,657–3,668 B；空闲菜单基线 `fps=0`；LIGHTING `fps=0`；从 Period 滑块开始的纵向滚动前后 `period=3000`；重置后从 x=60→270 横向拖动 Period 滑块得到 `period=5000`；按住 Period 滑块期间以 `glow` 动作推进 `state_epoch`（12→13 / 26→27，`layout_gen`/`topology_gen`/`viewport_gen` 不变），用按下时旧 epoch 发送 move/up 仍生效得到 `period=545`；随后用旧 epoch 发送新 Down 仅收到 `stale`（无其它错误）；摘除后堆从 81,112 / 77,896 B 回到 77,896 B，会话 `heapMin=36,160–36,196 B`，`errors=0`，无 panic。S3 本轮只验证镜像、烧录与启动，未重跑同型 scene 探针；共享输入/滚动逻辑由 host 单测与 C6 探针覆盖。

`[实测]` 2026-12-29 本轮最终门禁（未提交工作区）：根与 `apps/iot` 的 `cargo fmt --all -- --check`、`moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features`、`moon run iot:test`（`iot-core` 166 + 10 doc、`iot-app` 802 通过，0 失败）、`moon run iot:test-nopage`（222 通过）、`moon run iot:lint` / `lint-host` / `lint-smoke`、`cargo test -p iot-ui-core --lib --features localpage`（1005 通过）、`moon run docs:check-translation`（74 页）与 `moon run docs:build`（120 页）全部通过。

## 2026-12-29 页脚帧率来源与场景帧版本 4

`[测试]` 场景快照与增量统一改为 `fps_source=Remote`，VSF1/VSD1 版本由 3 升至 4，在 `fps` 后编码一字节 `fps_source`（0=Panel、1=Remote），解码拒绝未知值与非旧版本；`FrameOverrides`/`apply_overrides` 同步支持，`SnapshotRenderer` 的 `visible_changed` 比较 `fps_source`，debug 覆盖与页脚来源变化均参与 patch/重绘判定。`codec::tests::paint_overrides_round_trip_and_old_versions_are_rejected`、`render::snapshot::tests::scene_only_input_page_measures_and_publishes_the_debug_overlay` 及 `scene_only_fps_tracks_snapshot_updates_and_settles_to_zero` 覆盖；`cargo test -p iot-ui-core` 680 通过、host `iot-app` 818 通过，`moon run iot:check-s3`/`check-c6`/`check-host` 通过。未烧录，未验证旧监听端在线兼容（版本 4 明确拒绝旧帧）。
