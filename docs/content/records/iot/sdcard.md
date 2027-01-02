+++
title = "TF 卡（SD 卡）探针记录"
description = "S3 的 TF 卡以 SDMMC 1-bit 20 MHz 挂载 exFAT/FAT32：exfat-embedded 后端支持长文件名；exFAT 台架卡裸读 1.13–2.07 MB/s，Storage 追加 165.5 KB/s、读回 489.7 KB/s、建目录 145 ms；TF 录音容器固定 8 槽，200 帧批量追加约 60 ms。"
weight = 75
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# TF 卡（SD 卡）探针记录

`apps/iot` 的 TF 卡接入与 `sdcard-probe` 的硬件实测。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

复现：在 `apps/iot/` 下先 `moon run iot:probe-sdcard-s3`，再 `IOT_PORT=<port> moon run iot:flash-probe-sdcard-s3`，然后 `moon run iot:tool -- log s3 --secs 120 --idle 0 --until "probe done" --grep SDCARD --out /tmp/sdcard-probe.log`。日志行以 `[SDCARD]` 开头。`sdcard-probe` 只在自己的 `VPROBE/` 目录内写文件并删除，**不写裸块、不格式化卡**；阶段 1 起探针经 `iot-bsp-esp` 的 `SdCard` 组件调用 `Storage`/`BlockDevice` trait。

一次性破坏性台架准备：先 `moon run iot:probe-sdcard-format-s3`，再 `IOT_PORT=<port> moon run iot:flash-probe-sdcard-format-s3`（会擦除 S3 TF 槽里的卡并格式化为 exFAT，然后跑同一套验证）；只用于台架卡，产品挂载路径不会调用它。

TF 录音存储探针：先 `moon run iot:probe-recording-s3`，再 `IOT_PORT=<port> moon run iot:flash-probe-recording-s3`，日志行以 `[RECPROBE]` 开头；探针在 `recordings/` 下创建并删除自己的测试录音。

## 台架条件

`[实测，2026-12-31]` 以下数字均在本仓台架的立创 ESP32-S3 上取得：

- 接线：SDMMC slot 0，1-bit（CLK=GPIO47，CMD=GPIO48，D0=GPIO21），无 CD/WP；`esp-hal` 1.3.0 `sdmmc` + `sdio` 0.5.4 + `exfat-embedded` 0.2.0（`blocking`，自动识别 exFAT/FAT32）。
- 总线：20 MHz（`BUS_HZ`），512 B 块，单任务，CPU 240 MHz，无并发 I/O。
- 卡：31,914,983,424 B（62,333,952 块），`class=HighCapacity`（32 GB 档）。**经用户同意后，台架卡用一次性 `sdcard-format-probe` 擦除并格式化为整卡 exFAT**（分区起始 1、62,333,951 扇区），之后的 exFAT 与录音读数都在该状态取得；更早的阶段 0/1 读数是同一张卡上的 FAT32（MBR 分区类型 `0x0c`，引导扇区 `fs="FAT32"`、`oem="mkfs.fat"`，分区起始 8192、524,288 扇区即 256 MiB），两组条件分开记录、不混用。不记录品牌、序列号等标识信息。
- 适配器：`SdBlock` 把 `sdio` 的异步 `BlockDevice` 用忙等 `wait` 桥到 `exfat-embedded::blocking::BlockDevice`；**每次 `read_sector`/`write_sector` 仍是单块命令（CMD17/CMD24）**，没有扇区缓存、没有多块批写、没有流水线；`Scratch` 只有 1 个扇区（512 B）。文件系统内部不分配内存，`Workspace` 与 scratch 放在 `SdCard` 的 `OnlineState` 堆对象里。
- 时间：`exfat-embedded` 需要 RTC，组件注入固定时间 2026-01-01 00:00:00Z；目录项的修改时间据此写入，读取已有条目的 FAT 时间戳。
- 语义：同目录重命名走库的原生 `rename`；跨目录移动没有原生支持，由适配层递归复制后删除实现。组件**任何路径都不调用格式化**。
- 内部上拉：`esp-hal` 在 `SlotCmd`/`SlotData` 上设置 `Pull::Up`，`SlotClk` 是普通输出（未配置上拉）。20 MHz 通信无错误；更高频率未测。
- 功耗/并发/RTT 不适用（无网络，单任务串行）。

## 阶段 0：embedded-sdmmc 探针（历史，后端已移除）

`exfat-embedded` 接入前的阶段 0 探针使用 `embedded-sdmmc` 0.10.0；以下数字只代表那个已删除的后端，**不是当前组件读数**：

| 项目 | 实测 | 条件 |
| --- | ---: | --- |
| 卡初始化 | 17.4–17.6 ms | `new_sd_card` |
| FAT 挂载 | 1.6–1.8 ms | `open_volume` + 打开根目录 |
| 裸读单块 | 467–468 µs/块，1.09–1.10 MB/s | 128 次，1 × 512 B |
| 裸读多块 | 2.08 MB/s | 32 次，8 × 512 B |
| 新建文件，目录 0 / 50 / 200 个已有项 | 1.6–1.8 / 6.8 / 21.2–21.4 ms | 每次新建并关闭 |
| 建目录 / 删小文件 | 12.7–18.4 ms / 1.6–3.6 ms | |
| 201 文件建满 / 删完 | 约 2.2–2.4 s / 约 2.6–2.8 s | 目录内逐个新建再逐个删除 |
| 追加写（16 × 4 KiB，目标已有 512 B） | 总耗时 0.81–1.36 s，48–81 KB/s；`flush` 3.1–5.4 ms | `Mode::ReadWriteAppend` |
| 文件写入 1 MiB | 16.81 s，62,387 B/s | 4 KiB 块，`flush` 计入 |
| 文件读出 1 MiB | 1.649 s，635,950 B/s | 4 KiB 块 |
| 删除 1 MiB 文件 | 3.07 ms | |
| 长文件名列出 | 根目录 36–37 项，其中 35 项带 LFN | `iterate_dir_lfn` |
| 长文件名新建 | 拒绝：`InvalidCharacter` | `"vanling long name.txt"` |

历史结论：`embedded-sdmmc` 0.10 只能建 8.3 短名；目录从 0 涨到 200 项时新建慢约 13 倍（1.7 → 21.4 ms），且 `BlockCache` 固定只缓存 1 块。这些是首版换用 `exfat-embedded` 前的限制，不再适用于当前组件。

## 阶段 1：exfat-embedded 0.2.0（FAT32 台架卡读数）

`[实测，2026-12-31]` 下面的数字来自阶段 1 换后端后、台架卡格式化 exFAT 之前的两次 `sdcard-probe` 运行（最后一次含跨目录移动与 64 KiB 追加/读回）；当时卡上是 256 MiB FAT32 分区：

- 组件打开（host/slot、卡初始化、卷挂载）21.16–21.19 ms；日志 `volume mounted kind=FAT32`。
- 裸读 1 × 512 B：469.6 µs/块，1.09 MB/s；8 × 512 B：2.07 MB/s，与阶段 0 一致（裸路径未变）。
- 根目录 35 项；两次运行前后都是 35 项，说明 `VPROBE/` 清理完成。
- `mkdir`：277.2–280.6 ms。
- 小文件生命周期（写入 23 B、追加 10 B、读回、stat、覆盖 7 B 且不截断、重命名）：308.6–308.7 ms。
- 目录重命名 + 跨目录移动整段（含 `mkdir VPROBE/SUB`、嵌套写入、目录重命名、列目录、`mkdir DEST`、移动文件、stat/list）：约 1.13 s（单次）。
- 长文件名创建 + stat + 重命名 + stat：295–297 ms；`vanling long name.txt` 创建、列出与改名均成功。
- `Storage::append` 16 × 4 KiB（路径不存在时首块创建，后续追加扩展）总 2.67 s（24,573 B/s）；随后 `Storage::read` 16 次按偏移读回总 0.55 s（119,096 B/s）。单次样本，每次调用独立打开/关闭文件。
- `space` 首次 1.92 s，再次调用 10 µs（结果一致）；`total=264,289,280 B`、`free=229,207,552 B`（64 KiB 追加文件仍在时），MBR 分区起始 8192、524,288 扇区。`total` 是文件系统可分配数据区（cluster_count × cluster_size），比 268,435,456 B 的分区容量少引导/FAT 元数据区（8,098 扇区）。
- 静态 RAM（探针 ELF）：固定静态 69,980 B（`.bss` 42,316 B、`.rwdata_dummy` 22,192 B、`.data` 5,444 B、对齐 12 B；含探针 32,768 B 堆）；`esp_hal::sdmmc::ENGINE` 276 B。比 `embedded-sdmmc` 版本的 74,708 B 少 4,728 B。`iot-tool elf ram`；静态量，非 check 覆盖。

`[测试，2026-12-31]` 宿主适配器测试在内存块设备上用 `quick_format` 分别格式化为 exFAT（32,768 扇区）与 FAT32（140,000 扇区），对两种格式跑同一套 `Storage` 语义：列表/stat、mkdir、长中文文件名、偏移写不截断与扩展、append 新建/扩展、错误映射、同目录重命名、跨目录文件与目录移动（递归复制+删除）、非空目录拒绝、空间统计。运行：`moon run iot:test-bsp`（或 `cargo test -p iot-bsp-esp --no-default-features --features qmi8658,sdcard sdcard_fs`），2 项通过（0.05 s）。

### 阶段 1b：台架卡 exFAT 实测

`[实测，2026-12-31]` 用一次性破坏性 `sdcard-format-probe` 擦除并格式化为 exFAT 后，同一次运行先完成格式化再执行 `sdcard-probe` 验证：

- 格式化元数据共 274 扇区，`exfat formatted in 496,477 us`；挂载日志 `volume mounted kind=exFAT`。
- 格式化后根目录 `entries=0`。
- 裸读 1 × 512 B：452.2 µs/块，1,132,273 B/s；8 × 512 B：2,071,073 B/s。
- `mkdir`：145,426 µs。
- 小文件写 + 追加 + 读回 + 重命名：173,710 µs（33 B）。
- 目录重命名 + 跨目录移动：通过；长文件名创建 + 重命名：通过。
- append 16 × 4096 B：395,981 µs（165,502 B/s）；读回：133,836 µs（489,673 B/s）。
- `space` 首次 63,989 µs、再次 10 µs；`total=31,913,017,344 B`、`free=Some(31,912,361,984)`、分区起始 `Some(1)`、扇区数 `Some(62,333,951)`。`total` 仍是可分配数据区（cluster_count × cluster_size），不是整卡裸容量。

这些数字与阶段 1 的 FAT32 读数不是单变量对比：卡从 256 MiB FAT32 分区变为整卡 exFAT，分区容量与分配元数据结构同时改变；两组读数分别标注条件，不据此推断纯格式差异。

## 阶段 2：TF 录音存储

`[测试，2026-12-31]` `ui-core/src/drivers/recording/tf.rs` 新增 `TfStore<S: Storage>`，复用 `Recordings` trait 与既有 VLR1 容器语义（28 B `Meta` 头 + 2 B 长度帧 + 4 B 对齐）。固定 8 槽 `recordings/recording-0..7.vlr`（与 `MAX_RECORDINGS` 对齐），列表按 `sequence` 从新到旧；帧经共享 `encode_frame` 写入，`append` 在 4 KB `STAGE_BYTES` 内批量追加。`Storage` trait 加 `Send` 约束，`SharedStorage` 通过原子自旋锁让录音与后续文件管理共享同一后端句柄；**不能在临界区里持有存储操作**——`SdCard::wait` 轮询需要 SDMMC 中断完成传输，屏蔽中断会让卡操作永不返回（产品首次接入时实测卡死，改为自旋锁并保持中断开启后产品启动通过）。

- 启动选择：`open_hub(storage, flash)` 先 `TfStore::open(storage)`，成功即用 TF；返回 `Unavailable` 等错误时回退原 flash `recordings` 分区；两者都没有则无录音存储。**不迁移已有 flash 录音**。
- 满策略：8 槽都满时 `start` 返回 `RecordError::Full`，不覆盖、不删除旧录音或用户文件；卡满时 `append`/`stop` 拒绝继续写并保留已刷新的前缀，末批 flush 失败时提交此前已提交前缀并向上返回错误；不自动删旧录音。活动录音删除返回 `Busy`；零帧停止删除其文件。
- 未完成（ACTIVE）或损坏/截短的容器文件在挂载时被忽略，其槽位可被新录音复用。
- 宿主测试覆盖：重开/解码/下载、满槽拒写并保留用户文件、活动删除拒绝、损坏或未完成文件复用、满卡保留已提交前缀、末批 flush 失败报错并保留前缀、`open_hub` TF 优先/flash 回退/无存储返回 `None`。`moon run iot:test` 的 `iot-ui-core` 录音测试 16 项通过。

`[实测，2026-12-31]` `recording-probe` 在 exFAT 台架卡上通过 `SdCard` → `TfStore` 200 帧 × 80 B、20 ms/帧（4,000 ms、16,800 B 对齐负载）：

- `open=1692 us slots=8 existing=0`；`start=151213 us`；`stop=13097 us`；重开 `reopen=4246 us count=1`。
- 200 次 `append` 批量写入总 59,934 µs（最慢单次 15,342 µs；其中按 4 KB 分批刷盘）；`stop` 后元数据 `frames=200 bytes=16800 ms=4000`。
- 200 次 `read_frame` 总 641,290 µs；`read_payload` 16,800 B 总 53,892 µs；`delete=9097 us`；零帧停止清理通过；探针结束后恢复原有录音列表。
- `[实测，2026-12-31]` 烧录完整 S3 产品固件（`build-s3` / `flash-s3` 路径）后启动日志：`[SDCARD] volume mounted kind=exFAT`，随后 `[REC] 0 saved recordings on the TF card`，页面服务与网络正常启动；证明产品组合点确实选择 TF 存储而非 flash 回退。由录音协调器/语音链路驱动的端到端录音写入仍未在真机触发（宿主测试覆盖 `RecordingSystem` 与 hub 行为）。

## 阶段 3：文件管理（设备侧 + iot-ui）

`[测试，2026-12-31]` 设备侧新增 `runtime/feature/files/mod.rs` 的 `FilesHub`，由板卡 `HasStorage::supports_files()` 决定是否注入：S3 为真并接到 `SharedStorage` 与录音 hub，C6 为假（`NoStorage`，无 TF 槽）。S3 的 `backed` 第 6 位（`64`）打开 `files` 能力，manifest 按此声明 `files` 模块（`fields:["backed"]`、`groups:["files"]`、`actions:["files"]`）；iot-ui 复用能力门控与按需订阅，只在设备声明该能力时显示文件页。协议全部走现有 `/ws` 控制连接，不新增 HTTP 路由：

- JSON verb：`{"t":"req","id":N,"files":{"action":...}}`，动作 `list`（路径、游标、每页默认 50/上限 100；目录优先、大小写不敏感排序；隐藏 `.` 开头项；返回条目、总数、下一页与容量缓存）、`stat`、`mkdir`、`rename`、`delete`、`download`、`upload`、`cancel`、`ack`；成功回 `{"t":"ack","id":N,"files":{...}}`，失败复用 `err`。
- 二进制传输沿用录音分帧头：`[lane, flags, id u32 BE, total u32 BE, offset u32 BE, payload]`（14 B 头，块 2 KiB，窗口 8 KiB）；下载 lane `0x18`、上传 lane `0x19`，`flags` bit0 为 `FIN`。下载由客户端 `ack` 推进窗口，控制循环每次最多发一个块，`FIN` 帧后发 `complete` 事件；上传按顺序偏移写并回 `progress`/`complete`/`error` 事件，0 字节上传发一个空负载 `FIN`。
- 路径与并发：`validate_visible_path`/`validate_visible_name` 拒绝 `..`、反斜杠和任何越界，隐藏点文件不可访问；上传先写同目录隐藏 `.upload-<id>.part`，失败或取消删除，完成后 rename；`overwrite` 显式允许时才用 `.part.bak` 交换并清理；删除/重命名拒绝与活动录音路径或任何进行中的上传目标/暂存路径重叠。全局同一时刻最多 1 个上传 + 1 个下载；`SharedStorage` 只包住单次存储调用，不跨音频 feed 持有。连接断开时取消该会话的上传/下载并清理临时文件。
- 空间：容量经 `space` 按需扫描后缓存，mkdir/rename/delete/上传完成使缓存失效，遍历列表时复用缓存。

宿主 `iot-app` 测试覆盖文件格式化、列表过滤/排序/分页、上传/覆盖/失败清理、活动录音保护、递归删除与越界拒绝、跨路径重命名、下载偏移读取、单上传限制、容量缓存与零字节上传（`moon run iot:test-nopage` 242 项通过）。`ws.rs` 的文件事件/正文单元测试与既有 speaker/pause 测试同处 `wifi` 门控；`moon run iot:check-s3`、`check-c6`、`check-host`、`check-features` 全部通过。

`[测试，2027-01-01]` 设备 Files 页行点击收口到本地媒体：目录与 `recordings/*.vlr` 保持既有进入/录音动作，`.txt`（阅读）、`.opus/.ogg/.wav/.mp3/.flac`（音乐播放/停止）、`.mjpg/.mjpeg`（视频）按大小写不敏感扩展名经 `MediaIntent` 分发，其余扩展名无动作；同一音乐再次点击走停止。`FilesSnapshot` 行 `playing` 合并录音与本地媒体当前路径，返回 Files 页仍高亮；正在阅读/播放的路径及其父目录在服务层返回 `FileError::Busy`，同时 `MediaEngine` 打开时经 `FilesHub::protect_writer` 保护文件，关闭或失败释放。宿主测试覆盖扩展名/大小写/未知类型分发、行高亮、删除/重命名拒绝、空目录与无文件能力（C6）路径。

`[测试/实测，2027-01-02]` 读卡并发与保护（阶段 4/5）：`SharedStorage` 用一把自旋锁串行化所有存储调用，文件列表/上传/下载/删除/重命名、录音追加、系统日志刷盘与本地媒体读会话共用这把锁，任何调用都不跨音频 feed 中断持有；本地文本/音乐/视频会话每步只在 media 工作者读一个 4 KiB 块（文本每步最多 8×64 B），读卡不进入渲染帧或 feed 循环。本地媒体打开时经 `protect_writer` 保护当前路径（含父/子目录）并拒绝删除/重命名；录音/录音回放占用或浏览器画面需求到达时协调器先停本地会话再继续。真机串行读读数：四首音乐夹具 893,757 B / 2,424,724 µs 约 368.6 KB/s，视频逐帧读 29–43 ms/帧；播放中删除/重命名/父目录均返回 `busy`。上述都是本地会话独占总线的串行测量，未测上传/录音与本地读同时进行时的锁等待或吞吐。

`[测试，2026-12-31]` iot-ui 新增 `FileClient`（`src/files.ts`）与 `src/fileProtocol.ts`（协议类型、分帧与事件解析），经 `DeviceConnection.requestFiles`/`files` 事件接收，并在 `DeviceSession` 多标签中由 leader 直连、follower 经 `BroadcastChannel` 转发请求/事件/中断。`FilesPanel` 提供列表/网格切换、面包屑与上级、多选（悬停复选框、Ctrl/Cmd 点击、Shift 范围、移动端长按）、批量条与移动端底栏、拖放/粘贴/文件选择上传、逐文件进度/取消/重试/可折叠面板、右键/长按/`⋯` 菜单、F2 就地重命名、删除确认、图片/文本/音频预览（音频复用现有 Opus 解码）、元数据/容量预警/空态/骨架/错误重试、乐观更新与失败回滚，以及方向键、Enter、Space、F2、Delete、Esc、Ctrl/Cmd+A、Shift+F10 与 reduced motion。中英文案齐全，无 `console.log`。`moon run iot-ui:typecheck` 通过，`npx vitest run` 58 个文件 563 项通过（含新增 `tests/files.spec.ts` 9 项及连接/会话/清单/分区测试）。

`[实测，2027-01-01]` S3 产品固件（与阶段 4 同版）在 exFAT 台架卡上经 `/ws` 完成端到端文件管理：根目录 `list` 返回 `logs/`、`recordings/` 与容量（`total=31913017344`）；`mkdir`、10,240 B 上传并下载回读逐字节校验、3,100 B 显式 `overwrite`、零字节文件创建并回读为空、`rename`、递归删除目录与清理后根目录恢复均通过；`..` 与 `.hidden` 路径被拒绝。上传走 2 KiB 块/8 KiB 窗口与进度事件，下载按偏移顺序校验并在 `FIN` 后收到 `complete`。写测试只用临时目录 `RW_VPROBE` 并在结束时删除。

## 阶段 4/5：通用追加写、系统日志与设备文件页

`[测试，2027-01-01]` 保留阶段 1 `Storage` 追加 API 上的 `ui-core/src/drivers/file_log.rs` 通用 `AppendFile<S: Storage>`：一个写入者只占一条长路径，打开时自动建齐缺失父目录，写入先进固定 `flush_bytes` 缓冲，满批才追加；超大批次直写不缓冲，直写失败不污染缓冲，已缓冲批次刷盘失败时保留该批等待重试。`CsvLog`、`SensorCsv`、`SensorLogSystem` 与 `logs/sensors.csv` 写入已删除；台架卡上已有 `logs/sensors.csv` 不自动删除。

`[测试，2027-01-01]` 系统主日志改由 `chip-esp/src/logging.rs` 的静态 8 KiB 行环 + 协调器 `SystemLogSystem`/`SystemLogWriter` 落盘：每 tick 最多排空 1 KiB，只在完整行边界写文件（残行留在 RAM，切日/切段不拆行），有本地时钟写 `logs/system-YYYYMMDD.log`、无时钟写 `logs/system-uptime.log`，时钟恢复切日期文件，默认 512 KiB 分段、4 KiB 或 30 s 刷盘（可设 5..600 s）、WARN/ERROR 完整行立即刷盘、30 天/2 MiB 保留；保留只处理 `logs/system-*.log`，活动文件经 `FilesHub::protect_writer` 保护，失败保留批次 60 s 重试，无卡/C6 不创建写入器。设置 `LogConfig` 持久化到凭据 `Store` v2（v1 兼容），含 `enabled` 开关（默认开，关闭标记借用序列化 flush 字段最高位 `0x8000`，旧记录仍读作开启）；`WebState.sensors` 暴露 `log_enabled` 与 `log_flush_secs`/`log_segment_bytes`/`log_total_bytes`/`log_retention_days`，`log-config` 动作要求四项数值齐全并接受可选 `enabled`（缺省 true），manifest `system` 动作带 `log-config`。iot-ui `LogSettings` 位于 System 面板 `system.groupLogs`，提供一个 Mantine `Switch`（关闭后停止写入、保留已有日志文件并排空排队行）和四个 `NumberInput`（离线禁用）；写入器在关闭时 flush/关闭活动文件、丢弃残行并排空行环，重新开启后从新日志开始。

`[测试，2027-01-01]` 设备端新增 `PageId::Files`（仅 `backed.files`，C6 无此页），菜单归入 Devices 组并紧邻 `System` 之后（`PageId::ALL` 与菜单展示顺序一致），页面声明在 `ui-core/src/shared/pages/files/mod.rs`，业务与异步桥接在 `services/files/` 与协调器 `FilesSystem`：列表/删除/新建目录/重命名在协调器 tick 调 `FilesHub`，渲染与快照不做 SD I/O；列表固定 3 行触控行分页（行高 44 px、名称 16 px、固定 56×44 重命名/删除按钮、五键工具栏按钮高 44 px，整页适配 228 px 内容区）、显示名称/类型/大小/容量，支持进入/上级/刷新、二次确认删除、键盘文本输入新建目录与重命名、`recordings/recording-N.vlr` 经既有录音播放通道播放与停止（与 Audio 页状态同步），删除录音走 `RecordingIntent::Delete`，活动录音/日志返回 `busy`。快照编解码 v12 覆盖新增字段；页面 golden 只新增本页行，不静默改既有期望。

`[测试，2027-01-01]` 宿主测试：`SystemLogWriter` 13 项、`LineRing` 4 项、`FilesService` 17 项（含 `the_files_page_rows_and_controls_are_touch_sized`）、`FilesSystem` 7 项、编解码往返、日志配置（含 `enabled` 高位与旧记录）/凭据/路由/UI 设置测试；`moon run iot:test-nopage` 258 项通过，`moon run iot-ui:test` 62 文件 582 项通过，`moon run iot-ui:typecheck`、`moon run server-ui:typecheck`、`moon run server-ui:test` 及 `cargo fmt --check` 通过。`cargo test -p iot-app --lib --no-default-features --features host,localpage the_files_page_rows_and_controls_are_touch_sized` 1 项通过；全量 host+localpage 套件中既有 `every_page_draws_the_picture_the_golden_table_expects` 的 `env (debug=false)` 行在干净 HEAD 上同样失败（actual 3472571114 vs expected 2117727730），本轮未改既有 golden。

`[测试，2027-01-01]` 后续交互补齐（均未真机验证）：`FilesPanel` 对 `.vlr` 提供「原件 `.vlr`」与「转换 `.opus`」两种单文件下载（预览弹窗与菜单均可达，转换失败不保存损坏文件），批量/选中/目录操作进入浏览器侧 ZIP 归档（保留原件或把 `.vlr` 转为 Opus）；归档先经现有分页列表 API 递归列出（含空目录），再用现有下载通道顺序取文件，最后在浏览器用 `zipArchive.ts` 写 ZIP（UTF-8 名称、DOS 时间戳、普通 local header、无 ZIP64、仅对文本扩展名尝试 `deflate-raw`、不可用或压缩后不更小则 store），展示 listing/fetching/converting/packing 阶段与进度并可取消，ZIP32 条目/字节上限以 `too_many_entries`/`too_large` 拒绝而不截断，转换失败中止归档；无新增 npm 依赖。`MediaPanel`/`mediaController` 录音下载菜单增加「源文件（.vlr）」，并把流式分帧 Opus 载荷客户端包装为合法 VLR1（28 B 头、READY=2、sequence 0、帧数/毫秒/载荷长度、前 24 B 的 CRC32 小端）；WAV/Opus 转换失败时回退为 VLR1 包装并提示原始回退。`zipArchive.spec.ts` 3 项、`fileArchive.spec.ts` 5 项、`logSettings.spec.tsx` 4 项、`filesPanel.spec.tsx` 4 项及 `files.spec.ts`/`mediaController.spec.tsx` 48 项全部通过（并入上述 62 文件 582 项）。

`[实测，2027-01-01]` 最新 S3 产品固件（`IOT_PORT=<s3> moon run iot:flash-s3`，应用区 6,202,448/6,291,456 B，98.59%）经 watchdog 复位启动后：`/ws` 列出根目录 `logs/`、`recordings/`，`logs/` 下有旧 `sensors.csv`（454,112 B）、`system-20270101.log`（13,118 B、175 行）和 `system-uptime.log`（1,994 B、24 行），两份系统日志均可完整下载且本次启动追加的 55 个日期文件行均为完整行，串口启动行与文件一致；`sensors.csv` 未被删除或改写。活动日期日志的 `delete`/`rename` 返回 `busy`（更早一次对非活动 uptime 日志的删除成功）。设备端 `Files` 页未做真机触控视觉走查；无卡/损坏卡/挂载失败/满卡与跨天/30 天/真实掉电仍只有宿主测试或代码路径，没有板上读数。以上是阶段 4/5 原版固件的实测。

`[实测，2027-01-01]` 后续固件再次以 ELF 方式烧录 S3（`IOT_PORT=<s3> moon run iot:flash-s3`，应用区 6,213,808/6,291,456 B，98.77%）：烧录前后与 watchdog 复位后，串口 `[WEB] device key` 都是同一把既有 key，未出现 `first boot key stored`（已有 key 沿用、ELF 更新不清 `creds`；缺 key 首次生成的写盘分支只有宿主测试）。`/ws` 状态返回 `log_enabled=true`、`log_flush_secs=30`、`log_segment_bytes=524288`、`log_total_bytes=2097152`、`log_retention_days=30`；发送 `log-config` 把 `enabled` 置 false 后新连接状态为 false，watchdog 复位后仍为 false（关闭标志随 creds v2 持久化）；关闭期间 `logs/system-20270101.log` 停在 31,357 B、10 s 内未增长，`logs/sensors.csv` 454,112 B 未变；再发送 `enabled=true` 后新连接状态恢复 true。本轮未在真机触发 WARN/ERROR 立即刷盘或测量默认 30 s 刷盘间隔，也未真机走查设备 `Files` 触控页、源 `.vlr` 与浏览器 ZIP 下载；这些仍由宿主/前端测试覆盖。

## 结论

- `[实测]` **裸读仍贴近 1-bit 20 MHz 线速。** 多块 2.07–2.07 MB/s 对理论 2.5 MB/s；exFAT 单块 452.2 µs/块、FAT32 单块 469.6 µs/块，其中约 205 µs 是 512 B 线上传输，其余是命令与同步开销。
- `[实测]` **exFAT 与 FAT32 都能在真机挂载和操作。** 宿主适配器测试在内存盘上对两种格式跑同一套 `Storage` 语义；硬件上台架卡先验证 FAT32，经同意格式化 exFAT 后复测了格式化、挂载、读写、重命名、跨目录移动、长文件名与 `space`，全部通过。
- `[实测]` **当前后端支持用户可读的长文件名。** FAT32 与 exFAT 台架卡上创建、列出、stat 与重命名长文件名均成功，没有再出现 8.3 限制；阶段 3 文件管理可直接按真实文件名设计。
- `[实测]` **FAT32 小文件与元数据操作比旧后端慢，容量首次扫描是秒级；exFAT 台架卡读数明显更快。** FAT32（256 MiB 分区）：`mkdir` 约 280 ms、小文件生命周期约 309 ms、`space` 首次约 1.9 s。exFAT（整卡 32 GB 档）：`mkdir` 145.4 ms、小文件生命周期 173.7 ms、`space` 首次 64.0 ms。两组同时改变了格式、分区容量和分配元数据结构，**不是单变量对比**；机制上 FAT32 每次分配从 cluster 2 起扫描分配元数据且 `space` 首扫全 FAT，`Storage` 每次调用独立 open/close，适配层只有单扇区读写与 scratch，exFAT 位图路径改变了哪些成本需要另行单变量测量。
- `[实测]` **`Storage` 文件吞吐随格式与调用批量变化。** FAT32 台架卡 64 KiB 追加 24.6 KB/s、读回 119 KB/s；exFAT 台架卡 64 KiB 追加 165.5 KB/s、读回 489.7 KB/s；TF 录音探针按 4 KB 暂存批量追加 16,800 B 用 59.9 ms（约 280 KB/s），`read_payload` 读回 16,800 B 用 53.9 ms。相对 24 kbit/s Opus（约 3 KB/s）仍有充足余量；大文件上传/下载与按事件频繁建文件仍受 open/close 与元数据操作成本影响，沿用“按写入者追加到少数长文件”的约束。
- `[实测]` **`space` 的 `total` 是数据区容量，不是分区容量。** FAT32 分区读数 `total=264,289,280 B`（516,190 × 512 B 数据簇）；exFAT 整卡读数 `total=31,913,017,344 B`。首扫后缓存，后续 O(1)。不要在 UI 上把它当作整张卡容量；`free_bytes` 为 `Some`，由扫描得出。
- `[实测]` **跨目录移动已实现并在 FAT32 与 exFAT 上有硬件验证。** 适配层只在同父目录用原生 `rename`，跨父目录走递归复制后删除；探针确认源不存在、目标大小正确、源目录为空；宿主测试覆盖递归目录移动。移动期间中途失败的回滚只做尽力清理，未做掉电/拔卡测试。
- `[据称]` **产品挂载路径不自动格式化；失败路径不自动恢复。** 组件只在构造与 `Offline` 重试时挂载，任何挂载路径都不调用 `quick_format`；卡初始化或挂载失败记 `warn` 并保持 `Offline`（操作返回 `Unavailable`）。`format_exfat` 只由独立的一次性破坏性 `sdcard-format-probe` 调用，本次台架卡格式化即经用户同意走此路径。**本次未在硬件上制造无卡、损坏卡、挂载失败或真满卡场景**；这些只有代码路径、宿主测试与日志字符串，没有板上读数。
- `[实测]` **阶段 3 把文件管理接到了同一 `sdcard` 能力上，S3 真机经 `/ws` 端到端已测。** `/ws` JSON verbs 与 lane `0x18`/`0x19` 二进制分帧、窗口流控、`.part` 暂存与活动录音/上传保护由宿主测试覆盖；iot-ui 文件面板与多标签转发由前端测试覆盖；2027-01-01 在 S3 exFAT 台架卡上完成 `list`/`mkdir`/上传/覆盖/零字节/下载校验/`rename`/递归删除/越界拒绝，写测试目录已清理。
- `[实测]` **阶段 4/5 用可调轮转系统日志替换传感器 CSV，并加入设备端 Files 页；S3 真机日志落盘与 `/ws` 路径保护已测。** `AppendFile` 保留，`CsvLog`/传感器 CSV 已删除且旧 `logs/sensors.csv` 原样保留；`SystemLogWriter` 以固定行环、完整行、可调 flush/分段/总量/保留写 `logs/system-*.log`，活动文件经 `FilesHub::protect_writer` 保护。2027-01-01 最新 S3 固件经 `/ws` 列出并完整下载 `system-20270101.log`（13,118 B / 175 行）与 `system-uptime.log`（1,994 B / 24 行），本次启动追加行完整且与串口一致，活动日志 `delete`/`rename` 返回 `busy`；`sensors.csv` 未被删除。设备 Files 页仅由宿主测试与构建覆盖，未做真机触控视觉走查；无卡/损坏卡/满卡、跨天、30 天与真实掉电无板上读数，由宿主测试覆盖。后续固件再次以 ELF 烧录 S3 后真机确认：既有 key 跨烧录/复位不变，`/ws` 默认返回 30 s/512 KiB/2 MiB/30 天与 `log_enabled=true`，`log-config` 关闭后状态持久化到复位且日志文件 10 s 不增长，重新开启恢复；WARN/ERROR 立即刷盘、缺 key 首次自动落盘、3 行触控页、源 `.vlr`/ZIP 浏览器下载仍只有宿主/前端测试与静态检查。
- `[实测]` 普通探针运行后清理了自身文件（FAT32 两次运行根目录 35 项、`VPROBE/` 不存在；exFAT 格式化后根目录 0 项，验证后清理）；`recording-probe` 删除自己的测试录音并恢复原录音列表；普通探针未执行裸块写。
