+++
title = "HTTPS、WebSocket 与实时媒体记录"
weight = 68
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# HTTPS、WebSocket 与实时媒体记录

控制台现在同时承载页面、设备状态和双向音视频：443 上的 TLS、`/ws` 上的 WebSocket，以及挂在同一 socket 上的四个二进制媒体通道。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 为什么必须是 `https://vanling.local`

`getUserMedia` 只在 **secure context** 里存在。`http://192.168.x.x` 不是，`http://localhost` 是，但设备不在 localhost 上；因此站点必须走 HTTPS，而不能只把 WebSocket 升级成 `wss`。

HTTPS 只解决 scheme，浏览器还要验证 **URL 的主机名与证书 SAN 一致**。站点的地址由 DHCP 决定，构建期不可能写死；叶证书每次开机把**当前地址**写进 SAN，同时保留 `vanling.local`，固件再跑一个只回答 `vanling.local A` 的 mDNS 响应器。所以 `https://<ip>` 与 `https://vanling.local` 都能直接打开。

- 配网 AP 仍是纯 HTTP（`http://192.168.4.1`）：它只负责把凭据交出去，不需要媒体，也就没有 secure context 的问题。
- 不装 CA 时相当于自签，浏览器给一次可继续的警告；装锚后无警告，页面保持 secure context。锚从 `http://<ip>/ca.der` 下载，这是 80 端口唯一返回正文的请求。
- 手机与桌面的警告文案和点击路径没有逐项记录。`[据称]`

## 证书与密钥

设备自己签：首启（`creds` 记录里没有 CA 标量）生成 P-256 CA，私钥 32 B 存进 `creds` v4；叶密钥每次开机重新生成、不落盘；两者都在片上用 `p256` 做 ECDSA-SHA256。仓库里的 `apps/iot/crates/app/certs/` 和 `include_bytes!` 已经删除。

- CA 与叶证书的有效期都固定为 2026-01-01 到 2036-01-01。服务器只签名，不验证自己的链；`TimeProvider` 固定为 2026-01-01，TLS 1.3 ticket 关闭，固定时钟才不会让 ticket 年龄失真。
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
- 80 端口只做两件事：`GET /ca.der` 回明文 DER，其余 301 到 `https://<host><path>`；`Host` 头优先，没有就回落到当前 IPv4。配网 AP 仍是纯 HTTP，不加这条监听。
- S3 的 `PRODUCT_HEAP_BYTES` 从 512 KiB 提到 6 MiB（8 MiB PSRAM 的余量留给媒体）；16 条全忙约 1.4 MiB。
- **收尾的排空预算必须盖住一次重传**：TCP 只保证字节流按序到达，而 TLS 记录要整条才能解密，所以一条 16 KiB 记录被丢掉一个段时，对端在补齐前拿到的明文是零。smoltcp 的 RTO 从 1 s 起、丢一次翻倍，`settle` 原先给 1 s 就 `abort`，正好卡在重传之前：`[实测]` CSS 16,845 B 的答案写入只用 38 ms，收尾时 `send_queue` 停在 5,633 B 一动不动，1 s 到点复位，客户端 15 s 后收到 0 字节。现在给 10 s，复位前把残余字节数打进 debug 日志。
- 站态的 TX 缓冲 24 KiB 只是**应用侧**的上限；真正一次能压给电台的帧数由 `esp-radio` 的 `TX_QUEUE` 与驱动的内部堆决定。这块板给电台 48 KiB 内部堆（15.5 KiB `dram_seg` + 32 KiB 收回的 dcache），6 个动态 RX 缓冲之后实测还剩 14.3 KiB（`driver heap 14300 B of 48640 B left after init`）。`TX_QUEUE` 仍是 4：rc.0 的 `WIFI_TX_RETRY`（默认开，`.cargo/config.toml` 钉住）把被拒的帧留在队列里等下次轮询，不再像 beta.1 那样交出去就消失。`MAX_BURST_SIZE` 由 3 调到 4，等于 4 个动态 RX 缓冲：只改下行一次取多少，不多占堆，也不动 TX 队列。`[实测，beta.1 时代]` CSS 的 12 帧突发约有 11 KiB 被 ACK、其余靠重传补上，说明瓶颈在丢包，不在「突发过大」。
- `[实测，2026-12-13]` 改完排空预算后同一条 CSS 在 S3 上 6.7–11 s 完整到达（此前 0 字节后复位），190 KB 的 JS 31 s（≈6 kB/s）；同一时刻这条链路 ping 0 % 丢包但 RTT 24–738 ms。**同一份资源在 C6 上只要 0.125 s**（190 KB 的 JS 0.83 s，≈230 kB/s），两颗板连同一个 AP、同为 channel 11、RSSI −52…−61，所以 S3 上剩下的慢是这块板子的射频，不是这条写入或收尾路径。
- `[实测，2026-12-14]` **rc.0 + `codegen-units = 16` 的产品镜像**把这条路径跑到了头：握手 1.42 s（P-256 + `rustls-rustcrypto`，S3 上占掉整条请求的一半），190,004 B（gzip）的 JS 整条 2.57 s，扣掉握手约 160 kB/s；同一条连接上的下一个请求（CSS 16,845 B）78 ms，≈216 kB/s。落盘解压后 631,704 B，与 `apps/iot-ui/dist` 里的文件逐字节一致（TLS + gzip + 分块都没坏）。同一次开机：`/` 200（**必须带 `Accept-Encoding: gzip`，否则 406**——固件只带 gzip 的那一份）、`/ca.der` 200 341 B、80 端口 301 到 `https://192.168.1.136/`。C6 档不带 `tls`（`esp32c6-devkitc-1` 只有 `wifi`），所以它只有 80 端口的明文页：`/` 200（同样只带 gzip 的那份），`/ca.der` 没有这条路由、落到 SPA（开机 1.2 s 起页面、5.7 s 拿到地址）。那之后它已经带上 `tls`，见下面的 C6 产品档。

## WebSocket 会话

握手由 `ws.rs` 自己完成：`Sec-WebSocket-Accept = base64(SHA-1(key + GUID))`，`sha1` 是为此新增的唯一哈希依赖，base64 约 20 行手写，避免再引一个 crate。客户端收到的第一条文本必须是 `{"t":"hello","key":"<本次开机的 key>"}`，5 秒内不通过就 `1008` 关闭；通过后回 `{"t":"ready"}`。

服务端消息：

| 消息 | 语义 |
| --- | --- |
| `state` | 完整状态，顶层 12 组：page/link/roles/backed/lights/backlight/glow/audio/playback/muted/dropped/health |
| `diff` | 只带变化且被订阅的组；空 diff 不发 |
| `sub` | `{"t":"sub","fields":"link,health"}` 设订阅；字段名用逗号或空格分隔，未知名字忽略；全空返回 `err` |
| `op` | 复用 HTTP 的动作分派：`{"t":"op","op":"light",...}` |
| `media` | `{"t":"media","audio":bool,"video":bool,"remote":bool,"fps":1..10,"volume":0..100}` |
| `ack` / `err` | 带客户端给的 `id`（有则回） |

- 状态在 25 ms 的 tick 上比较；只有变化才发送。首次 `state` 与 `sub` 后都会重发全量，避免客户端拿旧缓存做 diff 合并。
- 会话不受 `ANSWER_BUDGET`（30 s）约束：那是 HTTP 写入和扫描流的上限，长连接只受写超时与 socket 错误约束。
- 连接结束（任何路径）都会 `media::want(0)`，板子停止打包没人看的帧；UI 断线时也会停麦、停摄像头并复位开关。
- 帧解析拒绝分片、未掩码和超长帧；`ping` 原样回 `pong`；正常关闭回 `1000`。
- **写循环按“有没有进展”计数，不按尝试次数**：摄像头一帧约 20 KB，要分两条 TLS 记录；加密下一条之前 rustls 会先把对端已经到达的记录交出来（`ReadTraffic`），这些交接同样是进展。早先按固定 4 次重试判定 `Busy`，视频一开就把会话踢掉（串口 `[TLS] the write stayed blocked ... state read`）。现在把“读出了字节 / 产生了记录”都算进展，只有连续 8 次毫无进展才断开；一帧写入超过 `WRITE_BUDGET`（2 s）视为对端不读，直接断会话，否则同一个任务上的 HTTP 会跟着卡死。`[实测]` 修复后同一场景会话不再中断。

## 状态文档

`/api/v1/state` 与 WS 的 `state`/`diff` 是同一个 `WebState`；2026-12-14 补了三组：`input`（`down`/`x`/`y`，屏幕坐标）、`motion`（`accel` 三个 mG、`gyro` 三个 0.1 °/s、`valid`）、`level`（A 加权麦克风 RMS，LSB）。三组各有 `FIELD_*` 掩码并参与 diff；没接运动部件的板子上 `motion` 全零、`valid=false`。

## 媒体帧

四个二进制通道共用一个 WebSocket，首字节是 lane：

| lane | 方向 | 载荷 |
| --- | --- | --- |
| `0x11` | 设备 → 浏览器 | 16 kHz μ-law 采样；每 25 ms 一个 tick，把 lane 里攒的样本一次发完（每帧约 400 B，均值 ≈ 16 kB/s） |
| `0x12` | 浏览器 → 设备 | 16 kHz μ-law；麦克风按音频回调、文件按 50 ms 一帧，两条都进同一 lane |
| `0x13` | 设备 → 浏览器 | `[0x13,w_hi,w_lo,h_hi,h_lo,jpeg]`，`w=160`、`h=120`，baseline 彩色 JPEG（4:2:2，质量 40，单帧上限 16 KiB） |
| `0x14` | 浏览器 → 设备 | `[0x14,w,h,packed]`，`w=80`、`h=60`，4 bit/像素，每字节两个像素，高 nibble 在前 |

设计取舍：

- **设备上行 160×120 彩色 JPEG**（4:2:2，质量 40，单帧上限 16 KiB）：色度按 2:1 横采样，两个亮度块配一个色度块，颜色回来只多约一成字节；实测 1.3–4.5 kB/帧，`CAMERA_MIN_MS` 把流的不求快于 500 ms 一帧（一次采集含唤醒、整帧读出与编码约 160–260 ms，时钟只在采集时开）。页面请求的 10 fps 也被 `camera_ms()` 夹到 500 ms。编码走堆缓冲，不占主栈；流式期间本地面板不画面面（`WANT_VIDEO && !WANT_REMOTE` 只采集与编码），浏览器自己的摄像头（`WANT_REMOTE`）才逐帧画。浏览器上行仍是 80×60、4 bit、5/10 fps ≈ 24 KB/s；音频 16 KB/s。
- 设备麦本来就是 16 kHz，线上不再降采样；`AUDIO_SAMPLES`（128 ms）只是每次取样的上限。
- 视频“最新帧优先”：`Frame` 用奇偶 `seq` 检测撕裂，慢读者拿到的不是半帧；lane 落后超过缓冲时丢最旧并记 `dropped`。
- **视频帧不占音频的坑**：每个 tick 先发麦，再在 tick 起点检查发送队列——队列不超过 `SEND_QUEUE_LIMIT`（12 KiB，半个 TX 缓冲）且剩余容量装得下整帧加 64 B 记录开销才发，否则本帧丢弃并 `delivered()` 让采集翻页。队列读数在 tick 的麦帧写入之前取，否则麦本身就会把队列看成忙、整场丢掉视频。丢一帧只少一张图，不关会话，也不把 HTTP/音频排在它后面。
- **设备摄像头由媒体 lane 决定，不由当前页决定**。`ScreenRenderer` 用 `media::WANT_VIDEO | WANT_REMOTE` 判断“相机占用画面”，UI 打开视频或浏览器摄像头上行即可出帧，用户可以停在任何页；流结束（`want(0)`）时强制重画用户所在页，把摄像头画面换回去。旧实现看当前页，导致“必须先进 Camera 页才有画面”，且离开页面后停在最后一帧摄像画面上。
- **停驻的帧循环由 `MediaWake` 拉起**：`media` 消息写入后 `wake_render()` 触发 `Signal`，协调器用 `select5` 把 `RenderSet::wake()` 插进这次 tick，否则页面静止时 renderer drive 是 `Idle`，新帧只能等下一次页面交互。
- 通话录音不受页面约束：`DemandSystem` 在 `media::wanted() & WANT_MIC` 时把 AUDIO 的 claim 强制为 `Continuous`，否则页面的需求会把采集停掉。
- **发送跟着 25 ms 的循环 tick 走，不按固定 50 ms 切**：绘制会周期性占住 executor（实测每 2 s 有 0.7–0.8 s），固定周期的定时器只能补上开头一帧，余下的样本被 lane 丢掉，线上就低于 16 kB/s（8 kHz 档实测曾只有 5.9 kB/s）。改成“每个 tick 把 lane 里攒下的全发”，迟到的 tick 由 `MIC_SAMPLES`(192 ms) 和 `SPEAKER_BYTES`(128 ms) 两个 lane 兜住。
- 喇叭端 `Live` 源把 μ-law 解成 48 kHz：相邻两个 16 kHz 样本之间线性插值，输出限幅到 ±23,000 LSB 给小功放留余量；3 秒没有新字节就静音退出，把喇叭还给页面提示音。欠载时不补 0 而保持上一样本：样本本该连续，跳 0 就是一次可听的 click。

## 16 条 socket 的 future 会撑爆主栈

`[实测，S3 2026-12-15]` 页面服务器把 16 条 `serve_socket` 直接 `join_array` 进调用者的帧：进 Camera 页开流的那个 tick 里这一帧量到 **125,344 B**，而主栈只有 68 KiB，于是复位/假死（串口没有一行，网络整个不通，像是板子挂了）。把每个 lane 先 `Box::pin` 成 `[Pin<Box<dyn Future + '_>>; N]` 再 `join_array` 之后，同一路径降到 **14,744 B**（`begin_connect` 从 130,784 B 到 16,736 B），`[DISPLAY] stack peak 22416 B of 78720 B`。

守卫不新增 state：`hold` 每轮调 `note_stack_high_water()`，网络帧因而并进同一条高水位统计，回到旧形状就会在日志里看到峰值跳回六位数。

## 麦克风默认不录

浏览器侧的媒体页 `talking` 默认 `false`，挂载时发出的 `media` 是 `audio:false`——设备麦不在 UI 里默认开录（设备自己的 Audio 页仍由它的按键决定）。`WANT_MIC` 只门控推送；关掉时 WS 发 `AudioIntent::Stop`，设备页不会继续显示“录音中”。连接断开时 `stopMicrophone` 同时停掉浏览器采集，避免 socket 掉了却还在推。

## 媒体自检（`iot-tool media`）

这些缺陷原本只能靠耳朵和眼睛判，现在由宿主侧命令给出数字并以非零退出码判失败：

```sh
moon run iot:tool -- media audio --host 192.168.1.136 --key <key> --ca <ca.pem> --secs 4
moon run iot:tool -- media video  ...   # 至少一帧；几何、亮度、色度、块缝、色度离群
moon run iot:tool -- media page   ...   # 先切到 Menu，再要求仍出帧且 state 不在 Camera 页
```

- 走 `openssl s_client -quiet` 加手写 WS 帧，不引第三方 WS 依赖；`zune-jpeg` 独立解码 `0x13` 帧，避免用自家编码器自证。
- 音频判据：稳态速率用“首帧到末帧”计算，启动慢 tick 不算慢放；单帧间隔超过 192 ms（lane 长度）判丢样本；均值电平只报告不设阈值。
- 视频判据：`160×120`，以及 `colour-over-brightness`（近邻像素色度步进大于亮度步进而亮度几乎不动的比例）不超过 4%；`colour` 平均值与块缝只报告——暗场景里它们会误判，字节序错时 `colour-over-brightness` 却是 9.5–13.7%（好帧 0.0%）。`page` 还会读 state 的 `"page":{"name":...}`，停在 Camera 页即失败，因为那证明不了解耦。
- 连接前先 `TcpStream::connect_timeout` 探端口：`s_client` 没有连接超时，板子正在复位时旧实现会一直挂住。

`[实测，S3 2026-12-15]` `media audio` 多次得 15.7–16.0 kHz、最长间隔 68–139 ms；`media video` 在 Menu 页得 1.8–2.2 fps、`160×120`、色度离群 0%；`media page` 先切 Menu 后得 2 帧、`page menu`。C6 没有摄像头与麦克风，两条都以非零退出，属于正确判失败。

`[实测，S3 2026-12-15]` **停在 Camera 页时麦克风会丢样本**：预览每帧都要整屏采集与重绘，采集 lane 被饿住 207–562 ms（超过 192 ms 的 lane 长度就是丢）。同一块板在 Menu 页同一条命令 65–90 ms、0 丢。所以 `media audio` 前先 `media page` 把设备从 Camera 页带走；这不是判据放宽，是那条路径的真实读数（视频开着时的分辨率与代价见上文 hazard）。

## 音量

`SpeakerOp::SetVolume` 一路传到 ES8311：

```text
REG_DAC_VOLUME(0x32) = DAC_VOLUME_MIN(0x5B) … DAC_VOLUME_MAX(0xB3)    // 0 → −50 dB，100 → −6 dB
```

上电默认仍是 60%（`DAC_VOLUME_60 = 0x97`）；百分比只在这个 −50…−6 dB 档上滑动，顶端不给 0 dB，因为小功放在满幅时会削顶。`Es8311` 缓存百分比，`start()` 与重试之后重新写入，避免被 START 表里的默认值盖掉。页面滑块提交时才发 `media.volume`，拖动过程不刷寄存器。浏览器里听到的设备麦另有一个本地 `GainNode` 音量，与设备喇叭互不影响。

`[实测]` 滑块一度完全无效：`BoardSpeaker` 没有转发 `Speaker::set_volume`，调用落到 trait 默认实现直接 `Ok(())`，日志说“接受”，`REG_DAC_VOLUME` 从未被写。转发到 `Codec` 之后，`RecordingCodec` 测试钉住“百分比确实换成寄存器值”，`Silent` 仍返回 `Ok` 让无声卡板子不报错。

## 浏览器一侧

- `MediaSession` 用 `AudioContext` + `ScriptProcessorNode`，不引入音频库；μ-law 编解码手写，环形缓冲丢最旧样本，播放侧按 `context.sampleRate` 做分数步长线性插值（44.1 kHz 不再按取整的 ÷3 放慢）。
- 浏览器麦克风先过 7 kHz 低通再按真实比率分数步长降到 16 kHz，相位跨回调保留；`autoGainControl` 关闭，静音房间不再被 AGC 抽上来削顶。
- 文件先 `decodeAudioData`，再用 `OfflineAudioContext(1, n, 16000)` 重采样到 16 kHz，按 50 ms 定时发 `0x12`（每帧 800 B）；文件播完停表并回调 UI。
- 浏览器摄像头画到 80×60 的离屏 canvas，取亮度高 4 位打包，按 UI 的 5/10 fps 发 `0x14`。
- 设备画面画到 canvas 上，浏览器负责放大显示（`image-rendering: pixelated`）。
- 非 secure context 时媒体页顶部给一条黄色提示，并链到 `/ca.der`：固件把证书锚当静态字节发出去，浏览器不必回仓库找文件。

## C6 产品档：同一套 HTTPS 页面

`esp32c6-devkitc-1` 从 2026-12-14 起带 `tls`，与 S3 走同一条页面路径。C6 没有 PSRAM，堆只有内部 DRAM，所以这档靠三件事凑出空间：

- **主栈抬进 `dram2_seg`**：`crates/app/linker/esp32c6-main-stack.x` 把 `_stack_start`/`_stack_start_cpu0` 放到 `dram2_seg` 顶部减 8 KiB（ROM 的 boot stack），用 `ASSERT` 钉住 `0x4087C610`。数据、`.bss` 和主栈原本正好填满 `RAM` 区间，抬栈后 `.bss` 里的堆数组多出 56 KiB。
- **堆 128 → 184 KiB**（`DRAM_HEAP_BYTES` 与 `PRODUCT_HEAP_BYTES` 同步）。
- **按芯片分档的 TLS 与 socket 缓冲**：S3 仍是 16 KiB 记录、12/24 KiB socket；C6 是出站 4 KiB、入站与明文 8 KiB、socket 4/6 KiB，3 条页面 socket。riscv 目标补了 `--cfg getrandom_backend="custom"`，`main.rs` 的 RNG 后端同时覆盖 `esp32c6`。

`[实测，2026-12-14]` C6 开机：`[HEAP] 188416 B at 0x40823470 in internal DRAM`、`[TLS] the page serves the certificate this part keeps`、关联后 `153808 B of heap free before the page server mounts`；`_stack_end 0x4085A680` → `_stack_start 0x4087C610`，主栈 139,152 B（下限 57,344）。本次镜像应用区 `2,414,080/6,291,456 B`（38.37%）。`https://192.168.1.158/` 200（274 B，须 `--compressed`）、`http://192.168.1.158/ca.der` 200（340 B）、`/api/v1/state` 带 `X-Device-Key` 返回完整文档、`/ws` 握手后 `hello`→`ready`。

烧 C6 必须带 `--partition-table partitions/esp32c6-devkitc-1.csv`：不回传这张表时 espflash 写默认布局，设备会报 ``this board's table has no `creds` partition``，已存网络看得到、用不上。

**摄像头不应答时 Camera 页会把整机拖死是 hazard**：这块板的传感器偶发在开机探针里读不到（`[HW] camera absent`），页面按 `SENSOR_RETRY_MS`（5 s）重试 bring-up，而每次重试都在单线程 executor 上阻塞数秒。实测切到 Camera 页后 HTTP 连续 30 s 以上无响应、只能复位（当时的 320×240 会话）。与 JPEG 改动无直接关系，但长会话更容易撞上。

**视频期间音频被 page repaint 饿住是 hazard**：面板重绘一次可占住 executor 数秒，`MIC_SAMPLES` 只有 192 ms，超出的采集样本被 lane 丢掉；320×240 视频开着时音频实测只剩 0.6–3.0 kB/s。160×120 档、3 fps 请求下实测 9.4 kB/s（视频同时在传），仍不到 16 kB/s；再往上要靠给 lane 扩容或把重绘让出 CPU，两者都要先量主栈余量。

**入站 8 KiB 是 hazard**：rustls 0.23 没有 RFC 8449 的 `record_size_limit`，`max_fragment_size` 只限出站，对端仍可发 16 KiB 记录把这条连接打错。这个页面发出的请求与 WS 帧都很小，实测没触发；接大 POST 或别的客户端前先量一遍。

**视频负载下新连接偶发直接 000 是 hazard**：`[实测，2026-12-14]` 3 fps 视频 + 音频的 20 s 会话里，4 次尝试中有 1 次在约 7 s 后 curl 新连接立即 000（0.000 s），随后 1 次 8 s 超时；当时 WS 画面与音频仍在走，复位后 HTTP 恢复。另外 3 次同样负载的每批 7 个探测全 200。与之前记录的 S3 会话级卡死同型，尚未定位到视频路径还是电台侧。

## 台架实测

- `[实测]` TLS 1.3 握手与校验：`curl --noproxy '*' -o ca.der http://<ip>/ca.der && openssl x509 -inform DER -in ca.der -out ca.pem`，再 `curl --noproxy '*' --cacert ca.pem --compressed https://<ip>/` 得到 200；不带 `--compressed` 回 `406 this build carries only gzip`。`/ca.der` 返回运行时拼出的 CA DER（341 B），与串口打出的 SHA-256 指纹一致。仓库里不再有任何证书文件，锚只从设备取。
- `[实测]` WS over TLS：101 与 `Sec-WebSocket-Accept` 正确；`hello`→`ready`、全量 `state`、`sub`→`ack` 且只发订阅组的 `diff`、`op page camera`→`ack` 加 page diff。
- `[实测，8 kHz 档]` 设备麦：`media audio` 后 `0x11` 稳定 ≈ 8 kB/s；迟到的 tick 把攒下的样本一次发完，单帧实测 120–1024 B。16 kHz 档的字节数按 2 倍计。
- `[实测，2026-12-14]` 设备摄像头：进 Camera 页并开 `video` 后 `0x13` 为 160×120 JPEG，单帧 1.3–4.5 kB（质量 40），`djpeg`/`identify` 认作 8-bit 灰度 baseline（本轮之前）；改为彩色 4:2:2 后同尺寸单帧约 1.5–4.5 kB，`identify` 认作 8-bit sRGB，纯色块回读的 RGB 与输入相差 < 10。按 3 fps 请求、时钟只在取帧时开，三次独立会话 18–19 帧 / 16.2–16.7 s = 1.11–1.14 fps，音频 9.2–9.4 kB/s，期间每次 7 个 HTTP 探测全 200（1.9–7.4 s）；没有视频帧被发送门限丢弃，也没有 `no descriptor completed`。此前 320×240 / 质量 60（19,402–22,196 B/帧）时同样负载只有 0.37–1.4 fps、音频 0.6–3.0 kB/s，会话结束后 HTTP 还有约 10 s 不应答。
- `[实测，2026-12-15]` 彩色 4:2:2 流（S3，5 fps 请求）：单帧 3243–4628 B（均值 3763 B），`identify` 认 160×120 sRGB TrueColor；26 帧 / 16.76 s = 1.55 fps，音频 13.6 kB/s，会话结束后 HTTP 200 用 2.2 s；没有 `no descriptor completed`，也没有视频帧被发送门限丢弃。首帧编码 37 ms（`[CAM] streaming 160x120 jpegs, first 3698 B in 37 ms`）。
- `[实测，2026-12-15]` 设备喇叭音量：`media.volume` 依次 100/0/100 时串口 DEBUG 日志出现 `[WS] speaker volume 100%` / `0%` / `100%`（无 `volume refused`），同一会话 `[WS] the browser's voice took the speaker`；`Live` 的 800 B 整帧不再被截断由单测 `a_whole_800_byte_wire_frame_is_taken_before_the_next_feed` 钉住。
- `[实测]` 音量与 `Live` 源：串口可见音量写入和“浏览器声音接管喇叭”，放音期间麦克风 RMS 从 ≈ 80 抬到 ≈ 250，持续时长与发送时长一致。
- `[实测]` **上行音高**：Mac 扬声器放 440 Hz，设备麦回采峰值 438 Hz（Goertzel，1.6 s 窗）。μ-law 编解码不变调。
- `[实测，纯 HTTP 档]` C6（当时未带 `tls`）：`/` 200、`/ws` 101、`hello`→`ready`、`media` 被接受；无麦无摄像头所以 0 帧，连发 2 s `0x12` 不崩也不刷日志。
- `[实测，8 kHz 档]` 音频与视频各自的速率：只开麦时 162 帧 / 6.84 s = 7.8 kB/s（接近当时 8 kB/s 的上限）；摄像头页在画并同时推视频时，麦掉到 ≈ 4.3 kB/s、视频 ≈ 2 fps。会话本身不中断，掉的是采集 lane 在上游被占住时溢出的样本——`MIC_SAMPLES` 只有 192 ms，而这台板子在这条路径上会整段地不给 WS 任务时间。
- `[实测]` 打开摄像头页不会再把媒体会话踢掉；这一点由上面的写循环修复保证。
- **两个方向都是 16 kHz μ-law**（2026-12-14）：设备麦本来就是 16 kHz；浏览器播放按 `context.sampleRate / 16 kHz` 的分数步长插值，设备 `Live` 按 48 kHz/16 kHz = 3 线性插值。
- **提示音叠加**：`playback::start` 把提示音放进 `CUE`，`Mix` 逐样本饱和相加，不再抢占正在播的浏览器语音；单独响的提示音仍按一支源结束上报 `Finished`。

### 判音高不要用设备自己的喇叭

设备放音时麦克风看到的是 AEC 之后的残余：既有回声抵消留下的失真，也有这块板固定的 ≈ 3.78 kHz 杂散（逐点交替，看起来像 220 Hz 的包络）。在这个窗口里做 Goertzel 会读出 220 Hz（发的是 440）或 880 Hz（1760 的提示音），**不等于喇叭降了八度**。要有外部基准：Mac 放一段正弦、设备麦回采，或者人耳。

## 未验证与已知限制

- `[据称]` 浏览器在 `https://vanling.local` 下的 `getUserMedia`、`AudioWorklet` 与自签警告的点击路径；本轮的真机验证都来自 curl 与 Node 客户端，浏览器这一侧要人手点一次。
- `[据称]` macOS 对 `vanling.local` 的解析：`dns-sd`/`ping` 没有结果、`dig @224.0.0.251` 超时。mDNS 报文本身有单元测试，但“系统能解析”没有证据；解析不了时只能按证书 SAN 用 IP 直连，浏览器会警告。
- `[据称]` 喇叭实际出声与音色（人耳）：RMS 与时长只能证明“有声音按计划播出”，证明不了听起来正常。
- mDNS 响应器**不做探测与冲突处理**，也不回答 AAAA/NSEC 之外的服务发现；同一链路已有 `vanling.local` 时行为未定义。
- 不含 IPv6、TLS 1.2、客户端证书；TLS 1.3 套件由 rustls-rustcrypto 决定。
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
