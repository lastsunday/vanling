+++
title = "放音实现记录"
weight = 10
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 放音实现记录

`apps/iot` 放音路径的当前约束与被否方案。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。系统说明在[放音语义](@/development/iot/playback.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## `Cp0Disabled`：合成音在 feed 中断里崩溃

`[实测]` 点 Speaker 页播 chime，设备立即停住、屏幕与声音一起停、**不复位**——看起来像「卡了」。根因：`Tone::fill` 在 Priority2 feed 中断里执行 FPU 指令，触发 `Cp0Disabled`（`EXCCAUSE: 0x20`），板子停在第一帧。**这是中断上下文的性质，不是算术的性质**：同一段代码在协作 executor 上完全正常。

复现靠自触发（每 1.2 s 往 `INTENT_BUS` 发一次 `PlaybackAction::Next`，走与真实轻点相同的链路），第一次 chime **首帧**就崩。自动化让每次修复验证都可重复。

两个被否的假设（都会把人带向错误修法）：

1. **合成成本太高，饿死协作 executor**：chime 最坏单次 feed 4434 µs（节拍 5000 µs 的 88.7%），Asset 只是 memcpy 5 µs。于是做 512 项查表 + 线性插值，降到 5 µs（887 倍），**板子照样卡死**——不存在「跑久了才饿死」的时间条件。
2. **查表 + 插值就够了**：表是 `f32`、插值也在 `f32` 里做，仍执行 FPU。把振荡器临时改回逐样本 `sinf`（唯一变量）**同样崩溃、异常相同**，这才把根因锁在浮点本身。

修法是运行时纯整数：相位是 1024 项静态表的 8 位小数定点下标，包络 Q16，`inv_ramp` 每音符预计算一次，逐样本只剩整数乘法与移位。表在编译期由 `sine()` 生成（`libm::sinf` 不是 `const fn`），**保真度由测试钉住**：

| 测试 | 守住什么 |
| --- | --- |
| `the_table_holds_the_oscillator_it_replaced` | 每项与 `sinf` 偏差 ≤1 LSB |
| `the_interpolated_oscillator_tracks_sinf_within_an_lsb` | 插值后仍 ≤1 LSB |
| `every_partial_stays_inside_the_table_it_indexes` | 相位永不越出表范围 |

`[实测]` 修后 40 次自动轻点（20 chime + 20 asset）0 panic，单次 feed 最坏 **786 µs**（节拍的 12%），`[PLAY]` 稳定 200 kHz，0 次 ring dry / restart / watchdog。

**教训**：`audio-probe` 一直是绿的，因为它的 feed 跑在**协作** executor 上；`HostSpeaker` 在 host 测试里也永远碰不到。**这类 bug 只有中断 executor 才暴露**，排查与回归都要放在真实中断上下文里。

## feed 节拍独占一个 executor

`[实测]` 协作式调度下「没有别的任务在跑」不成立：capture 单次 17 ms、面板一次写 16 ms、input 诊断在 5000 ms 窗口占 2470 ms，全都大于 5 ms 节拍。150 秒暖机 soak 里 120 ms 余量被吃掉 2 次，**最坏一次轻点迟到 167 ms**，直接放空一次 DMA。

所以 `feed_loop` 放在 `FROM_CPU_INTR1` 的 `Priority2`，`control_loop`（含 I2C）留在协作 executor。`[实测]` 挪后 158 秒：节拍 199.6–202.9 kHz（目标 200 kHz），最坏间隔 6 ms，>20 ms 的间隔 0 次，ring dry / DMA restart 0 次。`Priority2` 是有意上限：再高一级会反过来饿死 input 与渲染。

## ISR 与协作侧的职责边界

`feed()` 早期在中断里 log（抢日志锁）和 DMA restart（分配新环）：中断可以在协作任务持锁时抢占它，而那个任务要等 feed 返回才释放——**死锁，且无复位可清**。

修法是拆开：`feed()` 只**记录** `Recovery`，`recover()` 在协作侧重建。`recover()` 在**喂数中断也会取的同一把锁里**执行，所以它同样不能 log、不能分配；重建结果经 `Recovery::repaired` / `restarts` 带回，日志留在锁外。drain 边沿由 `Speaker::needs_recovery()` 报给喂数循环，后者用 `FEED_WAKE` 唤醒协作侧。

三处顺序反直觉、最容易改错：

1. `feed()` 必须**先 push 再记录**——往活的 transfer 写只有这一条路，刚排空的环全是空的，这个 push 给重启预热。
2. `stop()` 返回的 buffer **绝不能再 push**——它整体返回且 `pre_filled` 已置满，再 push 拿到的是环尾之后的空隙。
3. `write()` 会从第一个 descriptor 重放整个环——第 1 步预热的意义是让重放的是本节拍音频，而不是卡住前正在放的那个音。

## 两个判定在宿主上看不见，所以做成纯函数

`still_sounding(source_done, arm_sounded, arm_in_flight)` 回答「声音还在不在响」。

**被否**：源用尽即判定结束。**错**：正在播最后几帧的那一路（`arm_sounded`）得先放完。反过来写更糟：源用尽后仍每次 arm 一个静音环，每个都回答「还在响」，相位永远出不了 `Playing`，之后每次轻点都被记成「对一个已结束声音的丢弃」——而这个错误**在宿主上完全看不出来**（arm 只存在于板上）。

watchdog 的同类错法更贵：`tx_idle` 在 FIFO 瞬时空的那一刻就拉高，而那是两次 feed 之间的常态；当成故障会中途拆掉并重建 DMA，重启 codec 时钟并重放一整环陈旧音频。

`[测试]` `a_spent_source_never_reports_playing_again` 与 `a_brief_idle_between_feeds_is_not_a_drained_stream` 分别钉住两个方向；后者按一个整环的播放时长逐节拍走完。

## 总混音器：独立通道、one-shot 源槽与饱和总线

核心在 `crates/core/src/drivers/mixer.rs`，只认音频域概念：固定 8 条流通道（`MAX_STREAMS`）与 4 个 one-shot 源槽（`MAX_SOURCES`）。每条流由 `MixHandle` 推 16 kHz 单声道 i16；填充时按整数 3× 插值到 48 kHz，每通道 Q16 `Gain` 做 10 ms 线性淡入淡出；各通道与源槽用 i32 饱和累加，再限幅到 `DEFAULT_PEAK = 23_000`。`Mixer::fill` 在 feed 中断里只做整数算术、无分配、无日志、无长锁（见 `Cp0Disabled`）。

通道只在 `Mixer::open` 时从池里取，首次使用通过 `alloc_zeroed` 直接零填到堆（`StreamRing::alloc_zeroed`）；关闭时先按 ramp 淡出，淡出完成后回收环入池复用，池满时新连接可复用仍在淡出的通道（截掉剩余尾音）。`idle()` 要求 `!stopping && !flowing && !releasing && current == 0 && previous == 0` 且没有排队样本（`at == len && ring.behind(last) == 0`），所以 `done()`/`Finished` 会等 3 秒保持与淡出走完。

断流保持上一样本；空 `SILENCE_RELEASE_SAMPLES = 48_000` 个输入间隔（3 秒）后进入 `releasing`，按 ramp 淡到 0 再释放（`flowing=false`，状态清零）；淡出期间来新包恢复电平。对应测试：`a_gap_holds_the_last_sample_until_three_seconds_pass`；开始/结束淡入淡出见 `a_stream_fades_in_on_start_and_fades_out_on_close`；增益斜坡见 `gain_ramps_to_the_requested_level`；插值见 `a_stream_is_interpolated_three_to_one`；双源相加与余量见 `two_sources_sum_and_the_bus_holds_its_headroom`；源槽叠加与满池拒绝见 `sources_stack_and_a_full_pool_refuses_without_dropping_the_rest`；单通道 flush 不影响其他路见 `a_flush_cuts_one_stream_and_leaves_the_other_alone` 与 `a_flushed_stream_fades_out_then_in_at_its_new_position`；满环拒绝整次写入并计数见 `a_full_ring_refuses_pushes_and_counts_them`；通道复用不播放旧尾音见 `a_closed_channel_can_be_reused_without_hearing_the_old_cut`。

`[测试]` 业务层：每个控制 WS 会话认证后各拿一条 live 与 file 通道（8 通道池即最多 4 个会话），`sessions_allocate_lanes_per_packet_kind_and_flush_only_the_file_lane` 钉住每条会话的 live/file 包 lane 懒分配、`flush_file` 只重设 file 解码器与 file 游标而保留 live lane 包、关闭后槽位释放；`a_file_batch_yields_each_packet_and_rejects_malformed_bytes` 钉住 1–200 包/整帧 <32 KiB 校验，`full_packet_lanes_reject_a_whole_batch_and_count_it` 钉住 lane 满整批拒绝，`decode_leaves_a_packet_queued_when_the_mixer_ring_is_full` 与 `decode_rotates_sessions_and_alternates_live_and_file` 钉住 PCM 环余量节流与轮转公平；`a_stream_attachment_marks_the_bus_active` 与 `a_channel_gets_its_own_ring_and_releases_it` 钉住持久混音的附着/声明的活动与通道池释放。旧 `Mix`/`Live`/`CUE` 类型与全局喇叭 lane 已删除。

## 音效配方

配方现在是**文件本身**：`assets/*.mid` 五个文件共 488 字节，任何 DAW 都能打开。**事实来源是 `crates/tool/src/midi.rs` 的 `RECIPES` 表**，`.mid` 是它生成的构建产物（虽然入库）。改音效是改表里一行 + `moon run iot:gen-midi-assets`；DAW 改了文件而表没改，`the_files_are_what_the_recipes_generate` 会让构建变红。

生成资产不是测试，所以配方表和生成器搬出了 `bsp-esp` 的测试模块，进了零依赖的 `iot-tool`。代价是**两边看不见对方**：唯一的联结只剩文件名约定（`Rise` → `rise.mid`，`sound_label` 得说同一件事）。这条只有 `the_catalogue_names_the_same_files` 能验——读 `app/src/playback/sounds.rs` 的 `include_bytes!` 清单跟配方表对；少了它，一次只改一边的重命名会静默通过，设备放错。

**搬出去的代价**：`lefthook.yml` 的 `iot-clippy` 是全仓最后一处裸金属 `--workspace`，`iot-tool` 成了第一个 std crate，裸金属 target 立刻 `E0463: can't find crate for std`。**feature 修不了这个**（`required-features` 管的是「一个包里哪些 target 参与构建」，管不到「这个包本身」）；修法是 `--exclude iot-tool`。代价是再加一个主机侧工具就得来补一行。

## 为什么第一版五个音听起来不像五个

`[实测]` 上板听下来第一版「不够清晰」，原因量化成三条，每条都踩在耳标准则上：

1. **`TAP` 和 `ERROR` 用了同一个音高** E6 = 1319 Hz，零半音之差——五音里唯一一对连音高都共享的，只差上行还是下行。
2. **10 个两两组合里最近的音全落在 0–5 个半音内**，没有一个超过纯四度；总基频跨度只有 2 个八度，四个声音挤在 E5–G6。准则要的是「two or three octaves」。
3. **音符数是 `1/2/2/2/3`**，准则里最有效的维度，三个声音占俩；时长也挤在 290/330/338。

修法按准则：音符数摊到 1/2/2/3/4，音区按 3 个半音一档排开，一个音高都不共用，时长摊成 200/262/312/350/384 ms。唯一重复的「2 音」落在 `ERROR` 与 `RISE`——唯一一对轮廓相反的组合。

### 为什么排得下：五个音正好吃光可用音区

`[实测]` 这不是设计出来的，是搜出来的。约束：音高 277–1760 Hz（下面喇叭发不出，上面 ×2.76 的分音超过 5 kHz），相邻音区至少隔 3 个半音。

结果：**「纯八度 + 下行三度 + 上行三度」三种形状共 20 个半音，加四道间隔 12 个，正好 32，一个不剩。** 间隔提到 4 个半音就无解。

这套目录没有余量：任何一条音往旁边挪一档，就得从另一条的音区里抢。**要更大区分度只有两条路——拉开频率范围，或减少声音数。** McGookin & Brewster 2004 测到同时呈现 4 个耳标时只有约 30% 被正确识别。

### 为什么 `TAP` 从两音变成三音

这是这一版最贵的一处退让。`TAP` 既是默认音也是开机音，是目录里最高频的交互，而 Google 的规矩是**交互越频繁越该安静**。三音比两音长 30 ms。

准则要音符数，Google 要克制，两条都在对方领地上。`[判断]` 选了准则，因为用户反馈说的就是分不清；而**上板听之前这一版还没验过声音好不好听**——这是唯一一条听不到、只能靠数字兜底的改动。

### 为什么不是做成琶音

`RISE` 原本和 `TAP` 同为「两个上行音」。耳标指南说这种组合容易混淆，修法是「让节奏尽量不同」——**照那条做，第一版改成了四音符琶音**（第二版又把区分度问题推回来一次，见上节）。

**这是错的，被 Google 自己的十年数据否掉。** 他们的相机快门音最初「根本不像快门，带旋律，很有个性」，后来主动做减法：

> dialing up all individual sounds to that level often comes at the expense of the user experience. **Today, people don't really want to be hearing melodies when they're taking photos.**

> Good multisensory design often **disappears** — users might not actively notice it.

> **The more often an interaction happens, the less intrusive** that sound should be.

一个每天响几十次的功能音做成琶音 = 引人注意 = 削弱真正重要的时刻。**耳标文献测的是「用户能不能分辨 A 和 B」，那是数据界面；vanling 是桌面陪伴设备，五个音里没有一个绑数据参数，按 Google 的标准该往安静了做。**

修法改成**纯八度**，放在最低音区因此不与 `TAP` 撞。**留痕的理由**：这条依据是外部产品实践（Google 12 人专职声音团队、跨全公司产品），不是我们的实验。下次看到 `TAP` 和 `RISE` 音区接近想「改得更明显」会再犯——**音区重叠在两个轮廓不同的音上不是缺陷，是设计**。

### 为什么只有两个分音：分音数是成本

分音数直接乘在每样本成本上。`[实测]` 上板节拍 199.8–200.3 kHz、最坏单次 feed **583 µs**（节拍的 11.7%），加两个分音后仍有四倍余量。`583 µs` 比记录在案的 786 µs 还低，因为 `render_slice` 从逐帧改成整段调用，每拍少 240 次函数进入。

8 个分音会把 per-sample 工作推过 5 ms 节拍。届时只有两条路：缓存波表（只接受谐波 → 回到蜂鸣器），或拉长间隔。**加第三个分音之前先重新测一次 feed 成本。**

### 三个名字改过

| 现在 | 原来 | 为什么 |
| --- | --- | --- |
| `Tap` | `Chime` | `Chime` 与 `Bell` 英文近义，并排难分；`Tap` 说的是触发而非声音形状 |
| `Notice` | `Notify` | 原名是动词，同栏 `Warn`/`Error` 是名词 |
| `Rise` | `Bell` | 它是纯八度上行不是「铃」；五音共用音色，按音色命名会串味 |

对照 Google Material 官方音效库：`TAP`≈`ui_tap-variant-*`、`NOTICE`≈`notification_simple-*`、`WARN`≈`alert_high-intensity`、`ERROR`≈`alert_error-*`、`RISE` 无对应。**Material 的成对状态翻转音（`ui_lock`/`ui_unlock`）我们缺**：`PlaybackAction::SetMuted` 现在完全静默，补这一对是功能改动。Material 的三段式命名搬不过来：面板值槽 7 个字位，20 字放不下。

本页 `Cp0Disabled` 段落**保留当年的 `Chime` 字样**：那是一次真实故障的记录，改名会对不上当时的串口日志。

### 为什么是 MIDI 而不是采样

被否方向：把五个声音存成 PCM blob。**当时的配方写在 `audio_out.rs` 注释里的一串数字**，构建不运行，配方和代码可以各走各的而没人发现；31 KB 二进制在 `git diff` 里看不出任何东西。

MIDI 不解决合成能力（不带音色，逐音符包络两版都没有），它解决的是**出处**：标准格式、可打开修改、变更在 PR 里可读。代价是 `ramp_ms` 从声明退成推断。

### 分音为什么要非谐

`TIMBRE = [(100, 180), (276, 76)]`。**2.76 是真实钟声的第二泛音比**，整数倍只会听起来像蜂鸣器。`the_family_timbres_partials_are_inharmonic` 钉住 276 并断言它不是 100 的整数倍；`the_family_timbre_cannot_outrun_the_rail` 钉住增益加起来是满量程（两个分音对齐时推出满刻度就是末尾一个 click）。

### 单分音必须等于被替换的那套合成

`[测试]` `a_lone_partial_is_the_oscillator_it_replaced`：`Tone::on(score, &PLAIN)` 走单一满增益分音，与**被替换的那套合成原样写在测试里的参考实现**逐样本比对，跑完整条谱（1.6 万样本）。写成参考实现而不是粘 16 个数字：粘进来的数组只钉住 16 个样本。

## 测试是否真的在守：break test

「测试绿着跑」只证明代码被执行了。判断一条测试有用只有一个办法：**故意改坏它守的不变量，确认它变红**（改产品代码 → 跑测试 → 还原 → 比对 shasum 确认工作树回原状）。

`[实测]` 15 条候选**全部变红**，本次新增 4 条**全部变红**。代表性几行：

| 破坏 | 测试 |
| --- | --- |
| 合成表某项偏 4 LSB | `the_table_holds_the_oscillator_it_replaced` |
| watchdog 改用 `tx_idle` 直判 | `a_brief_idle_between_feeds_is_not_a_drained_stream` |
| HPF 写序 `0x0A`/`0x2A` 互换 | `es7210` MockI2c trace |
| 敲击去掉静音残余门限 | `recognizer` 敲击/转身 |
| 手势配对距离放宽 200 px | `input` 双击窗口 |
| 分音比值 2.76 改成整数 3 | `the_family_timbres_partials_are_inharmonic` |
| ramp 推断 `min(ms/4,40)` → `min(ms/2,40)` | `a_note_ramps_at_both_of_its_ends` |

**结论：342 条里没有装饰性测试，一条未删。** 曾按名字相似度筛出 4 组「疑似重复」，逐个读完发现各测不同对象（`spl()` 内部调用 `dbfs()`；两条 `off_…` 各断言不同计数器）——**按名字删测试会删掉真覆盖**。数量不是问题，可读性才是：新增测试必须落进不变量索引表某一行；某行从「变红」变成「一直绿」，它就不再是测试。

## `signal_loopback` 曾被判成反向，因为测量前提错了

`[实测]` 早期文档写 `with_signal_loopback(false)`，并断言 `true`「会反复重启采集 DMA」。那次测量是在 RX 仍拥有 BCLK/WS 引脚时做的：`rx_slave_mod=1` 让 RX 一边驱动引脚一边又从属，组合自相矛盾——坏掉的是「引脚归属 + 从模式」，不是 loopback。把引脚交回 TX 后，`loopback=true` 是唯一同时喂饱两只 codec 的排法。结论方向被反过来过一次，所以开发文档里按机制解释，不按「实测会炸」记。

## 首启 ES8311 没应答：探针吞了 init 的错误

`[实测]` 烧录后第一次启动报 `[HW] speaker 0x18 absent`、`[PLAY] no speaker wired`，Speaker 页整个不在轮播里；复位 4 次后 7 个设备全在。

根因：`probe_es8311` 先读 `chip_id`，再 `es8311.init().ok().map(|()| es8311)`——ID 对、init NACK 时 `ok()` 把错误丢掉并返回 `None`，日志只剩「找不到」。更关键的是 `Option<Es8311>` 同时被当成**接线事实**：一次探针失败就把页面从导航删掉，用户看到「这块板没有喇叭」。

修法：

- `probe_es8311` 不再返回 `Option`：`Es8311::with_alternate` 带两个地址回来，启动时 `retry(3, 20 ms)` 只记日志。
- `StartableCodec::ensure_started()` 第一次轻点时懒启动，两个地址都试，记住应答的那个；I2S 共用时钟由板子接线决定。
- 页面缺席只由 `Backed`（接线）决定；器件健康走 `Health::Down(reason)` / `Speaker::fault()`，页面写 `NO OUT` + 原因，轻点就是重试。
- 同一形状套到 Audio（`NO IN`，1 s 重试并丢弃旧样本）和 Camera（`NO CAM`，5 s 重试 `receive` + bring-up）。
- `plays` 改由 worker 确认的 `PlaybackAction::Started` 计数，失败那次不留「响过了」的假读数。

`[测试]` `a_codec_that_nacked_its_bring_up_starts_on_a_later_attempt`、`a_silent_part_is_named_as_not_answering`、Speaker 页拒绝/重试测试、Audio/Camera fault 读数测试。

`[实测]` 临时让 `ensure_started` 前 3 次失败、`IOT_BOOT_PAGE=speaker`：串口 `ES8311 deferred, retrying on the first tap`、`[HW] speaker 0x18 degraded: not running`、`[IOT] boot page is Speaker`（页面没消失）；3.16 s 后第一声 `[PLAY] Tap` 时打出 `codec answered after retry`。

## 音量滑块没反应：默认实现吞掉了写入

`[实测]` UI 滑到 0 和 100 声音一样大，日志却报“设置成功”。根因是 `BoardSpeaker` 只转发了 `Speaker` 的播放方法，没转发 `set_volume`，调用落到 trait 的默认实现 `Ok(())`；`Es8311::write_volume` 从未被调用。

修法：`BoardSpeaker::set_volume` 显式转发到 `Codec`，`Silent` 保持 `Ok`（无声卡板子不该报错）。`[测试]` `the_board_output_passes_a_volume_to_its_codec` 断言百分比确实到达 codec；`a_volume_percentage_slides_inside_the_usable_range` 断言它被换算成 `REG_DAC_VOLUME(0x32)` 的 0x5B…0xB3；`a_board_with_no_codec_accepts_a_volume_without_one` 钉住无声卡路径。

`[测试，2026-12-17]` 进入 Media 页曾把音量重置回 60%：页面 effect 挂载就发 `{audio, volume:60}`，设备 `media` 又无条件 `set_volume`；切页还会因 React Activity 重挂载而重发命令。现在 `playback::Output` 记住成功电平并写进 `WebState.volume`，页面滑块只跟随设备状态、仅在用户提交时发 `{volume}`；`control_media` 只处理出现的字段，只发 `volume` 不动麦克风；多设备控制台重构后视图挂在按设备复用的 `DeviceSession` 上，挂载/切换视图不重发媒体命令。单测：`a_volume_change_is_remembered_for_the_page`、`a_volume_only_media_message_does_not_touch_the_microphone`、`boot.spec.tsx` 的 `does not send media commands merely by booting or switching modules`。

## 断流保持上一样本然后淡出

`[测试]` `a_gap_holds_the_last_sample_until_three_seconds_pass`：流断流时保持上一样本，不跳 0（click）；3 秒无输入后按 ramp 淡出释放；淡出期间来包把增益拉回电平，完全释放后重新从 0 淡入。实现见上一节。

## 半速、降八度、爆音：MONO 下多写了一槽

`[实测]` 浏览器播放的文件听起来慢一倍、女声变低音男声，还夹着周期性爆音。线上的字节率却是对的（≈16 kB/s），所以问题不在网络，在喇叭的 DMA 环：`Channels::MONO` 只把**一个** active slot 放进缓冲（`BYTES_PER_FRAME` = 2 B），而 TX 环按 2 slot = 4 B/帧写入，DMA 把第二槽当成独立帧播出去——**每个样本播两遍**，于是半速、降八度；环按 16 kB/s 进、8 kB/s 出，每 105 ms 溢出一次，丢掉的正是听得到的那声爆音（`[实测]` ring 8,000 B/s 对 16,000 B/s 的 lane）。

修法：`BYTES_PER_FRAME` 改 2 B、`pack_mono` 只写 active slot、`CHUNK_BYTES` 960→480（仍是 `BYTES_PER_FRAME` 的整数倍，描述符才切得整帧），删掉多余的 `CAPTURE_BYTES_PER_FRAME`。`[实测，S3 2026-12-15]` 修完 `media tone` 得 `47760 bytes taken in 3.03 s = 15773 B/s, 0.99x real time`；`media audio` 得 `63255 samples over 4.01 s = 15947 Hz, 98 frames, longest gap 93 ms`。

## 播放控件：预填 2 s、200 ms 批量追发、进度按估计播放位置

设备只认“字节流 + 一个清空信号”，文件播放由浏览器按 20 ms、48 kbit/s Opus 包切好（实时语音仍是 24 kbit/s），经 `0x15` 批量消息发送（`[0x15][count u8][u16 BE len + opus]...`，`count` 1–200，整帧含 lane 字节 <32 KiB，见 `@/records/iot/https-ws.md`）。浏览器一次预填 100 包（2 s，默认 50 包一批，可选 10/25/50/100/200），随后每 200 ms 按 `起点 + 已过时间` 追发到“估计已播 + 2 s”：落后不超过 2 s（100 包）时在有界范围内补发；墙钟追上已发前沿时把起点重锚到该前沿并停在那里等编码/发送追上，**不再 flush 设备、也不跳过尚未编码的包**。编码器的 `output` 只把包压进数组，发送与进度统一由 200 ms pump 负责；`reportFile()` 按 `sent/total/frameMs/playing` 去重，避免每个编码包都推一次 React 状态。`sendBinary` 失败不推进 `fileAt` 并停住本轮追发等下一拍；`flushSpeaker` 返回成功与否，暂停、播放中拖动、继续和停止都一致处理。`FileStatus.sent` 和进度条因此是**按墙钟估计、并被已发前沿封顶的播放进度**，不再是已发送字节/包数，也不会在编码落后时越过实际可播内容。暂停把位置回卷到 `min(total, 起点 + floor(已过时间 / 20 ms))` 再 flush；继续从该位置重新预填并 flush；播放中 seek 从新位置重启定时器和预填并 flush；停止归零、停表并 flush。全部包已发完后不提前 flush 尾音，而是等估计播放位置走完整段文件才清状态并回调 `onFileEnded`；这条结束判据依赖设备按 16 kHz 实时消费，不读设备回执。文件准备是渐进的：解完一个文件后只用一个编码器按预填块编码，攒够预填包或文件已编完就开播并解析 `playFile`，余下编码在后台继续；播放中换曲/停止/拖动作废旧编码任务并关闭编码器，旧解码/编码输出按会话 token 丢弃，避免切歌竞态把上一首的包混进新曲目或卡住启动。后台编码失败会停止播放并报 `onError`，启动前失败则拒绝本次 `playFile`。`onFileProgress` 接受 `FileStatus | null`，没有文件时发 `null`，控制器据此清播放字段但保留正在准备的新曲目状态。`[测试]` `media.spec.ts` 覆盖 200 包/32 KiB 封顶、批量选项、立即预填、200 ms 补发、有界追发、编码滞后时停在已发前沿且不 flush/不跳包、进度去重、发送失败不推进、暂停/seek/停止/resume 与 flush 失败分支，以及渐进启动、后台编码失败、解码取消和切歌丢弃旧编码输出；`mediaController.spec.tsx` 覆盖后台失败清状态。进度条另外显示已播/总时长 `mm:ss / mm:ss`（超过 1 小时用 `h:mm:ss`，拖动时预览目标时刻），由 `formatClock` 格式化 `FileStatus.sent/total × 20 ms`；`formatClock` 覆盖 0 秒、分钟与小时边界。

设备侧 `0x15` 由发送方会话的 `push_file_batch` 先整批校验（`file_batch`：`count` 1–200、单包非空且 ≤1,276 B、整帧含 lane <32 KiB、无尾随字节；畸形/截断/超限整批丢弃，不部分入队），再推进该会话懒分配的 256 槽 file 包 lane（20 ms 约 5.12 s，给 200 包整批留 56 包头余量）；lane 放不下整批时整批拒绝并计数。S3 控制 WS 接收缓冲按 32 KiB 批次加 masked frame 头余量提到 33 KiB，C6 无喇叭且 DRAM 只有 184 KiB，保持 8 KiB。`0x12` 一包一条消息推进 32 槽 live 包 lane。每个控制 WS 会话认证成功后从混音器 8 通道池开 live + file 两条通道，各自有 Opus 解码器与 32,768 样本（2.048 s）的 PCM 环；解码前先确认 PCM 环能容下整帧 320 样本，放不下就不消费包、留待下一拍；协调器每拍以 `AUDIO_BURST_FRAMES = 10` 的有界预算在各会话间轮转，并在同会话 live/file 间逐包交替，解码 inbox 压到 1 包（省约 11 KiB 堆）。`MixHandle::push` 在环满时拒绝并计数，不再覆盖旧样本；`{"t":"speaker"}` flush 只作用于发送方会话的 file 通道（清 PCM 通道并重置 file 解码器/游标），混音器先按 ramp 把旧位置淡出到 0 再在新位置淡入，保留 i32 饱和累加与 `DEFAULT_PEAK = 23_000` 限幅。`query:true` 返回混音器跨所有通道消费的输入样本累计数 `samples`、拒绝计数 `dropped`（包 lane/批次拒绝 + 混音器 PCM 拒绝）、被整批拒绝的 file 批次数 `rejected_batches`、flush 计数 `flushes`、流中途断供后又恢复的 PCM 缺口 `pcm_underruns` 与缺失输入毫秒数 `pcm_underrun_ms`（不含尾部释放和 flush 丢弃的缺口）以及设备时间 `ms`；`VoiceHub` 暴露 dropped/rejected_batches/flushes。`playback::control_loop` 每 2 s 的 `[PLAY] cadence` 日志带本窗口的 `PCM underruns <n> (<ms> ms)`，正常为 debug，晚到 gap、新的 PCM 欠载或节奏 <95% 时升为 warn。无喇叭的板子（C6）不打开通道、不分配包 lane/PCM 环；PCM 环随通道打开零填充到堆，包 lane 与解码器在首次用时通过零填充堆分配懒创建。有排队包或静音/淡出输出待处理时协调器保持 awake。

`[实测，S3 2026-12-16]` **必须显式零填充堆分配**：早先懒分配若用 `Box::new(Lane::new(Packet::ZERO))`，123,276 B 的 `Lane` 临时对象先落主栈，溢出后破坏分配器状态，串口报 `memory allocation of 123276 bytes failed` 并复位；`speaker()` 的 65,536 B `Lane` 同理。现在包 lane（file 256 槽、live 32 槽）与混音器每通道 PCM 环（32,768 样本≈64 KiB）都走 `alloc_zeroed` / `Lane::alloc_zeroed()` 直接零填到堆，不在栈上造同尺寸临时量。`StreamChannel` 的 scratch 压到 `MIX_FRAME.div_ceil(3) = 80` 个输入样本（每输出块 240 帧最多消费 80 输入样本），减小 `MixerState` 构造时的栈峰值。

## 通话的 1.2 s 断音不在 codec：一次 TLS 握手停住 core 0

`[实测，S3 2026-12-16]` `media audio --secs 8` 两次都是 13,732 / 13,825 Hz、单次 1,222 / 1,274 ms 断音，位置不固定。断音窗口里串口恰好有 `[TLS] the handshake refused the client: AlertReceived(CertificateUnknown)`；带 `[WS] voice relay resumed after …` 探针的那次是 1,182 ms，紧跟在同一对 TLS 行前面——也就是握手结束的那一刻。

`[实测]` 空载 32 s 串口：没有客户端在跑，仍有 4 次握手失败，间隔 6.0–9.3 s（链路上有一个反复连上又拒掉证书的客户端，浏览器标签页的自动重连就能做到）。从宿主发起一次握手，Node `tls.connect` 记到 1.48 / 1.77 / 2.98 s。

结论：断音不是编码超预算（单帧 5.7 ms，512 ms lane 加 10 帧突发只够 200 ms 级），而是握手把 core 0 的执行器整段占住——握手、WebSocket 会话、协调者、codec、落墨在同一个核上。连带读数：`media video --fps 2` 4 帧 / 2.91 s = 1.37 fps（基线 1.8–2.2 fps），`media remote --fps 2` 6 帧 / 6.5 s 后管道断开。

`[实测，同一天收尾]` 修的是握手本身而不是搬 codec：套件从 `*_SHA384` 收到 `*_SHA256`（SHA-384 在这颗核上 82 ms/3 KiB，SHA-256 1 ms）、密钥交换只留 X25519、打开 TLS 1.3 会话恢复；Ed25519 叶子试过但浏览器不提供 `ed25519`（握手直接 `NoSignatureSchemesInCommon`），叶子保持 P-256（推导见 `records/iot/https-ws.md`）。最终构建的音窗口：空载 15,893–16,132 Hz / 88–89 ms，流中一次全新握手 15,905–15,971 Hz / 285–397 ms，一次恢复握手 16,117–16,154 Hz / 152–215 ms，模拟页面加载（1 新 + 6 并行恢复）15,635 Hz / 324 ms，每 1.4 s 重连一次 16,077 Hz / 252 ms（改前 619–770 ms、9.5–11.5 kHz）。`media video --fps 2` 回到 1.82 fps，`media remote --fps 2` 2.00 fps，复位后 `media tone` 1.02x。

`[实测]` 一条与它无关但会误导读数的：接在浏览器语音后面立刻跑 `media tone` 得 0.68x（当时浏览器会话的通道还占着总混音器、有残留播放），复位后同一命令 1.02x。播放速率要在干净启动后测。

`[实测，Round 11 同日]` 同 socket 队头的四处修正合入后（控制 tick 先发音频再发状态、`diff` 限速 100 ms、每条消息整帧一次写作一条 TLS 记录、媒体页缩小 diff 订阅；全量 `state` 仍完整），S3 `media audio --secs 8` 三次为 15,392 / 15,680 / 16,028 Hz，最长间隔 344–379 ms（期间 ping 最大 RTT 117–220 ms；另一次抖动下 2,105 ms 失败），`media remote --fps 2` 2.00 fps、lane 保持打开；浏览器侧由用户确认声音和画面正常。`media tone` 在链路抖动时读到 0.80–0.92x（工具按 20 ms 节拍发包，WiFi 停顿让喇叭环干涸），安静时 1.00x；量播放速率仍要先排除链路抖动。

## codec 没有第二核可放：内栈要不到，`.stack` 也长不动

`[实测，S3 2026-12-16]` 想把 `VoiceSystem` 挪到 core 1，三条路都堵：

- `esp_rtos::thread::ThreadSpawner::try_new(32 KiB)` 失败：6 MB 的通用堆是 PSRAM，线程栈要内部 DRAM，串口只剩 `[IOT] no 32768 B internal stack for a second-core thread`，`try_new` 返回 `None`，codec 留在协调者。
- 把栈加进 `.stack`：esp-hal 的链接断言要求主栈不小于 57,344 B，19 KiB 时报 `stack.x cannot move location counter backwards`，能挪的上限约 17 KiB。
- 做成 core 1 执行器上的异步任务（16 KiB）：`LoadProhibited`，落在 `esp_rtos::embassy::handle_interrupt::<2>`，随后堆损坏。

`[实测]` 留在协调者里并不挤：`[VOICE] encode base 20036 B of 69960 B`，主栈余量约 50 KB。所以 `VoiceSystem` 是协调者的一个 system，不再有「第二个栈」这条分支。

`[实测]` 同轮撤掉的另一个仪器：`esp_rtos::start_with_idle_hook` 的回调在 S3 与 C6 上 5 s 内一次都没进，而 `start_second_core` 给 core 1 装了自己的默认 hook，所以「空闲时间」这条读数不可得，`[CPU]` 报表整体删掉。

## Round 14 总混音器真机验证（2026-12-17）

`[实测，S3 + C6 最终构建，改动未提交]` S3 与 C6 重新构建并按各自分区表烧录，启动无 panic：S3 `[VOICE] encode base 19304 B of 69936 B`、`[STACK] core 1 peak 4668 B of 8192 B`；C6 `[PLAY] no speaker wired`。

- S3 三路并发（Node WSS `/ws`）：会话 A 连发 50 个 `0x12` 静音 Opus 帧（每帧 20 ms / 320 输入样本），会话 B 连发 5 个 `0x15` 十包批次（共 50 帧），会话 C 在发包中途发 `{"t":"op","op":"playback","action":"next"}`。`{"t":"speaker","query":true}` 在 1.8 s 后读数为 0 → 32,000 输入样本，正好等于两路各 50 × 320（设备 cue 不占输入样本）；先只发 file 批次 250 ms 后读数为 4,480，说明文件通道先独立消费；随后在 file 会话发 `{"t":"speaker"}` 清空该会话文件通道，live 会话再发 10 包后累计再增长 2,560，live 通道未受其他会话 flush 影响。串口无 panic/警告。
- C6（无喇叭）：同一 `media`/`0x12`/`0x15`/`speaker` 查询序列返回 `samples: 0`，串口无 panic/警告。

限制：探针用静音 Opus 帧，只验证通道同时消费与 flush 隔离，不证明混音听感/音色；未测多流下的 feed 最坏耗时（需 `audio`/`echo_room` 探针）。

## Round 15 混音器加固与 6 KiB 文件帧真机验证（2026-12-17）

`[实测，S3 + C6 最终构建，改动未提交]` 两块板按各自分区表烧录成功（S3 app 4,669,968 / 6,291,456 B，C6 3,054,880 / 6,291,456 B），启动无 panic：S3 开机后页面服务挂载前堆余 6,186,352 B、core 1 栈峰值 3,020 B of 8,192 B；C6 `[PLAY] no speaker wired`，页面服务挂载前堆余 150,988 B（控制 WS RX 提到 8 KiB 后无喇叭路径仍不分配通道/PCM 环/包 lane）。

- S3 `media file --secs 4`（48 kbit/s Opus，每批 50 包、整帧含 lane ≤7 KiB，走 8 KiB 控制 RX）：63,680 样本 / 4.04 s = 15,775 Hz（0.99× 实时），5 批共 22,629 B，平均 4,526 B/帧，`dropped 0`、`flushes 0`。
- S3 单发畸形 `0x15`（仅 lane 字节）后 `speaker` 查询 `dropped` 0 → 1、`samples` 不变（64,640）；再发 `{"t":"speaker"}` 后 `flushes` 0 → 1、`samples` 不变。串口无 panic/警告。
- C6 同一畸形批次与 `speaker` flush 序列查询返回 `samples 0, dropped 0, flushes 0`，串口无 panic/警告。

限制：`media file` 发的是 1 kHz 音调 Opus，只证明 48 kbit/s 50 包批量经 8 KiB RX 的消费速率与计数；未在本轮验证多路并发下混音听感、浏览器真实网络停顿/突发重同步，也未测多流 feed ISR 最坏耗时。C6 无通道分配由无喇叭路径与堆余读数支撑，未做逐项堆差分。探针脚本与日志已删除，双板已复位，改动保持未提交。

## Round 16 文件通道欠载修复（2026-12-17）

`[实测，S3 临时探针，改动未提交]` 用户复现卡顿时串口只有 `starve file`，没有 `starve live`；一次会话累计 `gaps=57 total_ms=1215 max_ms=420`，5 ms 缺口与 TLS `CertificateUnknown` 握手告警（每次约 350 ms）造成的大缺口并存。临时探针（按角色统计混音环欠载、批间隔/队列深度、协调器超 100 ms 帧）把原因分成两个结构缺陷：

- 文件预填只有 50 包（1 s），而一次 TLS 握手会占住设备执行器约 350–420 ms；`media file --secs 4` 对照测得 `64000 samples in 4.43 s = 14444 Hz`（0.90×），串口记录下一批晚到 `gap_ms=1389` 后出现 `starve file gaps=3 total_ms=380 max_ms=365`，说明 1 s 预填挡不住握手停顿。
- 混音器与包 lane 读路径用 `take_next` 的 `seq` 偶奇校验；生产端用 `try_push`/余量检查只追加、不覆盖未读数据，但并发写入让 `take_next` 在整段读取中返回 0，空转出 5–10 ms 缺口。对照串口在 `ring=2320`、`ring=9120` 仍有数据时分别记录 `aborts=1`、`aborts=2`。

修法：给只追加、不覆盖未读项的 lane 增加无 `seq` 中止的 `take_next_committed`（`StreamRing` 与 live/file 包 lane 使用；`MIC`/`Outgoing` 等仍用未检查 `push` 的 lane 保留 `seq` 保护）；flush 后未读旧样本保留到 feed 观察到 cut 并推进读游标，避免生产端覆盖 feed 可能还在拷贝的切片。浏览器文件预填改为 100 包（2 s，两批 50 包），追发/重锚阈值改为 2 s；`media file` 同步预填 100 包。

`[实测，修复后 S3，临时探针]` `media file --secs 4` 得 `65120 samples in 4.07 s = 16008 Hz`（6 批、27361 B、4560 B/帧、`dropped 0`、`flushes 0`），串口无 `starve`/`aborts`；同时制造 TLS 握手告警（重复 `CertificateUnknown`）再测仍得 `64800 samples in 4.05 s = 16004 Hz`，串口只有 TLS 告警、无欠载记录。移除探针后的最终 S3 构建复测得 `65040 samples in 4.06 s = 16004 Hz`，与 TLS 告警并发时得 `65120 samples in 4.07 s = 15996 Hz`，两次均为 6 批、27361 B、4560 B/帧、`dropped 0`、`flushes 0`，串口无 panic/欠载日志；C6 最终构建启动 `[PLAY] no speaker wired`，无 panic。

限制：修复后未再用浏览器做端到端听感复测；`media file` 仍是 1 kHz 音调，只证明文件通道消费速率与计数。临时探针与日志已删除，改动保持未提交。

## Round 17 提示音完成边沿、渐进文件编码与 200 包批量（2026-12-22）

`[测试]` 文件/实时流播放期间提示音无声的根因是完成判据只看整个混音器是否空闲：流持续占着 `sounding`，提示音的 `Finished` 永远不触发，`PlaybackState` 停在 `Playing` 并把后续 `Play` 当重播丢掉。修法是给 `Output` 单独的 one-shot 完成边沿（`cue_started`/`cue_done` 加 `Mixer::has_sources()`），`take_finished()` 同时消费提示音与流的完成边沿：只响提示音时只报一次，提示音在流旁边放完时上报但不把流标成空闲。`playback::` 的 25 条 host 测试与 `mixer` 测试覆盖这三种情况。

`[测试]` 浏览器文件播放改为渐进编码：单个编码器按预填块产出包，攒够预填或编码结束即开始播放并解析 `playFile`，剩余编码在后台继续；`fileToken` 让停止/换曲/拖动后的旧解码与旧编码输出失效，`failEncoding` 处理前后台错误，进度回调可发 `null` 让控制器清空状态同时保留新曲目的准备态。发送窗口取 `max(prefillPackets(frameMs), fileBatch)`（受已编码长度/总长限制），所以默认 2 s 预填之外，切到 200 包后首播、seek 或补发可发出实际 200 包的大帧，整帧仍按 32 KiB 字节上限拆分；200 ms pump 只补发墙钟越过已发前沿后经过的包，编码落后时把时钟重锚到已发前沿并停在那里，不 flush、不跳过未编码包，`FileStatus.sent` 和进度条不会越过已发前沿。播放中或暂停时 seek 到已编码前沿之外会作废旧编码段、从目标重新开一个编码段（旧输出按 token 丢弃）、flush 设备并把状态停在旧位置，直到目标预填或 EOF 就绪才从目标起播，目标未就绪时状态不会假装已发到目标。向左拖回当前编码段起点之前时，`fileTargetReady()` 必须先判未就绪，否则会把 `target..fileBase` 未编码区间算成可用包、跳过重开编码段，`sendFile()` 又因 `local < 0` 一包不发；现在回拖同样重开编码段。`[测试]` `media.spec.ts` 的 `sizes the lookahead to the larger batch and tops up only elapsed packets`、`catches up a window when the batch grows mid-playback`、`caps a batch at 200 packets and 32 KiB`、`holds at the encoded frontier and resumes without skipping when the encoder is slow`、`seeks beyond the encoded frontier by restarting the encoder at the target`、`restarts the encoder when a seek goes back behind the current segment`、`holds a paused seek beyond the frontier at the old position until resume`、`cancels each stale encoder segment across rapid repeated seeks`、`stops playback and reports a background encoder failure`、`drops stale encoder output and starts the next track cleanly` 覆盖窗口/批量切换、超前 seek 重开编码段、回拖越过段起点、旧输出丢弃、滞后不跳包和后台失败；`mediaController.spec.tsx` 覆盖后台失败清状态。`iot-ui:test` 41 文件 357 条和 `iot-ui:typecheck` 通过；`boot.spec.tsx` 仅给套件设 15 s 超时（不改断言），因为 `vi.resetModules()` 后首个整应用导入在并行全量测试中曾超过 5 s；`--maxWorkers=4` 与默认并发都跑过 357 条全过。

`[测试]` Media 页“高级参数”弹层里的下拉框改不动，根因是外层 Mantine `Popover` 与 `Select` 内层 `Combobox` 都用 portal：选项列表挂到 `document.body`，点击被外层判成 outside click，Popover 先卸载、`onChange` 来不及跑。修法是给文件播放的帧时长/码率/每批包数三个 `Select` 和本机麦克风的帧时长/码率两个 `Select` 加 `comboboxProps={{ withinPortal: false }}`，让选项留在弹层 DOM 内。`[测试]` `mediaPanel.spec.tsx` 用真实点击流程覆盖两处弹层：打开高级参数、展开下拉、点 `200`/`40 ms`/`96 kbit/s` 或 `32 kbit/s`，断言控制器 `audioConfig` 更新且弹层仍打开。

设备与工具同步把 `0x15` 批次上限提到 200 包 / 整帧 <32 KiB，file 包 lane 扩到 256 槽，S3 控制 RX 提到 33 KiB（C6 保持 8 KiB）；S3 的 TLS 入站仍为 16 KiB 记录缓冲，较大的 WS 帧跨多条 TLS 记录在 lane 接收缓冲里累积，不需要放大 TLS 记录缓冲。UI 批量选项增加 100/200（默认仍 50）；`iot-tool media file` 探针改用 1 s（50 包）一批，保持在 lane 容量内，批次解析上限仍为 200，并打印及校验 `pcm_underruns`/`pcm_underrun_ms`/`rejected_batches`（非零即失败）。`speaker` 查询 ack 新增这三个计数字段并有精确 JSON 测试，工具解析器要求全部计数。`[测试]` 新增设备测试覆盖 flush 后新批次顺序、连续快速 seek 只保留最后批次、200 包整批入队并在有界 tick 内排空、120 ms 最大帧等待完整 PCM 环容量，以及 PCM 中途欠载只在数据恢复时计一次（尾部释放与 flush 丢弃的缺口不计）；`iot-core` 665 条、`iot-app` host 1097 条、`iot-tool --lib` 28 条通过；`moon run iot:check-s3`、`check-c6`、`check-host`、`cargo fmt --check` 与相关 `clippy -D warnings` 通过。

`[实测]` 最终 S3 构建复位启动日志正常（`[BOOT] 0 crashed boot(s)`、`[IOT] boot complete`、`[WATCHDOG] this boot is healthy`、`[INPUT] page is now Menu`，无 panic）；页面服务挂载前堆余 6,181,876 B，显示栈峰值 20,528 B of 69,216 B，core 1 栈峰值 2,716 B of 8,192 B。C6 无喇叭路径在本轮早期构建上启动日志 `[PLAY] no speaker wired`，最终改动以 `moon run iot:check-c6` 编译覆盖。

`[实测，S3 直连 WS 探针，2026-12-22]` 用真实 ffmpeg libopus 包经 `/ws` 测文件 lane：单条 200 包 `0x15` 批（23,459 B）被接受，`samples` 在约 4.17 s 内 0→64,000，`dropped=0`、`flushes=0`、`pcm_underruns=0`、`rejected_batches=0`；flush 后接 200 包批再连续两次 flush/seek 重启，`samples` 持续前进且无拒绝/欠载；静置 2.5 s 后再发 100 包批，`samples` 增加 32,000 且无欠载。

`[实测，S3 浏览器端到端，2026-12-22]` 本机监听只开 80 端口明文页（443 拒绝连接），Chrome 经 `http://…/`、`ws://…/ws` 和另一条认证会话每 250 ms 查询 `speaker` 验证 12 s 16 kHz 单声道 WAV 与批量 200/10 切换：批量 200 首播帧计数 `[100,107,3,10,…]`，`samples` 1.6 s 内 +26,080；50% seek 发出一个 200 包帧（24,602 B）并 flush +1，进度到 `0:07 / 0:12`，`samples` 继续增加；播放中切批量 10 后 seek 25%，16 帧全为 10 包、无 200 包帧；切回 200 后 seek 99% 正常结束（`paused`、`0:00 / 0:12`），重播帧 `[100,105,5,10,10]`，重播后 40% seek 发出 200 包帧；批量 200 下快速拖动 `80/20/65/10/50` 产生 flush +5 与 `[10,120,200,200,200,200,10,…]` 帧，`samples` 继续前进；暂停时拖动再继续先发 200 包帧。全程 `dropped=0`、`pcm_underruns=0`、`pcm_underrun_ms=0`、`rejected_batches=0`、`requestfailed=[]`，探针退出 0；播放期间被动串口捕获正常退出且无日志行（正常 cadence 为 debug 级，无警告）。

`[实测，S3 回拖修复，2026-12-22]` 重新构建 UI/固件并烧录后，S3 复位启动日志正常（`[BOOT] reset reason Some(CoreUsbUart); 0 crashed boot(s)`、`[IOT] boot complete`、`[WATCHDOG] this boot is healthy`、`[INPUT] page is now Menu`，无 panic）。浏览器端到端用 12 s WAV、默认批量 50：播放中向右拖到 90%（越过当时编码前沿）发出 `[10,4,50,10]` 帧并 flush +1，进度到 `0:11 / 0:12`；随后向左拖回 25% 发出 14 帧 `[50,50,10,…]` 并 flush +1，进度回到 `0:05 / 0:12`，两次查询 `samples` 分别 +21,360 与 +20,560，全程 `dropped=0`、`pcm_underruns=0`、`rejected_batches=0`、`requestfailed=[]`。

限制：S3 本轮只在 80 端口明文 HTTP/WS 上验证，未复测 TLS/WSS；局域网低时延下未注入真实网络停顿或抖动，也未做人耳听感；C6 无喇叭路径最终构建只做 `check-c6` 编译覆盖，未在最终观测性改动后重新烧录；33 KiB 控制 RX 在活跃 WS 会话下的堆/栈余量未测。`cargo test -p iot-tool` 的 `module_boundaries` 有 3 条与本轮无关的既有失败（`text/mod.rs` 主题查询、`shared/` 桶重复、`host-smoke/board.rs` 构造 `ScreenContext`），本轮未改动这些路径。
