+++
title = "远程屏实现与测量记录"
weight = 84
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 远程屏实现与测量记录

远程屏四形态、动态 viewport/多屏模型、同屏多视图共享与 Host 测量的当前证据。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有可复现的测量并附语境，**`[据称]`** 未复现、仅留痕。

## 四形态与隔离边界

- 形态 1 保持现有 `/ws`、`WebState`、`Service::apply` 与旧页面状态机不动。
- 形态 2/3/4 各自为独立 feature：`remote-mirror` / `RemoteMirrorPage` / `/ws/mirror`，`remote-semantic` / `RemoteSemanticPage` / `/ws/semantic`，`remote-scene` / `RemoteScenePage` / `/ws/scene`。三者各有自己的页面、通道、会话、版本字段、ACK/队列与指针状态，不经过共享的 `RemotePage` 模式开关，也不读 `WebState` 的页面私有字段。
- 设备侧权威模型在 `iot-core::ui::topology`、`ui::scene`、`ui::semantic` 与 `drivers::capture` / `drivers::input::remote`；运行时组合在 `crates/app/src/runtime/feature/remote/`，路由在 `web/route` 的独立 lane 上。C6 不启用这些远程 feature；未新增 `LightPage`/`LocalPage` 远程页，物理屏默认 `320×240` 不变，虚拟屏不固定 4:3。
- 同屏多视图共享**会话级单 controller lease**（`Hub::controller_lease`）：合法 generation 的最新指针、焦点或 IME 视图取得 lease，另一视图接管时取消前一持有者按住的远程触点；视图 detach 或屏移除会清理失效持有者。物理输入仍优先并抢占远程按住。按屏独立 lease、独立 per-screen 页面栈、跨屏 span/wall、自动窗口摆放与混合语义控制树按 v1 范围延后，仅在 seam/协议字段预留。
- 远程通道认证与形态 1 同型但在各新通道内完成：浏览器直连 `/ws/mirror`、`/ws/semantic` 或 `/ws/scene`，首条 `hello` 带 `screen_id`/`key`/`caps`，设备以当前 `watch.key()` 校验后在 `ready` 返回权威 generations、协商 `caps` 与 `session`。设备 key 不入 URL；`POST /api/v1/screen/ticket` 路由、ticket 存储与 query ticket 均已移除，不添加 CORS。

## 验证覆盖与门禁

`[测试]` IoT Rust 新增/覆盖的关键用例包括：

- `iot-core`：拓扑增删/重排、物理屏拒绝 resize、generation 递增；`FrameDamage` 与 `capture::wanted` 按屏需求；`RemoteArbiter` 的远程触点偏移、物理抢占、generation 失效、旧输入丢弃和单视图 detach；scene 稳定节点 ID、增量 diff、资源哈希去重、wire patch 往返；语义快照编解码。
- `iot-app`：`wire` 握手（key/screen/caps 与缺 key 拒绝）/能力交集/单在途窗口；`hub` 的 stale generation 拒绝、镜像编码一次扇出、独立 ACK 窗口、队列上界、编码失败回退、无需求零编码、场景/语义基线、共享 lease 转移与取消、拓扑变化清理屏状态；`mirror` 关键帧/RAW patch/超时/无视图停捕；`scene` 分块、ACK 重传、resize 全量重建、资源缓存淘汰、bitmap 回退与迟滞；`semantic` 快照往返、焦点/IME、旧 generation 拒绝、重连基线；相机页远程投影捕获/快照（`render::screen::painter` 测试覆盖 `paint_camera`）；`DeviceManager::apply_business` 不因 worker 报告推进 `state_epoch`（仅动作/翻页推进）；`SceneScreen` 在仅 `state_epoch` 变化且 scene diff 为空时重发基线（`an_epoch_change_without_a_scene_delta_resends_a_baseline`）。
- `web/route`：`POST /api/v1/screen/ticket` 已移除（无 key 为 401、带合法 key 为 404），manifest 的远程模块 `actions` 为空（不再提供 ticket 动作）。
- `remote::simulation` 的五个可运行脚本由 `host-smoke` 启动时调用（`run_host_simulations`）：场景分块/缓存/resize/能力协商、重页回退与迟滞、镜像 ACK/重传/失败/无需求停捕、语义 focus/IME/hit/重连/抢占、拓扑移除屏 detach；同一组脚本还作为 `#[test]` 单独运行。
- 前端 `iot-ui`：`remoteProtocol`、`remoteChannel`、`remoteClient`、`remotePages` 覆盖四形态协议编解码、key `hello`/窗口 URL、RAW patch/JPEG/语义/场景解码与页面交互；`remoteChannel` 测试确认连接不发 HTTP `fetch`、直连 `/ws/<form>` 并在 `hello` 带 key，`ready` 后使用设备返回的 generations。`moon run iot-ui:typecheck`、`moon run iot-ui:test`、`moon run server-ui:typecheck`、`moon run server-ui:test` 均通过，无遗留 `console.log`。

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

## 最终门禁、镜像与烧录

`[实测]` 2026-12-25 最终门禁：`cargo fmt --check`（根与 `apps/iot`）、根 `cargo clippy --workspace -- -D warnings`、`moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `lint-host` / `lint-smoke` 通过；`moon run --force iot:smoke-host` 实跑并调用五组 remote 仿真；直接运行的测试结果：`iot-core` 713 + 10 通过，`iot-app` `host,localpage` 1245 通过，`host`（无 page）350 通过；`server-ui:typecheck` 与 `server-ui:test`（1 通过）、`iot-ui:typecheck` 与 `iot-ui:test`（54 文件 / 478 通过）通过；`moon run docs:check-translation` 74 页通过、`moon run docs:build` 120 页通过；改动源文件中无遗留 `console.log`。

`[实测]` `moon run iot:image`：S3 应用 `5,302,192/6,291,456 B`（84.28%），C6 应用 `3,394,112/6,291,456 B`（53.95%）。先以 `espflash board-info` 只读芯片/Flash 大小认板，再以显式 `IOT_PORT` 烧录：S3 走 `moon run iot:flash-s3`，C6 走 `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`；两板均报告 `Flashing has completed!`，应用大小与镜像一致。烧录后串口复位读回均无 panic：S3 为 `[IOT] boot page is Menu`、`[WATCHDOG] ... this boot is healthy`，页面服务挂载前 `6,176,948 B` 堆空闲，显示栈峰值 `22,992/64,176 B`、core 1 栈峰值 `3,004/8,192 B`；C6 为 `[BOOT] reset reason Some(CoreUsbUart) (6); 0 crashed boot(s) in a row; Normal start`、`Headless`、`160 MHz`、`[WATCHDOG] ... this boot is healthy`，页面服务挂载前 `148,964 B` 堆空闲。两块板均关联网络并走到页面服务挂载；该堆读数是启动时读数，运行期浏览器负载下 S3 `heapMin` 见上节。

## 无屏 S3 路径与未完成项

- `[实测]` `moon run iot:check-s3` 以产品 feature `lckfb-szpi-esp32s3`（含 `remote-mirror`、`remote-semantic`、`remote-scene` 与 `localpage`）编译通过，确认 scene/语义/镜像协议与运行时模块在 S3 目标可编译；`moon run iot:check-c6` 确认 C6 不启用远程 feature 的路径仍编译通过。Host 仿真不依赖物理屏幕或浏览器，`host-smoke` 已实际执行五组脚本。S3/C6 烧录与开机读回结果见上节。
- `[实测]` 无屏 S3 路径与 scene 后端/协议已在最终镜像验证：S3 启动到页面服务挂载前 `6,176,948 B` 堆空闲，显示栈峰值 `22,992/64,176 B`、core 1 `3,004/8,192 B`；运行期浏览器负载下 `heapMin` `3,801,796 B`、`crashedBoots` 0；host 24 页、S3 8 个代表页与浏览器 23 页的构建/编码/渲染/输入数据见上。未测项：TLS（本机 HTTP/WS 直连）、浏览器渲染与设备帧的像素级对比、S3 全 24 页逐页采集（S3 为 8 个代表页，浏览器覆盖 23 页）。这些保留为后续证据，不阻塞 v1 的编译、运行路径与协议验证。
- 延后项（未在 v1 实现）：独立 per-screen 页面栈、跨虚拟屏 span/wall、每屏独立 controller lease 与更细权限、Window Management API 自动摆放、可选混合语义控制树。它们仅保留协议/模型 seam，具体范围见开发文档 `docs/content/development/iot/remote.md` 的 v1 与延后说明。
