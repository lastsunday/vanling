+++
title = "音频实现记录"
weight = 40
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 音频实现记录

`apps/iot` 采集路径的当前约束与被否方案。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 静音必须读作「没变化」

`[测试]` `a_silent_capture_stops_reading_as_changed_once_the_ring_has_wrapped`（`core/src/drivers/audio.rs`）。

窗口写满后 `cursor` 每轮推进，`#[derive(PartialEq)]` 把每次推进都算成变化：600 次连续静音轮询中比较相等 **0 次**。后果不是显示抖动，而是整条渲染 diff 管线在安静房间上按 20 ms 节拍重画整帧，且 `Diagnostics` 内嵌的 1.6 KB 包络每次比较都按值拷贝。

`AudioEnvelope` 手写 `PartialEq`，只比**面板画得出来的部分**（已提交列数与被绘制列值），不比写指针。判据是「渲染层能看见的东西变了没有」。

## 采集链只有一处能停，停了就等于麦克风死掉

`[实测]` 复现：烧默认固件，连续快速点屏幕让 Camera 页反复进出（不用 `IOT_BOOT_PAGE`），读 220 s 串口。判据是 `[INPUT] held … worst source: … capture N ms` 从 17–20 ms 变成 **0 ms** 并一直是 0。

**`0 ms` 不是变便宜，是没有环可排空。** 故障轮 130 s 0 条 `[AUDIO]`、input 占用 52%→27%，而 `[DEMAND]` 全部 46 行都是 `capture on`——需求没关它，是链自己没了。

失效形状（安静且不可逆）：watchdog 判定静默 → 修复路径**先把自己的链取走**再 arm，于是 arm 找不到东西 → 环和 codec 一起被 drop、无日志 → `sample()` 在「没有链」处提前 return，而 watchdog 在那之后够不到 → 永远静音、永远不报警。**提前 return 把 watchdog 屏蔽在自己外面**，所以「链没了」表现为「一切正常，只是没声音」。

修法把不变量变成结构性的：**只有 `arm()` 能停一条在跑的链。** `Chain<A>` 同时持「在线上」与「已装好待命」两份，唯一取空方法 `take_to_arm()` 必定先 `stop()`。类型放 `iot-core`（已有 `CaptureWatchdog` / `CaptureBacklog` / `SampleStream`），因为真正值得持有的 I2S DMA transfer 在 host 上造不出来，而此前 `set_collecting` / `arm` / `restart` 一个测试都没有。

`[测试]` `parking_and_arming_returns_the_same_chain`、`repairing_a_stalled_capture_never_drops_the_chain`、`a_capture_with_the_demand_off_is_parked_and_not_lost`、`a_re_arm_that_refuses_reports_itself_rather_than_going_quiet`、`parking_nothing_is_not_a_second_park`。第二条对修复前的代码会失败。

`[据称]` 修好后硬件未复现：同段操作下负载更重（183 次页切换 vs 46，相机链重装 74 次 vs 9），capture 全程 12–20 ms 未掉到 0，watchdog 一次未开火——**修复本身未经硬件检验**，只是不再可能静默丢弃。

`sample()` 现在区分「按需求 park」与「链丢了」，后者打一条 error 且只打一次——两者从 `sample()` 里看完全一样，区别只在于还留着没有。

## 标定走查挂在需求门控的轮询上

`[实测]` `[AUDIO] HPF corner walk`（`HPF_CORNER_WALK`，生产构建应关闭）由 `sample()` 推进，而 `sample()` 是需求门控轮询，所以走查完成时间由节奏决定：

| 构建 | audio 需求 | 走查预计 | 实测 corner 报告 |
| --- | --- | --- | --- |
| 默认 | `Continuous@Secondary`，20 ms | 24 s | 每 3 s 一条 |
| Camera 页 + motion 批到 30 s | 30 s | ~240 s | 0 条 / 40 s |
| `audio=off` | 链被 park | 永不完成 | 0 条 / 40 s |

这解释了 `build-s3-thrift`（`audio=off`）日志里 `capture stopped` 之后没有任何 corner 报告——不是「没推进」，是**永远走不到**。

**若将来有必须按时完成的标定，它不能住在 `sample()` 里**——那个函数会被需求关掉。

## 一个设备的边际代价

`[实测]` 五个构建只改 `IOT_DEMAND`，各读 45 s `[INPUT] held`（8 个 5 s 窗口中位数）：

| `IOT_DEMAND` | `[INPUT] held` | 减地板 |
| --- | --- | --- |
| `motion=off,audio=off,display=off` | 10.87% | 交互面地板 |
| `audio=off,display=off` | 23.4% | 12.52%（motion 独自跑） |
| `audio=off,display=on-change` | 26.6% | 15.73%（motion + 面板醒着） |
| `motion=off,display=off` | 34.0% | 23.13%（audio 独自跑） |
| 默认 | 49.4% | — |

- **争用只与「有没有别的任务醒着」有关，与它做多少无关。** `display=on-change` 与 `display=off` 的差远小于 `OnChange` 与 `Continuous`：`Off` 让 render 循环 park（`Activity::Idle`），`OnChange`/`Continuous` 都持续唤醒，照样付争用——**做得少不等于醒得少**。
- **固定倍数换算不成立。** motion 单独 12.52%，旁边有醒着的任务就 15.73%（+26%），探针隔离测得 11.40%。按「隔离值 × 系数」构造的预算，场景开得越多错得越多。
- 差分给出的是**边际**且依赖上下文：同一个配置两个数。被当成「这个设备的代价」引用就会在换场景时失效。

## 节流把执行器从一处搬到另一处

`[实测]` motion 批到 30 s（`IOT_DEMAND='motion=on:30000,audio=on:30000,display=on:10000'`）与默认各 8 个 5 s 窗口：

| 构建 | `[INPUT] held` | `[DISPLAY] held` | 两侧相加 |
| --- | --- | --- | --- |
| 默认 | 49.5% | 45.3%（35 帧） | 94.8% |
| motion 30 s | 35.5% | 58.5%（45 帧） | 94.0% |

motion 让出 14.0 点，render 拿走 13.2 点，设备总量基本不动。每帧仍 26 ms（10 ms 渲染 + 16 ms 整帧 SPI 写），变的是帧数。

**「给 latency 加百分比上限」的形状是错的**：两个百分比互为此消彼长。面板传输已搬到第二核后，core 0 的账是 input + render，core 1 的账是 panel——两侧仍不能相加，只是相加对象换成两个核。

## 采集路径不能被节流

`[实测]` 把 capture 也批到 30 s：

```
WARN - [AUDIO] capture ring 10842 B deep, the input loop is behind the codec
INFO - [AUDIO] capture DMA had stopped, re-armed (1)
```

环 60 ms 就撞满、I2S 自行停机；watchdog 只在 `sample()` 里跑、`stalled()` 只在「本次 poll 一个字节都没拿到」时判，所以在**排空之后那一次**才发现自己刚把一个停了的链接上。这与 `audio=off` 是同一约束的两条路：`Off` 主动停链，节流是「不许更稀」。

修法 `InputSource::accepts_slower_poll()`，默认 `true`，`Es7210Rx` 答 `false`，`apply()` 把 plan 的 cadence 折回板级并如实打印。修后同一构建打印 `motion on 30000 ms, capture on 20 ms`。`[测试]` `a_device_whose_driver_needs_its_poll_is_not_stretched`。

## poll 侧按节奏缩放

设备在**板级节奏下的速率**才是单位，被批处理的设备更便宜。前提「节奏改变的是多久一次，不是一次多贵」由探针实测：板级 20 ms 每次 poll **2281 µs**，200 ms 格子里 **2282 µs**，差 0.04%。缩放后 poll 侧与整机对照：默认 497,300 对实测 494,600（+0.6%），motion 30 s 340,104 对 354,800（−4.1%）；缩放前 thrift 高报 40%。

## 采集积压判据的三档深度

`[测试]` `the_depth_a_healthy_capture_settles_at_is_not_called_a_backlog`。

按时到达的轮询只等约一个周期；比链路固定落后一拍的循环永远多深一个周期。把「两周期」当积压线，等于让一条从不积压的环每轮都报警。实测健康深度 `7_708 / 7_934 / 8_188` B（容量 `24_576`），告警/清除两档落在这里面，一档一个周期。

`[据称]` 面板曾把整条 ring 判为耗尽并重建 DMA，中途丢掉正在播的音频；触发条件未定位。

## dBA 表与原始表

`[测试]` `a_low_tone_drives_the_raw_columns_but_not_the_weighted_twin`、`a_mid_band_tone_reads_the_same_through_both_columns`、`spl_is_dbfs_with_the_microphones_own_reference_back`。

A 计权 1 kHz 为 0 dB、62.5 Hz 约 −26 dB。面板 scope 与 PK/RMS 读**未加权**（codec 交出来的样子），角落读数读 A 加权（能和别处 dB(A) 比）。`AWeight` 只跑一遍级联，峰值列与加权列吸收**同一批**样本——第二遍级联在系数与零状态下答案相同，只会让每样本成本翻倍。

## 量化噪声会喂出 65 dBA 的假底噪

`[测试]` `a_quiet_floor_reads_quiet_instead_of_feeding_a_limit_cycle`。

A 计权低频几乎平坦，滤波器极点靠近单位圆。定标器位宽足够宽时，量化噪声被自身放大并循环：只听得到自己 codec 底噪的板子稳定读出约 65 dBA。`STATE_FRACTION` 的宽度按这个上限反推——几十 LSB 的底噪必须读成几十 LSB。

## 0 dBFS = 102 dB SPL 是这一颗麦克风的标定

核心测 dBFS，偏移量归板级（`SPL_OFFSET_DECIBELS` 在 `bsp-esp`）。`core` 不能依赖携带该器件的板，所以 `spl()` 把偏移量当参数收。`spl_is_dbfs_with_the_microphones_own_reference_back` 顺带钉住两个读数的差值必须**全部**是那个偏移。

## HPF 两个寄存器不能按级序对调

`[实测]` 把 `0x22`（`REG_ADC12_FILTER_SET`，`0x2A`）与 `0x23`（`REG_ADC12_FILTER_CLEAR`，`0x0A`）对调后，安静时 `PK` 从约 −40 升到约 −30，底噪抬高约 10 dB——与「对调能修好偏置」相反。

前提「它们对应前后两级滤波器」没有公开资料能判定，两值只差 bit 5，而 bit 5 不携带截止频率语义：对调没有交换级序，只是换成更差的模式。现回到 `esp-bsp` 的字节次序，寄存器按携带的位命名而不是按级命名。

## 没应答的 codec 不拿走 Audio 页

`Es7210Rx::ensure_ready()` 在页面打开期间最多每 1 s 重新 init 一次。答应前 `poll()` 排空并丢弃 DMA 样本，返回 `fault: Some("the codec did not answer on I2C")`、包络归零的 `AudioSample`；state 映射成 `Health::Down`，页面画 `NO IN` 加原因，而不是消失。

启动失败的 codec 不再被丢掉：`Board::new` 总是建 RX transfer 与 `Es7210Rx`，启动期 `retry(3, 20 ms)` 只记日志，`Backed.audio` 仍是 true。`[测试]` `a_capture_that_lost_its_codec_reports_it_and_clears_it_when_it_returns`。

`[实测]` 临时让第一次 `ensure_ready()` 失败、`IOT_BOOT_PAGE=audio`：2.17 s 打 `ES7210 deferred, retrying while the page is open: forced`，3.18 s 打 `ES7210 answered, capture running`（正好一个重试间隔），之后 HPF 扫角继续。

## Audio 页的 view 栈帧

`[实测]` 2026-12-27 切到 Audio 页触发 S3 主任务栈溢出：`esp-rtos` 栈保护字 `0xDEEDBAAD` 被覆盖，随后 `RST_SW_SYS` 重启。旧 ELF 中 `AudioBody::view` 为 `entry a1, 0x4b90`（19,344 B）；根因是 `AudioSnapshot` 内嵌约 1.8 KiB 的 `AudioEnvelope`，Audio 页声明链按值传递并在绘制闭包里捕获整份快照。改为借用 `&AudioSnapshot`，绘制闭包只捕获 `weighted_released_peaks()` / `weighted_rms_columns()` 两列后，新 ELF 中 `AudioBody::view` 为 `entry a1, 0x3710`（14,096 B）。真机切页无 PANIC，`[DISPLAY] stack peak 50845 B of 68728 B`（余量 17,883 B）。
