+++
title = "本地媒体实现记录（文本 / 音乐 / 视频）"
description = "S3 本地媒体：factory 10M；文本阅读、WAV/Opus/MP3/FLAC 本地音乐（300 ms 门控预填充、真机 RTF 155–540%、零 underrun）与 320×240 MJPEG 视频（双缓冲、10 fps 上限、实测约 6.1–6.5 fps、37.2–37.7°C）实测记录。"
weight = 76
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 本地媒体实现记录（文本 / 音乐 / 视频）

`apps/iot` 本地阅读文本、播放音乐、播放视频的实现约束与实测。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 台架条件

`[实测，2027-01-02]` 除另注外均在本仓台架的立创 ESP32-S3（16 MB flash，板型 `lckfb-szpi-esp32s3`）上取得：

- 台架 TF 卡挂载 exFAT，SDMMC 1-bit 20 MHz，容量 31,914,983,424 B；卡上无真机网络凭据，产品按离线运行。
- 固件启动日志显示 16 MB 分区表：`factory` 起始 `0x10000`、大小 `0xa00000`（10 M）；TF 卡正常挂载。
- 串口命令用 `IOT_PORT=<port>`（端口随插拔变化，不写入仓库）；日志经 `moon run iot:tool -- log s3 ...` 采集。

## 阶段 0：基线与选型

`[实测，2027-01-02]` 扩分区前的构建与运行时基线：

| 项 | 读数 | 说明 |
| --- | --- | --- |
| S3 产品应用区 | 6,275,632 / 6,291,456 B（99.75%） | 原 6 M `factory` 已几乎占满，无法容纳解码器 |
| C6 应用区 | 5,467,792 / 6,291,456 B（86.91%） | C6 暂留 6 M；无 TF、无本地媒体页 |
| S3 新 `factory` | 10 M（`0xa00000`），`creds`/`recordings` 顺移 | `apps/iot/partitions/lckfb-szpi-esp32s3.csv` |
| S3 产品镜像 ELF | 8.6 MB | 扩分区后烧录并在新分区表启动 |
| S3 PSRAM 堆 | 约 6 MiB | 启动日志 |
| 旧 `sdcard-probe` 读数 | 裸读 1×512 B 1,134,626 B/s、8×512 B 2,072,350 B/s；`Storage::append` 16×4096 B 155,709 B/s；读回 411,012 B/s | 仅作阶段 4 重测前的参考，不直接当作当前构建吞吐 |

`[实测，2027-01-02]` MP3 / FLAC 解码依赖选型（已获确认）：

| crate | 版本 | license | 特性 | 体积/状态 |
| --- | --- | --- | --- | --- |
| `mbop3` | 0.1.0 | MIT OR Apache-2.0 | no_std + alloc，纯整数 MP3（MPEG-1/2/2.5 Layer III），源自 minimp3，Xtensa 可用，不带 `wide` SIMD | 临时 scratch 体积约 26.1 KB；解码器状态 12,392 B |
| `nanoaudio-flac` + `nanoaudio-core` | 0.1.2 / 0.1.1 | MIT | 无分配流式 FLAC 解码，Xtensa 可编译 | 临时 scratch 体积约 8.8 KB；解码器状态 37,616 B |

尚未测量、留到阶段 4/5 的项：MP3/FLAC 在 44.1/48 kHz 下的实时率与并行 UI/网络 CPU 余量；320×240 JPEG 单帧 `zune-jpeg` 解码耗时与可行帧率上限；当前构建下 TF 连续读吞吐（含与文件传输/录音并发约束）。这些数字不得用旧读数代替。

## 阶段 1–2：公共基础设施与文件管理收口

`[测试，2027-01-02]` 本地媒体状态/意图/命令/快照编解码（`FRAME_VERSION`/`DELTA_VERSION` 15→16）、`MediaService`、`MediaQueue`/`MediaSystem`/`MediaEngine`/`MediaReader`/`MediaSink`/`DeviceSink`/`StoredCodec` 骨架、`protect_writer` 生命周期，以及设备 Files 行分发（目录、录音 `.vlr`、音乐/视频/文本扩展名大小写不敏感、未知扩展名无动作、同音乐再次点击停止）、`playing` 高亮与删除/重命名保护已落地并有测试覆盖。

`[测试，2027-01-02]` Files 打开动作经业务意图进入 `Services::apply`；保护同时落在服务层与 `FilesHub::protect_writer`，当前本地媒体路径及父/子目录的删除/重命名返回 `FileError::Busy`。路由与运行时说明已同步到[架构文档](@/development/iot/architecture.md)；卡侧记录同步在 [TF 卡探针记录](@/records/iot/sdcard.md)。

## 阶段 3：本地阅读文本

`[测试，2027-01-02]` 文本页改为 1024 B 固定窗口（`TEXT_WINDOW_BYTES`），默认样张在构造时装入；worker 经 `MediaReader` 每步最多 `STEPS_PER_CALL = 8` 次、每次 `RAW_CHUNK = 64` B 分块读取，流式解码处理跨块 UTF-8（2/3/4 字节）、非法字节替换为 U+FFFD、仅流首 BOM 去除、CRLF/CR 归一到 LF；单页目标约 384 B、最多 12 个逻辑行，优先在换行切否则按 UTF-8 字符边界切；超过 64 KiB 只多探 1 字节并在到达上限后的页标 `limited`。`TextContent`/`TextSnapshot` 快照编解码版本升到 17，只编码实际窗口长度；排版、滚动、选择、复制和缺字计数都基于当前窗口，阅读模式声明返回 Files 按钮并显示 `READ P<页号>`、`+`、`LIMIT` 与当前窗口缺字提示；`ui12.bdf` 不含的字形仍画占位符，不做 GBK/GB18030 转码。

`[测试，2027-01-02]` 宿主验证：`cargo test -p iot-ui-core --lib -- shared::snapshot::web shared::text::tests shared::snapshot::codec` 27 passed；`cargo test -p iot-app --lib --no-default-features --features host,localpage -- runtime::feature::media runtime::feature::network::ws services::localpage::text services::files web::route` 134 passed；`moon run iot:test` 168 + 10 + 946 passed；`moon run iot:test-nopage` 285 passed；`moon run iot:test-bsp` 142 passed；`cargo fmt --check`、`moon run iot:check-s3`/`check-c6`/`check-host`、`moon run iot:lint-host`/`lint-smoke` 通过；`moon run iot-ui:typecheck` 与 `moon run iot-ui:test`（62 文件 / 591 用例）通过；`moon run server-ui:typecheck` 通过。`iot-core` 中 `mbop3`/`nanoaudio-*` 本阶段尚未被引用，`lint-host` 有未使用依赖告警，阶段 4 接入解码后消除。

`[实测，2027-01-02]` S3 真机文本阅读（临时 `panel-bench` 脚本，验证后已还原，不入库；镜像应用区 6,315,440/10,485,760 B = 60.23%）：

- 夹具 `BENCH/LONG.TXT`，6,592 B：流首 UTF-8 BOM、CRLF、跨 64 B 原始读块的三字节汉字 `中`、一个 `0xFF` 非法字节、一个 `ui12.bdf` 缺失的 4 字节 emoji、100 行 ASCII 文本。启动时经 `SharedStorage::write` 写入台架 exFAT 卡。
- 注入 `BusinessIntent::Media(MediaIntent::OpenText("BENCH/LONG.TXT"))` 后串口日志：
  `page1 file=true page=1 more=true limited=false len=344 lines=16 missing=2 bom=false cr=false repl=true cjk=true emoji=true valid=true local_kind=Text local_phase=Active`；随后
  `busy guards rename=Err("busy") delete=Err("busy") parent=Err("busy") protected=true`。
- 对 wrap 滚动区连续发送上滑手势后出现 `page2 ... len=384 lines=18 more=true ... cr=false` 与 `page3 ... len=384 lines=18 more=true ... cr=false`；日志 `paging verified pages=3 last_page=3 more=true swipes=6 local_phase=Active`。
- 注入导航回到 Files 后：`[MEDIA] stopped text BENCH/LONG.TXT`，日志 `STAGE3 RESULT ok=true pages=3 specimen_restored=true local_idle=true delete_after_stop=Ok(()) dir_delete=Ok(()) leftover=0`，即离开阅读页恢复默认样张、本地媒体状态回 `Idle`，文件与空目录均可删除且无残留。

阶段 3 未测项：超过 64 KiB 的 `LIMIT` 真机路径（仅宿主单测）；设备 Files 页真实触摸点行未在本次 bench 触发（经注入同一 `OpenText` 业务意图验证，行坐标命中由宿主测试覆盖）；`/ws` `openText` 与 iot-ui 在真机浏览器中的联调未做（设备离线，iot-ui 侧经宿主单测与 591 项前端测试验证）；阅读模式缺字提示与返回按钮的屏幕目视确认未单独记录。

## 阶段 4：本地播放音乐

`[测试，2027-01-02]` 解码与输出管线（`apps/iot/crates/core/src/media/`）：

- `probe` 按文件头识别 WAV/Opus/MP3/FLAC，空文件与未知格式拒绝；格式在流中变化或出现非法采样率/声道数报 `Decode`。
- WAV：流式 RIFF/PCM，8/16/24-bit、单声道或立体声，只解析 `fmt`/`data` 块。
- Opus：自写 Ogg 页解复用（`OggS` 页头、granule、pre-skip、CRC 校验、跨页包重组），接 `opus1` 48 kHz 解码；截断、坏 CRC、非 Opus 识别头、序列变化均拒绝。
- MP3：自写帧边界解析（跳过 ID3v2 syncsafe 大小/可选 footer、尾部 ID3v1/APE/padding，校验 MPEG-1/2/2.5 Layer III 头与帧长，拒绝 free-format 视为非同步），仅在整帧到齐时调用 `mbop3::decode_frame`；仅 ID3、截断帧、损坏流分别空结束或报错。旧实现在块尾不完整帧上触发 `mbop3` 的 `reset()` 清空 bit reservoir，4 KB 分块读 4.075 秒夹具只解出 56,007 samples；改为整帧边界后 1,024/4,096 B 分块均解出 65,202 samples（与整文件一致）。
- FLAC：`nanoaudio-flac` 流式解码，校验 STREAMINFO 声明样本数与截断/损坏帧。
- 输出统一为 16 kHz 单声道 i16：立体声 `(L+R)/2` 下混，`Resampler` 以 Q32 步进线性插值重采样（44.1/48 kHz 等常见采样率），结束时补齐到四舍五入的总时长；经 `MixHandle` 推共享 Mixer，再由 Mixer `STEP=3` 上采样到 48 kHz。测试覆盖四格式合法/截断/损坏/空/仅 ID3 夹具、下混与重采样参考值，以及分块喂入与整块逐样本一致（`cargo test -p iot-core --test media` 12 passed）。

`[测试，2027-01-02]` 播放控制与状态：

- 音乐会话打开时只读 64 B 探测；`step` 在队列 `pending < 4800` 且 sink 有余量时解码并按 256 样本块推送，缺输入再从 `MediaReader` 4 KB 块读盘。`begin` 给 Mixer 通道设 4,800 样本（300 ms）起播门限：门控期间输出静音、不消费、不计 underrun；短于门限的文件在输入结束时清零门限立即播放。自然 EOF 等队列排空（`pending()==0`）才报 `Finished`，随后关闭通道淡出释放。会话切换先关旧通道再开新通道；同曲再点走 `Stop`；录音播放/录音进行中打开本地媒体返回 `Busy`，删除/重命名当前及父/子路径返回 `Busy`；页脚 `PLAY`/波形沿用 `PlaybackSystem`/`speaker_live`，音量共用 `set_volume`。`/ws` 新增 `playMedia`（仅音乐扩展名，校验存在且非目录）与 `stopMedia`；iot-ui 仅对 `isMusicName`（opus/ogg/wav/mp3/flac）显示设备播放，`isAudioName` 中的 vlr/m4a/aac 只保留浏览器预览。
- 宿主验证（MP3 修复后最终一轮）：`moon run iot:test` 169 + 10 + 12 + 952 passed；`moon run iot:test-nopage` 290 passed；`moon run iot:test-bsp` 142 passed；`cargo fmt --check`、`cargo clippy -p iot-core --all-targets -- -D warnings`、app host bins clippy、`moon run iot:lint-host`/`lint-smoke`、`moon run iot:check-s3`/`check-c6`/`check-host`/`check-host-nopage`/`check-features` 通过；`moon run iot-ui:typecheck`/`test`（62 文件 / 596 用例）与 `moon run server-ui:typecheck` 通过。

`[实测，2027-01-02]` S3 真机播放（临时 `panel-bench` 脚本，验证后已还原不入库）：台架 TF 卡放 `A4A/A.WAV`（352,878 B，2 s）、`A4A/B.OPUS`（37,909 B，4 s）、`A4B/C.MP3`（48,946 B，4.075 s）、`A4B/D.FLAC`（454,024 B，4 s），触摸 Files 进入目录并点行：

- 点 WAV：`open_elapsed_ms=258`，堆空闲 6,231,868→5,979,024 B；播放中删除/重命名/父目录均 `busy`；再点同文件停止 `elapsed_ms=44`，`underruns_delta=0`、`rejected_delta=0`；重播后直接点另一行切到 Opus `switch_elapsed_ms=449`，Opus 自然播完 `elapsed_ms=3952`（输入 4 s），`underruns_delta=0`；返回上级点 MP3 后切 FLAC `switch_elapsed_ms=529`，FLAC 自然播完 `elapsed_ms=3900`，`underruns_delta=0`；重播 MP3 再点同文件停止 `elapsed_ms=108`，`underruns_delta=0`。四首全程无 PCM underrun 与拒绝计数。
- 播放中堆空闲约 5.85–5.98 MB，结束后回到约 6.00 MB，脚本结束 `heap_free=5,842,304` B。
- 解码实时率（16 kHz 单声道输出，同机单独解码）：WAV 32,000 samples/2,000 ms，`work_us=921,311`，`rtf_x100=217`；Opus 64,000/4,000 ms，`work_us=2,566,017`，`rtf_x100=155`；FLAC 64,000/4,000 ms，`work_us=3,056,665`，`rtf_x100=130`；MP3 修复前读 56,007 samples/3,500 ms，`work_us=917,902`，`rtf_x100=381`。MP3 修复后用临时 `sdcard-probe` 以 4 KB 分块读同文件：`samples=65202 audio_ms=4075 bytes=48946 work_us=753811 rtf_x100=540`（`ok=true`），实时率约 40%。
- TF 串行读卡：4 个夹具合计 893,757 B，4 KB 块、exFAT、SDMMC 1-bit 20 MHz，`work_us=2,424,724`，约 368.6 KB/s。
- 阶段 5 参考：3 张 320×240 JPEG（8,603 B），`decode_avg_us=94,311`（折算上限约 10 fps），`publish_avg_us=110,493`，`heap_before=5,995,940`→`heap_free=5,611,904` B。
- 含 MP3 修复的最终产品镜像：`moon run iot:build-s3` 产出 ELF 9,009,020 B，应用区 6,396,640/10,485,760 B（61.00%）；经 `iot-tool flash s3 --flash-size 16mb --partition-table partitions/lckfb-szpi-esp32s3.csv` 烧录到台架 S3 后启动正常（16 MB 分区表、10 M `factory`、exFAT 卡挂载、`REC 1 saved recording`）。

阶段 4 未测项：真机上与录音播放/录音互斥仅宿主单测覆盖；`/ws` `playMedia`/`stopMedia` 与 iot-ui 按钮在真机浏览器联调未做（设备离线，iot-ui 侧由宿主单测与 596 项前端测试覆盖）；TF 并发读（本地播放与上传/录音同时）未测；页脚 `PLAY`/波形和目录行高亮的屏幕目视未单独记录（触摸行点击由 bench 注入坐标完成）。

## 阶段 5：本地播放视频

`[测试，2027-01-02]` 格式、扫描与解码（`apps/iot/crates/core/src/media/mjpeg.rs`、`apps/iot/crates/core/src/drivers/media.rs`）：

- 格式固定为 MJPEG 裸帧序列：JPEG 帧以 SOI（`FF D8`）到 EOI（`FF D9`）首尾相接，扩展名 `.mjpg`/`.mjpeg`（大小写不敏感）；不解析 AVI/MP4，不含音频，不承诺 H.264/MP4/音轨。生成示例：`ffmpeg -y -i in.mp4 -vf "fps=10,scale=320:240" -q:v 5 -f mjpeg out.mjpg`（`-f mjpeg` 或 `-c:v mjpeg` 均可）。
- `MjpegScanner` 跨 4 KiB 读块保持 SOI/EOI 状态，帧可跨任意块边界；单帧上限 `REMOTE_JPEG_MAX = 256 KiB`，超限报 `TooLarge`，缺 EOI/截断/损坏报 `Decode`，无帧或非 JPEG 报 `Unsupported`。`decode_frame` 用 `zune-jpeg` 解码到共享 RGB888 工作区（320×240×3 = 230,400 B），帧头尺寸不等于 320×240 报 `Unsupported`，其余解码错误报 `Decode`，成功转成面板用的 RGB565 大端字节序。
- 本地视频缓冲为 `LOCAL_VIDEO_SLOTS = 2` 槽的 RGB565 双缓冲（2 × 320×240×2 = 153,600 B）：解码写后槽，面板读前槽，`video_publish_rgb888` 在锁内交换前槽；`video_close` 无 pin 时立即释放，被 pin 时延后到 painter 释放。`video_ready()` 仅在前槽被 pin 且 pin 的不是前槽（两槽都被占）时为 false；painter 在分带 flush 的 DMA 等待期间只 pin 前槽，后槽仍可收一帧。
- `VideoSession` 打开时先读并解码校验首帧，再打开 sink 保护文件；步进按固定 `VIDEO_FRAME_MS = 100` ms（10 fps 上限）设下一截止点，首帧发布后开始计时；每步有待发布帧立即发布并把下一截止点设为当前 +100 ms，否则等到截止点再读一帧、解码、发布，并在解码前锚定下一截止点（慢帧不会累计追赶）；`pause` 让会话 `wants_step=false`、`resume` 恢复；自然 EOF 等 `finish()` 校验干净后报 `Finished`，损坏帧报 `Failed(Decode/Unsupported/TooLarge)` 并停止。
- 节拍修复（阶段 5 真机定位）：`MediaEngine::output_ready()` 经 `MediaSink::step_ready` 对视频询问 `video_ready()`；`serve` 在输出未就绪时只消费命令、不调用 `step_at`，避免解码出必被丢弃的帧。修复前 painter 持 pin 约 130–150 ms 时每帧发布失败，显示只有约 2.3–2.9 fps；修复后即使 painter 在 flush 等待，后槽仍能收帧。

`[测试，2027-01-02]` 页面、仲裁与状态：

- `PageId::Video`（wire code 14，`Text` 之后顺移）只在 `supports_files()` 且有面板时进入，C6 无此页；页面声明全屏帧区与两个触摸控件：返回 Files（tag 970，发 `NavigationIntent::Go(Files)`）和暂停/继续（tag 980，发 `MediaIntent::Pause`/`Resume`）。离开页面或播放结束/失败时 `apply_business` 将页面切回 Files；`DeviceSink::close(Video)` 调用 `video_close()` 释放双缓冲。
- 仲裁（`coordinator/systems/media.rs`）：`MediaSystem` 每 tick 检查录音/录音回放占用，以及视频会话期间的浏览器画面需求（`media::wanted()` 的 `WANT_VIDEO`/`WANT_REMOTE`/`WANT_MIRROR`、远端镜像 demand、场景 demand）；命中时对活动本地会话发 `MediaIntent::Stop`，视频停在当前帧并回 Files，保护随关闭释放。音乐/文本与录音互斥同理。
- 状态：`LocalMediaState` 增加 `paused`，视频路径/相位/错误（`Unsupported` 几何、`Decode` 损坏、`TooLarge`、`Busy` 等）经 `FilesSnapshot` 与 `/ws` `local_media` 快照可见；Files 行 `playing` 覆盖本地视频；保护期间删除/重命名当前文件及父目录返回 `FileError::Busy`。
- 测试覆盖：`cargo test -p iot-core --lib media::mjpeg` 4 项（跨块扫描、缺 EOI/损坏/无帧拒绝、几何拒绝、双缓冲发布）；核心解码测试；宿主 app 视频会话测试（打开拒绝损坏/截断/超尺寸、跨块节拍/暂停恢复/自然完成、槽忙丢帧继续、输出未就绪等待不步进）、页面/服务与仲裁测试（`video_opens_on_the_video_page_and_requires_a_panel`、`video_pause_and_resume_only_command_a_live_video`、`browser_video_demand_stops_local_video_and_returns_to_files`）及 Files 保护/高亮测试。

`[实测，2027-01-02]` S3 真机视频（临时 `panel-bench` 脚本，验证后已还原不入库；修复后最终 bench 日志）：

- 夹具写入台架 exFAT 卡 `S5V/`，5 个文件共 456,741 B：CLIP10.MJPG（264,282 B，30 帧，320×240，7,895–9,794 B/帧）、CLIP20.MJPG（180,532 B，20 帧，320×240，8,985–9,070 B/帧）、BIG640.MJPG（640×480 1 帧）、CUT320.MJPG（320×240 1 帧，截断无 EOI）、BAD.MJPG（8 B 损坏）；写入耗时 14,751 ms，写后 `heap_free=6,100,996` B。
- CLIP10 打开：`open_first_ms=343`，`video_open=true`，堆空闲 5,296,540 B（含 2 槽 RGB565 153,600 B、RGB888 工作区 230,400 B、256 KiB 帧缓冲、4 KiB 读块与解码器临时分配）；播放中 `file_delete=Err("busy")`、`file_rename=Err("busy")`、`parent_delete=Err("busy")`。
- 修复后观测 1,789 ms 窗口 11 帧 = 6.14 fps，`max_gap_ms=470`，CPU 75，温度 37.2°C；CLIP20 观测 925 ms 窗口 6 帧 = 6.48 fps，`max_gap_ms=318`，CPU 70，温度 37.2°C。受 zune-jpeg 解码成本约束，实测约 6.1–6.5 fps，低于 10 fps 上限。逐帧打点（修复前日志，仅作代价拆分）：`read_us≈29–43 ms`、`decode_us≈77–101 ms`、`publish_us≈15–16 ms`（发布成功时），帧成本约 130–150 ms（读卡+解码+发布）。
- 暂停/恢复：点暂停 350 ms 后生效，601 ms 窗口内 `generation_delta=0`；点继续 20 ms 接受，恢复后首帧 495 ms，`frame_gen` 重新增长。
- 自然播完：CLIP10 `total_ms=5814` 后自动回 Files，`frame_gen=0`、`video_open=false`、`heap_free=6,100,468` B。离开播放页：CLIP20 点返回 `stop_ms=560`，`frame_gen=0`、`video_open=false`，保护释放后 `rename=Ok(())` 与 `rename_back=Ok(())`。
- 拒绝路径：BIG640→`Unsupported`，BAD→`Decode`，CUT320 先 Active 后 `Decode` 并自动回 Files（`video_open=false`）。
- 仲裁：视频播放中置 `WANT_VIDEO`（bits=2）后 1,252 ms 停止本地视频（先出现 `[CAM] streaming` 再 `[MEDIA] stopped video`），置 `WANT_REMOTE`（bits=4）后 63 ms 停止；需求释放后 `wanted=0x00`。清理 `delete S5V=Ok(())`，`STAGE5 RESULT ok=true failures=0`，最终堆空闲 5,836,304 B、温度 37.7°C、CPU 94。
- 文件码率：CLIP10 平均 8,809 B/帧、CLIP20 平均 9,026 B/帧，按 10 fps 目标约 700–720 kbit/s；实测 6.1–6.5 fps 时实际约 430–470 kbit/s。

阶段 5 未测项：真实屏幕目视撕裂/流畅度未单独记录（双缓冲与节拍由日志 `frame_gen`/`video_open` 验证，画面未截图）；高分辨率/高码率源未测，格式只接受 320×240；`.mp4`/AVI 与带音轨视频不支持；`/ws` `playMedia`/`pauseMedia`/`resumeMedia`/`stopMedia` 及 iot-ui 设备播放/暂停/停止/状态条未在真机浏览器联调（设备离线，由宿主单测与前端测试覆盖）；TF 并发读（本地视频播放与上传/录音同时）未测。

## 阶段 6：iot-ui 收口

`[测试，2027-01-02]` `FilesPanel.tsx` 对 `.txt`、音乐（`isMusicName`）、视频（`isVideoName`）按设备能力提供「在设备阅读/播放」与停止动作，区分浏览器预览入口；播放/阅读中显示设备状态并可停止，离线/无存储/忙态禁用并显示错误。`/ws` 扩展 `playMedia`/`stopMedia`/`pauseMedia`/`resumeMedia`/`openText` 及 `local_media.paused` 字段，`fileProtocol.ts`/`files.ts`/`schemas.ts`/`i18n.ts`/`manifest.ts` 同步。`moon run iot-ui:typecheck` 通过；`moon run iot-ui:test` 62 文件 / 601 用例通过；`moon run server-ui:typecheck` 通过。

## 阶段 7：最终检查与真机收尾

`[测试，2027-01-02]` 最终检查：

- `cargo fmt --check`（`apps/iot`）通过；`cargo clippy -p iot-core --all-targets -- -D warnings` 通过；`moon run iot:lint`、`moon run iot:lint-smoke` 通过。注：在 `apps/iot` 根目录直接执行 `cargo clippy -- -D warnings` 会因 host 平台无法编译 esp32c6/riscv 依赖（`esp-sync`/Mach-O section）失败，以 `iot:lint`/`iot:lint-smoke` 与 `iot-core` 目标 clippy 为准；ESP xtensa 链接器 `LOAD segment with RWX permissions` 为既有没有处理的告警。
- `moon run iot:test`（core 173 + 集成 10 + 12 + iot-app 960 passed）、`moon run iot:test-nopage`（296 passed）、`moon run iot:test-bsp`（142 passed）通过。
- `moon run iot:check-s3`、`iot:check-c6`、`iot:check-host`、`iot:check-host-nopage`、`iot:check-features` 通过（S3 经 Docker 镜像 `vanling/xtensa:esp32s3_1.100.0.0` 编译）。
- `moon run iot-ui:typecheck`、`moon run iot-ui:test`（62 文件 / 601 用例）、`moon run server-ui:typecheck` 通过。
- 文档：`local-media`、`playback`、`sdcard`、`architecture`、`records/iot/_index` 中英同步；`cargo run --quiet -p devtool -- docs translation --write` 刷新哈希后 `moon run docs:check-translation`（78 页 up to date）与 `moon run docs:build`（128 页 / 27 节）通过。未新增软 feature，未修改 `features.md`；未写 roadmap。
- 既有基线失败未在本次处理：`moon run iot:test-tool` 的 `feature_matrix`（`["sensors"]` 未在 `scripts/iot-feature-check.sh` 单独构建）与 `module_boundaries` 4 项（`a_page_does_not_wire_a_component_by_hand`、`a_page_reads_its_theme_through_the_furniture`、`the_pixel_layer_names_no_product`、`the_worker_handles_never_reach_a_worker`）。

`[实测，2027-01-02]` 最终真机收尾（S3 + 台架 TF；临时 `panel-bench` 脚本已完整还原并删除、不入库，夹具文件 `apps/iot/target/stage7-fixtures` 已删除）：

- 经 `SharedStorage::write` 写入台架 exFAT 卡 `S7V/` 六个夹具共 179,324 B：`1.TXT`（4,243 B）、`2.WAV`（64,078 B）、`3.OPUS`（9,939 B）、`4.MP3`（12,789 B）、`5.FLAC`（19,929 B）、`6.MJPG`（68,346 B）；staging 耗时 1,963 ms，写后 `heap_free=6,200,640` B，根目录 `total=5 rows=3 pages=2`。
- Files 页真实触摸（注入触摸坐标命中行）：翻到第二页点 `S7V` 进入目录；`1.TXT` 打开后 `page=Text`、`local_media` 为 `Text`/`Active`、`file=true lines=14 page=1 more=true`，删除/重命名/父目录均 `busy`；触摸返回 (32,30) 后 401 ms 停止并回 Files，保护释放后 `rename=Ok(())`、`rename_back=Ok(())`。
- `2.WAV`、`3.OPUS`、`4.MP3`（翻页后第 1 行）、`5.FLAC` 逐一点击：均在 Files 页进入 `Music`/`Active`，播放中删除/重命名/父目录均 `busy`；再次点击同一行停止（active 到停止回 Files 约 646–687 ms，含固定 bench 保持时间），保护释放后 rename 往返成功。播放中堆空闲约 5.84–5.98 MB。
- `6.MJPG` 点击后 `page=Video`、`local_media` 为 `Video`/`Active`，播放中堆空闲 5,198,728 B，删除/重命名/父目录均 `busy`；触摸返回 (32,30) 后回 Files 并停止（active 到停止约 1,014 ms，含 300 ms 保持时间），保护释放。
- 清理 `delete S7V=Ok(())`；日志 `[S7B] STAGE7 RESULT ok=true failures=0 heap_free=6,000,648 temp_c10=Some(350) cpu_load=Some(67)`（35.0°C，CPU 67）。测试期间观察到温度约 35.0°C、播放音乐 CPU 69–83、视频 76。
- 最终产品镜像：`moon run iot:image-s3` 产出 `vanling` ELF 9,036,800 B；经 `IOT_PORT=<port> cargo run --quiet -p iot-tool -- flash s3 --flash-size 16mb --partition-table partitions/lckfb-szpi-esp32s3.csv ...` 烧录，App 区 6,419,824/10,485,760 B（61.22%）；启动日志确认 16 MB 分区表、10 M `factory`、exFAT 卡挂载，并出现 `[WATCHDOG] the first frame was shown and the network path settled; this boot is healthy`。

阶段 6/7 未测项：设备无 WiFi 凭据，`/ws` 新动作与 iot-ui 设备播放/阅读控制条在真实浏览器到设备的联调未做（宿主单测与 601 项前端测试覆盖）；`/ws` `pauseMedia`/`resumeMedia` 真机路径与视频页暂停/继续按钮的真机触摸未在本次 bench 触发（暂停/恢复逻辑已由阶段 5 bench 注入 `Pause`/`Resume` 验证、触摸命中由宿主测试覆盖）；屏幕目视与截图未记录；TF 并发读（本地播放与上传/录音同时）未测。
