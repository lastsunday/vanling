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

## `--no-reset` 用一个被动读，不碰芯片

`[实测，2026-12-15]` `iot-tool log --no-reset` 原先走 `espflash monitor --no-reset`，它仍然进 `Using flash stub`，把应用停在那里：串口再无一行，`https://<ip>/` 与 ping 也一起不通——看上去像固件挂死，实际是芯片被监视器按住了。同一时刻 `cat /dev/cu.<port>` 一个字节不打扰，网络照跑。

所以 `--no-reset` 现在起 `cat <port>` 读同一路字节（`[测试]` `a_capture_resets_by_default_and_does_not_ask_espflash_when_it_must_not` 断言这条路不经过 espflash），复位那条仍走 `espflash monitor --after <reset>`。要一边跑流量一边看日志就不要再想别的办法。

## 已知缺口

- **没有 post-mortem 环形缓冲**：日志只走 USB CDC，panic 或复位后最后几行是否到达取决于主机是否还在读。要看复位前现场只能抓串口。
- **`HPF_CORNER_WALK` 在产品构建里仍是 `true`**，与[音频记录](@/records/iot/audio.md)写的「生产构建关闭」不符。它开机走 8 个 corner 码、每个 3 s，`info` 下只留一行，但**它改变音频行为**；关掉它是一次音频决定，不是日志决定。
- 面板没有读回：`[HW] panel present (declared)` 的 `declared` 就是这一句——日志能证明驱动接受了配置，不能证明像素对。
