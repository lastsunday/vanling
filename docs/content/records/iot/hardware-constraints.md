+++
title = "硬件约束记录"
weight = 20
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 硬件约束记录

`apps/iot` 在真实硬件上摸出来的当前约束与陷阱。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 还没有电源管理，所以没有时钟源锁——但顺序不能反

`[据称]` ESP-IDF 的 `esp_pm` 用三种**递归**锁表达功耗需求：`ESP_PM_CPU_FREQ_MAX`、`ESP_PM_APB_FREQ_MAX`、`ESP_PM_NO_LIGHT_SLEEP`。两条将来会撞上的事实：

- **Light-sleep 期间外设被时钟门控且不产生中断**，任何依赖外设中断的驱动必须持 `NO_LIGHT_SLEEP`。本板 DVP 采集链与 I2S 采集/放音链都靠 DMA，落在这一条里。
- `REF_TICK` / `XTAL` / `RC_FAST` 不受 APB 降频影响。

当前固件**没有任何 PM 配置**（没有 light-sleep、没有 `esp_pm_configure`、没有 `WFI`）；喂数任务在独立 `InterruptExecutor` 上，执行器争用已由结构解决。**没有实现锁是对的**：加两把没有持有者的锁就是死代码，而死锁比死代码更难查。

要加 light-sleep 必须先有引用计数锁，且至少这些持有：

| 持有者 | 原因 |
| --- | --- |
| 播放喂数 | 它的存在就是时钟来源；停它等于停 codec 主时钟 |
| 采集链 | DMA 完成即释放环，DMA 被门控则环永远不排空 |
| DVP 采集链 | 同上，且修复轮询住在 render 侧 |

`InputSource::set_demand_collecting` 已是这个形状（设备关闭不能靠下一次 poll 得知），接线位置已对，缺的只是锁本身。

## 共用一根 MCLK

`[实测]` 采集与放音两个 codec 挂同一组 MCLK / BCLK / LRCK。若各自用独立时钟声明，可相差几 Hz 而**没有任何东西会报告**：面板把采集计量对，喇叭却略微偏高。

`[实测]` **哪个单元驱动那对引脚，两个方向都试过，两个都坏**：

| 谁驱动 | 发送侧 | 采集侧 |
| --- | --- | --- |
| 采集单元 | 持续爆音 | 正常 |
| 发送单元 | 正常 | 恒定满刻度 + 死平波形 |

所以**发送单元驱动引脚、采集被强制为从属**，方向不可交换。代码里 `shared_tdm_config` 的 `with_signal_loopback` **其名是唯一误导之处**：它不跨单元传样本，只共享时钟。

`audio::tdm_config` 与 `audio_out::shared_tdm_config` 是**有意保留的两份拷贝**：两个 feature 相互独立（只有喇叭的板、只有麦克风的板都真实存在），不能让任何一半拥有共同答案。采集侧那份必须关掉从属——没有发送单元就没有主。

## 麦克风前端的 DC 阻断写序

`[测试]` ES7210 每对输入的 DC 阻断滤波器占两个只差 bit 5 的寄存器（`0x0A ^ 0x2A == 0x20`），拐角是两者唯一共享的字段；MockI2c 的写序 trace 守着这次写序。

寄存器按**携带的位**命名，而非级次：datasheet 是 "Everest Semiconductor Confidential"，位定义指向不公开的 guide，两个驱动家族连名字都不一致（`esp-bsp` 称 `0x22` 为 HPF2，`esp-audio-dev` 称 HPF1）。

`[实测]` 交换这一对**不是外观问题**：会抬高静音底噪。写序跟参考驱动走，不跟无文档支持的级次顺序。

## 0 dBFS = 102 dB SPL

`[据称]` 2026-09-28 以 30 cm 对语音标定：底噪 66 dB SPL，峰值到 80。本次未复现。

推导链：ES7210 满量程 AVDD/3.3 Vrms，`ANALOG_POWER_RUN` 下是 1.0 Vrms；ZTS6216 的 −38 dBV/Pa 即 12.59 mV/Pa，经 `GAIN_30DB` 到转换器 397.8 mV/Pa——满量程 2.51 Pa，对 20 µPa 即 101.98 dB。

**重新标定**（换胶囊或增益档）：设 `CAL_SPL_LOG`，在同一距离说话。这些数字留在代码注释里是因为它们决定读数；改数值必须同时改这里和代码。核心侧为什么把偏移当参数收见[音频记录](@/records/iot/audio.md)。

## 主任务栈容量

`[实测，2026-12-30，160×120 ring + 双条带构建]` 当前值（`moon run iot:image-s3` 后 `moon run iot:tool -- elf stack`）：

```
main stack: 149,944 B (0x3fcc4d58..0x3fce9710)
floor:      57,344 B
headroom:   92,600 B
```

静态区实测（`moon run iot:tool -- elf symbol`）：`FRAME_ARENA +0x9600`（38,400 B）、`PANEL_STRIP_A/B +0x3c00` 各 15,360 B，三块合计 69,120 B，比旧 153,600 B 整屏 arena 少 84,480 B，主栈相应加宽；启动日志实测 `[DISPLAY] stack peak 45565 B of 149944 B`（Menu 首帧路径）。旧 153,600 B 布局（`[实测，2026-12-14，esp-hal 1.3 + esp-bootloader-esp-idf 0.7.0]`）为 `_stack_start_cpu0 - _stack_end_cpu0 = 65,328 B`、余量 7,984 B、引导路径峰值 29,336 B；**全页最坏渲染峰值尚未逐页重测**。Audio 页曾在这个栈上崩溃（异常的 `A1` 落在 `_stack_end` 之下），旧跨度下的峰值是 38,152 B，换跨度后没重测——**Audio 页是下一处要盯的**。

- `esp-hal` 的 `stack.x` 把栈顶设在 `dram_seg` 末尾，`dram2_seg` 无人认领，`crates/app/linker/esp32s3-main-stack.x` 把它接上，栈跨两块连续。
- `_stack_start_cpu0` 比 `dram2_seg` 上沿低 `ROM_BOOT_STACKS`：ROM 的 PRO/APP 引导栈不能被主栈顶到。漏算这块会得出「ring 进 `vanling` 必然 region overflow」的错误结论。`esp-bootloader-esp-idf 0.7.0` 把 `dram2_seg` 上沿从 `0x3FCED710` 收到 `0x3FCEB710`，`ROM_BOOT_STACKS` 由 `0x4000` 改为 `0x2000`，跨度因此从 91,928 B 掉到 65,328 B（`_stack_start_cpu0` 未动）。
- `check-s3` 只 type-check、不链接，**静态量撞主栈断言只有 `build-s3` / `iot:image` 看得见**。

### 大件按值进 future 会被搬三份

`[实测]` `Board` 按值传进 `main` 的 future，future 驻在 `__embassy_main::POOL` 静态池里，**字段内联多少，静态量就多重多少**。把 S3 的 `Screen`（2,712 B）与 `Option<Es7210Rx>`（9,168 B）装箱后，`Board` 从 12,112 B 降到 240 B，POOL 减少 35,616 B（≈ 3 × 字段大小：构造、`take_*` 临时、落地各一份），主栈墙宽了 35,616 B。**按值携带的大值装箱一次即可。**

### 面板 SPI 拷贝缓冲必须留，但只需 128 B

`[实测]` `SpiDma::write` 对**内部 DRAM 切片**判 `InPlace`，所以内部 DRAM 条带切片（15,360 B）与栈上命令直传（旧整屏 153,600 B 帧时代同样直传）；只有 **rustc 提升到 `.rodata` 的常量切片**（`&[0x01]`）落在 flash、DMA 读不到，才走拷贝缓冲。删掉 `with_buffers` 直接 `board init failed: Spi(DmaError(BufferTooSmall))`——软件复位的 `&[0x01]` 正是那种常量。缓冲按「最长命令参数」定：两个 64 B，合计 128 B（原来两个 4 KiB，白占 8,088 B 主栈墙）。

### async DMA 不能与堆上 future 一起用

`[实测]` `SpiDma<Async>::write_async` 把 `[DmaDescriptor; …]` 放在协程帧里，而本仓 future 一律 `Box::pin` 到 PSRAM 堆，真机一写就 panic：

```
panicked at ... unwrap of DescriptorSet::new(descriptors) failed: UnsupportedMemoryRegion
```

描述符必须落内部 DRAM，堆上的 boxed future 给不了。所以驱动仍是 `SpiDma<'static, Blocking>`，`write_frame` 变 async、按 32 控制器行 = 15,360 B 分块，块间 `yield_now().await`；条带模式下 `write_band` 直接写一条 15,360 B 条带（320×24），窗口按 `band_top` 和 damage 裁剪；双条带各 15,360 B。`FRAME_CHUNK_BYTES ≤ 32,736`（esp-hal 私有 `MAX_DMA_SIZE`）由编译期断言钉住。`panel_spi` 不接 CS，分块只插 SCK 空闲间隙，字节流与一次发完一致。

### 第二个核的栈是从主栈墙切走的

`[实测]` `Stack<N>` 是 DRAM 静态量，直接从主栈墙切同样大的一块。当前 `PANEL_CORE_STACK = 12,304 B`；第二核实测峰值 **4,780 B of 24,576 B**（Audio 页，采集 + 面板 + 播放全开），12 KiB 是 2.5 倍。量法：把栈刷成 `0xA5`（字模式）再找最下面完整的字，从栈底 512 B 之上开始扫（esp-hal 的入口闭包停在栈底）；跨核补刷会让板子起不来。

`esp_rtos::start_second_core` 硬编码 `FROM_CPU_INTR1`，产品里 `Priority2` 的喇叭 feed executor 原本占着它，所以 feed 改到 `FROM_CPU_INTR2`。IRAM 的 DRAM 镜像 47,396 B（`.vectors` 1,024 + `.rwtext` 14,392 + `.rwtext.wifi` 31,980）**本仓占 0**：`#[ram]` 全仓只有一处数据。D-cache 只有 32/64 KB 两档，16 KB 被 esp-hal 构建脚本拒绝。

## `IOT_BOOT_PAGE` 必须在构建期解析

`[实测]` 任何**设置了** `IOT_BOOT_PAGE` 的构建都在连网时死：日志停在 `joining …`，异常 `StoreProhibited`/`LoadProhibited`，PC 落在 esp-radio 的 `os_adapter::free`/`event_post`，`EXCVADDR = 0x3`。不设变量则每次都连上。

崩的不在主栈：`THREADPTR` 是电台任务 TCB，`A1` 比 `_stack_end` 低 20,472 B。写坏的是电台 blob 的静态量，`sta_con_timer` 起那一整片紧贴主栈底。`ESP_HAL_CONFIG_STACK_GUARD_MONITORING = "false"` 让越界不出告警，只以「别人的代码崩了」出现。

差异锁在一处：`boot_page()` 当时在运行期解析 `option_env!`（`String` + 查表），设变量时主任务 poll 帧从 21,824 B 涨到 26,384 B，连接处 +4,336 B 然后必崩。修法是**编译期常量**：`const BOOT_PAGE: Page = boot_page_from_env(option_env!("IOT_BOOT_PAGE"))`，`const fn` 去空白与大小写；非法名另存 `const UNKNOWN_BOOT_PAGE: Option<&str>`。修后与产品构建逐项同值。`only_a_name_no_page_answers_to_is_reported` 钉住非法名才报警。

**约束**：启动页留在编译期——bench 与产品共用同一张栈预算，六页 `main stack` 一字不差靠的就是启动页不参与运行期布局。

## esp-hal 的栈溢出 watchpoint 会误触发

`[实测]` esp-hal / esp-rtos 在硬件 STORE watchpoint 上做栈溢出保护，被 arm 的窗口会压到合法写入，抛 level-6 Debug 异常把 boot 干掉（曾在渲染 `on_appearance` 上观察到）。

`.cargo/config.toml` 因此关硬件检测、开软件 canary：

```toml
ESP_RTOS_CONFIG_HW_TASK_OVERFLOW_DETECTION = "false"
ESP_HAL_CONFIG_STACK_GUARD_MONITORING = "false"
ESP_RTOS_CONFIG_SW_TASK_OVERFLOW_DETECTION = "true"
```

软件 canary 在每次上下文切换时检查栈底哨兵，并以出错的任务名 panic。

## 字模：12 px 点阵与整倍放大

字模在 `apps/iot/crates/core/src/ui/font.rs`，表是 `crates/core/assets/font/ui12.bin`（486,881 B），由 `cargo run -p iot-tool -- font` 从 `crates/tool/assets/fonts/ui12.bdf` 裁出。BDF 是 TakWolf Fusion Pixel 12px Mono：`zh_Hans` 的 GB2312 7,475 字形为底，并入 `zh_hant` 的 Big5 全表（13,706 码点），共 15,466 字形；Big5 有 866 个码点上游没有字形，按 `MISSING` 画 □。`SIZE 12 75 75`、`FONT_ASCENT 10`、`FONT_DESCENT 2`。

- **表格式 `VLF1`**：32 B 头 + 每字形码点 `u16`、打包度量 `u32`、位图偏移 `u32`、位图。码点有序、二分查找；`Face::glyph/advance/measure/glyphs` 是唯一入口。
- **等宽**：ASCII 步进 6 列、汉字 12 列；行高 12、行距 13、升部 10、降部 2。
- **字号只有整倍**：`Metrics::at(size)` 把 12 px 放大 `size.div_ceil(12)` 倍，13..=24 都取 24，36 取 36；没有 14/20 px。页标题、按钮、chip 用 24，正文与读数用 12。
- **面板度量跟着字面走**：页脚 12 行、内容底边 228、边距 10、触控最小 44 px。`panel.rs` 的 `FACE_HEIGHT == LINE` 与 `the_panel_is_measured_in_the_face_it_draws_with` 把「字号改了版面没改」挡在编译/测试里。
- **矢量链路已移除**：24 px 矢量正文首帧 52–55 ms、加 69 KiB `GlyphCache` 后稳态 30 ms；现在 24 px 直接查同一张表放大两倍，`vector.bin`、`iot-tool outline`、`ttf-parser` 都是历史。
- **颜色与 span**：`Color(u32)` 是 ARGB32；`Style`/`RunStyle` 只存 `ColorId`（16 槽调色板去重），`Canvas` 落墨时按覆盖率 src-over 到 RGB565。`Ui::span` 最多 8 条，只改颜色/装饰线/底色，不改行度量。
- **静态占用**：一张表 486,881 B 在 flash；`Ui` 声明区在生产路径堆分配（`Ui::boxed_*`），由 256 节点 × 160 B + 文本 2 KB + span 表组成，`Style` 84 B，`Length` 4 B；`Ui` 自身上限由 `a_declaration_fits_the_stack_the_panel_core_was_given` 钉在 48 KiB，不占主栈。

## Text 页：两段独立滚动区

`[测试]` 长内容拆成 `WRAP`（中英混排换行长文，24 px）与 `GLYPHS`（逐行 12 px 样张），各 306×90 px。正文 25 行共 600 px，可滚 510 px。

- **布局不夹偏移**：`Style::scroll_area(id)` 只命名并记录矩形与可滚距离，限界与回弹留在页面的 `ScrollState`。
- **滚动帧：落墨只写窄条，上屏写整框**。`AppPainter` 比较上一帧偏移，`memmove` 已有像素后算两份 `FrameDamage`。落墨集只含进入视口的窄条、头部读数与 thumb；上屏集把整个滚动框交给 `St7789`——面板是 GRAM，只写窄条会让框里其余行停在拖动开始时的内容上。**调试徽标曾让这条路整条失效**：`keeps_frame` 一看到 overlay 就返回 false，产品镜像每帧整帧重绘（拖动 ~35 ms/帧、约 20 fps）；现在徽标只把底部 320×12 footer 加进两份 damage。
- **只写脏矩形的第一版把面板写黑**：`write_rect` 发完 `0x2C` 后直接调 `write_chunk`，而 `write_chunk` 不碰 DC——`emit_command` 无参数时把 DC 留在低电平，整块像素被当命令送进 ST7789；覆盖率/红/accent 里必然出现 `0x01`（SWRESET）、`0x28`（DISPOFF），面板复位后不再初始化。现在 DC 由 `write_chunk` 自己拉高。
- **抬手按按下点找区会永久占住一区**：手指在框外按下、拖进框后由 `Drag` 认领，抬手时按下点仍在框外，`Release` 直接 `None`，`drag[slot]` 再不释放。现在 `Release` 先按 id 在已认领的 `drag` 里取 area，取不到才退回按下点。
- **触点身份按近邻配对，槽号只破平局**：FT6336 的突发带 `Pn_YH[7:4]` 槽位号（无效 `0x0F`），自容式面板会在两次采样间互换两点；`TouchContinuity` 把全部候选（80 px 内）按距离从小到大配对，先到先得。抬手要连续 3 个采样（约 30 ms）缺席才确认；幻点半径 16 px。
- **离散意图不丢**：输入环满时 `Press`/`Swipe`/`Tap`/`LongPress`/`Button` 走 `IntentBus::send().await` 等空位；只有 `Drag`/`Touch`/`Motion`/`ChipGesture`/`Ghost` 允许被拒——丢一个 `Press` 整条手势就没了，丢一个 `Drag` 下次采样补上。
- **动起来**：`PageSystem` 按墙钟增量调 `LocalPage::tick`（首帧 0，夹到 `MAX_CATCH_UP_MS = 5·STEP_MS`），不再固定 `STEP_MS`——一次 52 ms 光栅化曾让滑行只推进 20 ms。

## 一帧的声明占用

`[测试]` 布局层不保留树：`Ui` 在一次 `root` 里攒声明，布局一次、落墨一次。`MAX_NODES = 256`，每节点 160 B；最满的 Env 页（8 颗 PCF8591 芯片）仍在上限内。`Ui` 生产路径用 `Ui::boxed_*` 堆分配，`a_declaration_fits_the_stack_the_panel_core_was_given` 钉在 48 KiB 内。

三个「看起来该做」的重构及触发线：

- **`ControlRect` 不并入 `ui::Rect`**：前者面板空间（usize、非负），后者布局空间（i32、可为负、1/64 px）。合并要加 cast 并丢掉非负不变量，重复的 `holds` 只有两行。
- **`Style` 暂不打包**：84 B；压哨兵/flags 约省 18 B/Style，代价是页面最常写的 API 全走位操作。`Ui` 声明区仍在 48 KiB 上限内，**需要第 4 个字时再做**。
- **字模表不裁**：575,155 B 在 flash，镜像是 28.59%；墙是静态 RAM 不是 flash，只有双槽 OTA 或更小 flash 的板才需要裁。

## 数字不能带动布局

`[测试]` Attitude 页曾把三列读数写成 `grow(1)`：flex 起点是内容宽，位数一变列宽重分配，文本左右跳。修法两层：

- **读数行定宽**：`Row` 宽 84 px、两端对齐（`page::FIELD`），标签在左、值在 66 px 槽内右对齐（`page::VALUE`）；值超宽保留自身宽度而不截断。三列共 252 px，仍在 306 px 内容宽内。
- **列宽显式**：三列各 `width(84)`；表盘 `absolute().right(MARGIN).bottom(0)` 放 `stack` 右下角，声明在文字之后。

顺带补两处引擎缺口：`stack` 被 stretch 时绝对定位子节点按 tight 约束定边；`inset` 原来用 `0` 兼表「未设置」，改为 `Option<i16>`。

## 尺寸派生与触摸目标

`[测试]` 页面的关键尺寸不再抄像素：`FIELD_W = 14 * GLYPH = 84`、`VALUE_W = 11 * GLYPH = 66`、菜单 `BUTTON_W = (CONTENT_W - 2 * GAP) / 3 = 98`、表盘 `DIAL = 8 * LINE = 96`、灯效标签 `6 * GLYPH = 36`，每个常量旁一条 `const assert!` 钉住当前面板。`Style` 的 `*_len` setter 收 `Length`，百分比 / dp / rem 与像素 setter 同义。

`[测试]` 交互节点至少 `TOUCH_MIN = 44`：`Switch` / `Checkbox` / `Radio` 的命中区 44×44 包住原视觉尺寸，`Slider` 高 44，`TreeView` 行 44，键盘键 44，`Accordion` 头 44，日历单元格高 44，`Wheel` 最小行高 44。日历列宽仍可小于 44（高度已给瞄准带）；灯效页改成滚动宿主后 44 px 的滑杆行不溢出。

## 一帧的绘制：布局把同一段文本量了五十遍

`[实测]` Attitude 每帧约 104 ms、Ambient `worst render 92 ms`。拆成 `fill`/`layout`/`draw` 三段：`[PAINT] Attitude body 0.70 ms, layout 98.9 ms, finish 102.4 ms`——布局占 97%。

host 数出 `wrap` 每帧 2,394 次，Attitude 只有 45 个文本节点（约 53 次/节点）。修法是 `Node::measured_at: Measured(u64)` 把 `enforce` 后的四个约束压进一个字，全键命中即返回；文本只按宽度命中，高度变了重新夹紧而不重排。`Tree::push` 用 `..Node::default()`，`u64::MAX` 是哨兵。

| 读数（S3，240 MHz） | 改前 | 改后 |
| --- | --- | --- |
| `wrap` 调用/帧（host） | 2,394 | 41 |
| Attitude `[PAINT]` | layout 98.9 / finish 102.4 ms | layout 3.9 / finish 4.5 ms |
| Ambient `worst render` | 92 ms | 25–33 ms |

像素层同时收紧（16 行整页黄金哈希不动）：`draw_glyph` 按行取位图、空字节跳过八像素；`fill_rect` 每行求一次 span；`draw_text` 对不换行 run 直接画；`Screen::fill` 两像素一次写。Ambient 仍剩每帧 224 次 `wrap`、7 次不同约束测量（`grow` 级联），继续压要改 flex 测量顺序，本轮不动。整帧另有 15.36 ms 线上地板（153,600 B / 80 MHz）；条带模式下仍是 10 条 × 15,360 B，单条线上约 1.536 ms。

## panic 复位与看门狗

- **panic 默认只是停住**：esp-backtrace 的 `panic-handler` 打完回溯后把本核停在关中断空循环里。本仓给依赖打开 `custom-halt`，`custom_halt()` 先置崩溃标志再 `software_reset()`。**永远不要开 `halt-cores`**：它与 `custom-halt` 同时开启时后者不执行，而且编译不报错。
- **RWDT 被 esp-hal 的 `init` 关掉**，只能在芯片层重新武装：`watchdog.rs` 用 `Rtc::new(steal())` 取 `RTC_TIMER`，`Rwdt` 存进 `critical_section::Mutex<RefCell<Option<_>>>`。
- **分两次武装**：`arm_boot_watchdog()` 在堆与 `Board::new` 之前以 **30 s** 武装；`start_watchdog()` 拿到 coordinator 执行器后收紧到 **5 s** 并起喂狗任务。Stage0 用 `ResetCore` 而非 `ResetSystem`——后者复位 RTC 域，而崩溃计数在 `store0` 里。
- **崩溃计数与安全模式**：`store0` 一个字，高 16 位 magic `0x5642`、bit 15 是「上次 panic 过」、低 15 位是连续次数。panic、堆/PSRAM/板级失败都走 `crashed_reset()`；只有上电把 RTC 域清零，复位键与重烧都**不清** `store0`。**第 5 次**连续崩溃复位后进安全模式（之前 4 次正常重试）。`[实测，2026-12-14]` 计数停在 5 之后，`espflash` 的 watchdog 复位与重烧各试一次，仍进安全模式；要回到产品路径只能拔掉 USB 重新上电，或在代码里先写 `mark_healthy()` 再烧一次。
- **开机是否健康不按时间算**：`Readiness` 要两半都到——第一帧在每块有线屏上 `flush` 完成，且网络 worker 建好 IP 栈、或这个构建本来没有 radio。两半都到，喂狗任务才 `mark_healthy()` 清零。关联失败或 DHCP 拿不到地址**不算**崩溃。
- **安全模式仍保留 Wi-Fi 与只读诊断面**：不走 `Board::new`，只取 `WIFI`/`FLASH`/`TIMG0`/`FROM_CPU_INTR0`，用 `try_init_heap()` 和 `EspStation` 起栈。先用已存网络做一次 station 尝试，20 s 内拿到地址就以 station 地址提供诊断；否则拉开放 AP `vanling-safe-xxxx`（192.168.4.1），页面是 `GET /`、`/status`、`/health` 的只读文本，其它方法/路径 400。
- **安全模式锁存**：`enter_safe_mode()` 置位后，panic、`crashed_reset()`、堆/板级失败一律 `park_forever()`，不武装看门狗；只有断电回到一次正常启动（复位键与重烧不改 `store0`）。诊断路径自己 panic 时证据也还在。
- **喂狗是 coordinator 上的普通任务**，每 1 s 醒一次；`1 s × 3 ≤ 5 s` 是编译期断言。它**不覆盖**独立执行器或另一颗核单独卡住而 coordinator 照跑的情况。
- **WS2812 写失败会重试**：C6 的灯是唯一面板，写失败原来每帧 `expect`（5 s 重启环）且吞错；现在 `RgbLight::set_rgb` 返回是否写入，`Ws2812RgbLed` 失败返回 `false` 并保留单次 `[RGB]` 警告（带错误），`ColorOutput` 只在成功后提交去重颜色并在失败时置 `retry`，`LampRenderer`/`ScreenRenderer` 在重试或 steady 时持续重试，demand 切到 Off 时清除重试避免空转。`[测试]` 覆盖失败后重写黑色/主题底色与成功后去重；`moon run iot:test`、`iot:test-bsp`、`iot:check-s3`/`check-c6`/`check-host` 通过，C6 真机停止任务后的灯灭未复测。
- `[实测，2026-12-14]` panic → `custom_halt` → 复位、连续 5 次崩溃真的进安全模式、复位与重烧保留 `store0` 三项都已复现（见上）。
- `[据称]` 安全模式的开放 AP（`vanling-safe-xxxx`）还没在真机浏览器上读过：每次进安全模式时已存网络都连上了。

## 面板尺寸是编译期常量

`[测试]` 组件几何都从传入 `Rect` 推（`Wheel`/`MonthGrid`/`Picker`/`DatePicker`/`TimePicker` 各有四组尺寸测试）。但页面与渲染层仍把面板当常量：`ui::panel::{PANEL_COLUMNS, CONTENT_BOTTOM}` 被 `CONTENT_W`、`page::OVERLAY`、`ScrollAreaView` 与 painter 直接引用，全仓 111 处 `PANEL_*`（27 个文件）。让同一固件适配不同面板要 `PanelMetrics` 贯穿声明、布局与 painter；现在只有一块产品靶（320×240），**新板接入时先改这里，别在页面里再抄一份常量**。
