+++
title = "日志实现记录"
weight = 82
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 日志实现记录

产品固件串口日志的当前约束与陷阱。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 默认 `info`：稳态零行是正常

`[实测]` 默认产品构建改后 80 s 只有 35 行，最后一行在 6.2 s，之后 73.8 s 一条没有；`IOT_LOG_LEVEL=debug` 同一构建 40 s 有 137 行。改前 169 行里 81 行 `[DISPLAY]`、25 行 `[WIFI]`、22 行 `[PLAY]`，都是按窗口重复的同一句话，而它们回答的问题在稳态下答案不变。

**静默不算死机的判据是 `[IOT] log level …` 之后的 `[IOT] boot complete` 与 `[HW] N devices: …`**：这两行在，串口安静就是稳态。

复现：`espflash monitor --non-interactive --port <s3> --chip esp32s3 -a watchdog-reset`，拨动任意输入前后各截一段。

## `[HW]` 每一行由硬件自己给出

`[测试]` `hardware.rs` 的 `SelfCheck { name, id, check }`：驱动报自己的名字、自己的总线地址，并当场回答一次自检。板子只交对象，不写名字也不写结论——旧版三样都是板子手写的，换驱动或接错线都不会变。

- 第二列是 `Option<Address>`；SPI 面板、RMT 灯、GPIO 按键没有地址，列留空。
- `(read)` 是向部件真读过一次（WHO_AM_I、chip id、GC2145 ID、ES7210 配置寄存器、触摸 GESTURE_ID）；`(declared)` 是没有回读通路、只能由板子声明。
- **行只出现在板子真正接了的槽位**：S3 七行，C6 两行。C6 没有的六样连行都没有——复述 `Cargo.toml` 不是观测；接了却没起来（`None`）仍占一行 `absent (read)`。
- 汇总行由行本身数出来，`N` 与分布对不上只可能是计数漏了一行。

## 级别只有一个旋钮，只有一处持有

`[测试]` `configured_level` 的解析（`chip-esp`），`build_env.rs` 守着 `IOT_LOG_LEVEL` 必须出现在 `scripts/iot-xtensa.sh` 的 `FORWARDED_ENV` 里。

`IOT_LOG_LEVEL=error|warn|info|debug|trace`，缺省 `info`，**认不出的名字退回 `info` 而不是静音**：拼错一个字母只该丢掉想打开的遥测。级别用 `option_env!` 取，`enabled()` 读 `log::max_level()` 而不是自己存一份——两份状态就是两个能互相矛盾的答案。

**没有做按标签过滤**：一个全局旋钮够用，多一个维度就多一套「为什么这条没出来」的排查面。标签留着这扇门：真要按域关，`enabled()` 里按 `metadata.target()` 分派即可。

`init_logging` 在 `chip-esp` 一处实现，两种芯片共用。开机那行 `[IOT] log level INFO (IOT_LOG_LEVEL)` 是「这一版到底多安静」的唯一凭据。

## 事件 `info`、遥测 `debug`、越界 `warn`

| 行 | 级别 | 判据 |
| --- | --- | --- |
| 开机清单（`[HW]`、`[CREDS]`、`[HEAP]`、`[CLOCK]`、`[MOTION]`、`[DEMAND]`） | `info` | 每次开机恰好一次 |
| 状态迁移（页面、链路相位与地址、灯、配网模式） | `info`，**只在变化时** | 重复的同一相位不是事件 |
| 用户动作（tap、按住、面板请求） | `info` | 有人在按，必须留痕 |
| 帧成本与栈水位、feed 节奏、链路心跳、扫描列表、寄存器 dump | `debug` | 按窗口重复，稳态答案不变 |
| 单次持有 ≥ 30 ms、单帧写 > 20 ms 或占空 > 25%、feed 迟到或低于额定 95%、部件降级、DMA 重启 | `warn` | 越过阈值才算事件 |

同一句话既是遥测又是故障时用 `log::log!(level, …)` 一处写、两处给（`paint.rs` 帧成本、`input.rs` 执行器持有、`playback.rs` feed 节奏）。**`warn` 留在 `info` 构建里是刻意的**：串口上一条 warn 就是一次「本该不会有」的读数。

`[实测]` 开机那次 `[INPUT] held the executor 1970 ms … worst single hold 600 ms; worst source: motion 598 ms` 是真实开销（运动驱动等第一组样本），之后每 5 s 最坏单次 <5 ms，于是降到 `debug`；保留 `warn` 的形状是因为它第一次确实越界。

## 变化比对要盖住所有写入口

`[实测]` 页面切换曾只在 `Intent::Operation` 分支比对，而**开屏结束走 `Intent::Business`**（`SplashOver`）。于是开机那次 `Splash → Ambient` 不打印，`last_page` 停在 `Splash`，直到第一次触摸才把早就画好的页报出来：`[00:00:22.745] page is now Ambient`，而页面在 `00:00:02.7` 就已经是 Ambient。

比对现在放在 `match` 之外，两条入口共用。**只降噪不够，变化检测本身也得盖住所有写入口**——否则安静下来的日志里会留下一条时间戳错的真事件，比噪声更难发现。

## 过滤发生在格式化之前

`log::debug!` 在级别不够时**不格式化参数**，成本是一次原子读 + 分支；降级到 `debug` 的周期行因此几乎不占执行器。约束：**给降级行传的参数必须便宜**（`&'static str`、整数、已有结构体字段），不要为那一行先 `format!` 或读 I2C。

`[实测]` **删行并不省执行器**：改前 `1426 ms of 5002 ms`，改后 `1417 ms of 5000 ms`，差 0.2% 以内——USB CDC 的串口写没进这条账。买到的是**读的人的时间**，不是 CPU；省 CPU 要靠级别过滤掉格式化，只对按值携带大参数的调用有意义。

## 标签按「谁在说话」分

`[MIC]` → `[AUDIO]`、`[SPEAKER]` → `[PLAY]`、`[TOUCH]` → `[INPUT]`、`[RADIO]` → `[WIFI]`、`[PSRAM]` → `[HEAP]`、`[BACKLIGHT]` → `[DISPLAY]`。

判据是**一个模块一个标签**，不是一种外设一个标签：麦克风与喇叭是同一条采集/放音路径的两端，触摸与按键是同一条输入路径的两端，PSRAM 就是堆，背光是面板的一部分，射频只服务 Wi-Fi。

## 系统主日志落盘：固定行环、完整行与可调刷盘

`[测试]` `log::Log` 仍在 `chip-esp/src/logging.rs` 只格式化 `[hh:mm:ss.mmm] LEVEL - msg` 并写 USB CDC；同时把每行压入静态 8 KiB 行环（`ui-core/src/drivers/log_ring.rs` 的 `LineRing<8192>`，单行上限 256 B，满时丢最旧完整行并累计丢弃字节）。环里没有 SD I/O、没有堆分配、不调用 `log::`，不会从日志回调递归回日志；启动早期在协调器运行前的行留在环里，由 `SystemLogSystem` 在 core 0 的 tick 排空。

`[测试]` `SystemLogWriter` 每 tick 最多排空 1 KiB，只把完整行写入当前文件，跨 tick/切日/切段的半行留在 RAM，文件不会以半行结束。存在有效本地时钟（`DeviceState::local_clock()`）时写 `logs/system-YYYYMMDD.log`，无合法时钟时写 `logs/system-uptime.log`，时钟恢复后切到日期文件；日期文件按 `system-YYYYMMDD-01.log` 等后缀切段。缓冲满 4 KiB 或达到配置的 flush 间隔就刷盘，默认 30 s（可设 5..600 s）；含 ` WARN - ` 或 ` ERROR - ` 的完整行写后立即刷盘，不等间隔；两次刷盘之间其余日志仍可能停在缓冲里，掉电会丢掉未刷部分。

`[测试]` 保留策略只处理 `logs/system-*.log`：默认删除超过 30 天的日期文件，总量超过 2 MiB 时从最旧的非活动文件删起；当前活动文件经 `FilesHub::protect_writer` 登记，切日/切段时 `unprotect_writer` 后切保护；用户文件、录音、旧的 `logs/sensors.csv` 一律不删。存储失败保留未刷批次，60 s 后重试；无卡或 C6 没有写入器，串口照常。

`[测试]` 设置 `LogConfig` 存凭据 `Store` 记录 v2（v1 可读、缺省用默认值），含 `enabled` 开关（默认开）与四项数值；夹紧 flush 5..600 s、分段 64 KiB..4 MiB、总量 256 KiB..16 MiB 且不小于分段、保留 1..365 天。为不改 12 B `LOG_CONFIG_BYTES` 与记录版本，关闭标记写入序列化 flush 字段的最高位 `0x8000`，旧记录该位为 0 因而读作开启。`WebState` 的 `sensors` 组暴露 `log_enabled` 与 `log_flush_secs`/`log_segment_bytes`/`log_total_bytes`/`log_retention_days`；`log-config` 动作要求四项数值齐全并接受可选 `enabled`（缺省 true），经 `SystemIntent::SetLogConfig` 落盘；manifest `system` 动作包含 `log-config`。iot-ui 的 `LogSettings` 位于 System 面板的 `system.groupLogs`（配置页与摘要区共用），含一个 Mantine `Switch` 与四个 `NumberInput`（KiB 显示、总量 ≥ 分段、离线禁用）；关闭开关会立即阻止新行入文件。写入器每次 tick 读取最新配置，变化时先 flush 关闭活动文件，再按新参数重开并重跑保留策略；关闭时丢弃残行并排空行环（至多 16 × 1 KiB）防止重新开启后补写旧行，已有日志文件保留，重新开启从新日志开始。

`[测试，2027-01-01]` 宿主测试：`LineRing` 4 项（空环、顺序排空与续排、溢出丢最旧整行并计数、超大行丢弃不破坏环），`SystemLogWriter` 13 项（间隔刷盘、4 KiB 提前刷盘、无时钟降级与恢复、切日移保护、半行不跨切日/切文件、分段滚动、30 天到期、总量淘汰、失败保留重试、无存储惰性、配置间隔、关闭流/丢弃排队行、WARN/ERROR 立即刷盘），以及 `LogConfig` 夹紧、`enabled` 高位编解码与旧记录兼容、凭据 v2/v1 兼容、`FilesHub` 写保护路径、Web 路由（含可选 `enabled` 旧载荷）与设置持久化测试。`moon run iot:test-nopage` 258 项通过；`moon run iot-ui:test` 62 文件 582 项通过（含 `logSettings.spec.tsx` 4 项）；`moon run iot:lint`、`iot:lint-host`、`iot:lint-smoke`、`iot:check-host`、`iot:check-s3`、`iot:check-c6`、`iot:check-features`、`iot-ui:typecheck` 通过。

`[实测，2027-01-01]` 最新 S3 产品固件（`IOT_PORT=<s3> moon run iot:flash-s3`，应用区 6,202,448/6,291,456 B，98.59%）经 watchdog 复位启动后，串口与 `/ws` 均可读：`logs/system-20270101.log`（13,118 B、175 行）与 `logs/system-uptime.log`（1,994 B、24 行）均列出并可完整下载。该日期文件在本次烧录前已有旧内容，故文件头保留先前固件留下的半行；本次启动追加的 55 行全部以 `[hh:mm:ss.mmm] LEVEL - ` 开头且以换行结束，无半行；时钟恢复前的启动段在 `system-uptime.log` 以完整行结束，恢复后的第一行在日期文件以完整 `[AUDIO] HPF corner walk…` 行开始，串口抓到的对应启动行与文件一致。对活动日期日志 `delete`/`rename` 均返回 `busy`；旧 `logs/sensors.csv`（454,112 B）仍在且未被改写。两次刷盘之间掉电会丢未刷缓冲；跨天/分段/30 天/总量/无卡/满卡未在真机复现，由上面的宿主测试覆盖。

`[实测，2027-01-01]` 后续固件再次以 ELF 方式烧录 S3（应用区 6,213,808/6,291,456 B，98.77%）：串口 `[WEB] device key` 跨烧录与 watchdog 复位保持同一把；`/ws` 状态发布默认 `log_enabled=true`、flush 30 s、分段 524,288 B、总量 2,097,152 B、保留 30 天；发送 `log-config` 置 `enabled=false` 后新连接读到 false，watchdog 复位后仍为 false，期间 `logs/system-20270101.log` 保持 31,357 B、10 s 内未增长，旧 `logs/sensors.csv` 454,112 B 未变；重新置 `enabled=true` 后新连接恢复 true。WARN/ERROR 立即刷盘、默认 30 s 间隔的实际触发计时与缺 key 首次写盘未在真机触发，由宿主测试覆盖。

## `--no-reset` 用一个被动读，不碰芯片

`[实测，2026-12-15]` `iot-tool log --no-reset` 原先走 `espflash monitor --no-reset`，它仍然进 `Using flash stub`，把应用停在那里：串口再无一行，`https://<ip>/` 与 ping 也一起不通——看上去像固件挂死，实际是芯片被监视器按住了。同一时刻 `cat /dev/cu.<port>` 一个字节不打扰，网络照跑。

所以 `--no-reset` 现在起 `cat <port>` 读同一路字节（`[测试]` `a_capture_resets_by_default_and_does_not_ask_espflash_when_it_must_not` 断言这条路不经过 espflash），复位那条仍走 `espflash monitor --after <reset>`。要一边跑流量一边看日志就不要再想别的办法。

## 已知缺口

- **panic/复位前最后几行没有落盘保证**：RAM 行环只由协调器 tick 排空，panic 发生在排空前或卡不可用时最后几行仍只走 USB CDC；要留复位前现场仍须抓串口。有卡时已写入并刷盘的系统日志会留在 `logs/system-*.log`。
- **`HPF_CORNER_WALK` 在产品构建里仍是 `true`**，与[音频记录](@/records/iot/audio.md)写的「生产构建关闭」不符。它开机走 8 个 corner 码、每个 3 s，`info` 下只留一行，但**它改变音频行为**；关掉它是一次音频决定，不是日志决定。
- 面板没有读回：`[HW] panel present (declared)` 的 `declared` 就是这一句——日志能证明驱动接受了配置，不能证明像素对。
