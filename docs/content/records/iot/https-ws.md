+++
title = "HTTPS、WebSocket 与实时媒体记录"
weight = 68
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# HTTPS、WebSocket 与实时媒体记录

控制台现在同时承载页面、设备状态和双向音视频：443 上的 TLS，`/ws` 上的状态与语音，以及 `/ws/video` 上的相机——两条 WebSocket，各自一条连接。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 为什么必须是 `https://vanling.local`

`getUserMedia` 只在 **secure context** 里存在。`http://192.168.x.x` 不是，`http://localhost` 是，但设备不在 localhost 上；因此站点必须走 HTTPS，而不能只把 WebSocket 升级成 `wss`。

HTTPS 只解决 scheme，浏览器还要验证 **URL 的主机名与证书 SAN 一致**。站点的地址由 DHCP 决定，构建期不可能写死；叶证书每次开机把**当前地址**写进 SAN，同时保留 `vanling.local`，固件再跑一个只回答 `vanling.local A` 的 mDNS 响应器。所以 `https://<ip>` 与 `https://vanling.local` 都能直接打开。

- 配网 AP 仍是纯 HTTP（`http://192.168.4.1`）：它只负责把凭据交出去，不需要媒体，也就没有 secure context 的问题。
- 不装 CA 时相当于自签，浏览器给一次可继续的警告；装锚后无警告，页面保持 secure context。锚可从 `http://<ip>/ca.der` 下载（开启 HTTP 时，跳转模式下明文返回 `/ca.der` 也保留）；80 端口关闭时只能预装锚或从 `https://<ip>/ca.der` 获取。
- 手机与桌面的警告文案和点击路径没有逐项记录。`[据称]`

## 证书与密钥

设备自己签：首启（`creds` 记录里没有 CA 标量）生成 P-256 CA，私钥 32 B 存进 `creds`（单版本 1）；叶密钥每次开机重新生成、不落盘；两者都在片上用 `p256` 做 ECDSA-SHA256。仓库里的 `apps/iot/crates/app/certs/` 和 `include_bytes!` 已经删除。

- CA 与叶证书的有效期都固定为 2026-01-01 到 2036-01-01。服务器只签名，不验证自己的链；`TimeProvider` 固定为 2026-01-01。固定时钟只让会话恢复的 `freshness` 判假（那是 0-RTT 的门槛，0-RTT 关着），恢复本身照常。
- 叶密钥同样是 P-256。`[实测]` 试过 Ed25519 叶子（CA 仍 P-256）：Chrome headless 与只报 `ECDSA+SHA256` 的 openssl 都进不了握手（设备日志 `PeerIncompatible(NoSignatureSchemesInCommon)`），浏览器的 `signature_algorithms` 里没有 `ed25519`。P-256 签名比 Ed25519 贵约 70 ms（ClientHello 一趟 196–203 ms 对 129 ms），但断浏览器换不值；`ed25519-dalek` 依赖已删。证书显示 `EC (prime256v1)`，仍由 P-256 CA 签出。
- 叶证书 SAN：`vanling.local`、当前 DHCP 地址、`192.168.4.1`、`127.0.0.1`，再加页面上最多 4 个自定义域名（`creds` 里 48 B/个，DNS 字符校验）。
- 地址变了（换网、续租）就按同一 CA 重签叶证书，已安装的锚继续有效。`LinkWatch` 缓存 `ServerConfig`，地址或名字变化时重建。
- 锚的 DER 只在内存里拼接；`http://<ip>/ca.der` 与 `https://<ip>/ca.der` 从同一份字节发出。配网页显示 SHA-256 指纹，支持改名字和重新生成 CA（旧锚立即失效）。
- **CA 私钥明文存在 flash 的 `creds` 记录里**：能读 flash 的人可以冒充这台设备，但拿不到别的设备。局域网控制台可接受，产品化要换安全元件或加密存储。
- `rustls-rustcrypto` 的 README 明确写着 **“USE THIS AT YOUR OWN RISK! DO NOT USE THIS IN PRODUCTION”**：只实现了部分套件，rustls 与 RustCrypto 都没有 FIPS 认证。这里选它是因为纯 Rust、无 C 工具链，能在 xtensa 上直接编译。

依赖面：`rustls 0.23` 关默认特性，开 `custom-provider`、`hashbrown`；provider 用 `rustls-rustcrypto`。`getrandom` 走自定义后端，`main.rs` 导出的 `__getrandom_v03_custom` 直接读芯片 RNG；`xtensa-esp32s3` 的 rustflags 带 `--cfg getrandom_backend="custom"`，否则链接不到熵源。`p256` 与 `sha2` 本来就在 `rustls-rustcrypto` 的依赖树里，这里只是直接命名。

## TLS 只用 unbuffered API

`tls.rs` 把 `embassy_net::TcpSocket` 包成 `TlsStream`，每次读写都自己驱动状态机：

- `process_tls_records` 返回的 `discard` 必须在**下一次调用前**从 `incoming` 前端移走；这条不做，记录会被反复解析。
- `EncodeTlsData` 编码出的字节要 `flush`，`TransmitTlsData` 之后必须 `done()`，否则握手停在原地。
- 写方向先 `WriteTraffic::encrypt(fragment, room)`，密文长度由它返回；这里按 `MAX_FRAGMENT = 16 KiB` 切，服务端配置的 `max_fragment_size` 同值。16 KiB 是 TLS 记录的上限，也是一条记录装进 `OUT_BYTES = 16 KiB + 512 B` 后只 flush 一次的依据。
- 三块缓冲区都是堆 `Vec`：`IN_BYTES` 与 `PLAIN_BYTES` 是 **16 KiB + 256 B**，`OUT_BYTES` 16 KiB + 512 B。入站开到 16 KiB 是实测出来的：浏览器会把多条 WebSocket 消息合进一条 TLS 记录连续发，3 KiB 的 `incoming` 在音频+视频同时开时溢出，会话当场断开。`fill()` 发现 `incoming` 满了就报 `Oversize`，不静默截断。
- `read` 在 `Idle` 时阻塞读 socket；返回 `Ok(0)` 表示对端关闭。`write` 返回 `bytes.len()`，调用方沿用 HTTP 写入的“全写成功”约定。

## 吞吐与并发

- 站态开 16 条页面 socket（`STA_PAGE_SOCKETS`，S3 专属；C6 的堆放不下 16 条，16 条会让它在挂载页面服务器时 `memory allocation of 5840 bytes failed` 反复重启），RX 12 KiB、TX 24 KiB，一条 TLS 记录不再被 4 KiB 缓冲截断；socket 缓冲全部堆分配，不占主栈的静态池。C6 的 socket 与记录缓冲另有一套更小的数值，见下节。
- `set_nagle_enabled(false)`：答案按加密速度直接发出，不等一个满段。
- 握手与首请求分开计时：握手 10 s，首请求 3 s。第一次读同时驱动 TLS 握手，所以只有它用长预算。
- STA 的端口按 `creds` 持久化的 `WebConfig` 分派，最多两个服务：HTTP+HTTPS+跳转时 443 跑完整页面、80 只做轻量跳转器（`GET /ca.der` 回明文 DER，其余 301 到 `https://<host><path>`，`Host` 优先、缺失回落到当前 IPv4）；HTTP+HTTPS 且不跳转时两端口都跑完整页面；仅 HTTP 时只有 80 页面；仅 HTTPS 时只有 443 页面、80 不监听。无 TLS 构建强制 HTTP-only（`effective_web()`）。配网 AP 仍是纯 HTTP，不走这套监听。
- S3 的 `PRODUCT_HEAP_BYTES` 从 512 KiB 提到 6 MiB（8 MiB PSRAM 的余量留给媒体）；16 条全忙约 1.4 MiB。
- **收尾的排空预算必须盖住一次重传**：TCP 只保证字节流按序到达，而 TLS 记录要整条才能解密，所以一条 16 KiB 记录被丢掉一个段时，对端在补齐前拿到的明文是零。smoltcp 的 RTO 从 1 s 起、丢一次翻倍，`settle` 原先给 1 s 就 `abort`，正好卡在重传之前：`[实测]` CSS 16,845 B 的答案写入只用 38 ms，收尾时 `send_queue` 停在 5,633 B 一动不动，1 s 到点复位，客户端 15 s 后收到 0 字节。现在给 10 s，复位前把残余字节数打进 debug 日志。
- 站态的 TX 缓冲 24 KiB 只是**应用侧**的上限；真正一次能压给电台的帧数由 `esp-radio` 的 `TX_QUEUE` 与驱动的内部堆决定。这块板给电台 48 KiB 内部堆（15.5 KiB `dram_seg` + 32 KiB 收回的 dcache），6 个动态 RX 缓冲之后实测还剩 14.3 KiB（`driver heap 14300 B of 48640 B left after init`）。`TX_QUEUE` 仍是 4：rc.0 的 `WIFI_TX_RETRY`（默认开，`.cargo/config.toml` 钉住）把被拒的帧留在队列里等下次轮询，不再像 beta.1 那样交出去就消失。`MAX_BURST_SIZE` 由 3 调到 4，等于 4 个动态 RX 缓冲：只改下行一次取多少，不多占堆，也不动 TX 队列。`[实测，beta.1 时代]` CSS 的 12 帧突发约有 11 KiB 被 ACK、其余靠重传补上，说明瓶颈在丢包，不在「突发过大」。
- `[实测，2026-12-13]` 改完排空预算后同一条 CSS 在 S3 上 6.7–11 s 完整到达（此前 0 字节后复位），190 KB 的 JS 31 s（≈6 kB/s）；同一时刻这条链路 ping 0 % 丢包但 RTT 24–738 ms。**同一份资源在 C6 上只要 0.125 s**（190 KB 的 JS 0.83 s，≈230 kB/s），两颗板连同一个 AP、同为 channel 11、RSSI −52…−61，所以 S3 上剩下的慢是这块板子的射频，不是这条写入或收尾路径。
- `[实测，2026-12-14]` **rc.0 + `codegen-units = 16` 的产品镜像**把这条路径跑到了头：握手 1.42 s（P-256 + `rustls-rustcrypto`，S3 上占掉整条请求的一半），190,004 B（gzip）的 JS 整条 2.57 s，扣掉握手约 160 kB/s；同一条连接上的下一个请求（CSS 16,845 B）78 ms，≈216 kB/s。落盘解压后 631,704 B，与 `apps/iot-ui/dist` 里的文件逐字节一致（TLS + gzip + 分块都没坏）。同一次开机：`/` 200（**必须带 `Accept-Encoding: gzip`，否则 406**——固件只带 gzip 的那一份）、`/ca.der` 200 341 B、80 端口 301 到 `https://192.168.1.136/`。C6 档不带 `tls`（`esp32c6-devkitc-1` 只有 `wifi`），所以它只有 80 端口的明文页：`/` 200（同样只带 gzip 的那份），`/ca.der` 没有这条路由、落到 SPA（开机 1.2 s 起页面、5.7 s 拿到地址）。那之后它已经带上 `tls`，见下面的 C6 产品档。

## WebSocket 会话

握手由 `ws.rs` 自己完成：`Sec-WebSocket-Accept = base64(SHA-1(key + GUID))`，`sha1` 是为此新增的唯一哈希依赖，base64 约 20 行手写，避免再引一个 crate。客户端收到的第一条文本必须是 `{"t":"hello","key":"<本次开机的 key>"}`，5 秒内不通过就 `1008` 关闭；通过后回 `{"t":"ready"}`。`/ws` 与 `/ws/video` 各自握手、各自认证；`/ws` 只收 `hello/state/sub/op/media(音频)/speaker/describe/manifest`，`/ws/video` 只收 `hello/media(相机)`，别的 `t` 回 `err not this lane`。

服务端消息：

| 消息 | 语义 |
| --- | --- |
| `state` | 完整状态：page/link/roles/backed/lights/backlight/glow/audio/playback/volume/muted/dropped/health/input/motion（含 `tilt`）/level |
| `diff` | 顶层 `d` 只带变化且被订阅的顶层字段；空 diff 不发；客户端可浅合并进上一份 state |
| `sub` | `{"t":"sub","fields":"link,health"}` 设订阅；**字段名列表**（逗号或空格分隔，不是数字位掩码），未知名字忽略；全空/全未知返回 `err`；设置后下一次发全量 `state` |
| `describe` | `{"t":"describe","id"}` → 设备身份 `{name,mac,setup,fw,chip,heap,heapTotal}` 加 `manifest`（见下节） |
| `manifest` | `{"t":"manifest","id"}` 只回 `manifest`，不带 `device` |
| `op` | 复用 HTTP 的动作分派：`{"t":"op","op":"light",...}` |
| `media` | `/ws`：`{"t":"media","audio":bool,"volume":0..100}`，两字段独立、只处理出现的字段（只发 `volume` 不动麦克风需求）；`/ws/video`：`{"t":"media","video":bool,"remote":bool,"videoTier":"low"\|"medium"\|"high"\|"unlimited","remoteTier":"low"\|"medium"\|"high"\|"unlimited","cameraWidth":W,"cameraHeight":H,"cameraQuality":30..100,"cameraFormat":"color"\|"gray"}`，相机四字段与两个档位字段可选、只处理出现的字段，未知档位 ID 忽略，几何必须是 `160×120`/`256×192`/`320×240` 之一（非法几何忽略），质量夹到 30..100，`video` lane 释放时相机设置复位为 `320×240`/80/`color` |
| `ack` / `err` | 带客户端给的 `id`（有则回） |

- 状态在 25 ms 的 tick 上比较；只有变化才发送。首次 `state` 与 `sub` 后都会重发全量，避免客户端拿旧缓存做 diff 合并。控制 tick 先搬麦克风包再比较状态，`diff` 最小间隔 100 ms（`DIFF_INTERVAL`）；一次 tick 的音频 burst 最多占 20 ms（`AUDIO_BURST_BUDGET`）、单帧写入超时 250 ms（`AUDIO_WRITE_BUDGET`），超时丢掉剩余包，避免抖动链路上音频长期饿死状态与读取。
- `sub` 只过滤 `diff`：`full_message` 忽略掩码始终写全字段，`diff_message` 只输出掩码命中的顶层字段到 `"d":{...}`。`sub` 会设 `pager.mask = fields_mask(fields)` 并把 `pager.last = None`，所以下一条必是全量。空 diff 不发。控制台按视图订阅（多标签页取请求字段的并集，页面卸载恢复全量），每份 `diff.d` 浅合并到当前状态；`sub` 仍是协议能力，无订阅时等价于 `FIELD_ALL`。
- 一条消息整帧只做一次 `Stream::write`：`frame_in_place` 把帧头写在正文前；小控制帧栈上合并，状态与音频复用带 `FRAME_HEAD` 的堆缓冲，视频帧在缓冲前留 4 B。只有超长控制帧（如大 ping 回显）退回两次写；一条 TLS 记录只装一条消息，头和体不再各占一条记录。
- 写结果分 `Sent / TimedOut / Lost`：`diff` 超时不推进 `last`，100 ms 后重算重发；音频超时丢掉当前 burst 剩余包，不断会话；I/O 错误断开。
- 会话不受 `ANSWER_BUDGET`（30 s）约束：那是 HTTP 写入和扫描流的上限，长连接只受写超时与 socket 错误约束。
- 连接结束（任何路径）只释放本 lane 占的位：`/ws` 还 `WANT_MIC`，`/ws/video` 还 `WANT_VIDEO | WANT_REMOTE`；关闭相机 lane 时给相机帧补一次 `delivered()`，下一场会话才不会继承上一场留下的“未送达”。UI 断线时也会停麦、停摄像头并复位开关。
- 帧解析拒绝分片、未掩码和超长帧；`ping` 原样回 `pong`；正常关闭回 `1000`。
- **写循环按“有没有进展”计数，不按尝试次数**：摄像头一帧约 20 KB，要分两条 TLS 记录；加密下一条之前 rustls 会先把对端已经到达的记录交出来（`ReadTraffic`），这些交接同样是进展。早先按固定 4 次重试判定 `Busy`，视频一开就把会话踢掉（串口 `[TLS] the write stayed blocked ... state read`）。现在把“读出了字节 / 产生了记录”都算进展，只有连续 8 次毫无进展才断开；一帧写入超过 `WRITE_BUDGET`（2 s）记为 `TimedOut`：视频 lane 视为对端不读直接断开，控制 lane 的 `diff` 不推进 `last`、音频丢本 burst，I/O 错误仍断会话，否则同一个任务上的 HTTP 会跟着卡死。`[实测]` 修复后同一场景会话不再中断。

## 模块 manifest（`describe` / `manifest`）

控制台不按产品名硬编码页面：`/ws` 认证后发 `{"t":"describe","id":N}`，设备用同一份身份信息（与 `/api/v1/hello` 一致的 `name`/`mac`/`setup`/`fw`/`chip`/`heap`/`heapTotal`）加编译期 manifest 作答；`{"t":"manifest","id":N}` 只回 manifest。manifest 的 `api` 是语义标识 `"/api/v1/manifest"`（**不是 HTTP 路由**），`version: 1`，`modules[]` 每项为 `{type,instance:0,version:"1.0",fields,groups,actions[,assets]}`，由 `WebState.roles`/`backed` 与板卡 feature 生成：`system`、`network`、`display`、`lights`、`motion`、`audio`、`playback`、`camera`（`system` 带 `assets:["/ca.der"]`，`camera` 带 `assets:["/ws/video"]`）。其中 `display` 只在 `roles` 含屏幕角色（1）时发出（`fields=["page","roles","display","backlight","glow"]`、`actions=["page","display","lighting","glow"]`），`lights` 只在含灯角色（2）时发出（`fields=["roles","lights"]`、`actions=["light","lamp"]`）；状态尚未发布（`state: None`）时没有真实角色，`network` 按 `cfg!(feature="wifi")` 回退，但不再由 `page-model` 补出 `display`/`lights`。运行期硬件探测热插拔不在本轮。

- 消息缓冲独立为 `MANIFEST_MSG_BYTES = 1536`，复用 WS 会话的 scratch；装不下时不截断，回 `{"t":"err","id":…,"msg":"the manifest did not fit"}`。
- `[测试]` `the_manifest_follows_the_board_capabilities_and_keeps_assets_optional`（按 `roles`/`backed` 选模块、`assets` 只出现在相机）、`the_manifest_refuses_a_buffer_that_cannot_hold_it`、`describe_carries_identity_and_the_manifest_and_manifest_alone_does_not`、`describe_reports_a_short_buffer_instead_of_truncating` 钉住输出与上限。
- 客户端（`apps/iot-ui/src/manifest.ts`）把已知模块映射到视图并按视图用 `sub` 订阅 `fields`；版本或 `api` 不匹配时全部模块降级为 `GenericModule` 通用面板，未知类型只降级它自己且过滤未知字段名；`describe` 没到之前按 `roles`/`backed` 合成同一份列表。
- `[实测，2026-12-18]` 双板烧录后从宿主机直连 `/ws`（双板都要显式带设备 CA，否则 C6 会被误判成 1006）：S3 的 `describe` 返回 8 个模块（`system`/`network`/`display`/`lights`/`motion`/`audio`/`playback`/`camera`）与 `system:["/ca.der"]`、`camera:["/ws/video"]`；独立 `manifest` 同样返回 8 模块，`api:"/api/v1/manifest"`、`version:1`。C6（无屏、无传感/音频/相机硬件）的 `describe` 与 `manifest` 都只返回 `system`/`network`/`lights` 三个模块且只有 `system` 带资产。两板 `sub {"fields":"health"}` 回 `ack`、下一条 `state` 仍是全量，此后样本的 `diff.d` 只含 `health`（S3 2 条、C6 6 条）；S3 `sub {"fields":"motion"}` 后 `motion.tilt` 有值，静止 6–10 s 内没有非空 `diff`（符合仅在字段实际变化时才发 diff 的门控），C6 的 `motion` 全零、`valid:false`。两板启动无 panic，挂载页面服务前堆 S3 6,182,748 B、C6 150,832 B。

## 状态文档

`/api/v1/state` 与 WS 的 `state`/`diff` 是同一个 `WebState`；2026-12-14 补了三组：`input`（`down`/`x`/`y`，屏幕坐标）、`motion`（`accel` 三个 mG、`gyro` 三个 0.1 °/s、`valid`）、`level`（A 加权麦克风 RMS，LSB）。三组各有 `FIELD_*` 掩码并参与 diff；没接运动部件的板子上 `motion` 全零、`valid=false`。2026-12-17 补了 `volume`（0–100，设备最近一次成功应用的喇叭电平，无喇叭板为 0），掩码 `FIELD_VOLUME = 1 << 15`，`FIELD_ALL = u16::MAX`。2026-12-18 `motion` 增加 `tilt:[roll,pitch,yaw]`（0.1°，来自 `MotionSample.tilt_deg_x10` 并提升到 `WebState.motion_tilt`），参与 diff 与 `FIELD_MOTION`；偏航是相对积分值，无磁力计时会漂移（控制台明确标注）。

## 媒体帧

四个二进制通道分两条 WebSocket，首字节是 lane：

| lane | 方向 | 载荷 |
| --- | --- | --- |
| `0x11` | 设备 → 浏览器 | `/ws` 上一包 20 ms 单声道 Opus（16 kHz、24 kbit/s、CELT-only），一个二进制消息一包 |
| `0x12` | 浏览器 → 设备 | `/ws` 上一包 20 ms Opus；浏览器每 20 ms 编一包，实时语音一包一条消息 |
| `0x13` | 设备 → 浏览器 | `/ws/video` 上 `[0x13,w_hi,w_lo,h_hi,h_lo,jpeg]`，`w×h` 为 `160×120`/`256×192`/`320×240` 之一（默认 `320×240`），baseline JPEG：默认彩色 4:2:2 质量 80，可选灰度单分量，质量 30..100，单帧上限 256 KiB |
| `0x17` | 浏览器 → 设备 | `/ws/video` 上 `[0x17,w_hi,w_lo,h_hi,h_lo,jpeg]`，`w×h` 为同一组预设之一（默认 `320×240`），JPEG，单帧上限 256 KiB；设备解码后缩放到 320×240 面板 RGB565 |
| `0x15` | 浏览器 → 设备 | `/ws` 上文件播放批次 `[0x15,count u8,(len u16 BE,opus)...]`，`count` 1–200、整帧含 lane <32 KiB、单包非空且 ≤1,276 B；文件 Opus 48 kbit/s |

设计取舍：

- **双向相机都走可选预设 JPEG，资源消耗由独立档位预算限制**：几何共用 `160×120`/`256×192`/`320×240`（默认 `320×240`），质量 30..100（设备默认 80、浏览器默认 60），格式 `color`/`gray`。传感器读出窗口仍是固定 320×240，设备在编码前缩到所选几何，灰度直接编单分量，彩色是 4:2:2 横采样（单帧上限 256 KiB，`CAMERA_STEP = 1`）；设备流与浏览器上行各用 `videoTier`/`remoteTier` 选择 `ResourceTier::{Low, Medium, High, Unlimited}`（默认 `medium`），档位不承诺实际 fps，只给每秒 JPEG 字节与执行器工作毫秒预算（`StreamBudget`）；账本按时间累计、按实际 JPEG 字节与编码/解码耗时扣费，余额转正才允许下一帧，首帧直接允许，正余额封顶 1 秒，`Unlimited` 不设软件预算；板级 `MediaBudgets` 标定预算（S3 与默认：设备流 5,000/60、10,000/120、18,000/200，上行 4,000/50、8,000/100、16,000/200）。较小预设只减帧字节与编码/解码量，不改变档位语义。编码走堆缓冲，不占主栈；`WANT_VIDEO && !WANT_REMOTE` 只采集与编码，`WANT_VIDEO | WANT_REMOTE` 按时间节拍采集并叠浏览器画面，仅 `WANT_REMOTE` 走 `CameraPaint::RemoteOnly` 不碰传感器（见 `camera.md`）。浏览器上行可选同一组预设（默认 320×240 质量 0.6、单帧上限 256 KiB）；灰度在画布上转灰后仍由浏览器编 JPEG，设备用 `zune-jpeg` 按帧头几何解码（320×240 约 100 ms/帧，占主执行器）再最近邻缩放到面板。浏览器与工具按固定 100 ms 探测节拍发帧，设备端上行账本按档位拒绝超预算帧；固定节拍不随档位降速，入站字节仍会先到设备端（见文末限制）。音频仍是 16 KB/s。
- **音频走 Opus，两端同一套设置**：16 kHz 单声道、实时语音 24 kbit/s、文件播放 48 kbit/s、complexity 0、VBR，DTX 与 FEC 关；设备用 `opus1` 的 `Application::RestrictedCelt`，浏览器用 WebCodecs 的 `AudioEncoder`/`AudioDecoder`，宿主工具也用 `opus1`（`opus-pure` 只在双向互操作测试里作第二实现），三方对同一包不转码。`[实测，S3 240 MHz]` CELT-only 一帧编码 5.7 ms（最大 5.9 ms），同一帧走 VoIP/SILK 是 12.2 ms——这是编码能留在协调器 tick 里的前提。一包 61 B 均值。
- 视频“最新帧优先”：`Frame` 用奇偶 `seq` 检测撕裂，慢读者拿到的不是半帧；lane 落后超过缓冲时丢最旧并记 `dropped`。
- **图片不再和样本抢同一条队列**：相机有自己的 `/ws/video`，一帧 25–40 KB 的 JPEG 要分十几条 TLS 记录，只排在自己的 socket 上；`/ws` 的麦每 25 ms 一帧，不再被图片推后。原先的 `SEND_QUEUE_LIMIT` 与 `backlog_ok` 是给一条 socket 上两种时延类打的补丁，已删除；每条 lane 只受自己的 `WRITE_BUDGET`（2 s）约束，画面发不完只断视频 lane，HTTP 与音频不受牵连。视频 lane 仍按 generation 只发最新帧，慢读者不会拿到半帧。
- **设备摄像头由媒体 lane 决定，不由当前页决定**。`ScreenRenderer` 用 `media::WANT_VIDEO | WANT_REMOTE` 判断“相机占用画面”，UI 打开视频或浏览器摄像头上行即可出帧，用户可以停在任何页；流结束（`/ws/video` 释放位）时强制重画用户所在页，把摄像头画面换回去。旧实现看当前页，导致“必须先进 Camera 页才有画面”，且离开页面后停在最后一帧摄像画面上。
- **仅浏览器摄像头（`WANT_REMOTE`）不逐拍重画**：旧实现没有 `WANT_VIDEO` 时走 `advance` 预览，缓存帧每 20 ms 返回 `Fresh`，连续整屏刷新把执行器/网络饿死；现由 `CameraPaint::RemoteOnly` 只读传感器缓存、不 resume/advance，渲染器只在浏览器图片 generation 变化时画一帧并返回 `Drive::Idle`，`serve()` 释放位后 `wake_render()` 把用户页画回，详见 `@/records/iot/camera.md`。`[实测，S3 2026-12-18]` 仅浏览器上行 `13.54 s / 13` 帧期间独立 Node HTTPS 探针每 500 ms 取 `/api/v1/state` 得 30/30 个 200（中位 310 ms、最大 1,915 ms）。
- **停驻的帧循环由 `MediaWake` 拉起**：`media` 消息写入后 `wake_render()` 触发 `Signal`，协调器用 `select5` 把 `RenderSet::wake()` 插进这次 tick，否则页面静止时 renderer drive 是 `Idle`，新帧只能等下一次页面交互。
- 通话录音不受页面约束：`DemandSystem` 在 `media::wanted() & WANT_MIC` 时把 AUDIO 的 claim 强制为 `Continuous`，否则页面的需求会把采集停掉。
- **编码跟着 25 ms 的协调器 tick 走，不在 WS 会话里**：会话 future 自己已坐在主栈 36,684 B 处（TLS 记录缓冲加会话状态），Opus 的编码链再叠上来就溢出（真机触发过 `Stack overflow detected`）。现在 `VoiceSystem` 在协调器里持有编码器：麦 lane 由它按 tick 编码成堆上的 16 槽出站包环（320 ms），所有控制会话共享读这一只环；每个控制会话认证时从总混音器的 8 通道池开 live + file 两条通道，并各带一条 32,768 样本（2.048 s、约 64 KB）零填到堆的 PCM 环；包 lane（32 / 256 槽，640 ms / 5.12 s）与 Opus 解码器在该路首个包到来时才零填到堆，`VoiceSystem` 按 tick 以有界预算（每拍最多 10 包）在各会话及每会话 live/file 间轮转解码进这些通道，解码前确认 PCM 环能容下整帧，放不下就把包留在 lane；`MixHandle::push` 满时拒绝并计数。会话只搬成品包，不碰 codec。`VoiceHub` / `VoiceSystem` 由组合根建出并注入（`runtime/` 里不留模块级 `static`，`module_boundaries` 钉住这条）；没开过语音或没喇叭的板子（C6）不付这笔堆。实测协调器里编码前的基线是 20,036 B，主栈 69,960 B，连续 295–1,005 帧（6–20 s）无溢出、最长间隔 93–130 ms。迟到 tick 一次最多编十帧（200 ms），更旧的整帧丢掉；`AUDIO_SAMPLES`（512 ms）按 320×240 编码一次约 380 ms 定。浏览器侧文件播放先预填 100 包（2 s），随后每 200 ms 按估计播放位置追发到“已播 + 2 s”，每批最多 200 包且整帧含 lane <32 KiB（`0x15` 批量，UI 可选 10/25/50/100/200，默认 50）；墙钟追上已发前沿时停在那里等编码/发送追上，不 flush、不跳过未编码内容；S3 控制 WS RX 提到 33 KiB（含 masked frame 头余量断言，足以容下 32 KiB 批次），C6 现为 2 KiB（2026-12-29 收紧；更早为 8 KiB）。
- 喇叭端是 `core::drivers::mixer` 总混音器：每条流把解码出的 16 kHz PCM 按整数 3× 插值到 48 kHz，过 Q16 增益与 10 ms 淡入淡出；各通道与 one-shot 源槽用 i32 饱和累加再限幅到 ±23,000 LSB 给小功放留余量。短欠载保持上一样本，3 秒无输入后按 ramp 淡出并释放，不跳 0（click）；提示音进 4 个源槽，与所有流同时混音、互不打断。通道池固定 8 条，`fill` 在 feed 中断里只做整数运算、无分配、无日志、无长锁。

## 16 条 socket 的 future 会撑爆主栈

`[实测，S3 2026-12-15]` 页面服务器把 16 条 `serve_socket` 直接 `join_array` 进调用者的帧：进 Camera 页开流的那个 tick 里这一帧量到 **125,344 B**，而主栈只有 68 KiB，于是复位/假死（串口没有一行，网络整个不通，像是板子挂了）。把每个 lane 先 `Box::pin` 成 `[Pin<Box<dyn Future + '_>>; N]` 再 `join_array` 之后，同一路径降到 **14,744 B**（`begin_connect` 从 130,784 B 到 16,736 B），`[DISPLAY] stack peak 22416 B of 78720 B`。

守卫不新增 state：`hold` 每轮调 `note_stack_high_water()`，网络帧因而并进同一条高水位统计，回到旧形状就会在日志里看到峰值跳回六位数。

`[实测，S3 2026-12-16]` **语音 codec 也不留在会话里**：编码器一度在 WS 会话里启动，那一帧的基线是 36,684 B，编码一进来就触发 `esp-rtos` 的 canary。移到协调器的 `VoiceSystem` 后同一块板基线降到 34,844 B（主栈 65,824 B），`media audio` 491 帧 / 10 s 无溢出。编码链的大帧是 `OpusEncoder::encode` 8.8 KB、`encode_frame` 5.8 KB、`CeltEncoder::encode` 6.0 KB；`opus1` 的 `xtensa` 分支（`heap` feature）把 32 KB 的 CELT 模式表放到堆上，`.bss` 让出来的空间才把主栈从 57,344 B 的地板抬到 65,824 B。

`[实测，S3/C6 2026-12-17]` 切到 fork 的 `xtensa` 分支后重新构建、烧录：S3 启动主栈 69,936 B，`media audio` 110,720 样本 / 10.16 s = 15,691 Hz（346 帧，最长间隔 266 ms，均值 1,309 LSB），`media file` 98,640 样本 / 6.18 s = 15,966 Hz（8 批，dropped 0、flushes 0）；C6 启动 `[PLAY] no speaker wired`，页面挂载前堆 150,984 B，未分配 codec、无 panic。宿主工具与 `opus-pure` 的双向互操作测试通过。

`[实测，S3 2026-12-16]` **喇叭侧的样本缓冲也上堆**：当轮共享喇叭 lane 的 `SPEAKER_SAMPLES` 提到 4,096（256 ms）后主栈又掉进 WiFi 的 `.bss`，真机 panic。把 `Lane` 本体放到 `AtomicPtr` 后面（首次用时分配，`_stack_end_cpu0` 之外）之后主栈回到 69,960 B，比崩溃那版大 8,208 B，`g_pm` 等 WiFi 符号整体下移、和主栈不再重叠。修法是让 `.bss` 变薄，不是把音频缓冲改小；Round 14 改为每通道 PCM 环按需堆分配。

## 文件播放：`0x15` 批量、2 s 预填、每会话独立通道

`[实测，S3 2026-12-16]` 浏览器文件播放从逐包 `0x12` 改走 `0x15`：单条二进制消息最多 50 包、整帧含 lane ≤7 KiB，设备由发送方会话整批校验（`file_batch`：畸形、截断、零包、超限或尾随字节整批丢弃）再推进该会话懒分配的 128 槽 file 包 lane；`0x12` 一包一条消息推进 32 槽 live 包 lane。无喇叭的板子直接返回，不打开通道也不分配包 lane。浏览器预填 100 包（2 s，两批 50 包），每 200 ms 追发到“估计已播 + 2 s”；暂停、seek、恢复、停止都发 `{"t":"speaker"}`，设备只 flush 发送方会话的 file 通道（清其 PCM 通道并重置 file 解码器/游标）并唤醒渲染，其他会话与提示音不受影响；`{"t":"speaker","query":true}` 返回混音器跨所有通道消费的输入样本累计数 `samples`、拒绝计数 `dropped`、被整批拒绝的 file 批次数 `rejected_batches`、flush 计数 `flushes`、中途断供后恢复的 PCM 缺口 `pcm_underruns`/缺失输入毫秒数 `pcm_underrun_ms` 与设备时间 `ms`（工具里的 `speaker_taken` 读 `samples`；Round 17 起新增这三项，工具 `media file` 非零即失败）。进度条按墙钟估计、被已发前沿封顶的播放位置而不是已发包数；编码落后时停在已发前沿等编码/发送追上，不 flush、不跳过未编码内容（Round 17 起；此前的 2 s 落后 flush/重锚已删除）。每个控制 WS 会话认证后从 8 通道池开 live + file 两条通道，各持一条 32,768 样本（2.048 s，约 64 KiB）PCM 环，PCM 环随通道打开零填到堆（`alloc_zeroed`）；包 lane 与解码器在首个包到来时才零填到堆。

- **懒分配曾用栈临时量触发分配器损坏**：早先共享包环写成 `Box::new(Lane::new(...))`，123,276 B 的 `Lane` 先落在 worker 主栈上再搬到堆，串口报 `memory allocation of 123276 bytes failed` 并复位。现在包 lane 与 `StreamRing` 都直接走 `alloc_zeroed`（失败才 `handle_alloc_error`），不在栈上造同尺寸临时量；S3 当轮烧录后启动正常：`[STACK] core 1 peak 2908 B of 8192 B`、页面挂载前堆 6,178,728 B；C6 页面挂载前堆 151,016 B（`[PLAY] no speaker wired`，不建通道与环）。`StreamChannel` 的 scratch 压到 `MIX_FRAME.div_ceil(3) = 80` 个输入样本，减小 `MixerState` 构造时的栈峰值。
- **批量探针**（当轮共享 lane 模型）：Node WSS 连 `/ws`，发 5 批 × 10 包（10 ms TOC 包）后每 200 ms 查 `speaker` 查询累计样本：0 → 7,520 → 8,000 → 8,000 → 8,000，恰好等于 50 × 160 样本，无 panic。
- **浏览器文件播放**（当轮共享 lane 模型）：headless Chrome 打开 `https://<ip>/` Media 页，选 6.0 s 16 kHz WAV 并点 Play on device；进度条在约 2 s 内走 3→7→10→13→20→23→27→30%，`speaker` 查询累计样本从 8,000 单调升到 112,320（前 6.3 s 累计 15.3–15.7 kHz，标称 16 kHz），随后约 4 s 持平，捕获窗内无 panic。
- 该轮 Wi-Fi 链路仍有抖动与丢包，`speaker_taken` 的墙面时间速率只作量级读数；实际听感（有无卡顿、音色）未由人耳确认。

## 麦克风默认不录

浏览器侧的媒体页 `talking` 默认 `false`，挂载时发出的 `media` 是 `audio:false`——设备麦不在 UI 里默认开录（设备自己的 Audio 页仍由它的按键决定）。`WANT_MIC` 只门控推送；关掉时 WS 发 `AudioIntent::Stop`，设备页不会继续显示“录音中”。连接断开时 `stopMicrophone` 同时停掉浏览器采集，避免 socket 掉了却还在推。

## 媒体自检（`iot-tool media`）

这些缺陷原本只能靠耳朵和眼睛判，现在由宿主侧命令给出数字并以非零退出码判失败：

```sh
moon run iot:tool -- media audio --host 192.168.1.136 --key <key> --ca <ca.pem> --secs 4
moon run iot:tool -- media video  ...   # 至少一帧；几何、亮度、色度、块缝、色度离群
moon run iot:tool -- media page   ...   # 先切到 Menu，再要求仍出帧且 state 不在 Camera 页
moon run iot:tool -- media remote ...   # 浏览器方向：320×240 JPEG，判据是设备没关 lane
```

- 走 `openssl s_client -quiet` 加手写 WS 帧，不引第三方 WS 依赖；`zune-jpeg` 独立解码 `0x13` 帧，避免用自家编码器自证。
- **上行的判据只认 close 帧**：设备关 lane 会带 0x08；管道断了却没有 close 帧，是工具自己的 `s_client` 掉了——它一次 stdin 读满 16 KiB 就静默 `close_notify`（12,000 B 能过，16,384 B 必掉）。所以图片按 4 KiB / 15 ms 分片写、首帧前等 600 ms 让传感器起完，报错时明说“这是 `s_client`，不是 lane”。上行按固定 100 ms 探测节拍发帧（与页面一致），设备端按所选 `remoteTier` 的预算决定接受与否；`--tier` 可选 `low|medium|high|unlimited`，缺省保持设备当前档位。
- 音频判据：稳态速率用“首帧到末帧”计算，启动慢 tick 不算慢放；单帧间隔超过 512 ms（lane 长度）判丢样本；均值电平只报告不设阈值。
- 视频判据：`320×240`，以及 `colour-over-brightness`（近邻像素色度步进大于亮度步进而亮度几乎不动的比例）不超过 4%；`colour` 平均值与块缝只报告——暗场景里它们会误判，字节序错时 `colour-over-brightness` 却是 9.5–13.7%（好帧 0.0%）。`page` 还会读 state 的 `"page":{"name":...}`，停在 Camera 页即失败，因为那证明不了解耦。
- 探针跟着 lane 走：`audio`/`tone` 连 `/ws`，`video`/`page` 另开一条 `/ws/video`；两条都自己握手、自己 `hello`。
- 连接前先 `TcpStream::connect_timeout` 探端口：`s_client` 没有连接超时，板子正在复位时旧实现会一直挂住。

`[实测，S3 2026-12-16，Opus]` `media audio`：15,860–16,050 Hz、295–1,005 帧 / 6–20 s、最长间隔 93–130 ms（同批一次 1,329 ms 的运行没有日志，按不可复现计）；`media video --fps 3`：2.78 fps、320×240 彩色 JPEG、色度离群 0%（`--fps 2` 与页面默认一致，1.98 fps）；`media page` 先切 Menu 后仍得帧、`page menu`，4.45 fps；`media remote --fps 2`：10–16 帧 / 5–8 s、2.00 fps、375–600 KiB 上行、连续 5 次 lane 都还在（同一镜像后来又断过两次，第 7 / 9 帧处管道先断，设备侧无 close 帧、无 panic，见上面的 `s_client` 上限）；`media tone`：15,864 Hz = 0.99× 实时。C6 没有摄像头与麦克风，两条都以非零退出，属于正确判失败。

`[实测，S3 2026-12-15]` **停在 Camera 页时麦克风会丢样本**：预览每帧都要整屏采集与重绘，采集 lane 被饿住 207–562 ms（当时 lane 只有 192 ms，超过就是丢）。同一块板在 Menu 页同一条命令 65–90 ms、0 丢。所以 `media audio` 前先 `media page` 把设备从 Camera 页带走；这不是判据放宽，是那条路径的真实读数（视频开着时的分辨率与代价见上文 hazard）。

## 音量

`SpeakerOp::SetVolume` 一路传到 ES8311：

```text
REG_DAC_VOLUME(0x32) = DAC_VOLUME_MIN(0x5B) … DAC_VOLUME_MAX(0xB3)    // 0 → −50 dB，100 → −6 dB
```

上电默认仍是 60%（`DAC_VOLUME_60 = 0x97`）；百分比只在这个 −50…−6 dB 档上滑动，顶端不给 0 dB，因为小功放在满幅时会削顶。`Es8311` 缓存百分比，`start()` 与重试之后重新写入，避免被 START 表里的默认值盖掉。页面滑块提交时才发 `media.volume`，拖动过程不刷寄存器。浏览器里听到的设备麦另有一个本地 `GainNode` 音量，与设备喇叭互不影响。`playback::Output` 记住成功设置的电平并由 `WebSystem` 写进 `WebState.volume`，滑块跟随设备状态；只发 `volume` 的 `media` 消息不改 `WANT_MIC`/`AudioIntent`（`control_media` 单测），进入或切换页面也不发送默认音量或 `audio:false`。

`[实测]` 滑块一度完全无效：`BoardSpeaker` 没有转发 `Speaker::set_volume`，调用落到 trait 默认实现直接 `Ok(())`，日志说“接受”，`REG_DAC_VOLUME` 从未被写。转发到 `Codec` 之后，`RecordingCodec` 测试钉住“百分比确实换成寄存器值”，`Silent` 仍返回 `Ok` 让无声卡板子不报错。

## 浏览器一侧

- 编解码用 WebCodecs：`AudioEncoder`（`opus`，16 kHz 单声道，实时 24 kbit/s、文件 48 kbit/s）与 `AudioDecoder`（48 kHz 输出），没有音频库；采集与播放仍用 `ScriptProcessorNode`，环形缓冲丢最旧样本。
- 浏览器麦克风按 20 ms（320 样本）切包交给编码器；`autoGainControl` 关闭，静音房间不再被 AGC 抽上来削顶。没有 WebCodecs 的浏览器在媒体页直接禁用通话并说明原因，不再发 μ-law。
- 文件先 `decodeAudioData`，按 20 ms 连续编成 48 kbit/s Opus 包；编码按预填块渐进进行，攒够 2 s 预填或文件编完即开播，后台继续编码，换曲/停止/拖动作废旧编码任务；预填后每 200 ms 以最多 200 包 / 整帧 <32 KiB 的 `0x15` 批量追发；落后时停在已发前沿等编码/发送追上，不 flush、不跳过未编码内容，按估计播放位置走完整段才清状态并回调 UI；暂停/seek/继续/停止先发 `speaker` flush。进度条显示 `mm:ss / mm:ss`（≥1 小时用 `h:mm:ss`），拖动时预览目标时刻，时间由 `FileStatus.sent/total × 20 ms` 按 `formatClock` 格式化。
- 控制台的远程页都挂在一个按设备复用的 `DeviceSession` 上：切视图只换订阅字段（`sub` 字段名列表），不重开 socket，也不丢浏览器环形缓冲里的历史；`MediaController` 按设备常驻并订阅 `/ws` 与 `/ws/video` 的二进制回调转交 `MediaSession.handleBinary`（dispose 时退订），离开 Media 视图只解绑 canvas/preview，只有显式停止、移除设备、断线、`pagehide` 或 dispose 才发 `media:{audio:false}` 与 `closeVideo`。
- 浏览器摄像头按所选预设分辨率画到离屏 canvas（优先 `OffscreenCanvas`），可选质量 40/60/80/100 与彩色/灰度（灰度先按亮度替换像素再编 JPEG）；用 `convertToBlob`/`toBlob` 编 JPEG（默认质量 0.6；超过 256 KiB 再以一半质量重编，仍超则跳过本帧），按 `requestVideoFrameCallback` 探测、每 100 ms 最多发一帧 `0x17`；实际接受率由设备端 `remoteTier` 预算决定，设备按帧头几何解码并缩放到面板。
- 不用裸 RGB565：320×240 一帧 153,600 B 会打满实测约 200 kB/s 的 TLS 上行；JPEG 只几 KiB 一帧，剩下的是设备软件解码的 ~100 ms 执行器占用。
- 设备画面按帧头几何画到 canvas，再由 CSS 的 4:3 比例放大到卡片宽度（`image-rendering: auto`）；设备摄像头卡片在流打开时提供分辨率/质量/图像格式选择，变化通过 `/ws/video` 的 `media` 重发；浏览器摄像头卡片同样三个选择器，只改本机下次编码参数。
- 非 secure context 时媒体页顶部给一条黄色提示，并链到 `/ca.der`：固件把证书锚当静态字节发出去，浏览器不必回仓库找文件。

## C6 产品档：同一套 HTTPS 页面

`esp32c6-devkitc-1` 从 2026-12-14 起带 `tls`，与 S3 走同一条页面路径。C6 没有 PSRAM，堆只有内部 DRAM，所以这档靠三件事凑出空间：

- **主栈抬进 `dram2_seg`**：`crates/app/linker/esp32c6-main-stack.x` 把 `_stack_start`/`_stack_start_cpu0` 放到 `dram2_seg` 顶部减 8 KiB（ROM 的 boot stack），用 `ASSERT` 钉住 `0x4087C610`。数据、`.bss` 和主栈原本正好填满 `RAM` 区间，抬栈后 `.bss` 里的堆数组多出 56 KiB。
- **堆 128 → 184 KiB**（`DRAM_HEAP_BYTES` 与 `PRODUCT_HEAP_BYTES` 同步）。
- **按芯片分档的 TLS 与 socket 缓冲**：S3 仍是 16 KiB 记录、12/24 KiB socket 与 16 条页面 socket；C6（2026-12-29 收紧后）是出站 2 KiB、入站与明文 `2,304 B`（2 KiB + 256 B）、控制 WS RX 2 KiB，4 条页面 socket 按监听协议拆分：混合 HTTP+HTTPS 非跳转时 2 条 HTTPS 用 4/6 KiB socket，2 条 HTTP 用 1,460/1,460 B socket。riscv 目标补了 `--cfg getrandom_backend="custom"`，`main.rs` 的 RNG 后端同时覆盖 `esp32c6`。

`[实测，2026-12-16]` C6 开机：`[HEAP] 188416 B at 0x40823470 in internal DRAM`、`[TLS] the page serves the certificate this part keeps`、关联后 `153800 B of heap free before the page server mounts`（语音两环只在有麦或喇叭时才注册，省下 33 KB）；`_stack_end 0x4085A680` → `_stack_start 0x4087C610`，主栈 139,152 B（下限 57,344）。`https://192.168.1.158/` 200（274 B gzip，1.33 s）、`http://192.168.1.158/ca.der` 200（340 B）、`/api/v1/state` 带 `X-Device-Key` 返回完整文档、`/ws` 握手后 `hello`→`ready`、`openssl s_client` 验证 `Verify return code: 0`（TLS1.3 / AES-256-GCM）。**宿主 shell 里的 `https_proxy` 会让 `curl` 报 `error 35`**：那是代理不是板子，设备侧 `curl` 一律加 `--noproxy '*'`。

烧 C6 必须带 `--partition-table partitions/esp32c6-devkitc-1.csv`：不回传这张表时 espflash 写默认布局，设备会报 ``this board's table has no `creds` partition``，已存网络看得到、用不上。

**摄像头不应答时 Camera 页会把整机拖死是 hazard**：这块板的传感器偶发在开机探针里读不到（`[HW] camera absent`），页面按 `SENSOR_RETRY_MS`（5 s）重试 bring-up，而每次重试都在单线程 executor 上阻塞数秒。实测切到 Camera 页后 HTTP 连续 30 s 以上无响应、只能复位（当时的 320×240 会话）。与 JPEG 改动无直接关系，但长会话更容易撞上。

**视频期间音频被 page repaint 饿住仍是 hazard**：面板重绘一次可占住 executor 数秒；`MIC_SAMPLES`/`AUDIO_SAMPLES` 现在都是 512 ms，320×240 编码一次约 380 ms 能兜住。旧的单 socket 时代，320×240 视频开着时音频实测只剩 0.6–3.0 kB/s（160×120 档 9.4 kB/s），其中既有重绘也有图片排队；lane 拆分 + 512 ms 后同分辨率实测 15.6 kHz（见下），重绘再长仍会丢，进一步要靠让重绘让出 CPU。

**C6 入站 2 KiB + 256 B 是 hazard**：rustls 0.23 没有 RFC 8449 的 `record_size_limit`，`max_fragment_size` 只限出站，对端仍可发更大的记录把这条连接打错。2026-12-29 起 C6 的入站与明文记录缓冲只有 2 KiB + 256 B（此前 8 KiB）；当前页面的 GET/WS 控制消息很小，HTTP/HTTPS 控制+场景探针与 Chromium 实测未触发，但接大 POST、大上行帧或会合并 >2,304 B TLS 记录的客户端前必须先量。S3 的控制 WS RX 虽为 33 KiB，TLS 入站记录缓冲仍是 16 KiB + 256 B：浏览器 TLS 记录不超过 16 KiB，32 KiB 的 WS 帧跨多条记录在 lane 接收缓冲里重组。

**视频负载下新连接偶发直接 000 是 hazard**：`[实测，2026-12-14]` 3 fps 视频 + 音频的 20 s 会话里，4 次尝试中有 1 次在约 7 s 后 curl 新连接立即 000（0.000 s），随后 1 次 8 s 超时；当时 WS 画面与音频仍在走，复位后 HTTP 恢复。另外 3 次同样负载的每批 7 个探测全 200。与之前记录的 S3 会话级卡死同型，尚未定位到视频路径还是电台侧。

### 2026-12-29 C6 并发控制与场景会话的堆收紧

`[实测]` 在 C6 混合 HTTP+HTTPS 非跳转配置（2 条 HTTP / 2 条 HTTPS 监听）、release 镜像上复现并发 `/ws` 控制 + `/ws/scene` 场景会话：修复前两条 HTTPS 会话后只剩约 14 KiB 空闲，再发一次 HTTP 健康请求即 `memory allocation of 6960 bytes failed` 并复位。当前收紧项：

- 监听池按协议分配异构缓冲，C6 的 4 条页面 socket 拆成 2 条 HTTPS（RX 4,096 B / TX 6,144 B）与 2 条 HTTP（RX/TX 1,460 B）；`STA_PAGE_SOCKETS = 4` 有编译期下界断言；S3 保持 16 条统一大缓冲。
- C6 TLS 出站片段 2 KiB，入站/明文 `2,304 B`，控制 WS RX `2,048 B`；每连接 `serve_connection` 先 `Box::pin`，控制/场景/视频升级前释放请求缓冲，语音 `voice::Packet` 仅在 `WANT_MIC` 时按需 `Box` 分配（场景/控制空载不占这约 1.3 KiB）。
- 复核设备：空闲（挂载后 `/api/v1/hello`）堆 `81,128 B`；两条 HTTPS 会话下控制就绪 `60,828 B`，场景就绪健康查询 `heapFree=24,408 B / heapMin=13,192 B`；首帧 `frames=5 baseline=4 patch=1 bytes=3,987 errors=0`；并发健康查询 `heapFree=heapMin=9,192 B`、`wsSessions=2`、`crashedBoots=0`、`page=menu`；`detach` 关闭码 `1000`，场景关闭后 `heapFree=59,172 B`，两路都关闭后 `78,824 B`、`wsSessions=0`；串口无 panic/复位。
- 同一镜像直连 HTTP 复测：`/ws/mirror` 升级失败（`opened=false timeout=false`），控制+场景并发 `frames=4 baseline=4 patch=0 bytes=3,770 errors=0`，detach 后关闭，两路关闭后 `heapFree=80,168 B`、`wsSessions=0`、无 panic。混合盘点只有 2 条 HTTP 监听，两条 HTTP 会话占满时第三个 HTTP 健康请求会等待（不打断会话、不重启）；上条健康读数在 HTTPS 会话占用 443 时经空闲的 80 监听取得。
- Playwright 无头 Chromium 经 Vite 开发页验证 HTTP 与 HTTPS 两条路径（隔离本地存储、合成设备条目、inline `#/device/<id>/scene`；自签证书仅在测试启动参数放行）：两者均 `live=true`、`error=false`、无告警、`badges=["Live"]`、canvas `320×240`，网络事件包含 `/ws` 控制与 `/ws/scene` 场景会话，页面无 console error、无 panic、无重连。HTTPS 探针仅测试期关闭自签校验（Node `NODE_TLS_REJECT_UNAUTHORIZED=0` 与 Chromium `--ignore-certificate-errors`），生产证书校验未放宽。
- `[实测]` 明文 HTTP 单连接资源抓取（80 端口、无 TLS、单并发、1,460 B socket 缓冲，抓取前 20 次 ICMP：0 丢包、p50 `8.8 ms`、p90 `15.6 ms`、max `18.0 ms`）：主页 507 B `0.021 s`；CSS 35,770 B `0.18–0.49 s`；初始 JS 66,699 B `0.31–0.35 s`；vendor JS 88,435 B `0.49–0.60 s`；Mantine JS 96,466 B `0.48–0.58 s`（三次串行抓取范围，wire 为 gzip 后字节）。小缓冲下页面资源仍能送达；Wi-Fi 抖动较大，这些值只作当前台架可用性量级，不作吞吐对比。

## 台架实测

- `[实测]` TLS 1.3 握手与校验：`curl --noproxy '*' -o ca.der http://<ip>/ca.der && openssl x509 -inform DER -in ca.der -out ca.pem`，再 `curl --noproxy '*' --cacert ca.pem --compressed https://<ip>/` 得到 200；不带 `--compressed` 回 `406 this build carries only gzip`。`/ca.der` 返回运行时拼出的 CA DER（341 B），与串口打出的 SHA-256 指纹一致。仓库里不再有任何证书文件，锚只从设备取。
- `[实测]` WS over TLS：101 与 `Sec-WebSocket-Accept` 正确；`hello`→`ready`、全量 `state`、`sub`→`ack` 且只发订阅组的 `diff`、`op page camera`→`ack` 加 page diff。
- `[实测，2026-12-16]` 设备麦：`media audio` 后 `0x11` 是 20 ms 一包、均值 61 B，10 s 内 491 帧、速率 15,795 Hz；迟到的 tick 一次补最多十包。
- `[实测，2026-12-14]` 设备摄像头：进 Camera 页并开 `video` 后 `0x13` 为 160×120 JPEG，单帧 1.3–4.5 kB（质量 40），`djpeg`/`identify` 认作 8-bit 灰度 baseline（本轮之前）；改为彩色 4:2:2 后同尺寸单帧约 1.5–4.5 kB，`identify` 认作 8-bit sRGB，纯色块回读的 RGB 与输入相差 < 10。按 3 fps 请求、时钟只在取帧时开，三次独立会话 18–19 帧 / 16.2–16.7 s = 1.11–1.14 fps，音频 9.2–9.4 kB/s，期间每次 7 个 HTTP 探测全 200（1.9–7.4 s）；没有视频帧被发送门限丢弃，也没有 `no descriptor completed`。此前 320×240 / 质量 60（19,402–22,196 B/帧）时同样负载只有 0.37–1.4 fps、音频 0.6–3.0 kB/s，会话结束后 HTTP 还有约 10 s 不应答。
- `[实测，2026-12-15]` 彩色 4:2:2 流（S3，5 fps 请求）：单帧 3243–4628 B（均值 3763 B），`identify` 认 160×120 sRGB TrueColor；26 帧 / 16.76 s = 1.55 fps，音频 13.6 kB/s，会话结束后 HTTP 200 用 2.2 s；没有 `no descriptor completed`，也没有视频帧被发送门限丢弃。首帧编码 37 ms（`[CAM] streaming 160x120 jpegs, first 3698 B in 37 ms`）。
- `[实测，2026-12-15，两条 lane]` 320×240 彩色 4:2:2（质量 40，Menu 页静态场景）：单帧 4,214–4,357 B，`identify` 认 320×240 sRGB；`media video` 连 `/ws/video` 得 1.1–1.8 fps、色度离群 0%。同分辨率视频开着时 `media audio` 在 `/ws` 上四次得 15.6 / 15.8 / 15.8 / 16.1 kHz（旧单 socket 同分辨率只有 0.6–3.0 kB/s），最长间隔 303–714 ms；只开麦时 16.0 kHz、最长 180 ms。`AUDIO_SAMPLES` 512 ms 覆盖编码一次的 ~380 ms，700 ms 级的停顿偶尔仍丢一点，浏览器 2 s 的环吸收。
- `[实测，2026-12-16]` 浏览器上行：`media remote --fps 2` 每拍一张完整 160×120 RGB565 帧（载荷 38,400 B，线上 38,419 B），5–8 s 得 10–16 帧、2.00 fps，连续 5 次跑完 lane 都还开着。先用 Node 的 WebSocket（undici，走和浏览器同样的 TLS 1.3 路径）复现：三张图逐张打 `[WS] the browser's 38400 B picture reached the lane`，会话撑到 7.4 s。头部几何不匹配的帧整帧丢弃，不做半帧 blit。
- `[实测，2026-12-16]` 文件播放走 `0x15` 批量（≤10 包/条）：Node 探针 50 包消费 8,000 样本；浏览器 6 s WAV 预填 1 s、200 ms 追发，进度 3→30%，`speaker` 查询累计样本 15.3–15.7 kHz 升至 112,320 后持平，无 panic（当轮共享 lane 模型）。
- `[实测，2026-12-15]` 设备喇叭音量：`media.volume` 依次 100/0/100 时串口 DEBUG 日志出现 `[WS] speaker volume 100%` / `0%` / `100%`（无 `volume refused`）。
- `[实测]` 音量与浏览器语音通道：串口可见音量写入，放音期间麦克风 RMS 从 ≈ 80 抬到 ≈ 250，持续时长与发送时长一致。
- `[实测，μ-law 时代]` **上行音高**：Mac 扬声器放 440 Hz，设备麦回采峰值 438 Hz（Goertzel，1.6 s 窗）。Opus 这一轮没有重测音高，只测了速率与电平。
- `[实测，纯 HTTP 档]` C6（当时未带 `tls`）：`/` 200、`/ws` 101、`hello`→`ready`、`media` 被接受；无麦无摄像头所以 0 帧，连发 2 s `0x12` 不崩也不刷日志。
- `[实测，8 kHz 档]` 音频与视频各自的速率：只开麦时 162 帧 / 6.84 s = 7.8 kB/s（接近当时 8 kB/s 的上限）；摄像头页在画并同时推视频时，麦掉到 ≈ 4.3 kB/s、视频 ≈ 2 fps。会话本身不中断，掉的是采集 lane 在上游被占住时溢出的样本——当时 `MIC_SAMPLES` 只有 192 ms，而这台板子在这条路径上会整段地不给 WS 任务时间。
- `[实测]` 打开摄像头页不会再把媒体会话踢掉；这一点由上面的写循环修复保证。
- **两个方向都是 16 kHz Opus**（2026-12-16）：浏览器解码出 48 kHz 交给 `AudioContext`，设备总混音器按 48 kHz/16 kHz = 3 做整数插值。
- **提示音叠加**：`playback::start` 把提示音放进 4 个 one-shot 源槽之一，混音器逐样本饱和相加到所有流上，不再抢占正在播的浏览器语音；单独响的提示音仍按一支源结束上报 `Finished`。每个控制会话的 live/file 通道独立，`{"t":"speaker"}` 只 flush 发送方会话的 file 通道。

### 判音高不要用设备自己的喇叭

设备放音时麦克风看到的是 AEC 之后的残余：既有回声抵消留下的失真，也有这块板固定的 ≈ 3.78 kHz 杂散（逐点交替，看起来像 220 Hz 的包络）。在这个窗口里做 Goertzel 会读出 220 Hz（发的是 440）或 880 Hz（1760 的提示音），**不等于喇叭降了八度**。要有外部基准：Mac 放一段正弦、设备麦回采，或者人耳。

## 一次握手停 1.2 s：SHA-384 在这颗核上是 82 ms/3 KiB

`[实测，S3 2026-12-16]` 现象：`media audio --secs 8` 13,732–13,825 Hz、单次 1,222–1,305 ms 断音，位置不固定，断音窗口里恰好有一次 TLS 握手；空载 32 s 也有 4 次握手（间隔 6.0–9.3 s）；宿主侧一次握手 1.48–2.98 s。

假设依次量过去，前两刀都被数据否掉：

| 假设 | 改法 | 结果 |
| --- | --- | --- |
| 叶子签名是瓶颈 | leaf 换 Ed25519（CA 仍 P-256） | 宿主握手 1.43–1.77 s，没变——否掉；且浏览器与只报 ECDSA 的客户端直接 `NoSignatureSchemesInCommon`，最终退回 P-256 |
| 曲线是瓶颈 | 只留 X25519 | 暖机单次 963 → 167 ms；会话恢复后仍 ~600 ms——不是全部 |
| 套件哈希 | 只留 `*_SHA256` | 见下，这是主项 |

`[实测]` 设备内 CCOUNT 把一次握手拆成两趟 `process_tls_records`：ClientHello 一趟 **142 M 周期（593 ms）**，客户端 Finished 一趟 35 M（145 ms），8 个字节的 close_notify 也要 21 M（90 ms）——量级和数据量无关。而密码学原语都填不满：X25519 `complete()` 20 ms、P-256 62 ms、P-384 253 ms，Ed25519 签名 33 ms，AES-256-GCM 加/解密 1.6 KiB 各 2–3 ms，`getrandom` 96 B < 1 ms。

`[实测]` 同一颗核上的哈希吞吐：SHA-256 3 KiB **1 ms**，SHA-384 3 KiB **82 ms**（连测两轮都是 82），约 6,400 周期/字节。`rustls-rustcrypto` 的默认套件把 `*_SHA384` 排在最前，Node/OpenSSL 协商到的正是 `TLS_AES_256_GCM_SHA384`；一次握手的 transcript 与 HKDF 要过几 KiB 的 SHA-384，账全在这里。

修法四处，三处在 `tls.rs::config`，一处在 `LinkWatch`：

- `provider.cipher_suites` 只留 `TLS13_AES_128_GCM_SHA256` 与 `TLS13_CHACHA20_POLY1305_SHA256`（RFC 8446 要求每个客户端都实现 AES-128-GCM）。
- `provider.kx_groups` 只留 X25519：Node 默认选 P-384，其 `complete()` 要 253 ms；只剩 X25519 时它走 HelloRetryRequest，仍比 P-384 便宜。
- 打开 TLS 1.3 会话恢复：状态化 `session_storage` 64 槽（`iot_core::web::session::Sessions`）+ `send_tls13_tickets = 6`。六张票是浏览器对一个源并行开的 socket 数；槽位要容下「这次加载的 6 个连 + 它们各自新发的 6 张票 + 上一次加载正在拆的连接」——16 槽时并发恢复会互相挤掉（实测 6 并行只成 3/6），64 槽 6/6。
- 地址一拿到就预建 `ServerConfig`（`LinkWatch::note_address` 调 `secure()`）：P-256 叶密钥生成加 CA 签名实测 363 ms，不预热就叠在启动后第一次页面加载上（首连 1.04 s → 0.43 s）。

`[实测，最终构建：设备 [TLS] pass 探针 + 宿主 tls.connect]`（叶子 P-256）：

| 场景 | 改前 | 最终 |
| --- | --- | --- |
| 全新握手（宿主 `tls.connect`） | 1.42–2.98 s | 248–382 ms |
| 恢复握手（同一客户端重连） | —（tickets 当时关着） | 88–111 ms |
| 设备内 ClientHello 一趟 | 142 M 周期 / 593 ms | 196–203 ms（Ed25519 叶子时 129 ms） |
| 设备内客户端 Finished 趟 | 35 M / 145 ms | 11 ms |
| 页面 6 个并行 socket 的恢复 | — | 6/6 reused |

`[实测]` 音频窗口（最终构建，`media audio --secs 8–9`）：空载 15,893–16,132 Hz / 88–89 ms；流中一次全新握手 15,905–15,971 Hz / 285–397 ms；流中一次恢复握手 16,117–16,154 Hz / 152–215 ms；模拟页面加载（1 新 + 6 并行恢复）15,635 Hz / 324 ms；每 1.4 s 重连一次 16,077 Hz / 252 ms（改前 9.5–11.5 kHz / 619–770 ms）。同轮 `media video --fps 2` 1.82 fps、`media remote --fps 2` 2.00 fps、复位后 `media tone` 1.02x。一次全新握手的 P-256 签名本身约 200 ms，落在 512 ms 采集 lane 内；P-256 叶子的试跑里十余次见过一次 1,450 ms 的断口（设备侧那次的握手只有 367 ms），未能归因。

## 同 socket 队头收尾（2026-12-16）

`[实测，S3 + C6 最终构建，改动未提交]` 四处修正同一条控制 socket：音频先于状态 diff、`diff` 限速 100 ms、每条 WebSocket 消息整帧一次写（一条 TLS 记录）、媒体页只订阅 `roles,backed,audio,playback`（全量 `state` 仍完整；该局部订阅在 2026-12-17 已移除，见下节）。`DeviceStream.subscribe` 记住订阅并在每次重连 `hello` 后重发，媒体页卸载恢复全量；`frame_in_place`/`fields_mask` 与订阅重连各有单测。S3 与 C6 均已重建、烧录，启动日志无 panic/TLS 会话错误：S3 `[STACK] core 1 peak 2908 B of 8192 B`、页面挂载前堆 6,178,724 B；C6 页面挂载前堆 151,016 B。

同轮读数（期间链路有抖动：40 包 ping 最大 RTT 117 ms，更早一轮慢包 105–220 ms）：

- `media audio --secs 8` 三次：15,392 / 15,680 / 16,028 Hz，最长间隔 364 / 379 / 344 ms（低于 512 ms lane）；另有一次在 tone 失败后读到 2,105 ms 并因此退出非零。
- `media video --fps 2` 1.66–2.14 fps；`media page` 3.45–3.53 fps；`media remote --fps 2` 20 帧 / 10.01 s = 2.00 fps、上行 750 KiB、lane 保持打开。
- 复位后 `media tone` 0.80–1.00x：链路安静时 1.00x（16,069 Hz），抖动读数偏低是宿主按 20 ms 节拍发包时 WiFi 停顿让喇叭环干涸；浏览器一侧由用户确认声音与画面正常。

## 页面生命周期、设备音量与状态送达（2026-12-17）

`[实测，S3 + C6 最终构建，改动未提交]` S3 与 C6 重新构建并按各自分区表烧录；启动无 panic：S3 页面挂载前堆 6,178,720 B、core 1 栈峰值 2,908 B / 8,192 B；C6 `[PLAY] no speaker wired`、页面挂载前堆 151,012 B，`/api/v1/state` 返回 `volume=0`、`backed` 不含 playback。

- 浏览器（headless Chrome 打开控制台，注入记录 `WebSocket.send`）：启动与在「多媒体」/「系统」之间切页期间只发送 `hello`，没有 `media`/`sub`/`speaker` 命令；进 Media 页不再重置音量或发 `audio:false`。选 6.0 s WAV 点播后进度读数为 `0:01 / 0:06`，切到系统页 1.8 s 再切回为 `0:04 / 0:06`，播放不中断；期间收到 8 条 `diff`（`health`、`motion`）。停止只发 `{"t":"speaker"}` flush，时钟回到 `0:00 / 0:06`。
- Node WSS `/ws`（S3）：只发 `volume=43` 得 `{"volume":43}`（111 ms），diff 不带 `audio`；重连后全量 `state` 仍是上次设备接受的电平，说明音量归设备所有。开麦克风后 0.5 s 收到 25 帧、再 0.5 s 11 帧 `0x11`，其间只发 `volume=47` 的 diff 74 ms 到达并与 `level` 同帧；`0x15` 文件批次流中发 `volume=52` 的 diff 63 ms 到达，同时每秒 `health` diff 照常到达。该轮链路仍有抖动，单次延迟不是稳定基线。
- 听感与实播音色仍需人耳确认，见下面的限制。

## Round 17 文件批次 200 包 / 32 KiB（2026-12-22）

`[测试]` `0x15` 批次上限从 50 包 / 整帧 7 KiB 提到 200 包 / 整帧 <32 KiB，file 包 lane 从 128 槽扩到 256 槽，S3 控制 WS RX 从 8 KiB 提到 33 KiB（C6 无喇叭、DRAM 184 KiB，保持 8 KiB）。S3 的 TLS 入站/明文缓冲保持 16 KiB + 256 B：入站 TLS 记录仍 ≤16 KiB，大 WS 帧在 lane 接收缓冲里跨记录累积，不需要也不应把 TLS 记录缓冲一起放大。`MAX_FRAME_BYTES`、WS 帧头余量断言和工具/UI 批次常量同步更新；`speaker` 查询 ack 新增 `pcm_underruns`、`pcm_underrun_ms`、`rejected_batches` 并有精确 JSON 测试，工具解析器与 `media file` 校验全部计数。新增测试覆盖 flush 后新批次顺序、连续快速 seek 只保留最后批次、200 包整批入队且在有界 tick 内排空、120 ms 最大帧等待完整 PCM 环、PCM 中途欠载只在恢复时计数（尾部释放与 flush 不计）；`iot-core` 665 条、`iot-app` host 1097 条、`iot-tool --lib` 28 条覆盖，`moon run iot:check-s3`/`check-c6`/`check-host`、`cargo fmt --check` 和相关 `clippy -D warnings` 通过。`playback::control_loop` 每 2 s 的 `[PLAY] cadence` 日志带 `PCM underruns <n> (<ms> ms)`，正常为 debug，晚到 gap、新欠载或节奏 <95% 时升为 warn。

`[实测]` 最终 S3 构建复位启动日志正常（`[BOOT] 0 crashed boot(s)`、`[IOT] boot complete`、`[WATCHDOG] this boot is healthy`、`[INPUT] page is now Menu`，无 panic），页面服务挂载前堆余 6,181,876 B，显示栈峰值 20,528 B of 69,216 B，core 1 栈峰值 2,716 B of 8,192 B；C6 无喇叭路径在本轮早期构建上启动过（`[PLAY] no speaker wired`），最终改动以 `check-c6` 编译覆盖。S3 直连 WS 探针实测单条 200 包 `0x15` 批（23,459 B）被接受，`samples` 约 4.17 s 内 0→64,000，`dropped=0`、`flushes=0`、`pcm_underruns=0`、`rejected_batches=0`；flush 后 200 包批与连续两次 flush/seek 重启无拒绝/欠载，静置 2.5 s 后 100 包批 `samples` +32,000。S3 经 80 端口明文 HTTP/WS 的 Chrome 端到端在 12 s 文件上实测批量 200/10 切换、50% seek 发出 200 包帧（24,602 B）并 flush +1、批量 10 时 16 帧全为 10 包、重播后 40% seek 发出 200 包帧、快速拖动 flush +5 且 `samples` 持续前进，全程 `dropped=0`、`pcm_underruns=0`、`pcm_underrun_ms=0`、`rejected_batches=0`（详见 `records/iot/playback.md` Round 17）。串口捕获无 panic/警告；活跃 WS 会话下 33 KiB 控制 RX 的堆/栈余量仍未测。

## 浏览器上行 JPEG 与帧率上限（2026-12-23）

`[实测，S3 最终构建]` 设备端 `zune-jpeg` 解码耗时（临时串口打点，测完已删）：320×240 约 98–109 ms/帧，224×168 约 80–85 ms/帧。并发 10 s（`media remote` + `media audio` + `ping -i 0.2`）：

- 224×168 @3 fps：音频 14,036 Hz（请求 16 kHz），ping 42/50（16% 丢包）；@2 fps：音频 16,303 Hz，ping 49/50。
- 最终 320×240 @2 fps（两次）：音频 16,010 / 15,935 Hz，`remote` 20 帧 / 10.01 s = 2.00 fps，ping 49/50 与 50/50；@1 fps 音频 16,224 Hz，ping 45/50（链路抖动，音频未掉）。3 fps @320×240 历史实测音频 14.4–14.9 kHz、ping 18–22% 丢包。
- 因此 224×168 双线性放大没有换来可用的 3 fps，已撤回；两端固定 320×240 JPEG、`UPLINK_FPS_MAX = 2`，去掉设备端缩放与 `REMOTE_WORK_BYTES`。
- 设备摄像头最终实测：`media video --secs 8 --fps 3` 得 24 帧、3.00 fps 稳态、320×240 JPEG（质量 80，均值 11.4 KB、范围 10.9–12.7 KB；另一静态场景 7.6–35.4 KB，均在当时的 40 KiB 上限内），帧间隔 333 ms 均值 / 583 ms 最大，色度离群 0%。

## 可选 JPEG 预设（2026-12-23）

`[测试]` `a_grey_picture_is_one_component_and_decodes`（单分量 JPEG 可解且亮度正确）、`the_device_picture_scales_to_a_preset_geometry`、`a_smaller_browser_jpeg_scales_onto_the_panel`、`a_grey_browser_jpeg_decodes_into_the_remote_frame`、`camera_settings_accept_only_presets_and_clamp_quality`、UI `offers the same JPEG geometry and format presets in both directions` 与 `pushes camera settings to the device lane and browser uplink separately`；`iot-core` media/jpeg、`iot-tool media::tests`、`iot-ui` typecheck/media vitest 与 `iot:check-s3`/`check-c6`/`check-host`、`clippy -D warnings` 全部通过。

`[实测，S3 最终构建，同一直播场景]` 用 `/ws/video` 逐项切换并读 `0x13` 帧头 + SOF：`160×120` 灰度 q40 为单分量、约 1.05–1.14 KB；`256×192` 彩色 q60 为 3 分量、约 3.7–4.8 KB；再发非法几何 `200×150` + 灰度 q40，几何保持 `256×192`、格式切换为灰度、约 1.9–2.6 KB；`320×240` 灰度 q40 约 2.6–3.0 KB，彩色 q80 约 9.6–10.2 KB。`media video --secs 5 --fps 3` 在自定义会话结束后重新请求默认值，回到 320×240 彩色 JPEG（14 帧 / 2.55 fps steady，色度离群 0%）。重连后的第一帧可能仍是上一场留在 `Frame` 里的最新画面（帧头与像素一致，下一拍 320 ms 后换成新设置）；这是最新帧缓冲的既有行为，浏览器按帧头几何绘制。

`[实测，S3]` 浏览器上行用 ffmpeg 编出的 `160×120` 彩色（4:2:0）与 `256×192` 灰度 JPEG 交替按 2 fps 发 `0x17` 六帧，lane 全程保持 `OPEN`，设备仍能响应后续 `/ws/video` 会话；设备端实际玻璃显示仍需人眼确认（`[据称]`，见下）。预设不解除当时 320 ms 帧间隔下限；2026-12-24 起改为资源档位/预算模型（见下节），不再使用固定帧率上限，本次只验证字节数与格式按选择变化。

## 摄像头提速、资源档位与 footer 泄漏修复（2026-12-24）

`[实测]` 传感器上电表 `0xfa` 改为 `0x00`（divide_by = 0）后整屏约 10 fps，仍用 ratio 5 读 1616×1208 阵列、输出 320×240 满视野；`PIXEL_CLOCK_HZ` 仍 24 MHz。帧率提升与视野正交，`camera.md` 记录了完整的寄存器对照。

`[测试]` 设备流与浏览器上行不再承诺实际 fps，改为板无关的 `ResourceTier::{Low, Medium, High, Unlimited}`（ID `low`/`medium`/`high`/`unlimited`，默认 `medium`）与 `StreamBudget { bytes_per_second, work_ms_per_second }`：账本按时间累积，按实际 JPEG 字节与编码/解码耗时扣费，余额由负转正才放行下一帧，首帧直接允许，正余额封顶 1 秒，`Unlimited` 不设软件预算。`/ws/video` 的 `media` 消息用 `videoTier`/`remoteTier` 选择两条方向的档位（未知 ID 忽略，缺省保持当前值）；`iot-tool` 提供 `--tier`；UI 设备流与上行各一个下拉（`Device resource tier`/`Uplink resource tier`），移除 fps 控件、展示与 `DEVICE_FPS_MAX`/`UPLINK_FPS_MAX`，`MediaOptions`/`VideoAsk` 改传 `videoTier`/`remoteTier`。浏览器与工具按固定 100 ms 探测节拍发帧，设备端 `upload_budget`/`StreamLedger` 按档位拒绝超预算帧。预算由 BSP `S3_BUDGETS`（与 `DEFAULT_BUDGETS` 相同）标定：设备流 `low` 5,000 B/s + 60 ms/s、`medium` 10,000 + 120、`high` 18,000 + 200；上行 `low` 4,000 + 50、`medium` 8,000 + 100、`high` 16,000 + 200；`Unlimited` 不设上限。对应测试：`tiers_round_trip_their_ids_and_the_unlimited_tier_has_no_ceilings`、`the_first_frame_is_allowed_and_a_later_one_waits_for_its_debt`、`both_budget_axes_gate_and_unconstrained_axes_are_ignored`、`unused_credit_is_capped_at_one_second_and_cannot_bank_idle_time`、`a_zero_charge_still_waits_for_the_measured_work_axis`、`a_media_message_selects_each_direction_tier_independently`、`the_camera_requests_carry_only_the_selected_tier_id`、`the_remote_probe_uses_a_fixed_neutral_cadence`，以及 UI `offers resource tiers and probes the uplink at a neutral cadence`、`gives each camera direction its own resource tier`。

`[实测，S3 最终构建，320×240 彩色 JPEG 质量 80，亮场景 luma 92–94]` 复位后用 `iot-tool media video --secs 8 --tier ...` 顺序实测四档：

| 档位 | 帧数 / 观测帧率 | JPEG 均值（范围） | 帧间隔均值 / 最大 | colour-over-brightness |
| --- | --- | --- | --- | --- |
| `low` | 4 / 0.49 fps | 10,661 B（9,265–11,602） | 2,039 / 2,078 ms | 0% |
| `medium` | 9 / 0.98 fps | 11,513 B（11,218–12,217） | 1,022 / 1,265 ms | 1% |
| `high` | 15 / 1.77 fps | 11,430 B（11,332–11,670） | 566 / 692 ms | 1% |
| `unlimited` | 31 / 3.87 fps | 11,437 B（11,317–11,691） | 259 / 515 ms | 1% |

观测帧率只作实测结果，不是任何档位的承诺；实际节奏由帧字节和编码耗时对预算的扣费决定。

`[实测，S3 最终构建]` 浏览器上行并发（Node WebSocket 客户端 `--tier ... --secs=10 --period=100` + `media audio` + `ping -i 0.2`，各 10 s）：

| 上行档位 | Node 发出 / 连接时长 | 音频 | ping |
| --- | --- | --- | --- |
| `low` | 99 帧 / 12.09 s | 16,370 Hz，511 帧，最长 gap 275 ms | 38/50（24% 丢包），RTT 均 35 / 最大 220 ms |
| `medium` | 99 / 11.68 s | 16,351 Hz，513 帧，301 ms | 39/50（22%），均 39 / 最大 148 ms |
| `high` | 99 / 12.04 s | 16,256 Hz，504 帧，353 ms | 37/50（26%），均 69 / 最大 329 ms |
| `unlimited` | 99 / 20.98 s | 13,448 Hz，420 帧，478 ms（工具 exit=1） | 33/50（34%），均 70 / 最大 221 ms |

同轮临时串口计数（与最终固件同行为，测后已删）按预算拒收超限帧并记录实际消耗：`low` 8 s 接受 5 帧 / 25,736 B / 458 ms；`medium` 增量约 9 帧 / 47,142 B / 832 ms；`high` 增量约 18 帧 / 94,572 B / 1,634 ms；`unlimited` 40 帧 / 4 s。空载基线本身抖动明显（两次 10 s 音频：15,912 Hz / 最长 gap 1,128 ms / 工具 exit=1 与 16,262 Hz / 141 ms；同时 ping 48/50 与 49/50、RTT 均 95 / 33 ms、最大 987 / 192 ms），链路抖动下四档并发均出现 ping 丢包；把探测节拍补测到 500 ms 时 `low` 为 19 帧 / 10.77 s、音频 16,478 Hz / gap 237 ms、ping 46/50（8%），`unlimited` 为 19 帧 / 10.76 s、音频 15,904 Hz / gap 353 ms、ping 39/50（22%），说明降低节拍可减小入站负载但不能消除链路抖动。**当前限制**：固定 100 ms 探测节拍使设备端按 10 帧/s 接收（JPEG 约 50–110 KB/s 入站、经 TLS 解密后才由上行账本拒绝），预算只限制解码/执行器工作与保留后的字节，不限制无线电入站负载；若需进一步降低入站消耗，需要拉取/背压协议，或在浏览器侧按档位降速（会重新把档位与请求节拍耦合）。

`[测试]` 浏览器查看设备摄像头时 JPEG 底部间歇带出设备 footer 的根因是 S3 内部 DRAM 不经 D-cache，`FrameRing`/`SpiDma` 的 cache 操作是 no-op；Stream 分支在 DMA 未完成（`FrameAdvance != Fresh`）时仍 `paint_footer` 写共享 `FRAME_ARENA` 底部 12 行，随后 `Fresh` 编码把 footer 编进 JPEG。修复为 `iot-core` 的 `CapturePass::{Running, Gated}` 与 `footer_safe()`：`Running` 拍不写 footer、直接返回，时钟门控后的 `Gated` 拍才 `paint_footer`；`a_running_capture_forbids_writing_the_footer_into_the_dma_buffer` 回归测试钉住该约束。最终构建四档全部保存帧底部 320×12（y = 228..239）无 footer（亮场景 max 209.8–232.0、mean 77.3–111.7、相邻像素 edge 2.48–4.54；旧泄漏帧 max 255、edge 20.5），细节见 `camera.md`。

`[测试/实测]` 画质上限开放到 100% 后，320×240 彩色 4:2:2 q100 的随机最坏帧在 host 为 203,602 B，超过旧 128 KiB 候选，因此 `CAMERA_MAX_BYTES`、`REMOTE_JPEG_MAX`、`UPLINK_JPEG_MAX` 与两侧 WS 帧/接收缓冲统一为 256 KiB（262,144 B）；测试 `a_full_size_quality_100_frame_fits_the_camera_cap` 断言最坏帧 >128 KiB 且 ≤256 KiB。真机首次 q100 时设备流 WS 被关闭，根因是 `web/ws.rs::frame_in_place` 对 >65,535 B payload 返回 `None` 使 `stream_video` 结束会话；`FRAME_HEAD` 增至 10，`frame_in_place` 与 `send_split` 支持 RFC 6455 64-bit 长度（127），`web::ws` 单测覆盖 65,536 B 大帧。修复后 S3 `unlimited` 档 q100 连续 10 s 出 17 帧，JPEG min 62,869 / mean 约 90,291 / max 189,512 B，帧间隔均值约 515 ms，首帧 1,613 ms，全部 <256 KiB；保存帧为 320×240 三分量 baseline。细节见 `camera.md` 同日期节。

`[测试/未验证]` 采集 stall 时旧固件只重挂 DVP 链（`rearm()`），传感器仍停流；新增 `SensorStart::recover`，S3 调 `Gc2145::reinit` 重放软复位与完整上电表，`check_stall` 在 `STALL_MS = 400 ms` 后按 `SENSOR_RETRY_MS = 5_000 ms` 冷却触发恢复，成功清 fault 并重新 `rearm()`，失败交回页面重试；`reinit_replays_the_reset_and_power_on_table_on_a_running_part` 覆盖重放顺序。真机本轮未再次复现 stall 验证恢复日志，详见 `camera.md`。

## 未验证与已知限制

- `[据称]` 浏览器在 `https://vanling.local` 下的 `getUserMedia`、`AudioWorklet` 与自签警告的点击路径；本轮设备的媒体路径已由 Chrome 经明文 HTTP/WS 自动验证，但 HTTPS 域名下的浏览器路径仍需人手点一次。
- `[据称]` macOS 对 `vanling.local` 的解析：`dns-sd`/`ping` 没有结果、`dig @224.0.0.251` 超时。mDNS 报文本身有单元测试，但“系统能解析”没有证据；解析不了时只能按证书 SAN 用 IP 直连，浏览器会警告。
- `[据称]` 设备面板上浏览器摄像头的实际颜色（人眼）：整帧已被 `/ws/video` 接受且 lane 保持打开，`blit_rgb565` 有单测，但“玻璃上的红蓝分屏看起来对”只能由人确认。
- `[据称]` 喇叭实际出声与音色（人耳）：RMS 与时长只能证明“有声音按计划播出”，证明不了听起来正常。
- mDNS 响应器**不做探测与冲突处理**，也不回答 AAAA/NSEC 之外的服务发现；同一链路已有 `vanling.local` 时行为未定义。
- 不含 IPv6、TLS 1.2、客户端证书；TLS 1.3 套件只有 AES-128-GCM-SHA256 与 ChaCha20-Poly1305-SHA256，密钥交换只有 X25519（理由见上）。
- 固件只带 gzip 的 SPA；测吞吐要 `curl --compressed`。

## 复现

```sh
# 浏览器：先从设备下载锚，再访问域名或地址
curl --noproxy '*' -o ca.der http://192.168.1.136/ca.der
open ca.der                                    # 钥匙串：系统 → 始终信任
open https://vanling.local

# TLS、静态资源与锚
curl --noproxy '*' --cacert ca.der --compressed \
  -o /dev/null -w '%{http_code}\n' https://vanling.local/
curl --noproxy '*' --cacert ca.der \
  https://192.168.1.136/ca.der | cmp - ca.der

# C6：iot:flash 带 --monitor，非交互 shell 里 espflash 会报
# "Failed to initialize input reader"，所以直接调 espflash、不加 --monitor
cd apps/iot && espflash flash --chip esp32c6 --flash-size 8mb \
  --partition-table partitions/esp32c6-devkitc-1.csv -a hard-reset \
  --port "$IOT_PORT" target/riscv32imac-unknown-none-elf/release/vanling
```

WS 与媒体的探测用 Node 24 的 `tls.connect` 加手写帧就够（系统 Python 3.9 只带 LibreSSL，没有 TLS 1.3，连不上）。设备 `key` 是一台一个、重启不变（S3 与 C6 各不相同），串口 `[WEB] device key` 会打印。
