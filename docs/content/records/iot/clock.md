+++
title = "运行期改 CPU 频率"
description = "esp-hal 文档写明频率被冻结；绕过它写寄存器在这块板上真的能把频率切到 80/160/240，比值实测 1 : 2.00 : 2.95。切频 1-50 µs，tick 不受影响，两个核都对。"
weight = 72
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 运行期改 CPU 频率：能，但走越界路径

`clock-probe` 的当前结论与陷阱。**本文只记录已在板上实测的数字**，未测的明确标注。

## esp-hal 不提供这个能力

esp-hal 1.2.2 的 **Frozen Clock Frequencies** 一节写明频率一旦应用就冻结、不能改。运行期接口只有 `cpu_clock()` / `xtal_clock()`（读）、`RtcClock`、`PhyClockGuard`（防止时钟被关）、`ModemClockController`、`init_radio_clocks`——**没有一个能改 CPU 频率**。

官方 API 路线只有换 `esp-idf-hal`（封装 `esp_pm_configure` / `esp_pm_lock_*`），那是 `std` + FreeRTOS 生态，与本仓 `no_std` + embassy + 裸机不兼容，代价是重写。

## 越界路径能做什么

`set_cpu_clock` 写三个公开外设加一次 ROM 调用，照抄 esp-hal `configure_cpu_clk_impl` 的可达子集：

| 寄存器 | 内容 |
| --- | --- |
| `SYSTEM.cpu_per_conf.cpuperiod_sel` | **2 bit**，唯一真正变化的字段 |
| `SYSTEM.cpu_per_conf.pll_freq_sel` | 恒 `1`（永远用 PLL_480） |
| `SYSTEM.sysclk_conf.soc_clk_sel` | 恒 `1`（PLL 源） |
| `LPWR.date.ldo_slave` | `0x7 >> (mhz / 80)` → 80 为 `0x3`、160 为 `0x1`、240 为 `0x0` |
| `ets_update_cpu_frequency_rom(mhz)` | ROM 时基标定 |

**不重配 PLL、不刷 flash 缓存、不等锁定。** 三个预设的 `pll_clk` 全是 `PllClkConfig::_480`，只有分频不同——旧注释说「160/240 预设把 PLL 从 480 改掉因而破坏 USB Serial/JTAG」**是读错了源码**，240 MHz 控制台完好也否证了它。

**跳过的部分**：esp-hal 切频还会经 `regi2c` 写数字/RTC 偏置并做 PVT 标定，这些是 `pub(crate)` 或私有 `fn`，外部拿不到。**为什么仍安全**：esp-hal 在**升到** 240 时写该频率的 PVT 偏置、**降出**时调低省电；探针**只降不调**，频率低时偏置偏高是保守方向。

## 实测：频率真的变了

同一工作单元（`#[inline(never)]` + `black_box`，256×64 次整数运算）：

| 预设 | 耗时 | 相对 |
| --- | ---: | ---: |
| `_80MHz` | **1731 µs** | 1.00× |
| `_160MHz` | **864 µs** | 2.00× |
| `_240MHz` | **587 µs** | 2.95× |

`esp_hal::clock::cpu_clock()` 在三档都仍报 240 MHz——它读配置树不是硬件，所以探针以「同一工作量在三档的耗时比」为依据。

## 实测：启动频率不影响结果

esp-hal 的偏置分两套（240 约 dbias 28，非 240 约 27），以 80 MHz 启动后升到 240 就是欠驱动；失败模式是复位，不是损坏。**探针以 80 MHz 启动跑完整轮，与 240 MHz 启动逐位一致**（1730/864/582 µs；切到 80/160/240 为 48/56、2/3、1/2 µs；128 次连续切换 1–2 µs 每次），无欠驱动、无复位。

**边界**：探针跑约 0.24 s。这证明「不会失败」，不证明「最优」或长期可靠。

## 实测：切换代价与外围

| 切到 | 均值 | 最坏 |
| --- | ---: | ---: |
| `_80MHz` | **50 µs** | 58 µs |
| `_160MHz` | **2 µs** | 3 µs |
| `_240MHz` | **1 µs** | 2 µs |

首次贵是因为寄存器页第一次触碰；128 次连续切换稳定 1–2 µs，**无累积漂移**。文献里「全芯片 DVFS 可达 6 ms、决策间隔 ≥20 ms」是大芯片电压缩放的数字，本板是两个 bit 的寄存器写，差三个数量级。

跨切换后 `Instant` 推进 43–47 µs，紧接的工作单元耗时正确。时钟域：

| 外设 | 时钟域 | 只切 CPU 后 |
| --- | --- | --- |
| embassy tick（SYSTIMER） | XTAL/2 | 不受影响 |
| I2S / I2C / SPI / TimerGroup | APB | APB 不动 |
| USB Serial/JTAG | 独立域 | 不受影响（240 MHz 已实测） |

**S3 上没有任何外设挂在 CPU 时钟上。**

## 实测：第二核没有可观测差异

`ets_update_cpu_frequency_rom` 只作用于当前核，所以 core 1 的 ROM 标定在 core 0 切换后是过期的。同一工作量两核各测：**core 0 585 µs / core 1 566 µs，比值 1.03×**；585 正落在 240 MHz 单核耗时上。**过期的 ROM 标定在这块板上没有产生可观测差异**——但这是「一个工作量、一块板」，依赖 `ets_delay_us` 精确计时的代码不能据此假定两核都准。

## 接入产品

`ClockGovernor::apply` 挂在 `render_loop` 的 `demand::propose` 旁边，每帧解析一次，只在结果变化时写寄存器。决策是 `iot-core` 的类型，映射和写寄存器是芯片的。`IOT_DEMAND` 的 `speed=` 项让整条链只改构建期变量：

```sh
IOT_DEMAND="display=continuous,audio=continuous,speed=slow"
```

`[实测]` 产品固件：`[CLOCK] a page asked for Slow, but motion is running and needs Fast` + `running at _80MHz`——**显式档位不被仲裁改写，被压过的设备被指名报出**。

网页要读「现在跑多少」：`ClockSink::mhz(speed)` 带默认实现 `0`（sink 说不出来时），`iot-chip-esp` 的 `Clock` 用 `clock_mhz()` 报实际档位；`GovernorSystem` 在 `apply` 返回 `Some(applied)` 时把 `applied.running` 经 sink 写成 `DeviceManager::note_clock` → `DeviceState.clock_mhz`（只在变化时写），`WebState.health.clock` 再发布给 `state`。所以页面上的 CPU 数字与实际寄存器一致，C6 那种「问 Fast 得 Normal」也显示达成档而不是请求档。

代价同一次运行就有：`@240` 每 2 s 49–50 repaint / 48% / worst render 4 ms；`@80` 19–27 / 24% / 10 ms。**降频不制造空闲，它把同样的活摊到更长的墙钟上**，而每帧都有 deadline。

## 表第一次真的会做选择

| 在跑的键 | 时钟 |
| --- | --- |
| motion + audio + display（默认开机形态） | **240 MHz** |
| **只有 motion** | **80 MHz** |

三条路径都验过：`Auto` 满配 240、`Auto` 只有 motion 降 80、显式 `speed=slow` 强制 80 并 warn。每行来源：

| device | 最坏 @240 | ×3 | 档 |
| --- | ---: | ---: | --- |
| Interaction（touch poll） | 3 ms | 9 ms | Slow |
| Motion | 3 ms | 9 ms | **Slow** |
| Audio（AEC tick） | 13.3 ms | 40 ms | Fast |
| Camera（capture poll） | 8 ms | 24 ms | Fast |
| Display（render） | 4 ms | 12 ms | Fast |

- **Motion 在 240 和 80 下都是 3 ms**：开销几乎全在 I2C 等待，不随时钟缩放，是唯一「降频对它没影响」的行。
- **Display 按 render 的 4 ms 收，不按面板写的 16 ms**：16 ms 是线上时间不随频率变。分块前它确实忙等（Audio 页 44 帧 × 18.6 ms 记在 `[DISPLAY] held`），只是不缩放；分块后 `longest chunk` 1–2 ms，搬核后整段不在 core 0。
- 逐源最坏本来就是现成的：`input.rs` 每窗口报 `worst source: button 0 ms, touch 1-3 ms, motion 3 ms, capture 5-8 ms`。

## 表回答不了整轮最坏

逐源最坏加起来不等于一轮最坏：`@240` 最慢单源（capture poll）5–8 ms，而**整轮最坏 10–13 ms**。一轮里不止一个源到期，**每行单独合格，加起来不一定**。

**整轮最坏才是绑定约束**，因为 30 ms 的界是对「单次持有」说的：`@80` 全部设备开着时最慢单源 20–21 ms、**整轮最坏 25–26 ms**——用掉 83%，任何额外工作都会破界。

顺带修正：13 ms @240 到 26 ms @80 是 **2.0×** 不是 3×，有一截不随时钟缩放。表里的「×3」偏保守，对「能不能慢」偏向放行。**未测**：具体哪几个源在同一轮叠加、叠加多少（`input.rs` 只报整轮最坏，没有逐源时间戳）。

## 表跟着芯片走

每行是**这块板上测的最坏持有**（墙钟）；同一 deadline 在更慢的核上是更长的持有，**数字不能住在看不见芯片的层里**。`speed_for` 是 trait，各芯片实现：

| 层 | 内容 |
| --- | --- |
| `iot-core::demand` | `Speed` / `SpeedRequest` / `SpeedTable` / `ClockSink` / `resolve_speed` / `speed_shortfall` / `ClockGovernor`——机制，无数字 |
| `iot-chip-esp` | 每片一份 `Table`、`Speed → CpuClock`，实现 `ClockSink` 的 `Clock` |
| `iot-app` | `render_loop` 里两行日志，**不再知道 `CpuClock` 存在** |

**表从 sink 上取**（`ClockSink::Table` 关联类型）：一行说的是**那块芯片上**某设备持有多久，拿 A 片的表配 B 片的 `set_speed` 就是替一块没在跑的芯片算 deadline。关联类型让这个配对变成编译错误。

`Governor` 在 core 里，形状同 `RenderController`：有状态、`&mut self`、变了才动、效果经注入、返回「有没有动」。`&mut self` 换回三样：测试能拆开（static 会把四个断言塞进一条顺序 walk）、两个 `run()` 不互相踩、core 不必引入 `log`（`apply` 返回结构化 `Applied`）。切频每帧几微秒（20 ms 的 0.25%），**真正贵的是每帧一行串口日志**（80 MHz 下 2634 µs），dedup 是为日志省。

两片能力不同：S3 80/160/**240**，C6 80/**160**（顶档即此）。**C6 的表一行都没测**，刻意全填 `Fast`——**在没测过的芯片上「未知的最坏情况」不是小的情况**。上一版把 S3 三行数字直接给 C6 是错的。

`set_speed` 返回**实际达成的档位**而不是问的档位：S3 `Fast → Fast`，C6 `Fast → Normal`，`Clock` 一比就报「问 Fast，这片达成 Normal」——不崩、不静默、不说谎。**C6 上 `set_cpu_clock` 的越界警告不成立**：esp-hal 在 C6 没有运行期改频接口，`set_speed` 只接受请求不动时钟，这件事写进注释而不是藏起来。

这条路径不靠板子测：`ClockGovernor::apply` 从 bin 注入 sink，host 侧传记录式 sink 断言「问的是不是它达到的」；C6 的降级就是 host 上钉住 `Some(Normal)` 测出来的。

## 一个挡路的既有缺陷

`vanling` 的 release 构建此前编不出来，且 `check-s3` 看不见（`cargo check` 不跑 codegen），`build-s3` / `image-s3` 又 `runInCI: false`。症状是 Xtensa 后端中止：`Cannot select: i32 = XtensaISD::PCREL_WRAPPER TargetConstantPool`，发生在 `Board::new`，符号是含中断处理函数指针的 `DMA_CH2::INFO`。

已排除：不是本次引入（`git stash` 同样复现）、不是 LTO（关掉照样）、不是内联深度本身。有效的是把 `#[inline(never)]` 加在 `new_dvp` 上，让 DVP 构造不内联进 `Board::new`；代价是一次性 bring-up 的优化机会，未测。

## 未测与明确不做

- **功耗**：探针不降偏置，测不出真实省电效果。刻意取舍。
- **APB 降频**：明确不做，会动 I2S/I2C/SPI/TimerGroup 与 USB Serial/JTAG，失败模式是把板砖。
- **light sleep**：esp-hal 1.2.2 没有该 API。
- **esp-hal 升级后的持续有效性**：依赖 `configure_cpu_clk_impl` 的当前写法。
- **长期可靠性**：全程约 0.24 s。

## 探针自己踩的四个坑

1. **LTO 把工作循环删了**：三档都报 21/20/21 µs，那是两次时钟读取的成本。修复 `#[inline(never)]` + `black_box`。
2. **第二核读数顺序反了**：在 `measure()` 内读 core 1，而握手在之后，读到 `u64::MAX`。改为切换完成 → 发信号 → 读本地 → 等对端。
3. **日志写进了被计时函数**：`switch()` 里的 `log::info!` 被 `cost()` 包住，80 MHz 下切换读成 2634 µs，真实 48 µs。日志移到调用方。
4. **两核同时测把自己测慢了**：先发信号再读本地，core 1 启动与 `local_reading()` 抢内存，两个读数都落 160 MHz 区间（861/830 µs）而芯片在 240。改为先读本地再发信号，得到 585/566 µs。

③④ 的共同特征：**两版都产出了看起来正常的数字**，没有报错；是「比值不对」和「绝对值落错区间」揭穿的。

## 相关

- [AEC 的 CPU 预算](@/records/iot/aec.md)——240 MHz 是 AEC 侧强制要求：80 MHz 下延迟搜索单独就破 30 ms 界。
