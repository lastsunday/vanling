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

## 提示音叠加到通话上

`[测试]` `a_cue_adds_to_the_call_instead_of_cutting_it`：`Mix` 把 `CUE` 和正在放的 `Live` 源逐样本饱和相加，两支源都放完才报 `Finished`。

改之前 `start()` 直接把页面提示音交给喇叭：通话期间触发提示音，页面相位是 `Playing`，触发被记成 `dropped`，喇叭仍放浏览器语音。改成叠加后，提示音在通话中也能听见，且不打断语音；单独的提示音仍是普通一支源，`start()` 在喇叭空闲时立即起 `Mix`。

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

## 通话欠载保持上一样本

`[测试]` `Live` 源在没有新字节时不再补 0：样本本该连续，跳 0 是一次可听的 click。保持上一样本直到 3 秒静音退出，`ws` 侧的 `pull` 同规则。`a_gap_holds_the_last_sample_instead_of_dropping_to_silence` 钉住这一点。

## 半速、降八度、爆音：MONO 下多写了一槽

`[实测]` 浏览器播放的文件听起来慢一倍、女声变低音男声，还夹着周期性爆音。线上的字节率却是对的（≈16 kB/s），所以问题不在网络，在喇叭的 DMA 环：`Channels::MONO` 只把**一个** active slot 放进缓冲（`BYTES_PER_FRAME` = 2 B），而 TX 环按 2 slot = 4 B/帧写入，DMA 把第二槽当成独立帧播出去——**每个样本播两遍**，于是半速、降八度；环按 16 kB/s 进、8 kB/s 出，每 105 ms 溢出一次，丢掉的正是听得到的那声爆音（`[实测]` ring 8,000 B/s 对 16,000 B/s 的 lane）。

修法：`BYTES_PER_FRAME` 改 2 B、`pack_mono` 只写 active slot、`CHUNK_BYTES` 960→480（仍是 `BYTES_PER_FRAME` 的整数倍，描述符才切得整帧），删掉多余的 `CAPTURE_BYTES_PER_FRAME`。`[实测，S3 2026-12-15]` 修完 `media tone` 得 `47760 bytes taken in 3.03 s = 15773 B/s, 0.99x real time`；`media audio` 得 `63255 samples over 4.01 s = 15947 Hz, 98 frames, longest gap 93 ms`。

## 播放控件：进度、暂停、停止在浏览器侧管节奏

设备只认“字节流 + 一个清空信号”，所以进度/暂停/停止/拖动都由浏览器算：文件按 50 ms 一帧切（`0x12`），进度条读发送字节数（`percent` 只在变化时 setState，50 ms 一帧也不会让 React 每帧重画），暂停即停发，停止则停发 + `{"t":"speaker"}` 让设备 flush 掉喇叭 lane 里还没播的部分（`media::flush_speaker()` / `take_speaker_flush()`）。不 flush 的话，暂停后还能听到最多一个 lane 长度（128 ms）的残音，停止更是要把整段排空。

`[测试]` `a_flush_skips_the_old_position_but_keeps_what_came_after` 钉住 flush 只丢已经写出去的位置之前的部分；前端 `media.spec.ts` 覆盖暂停/继续/停止/拖动后的发送节奏。
