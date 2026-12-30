+++
title = "摄像头实现记录"
weight = 30
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 摄像头实现记录

`apps/iot` 的 GC2145 采集链路与 ST7789 面板接线，在真实硬件上摸出来的判断。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

复现：从 `apps/iot/` 烧 `camera-probe`，看 `[PROBE]` / `[CAM]` 开头的行。探针每 2 s 打印 `sensor exposure`、`blanking h/v` 与该窗口 KB/s。

## 传感器是 GC2145，wiki 说的 GC0308 是错的

`[实测]` 立创 wiki 写该板是 **GC0308**，仓库驱动的是 **GC2145**：ID 寄存器位置不同（GC2145 在 page 2 的 `0xf0`/`0xf1`，GC0308 在 page 0 的 `0x00`），阵列 1600×1200 对 640×480。

`[实测]` 探针读回 `[CAM] sensor id 0x2145`、`sensor reports 320x240 out, read 1616x1208 at 0,0 ratio 5:5`、`691 KB/s of new sensor data`——GC2145 的形状且在真出帧。**代码是对的，wiki 是错的。**

但 `lckfb_szpi_esp32s3/camera.rs` 对这个 ID **只打日志、不校验**：若板上真是 GC0308，`read_id()` 只会读回垃圾而不是报错。这是真实的静默失败缺口。

## 视野是算术，不是寄存器

`[实测]` **视野 = 输出像素宽 ÷ 阵列宽，与任何寄存器取值无关。** 320 宽输出最多覆盖 1600 宽阵列的 20%；改 ratio、bins、标量、边距都不改变这个数。

ratio 5 作用在整个 1600×1200 上，`1600÷5` 与 `1200÷5` 都整除，所以 `320×240` **就是**抽取后的完整图像，`out_win` 一个像素都不裁——满视野。

由此推翻「换个更大的输出能拓宽视野」：**800×600 在 ratio 2 下同样整除、同样满视野**，只是多 6.25 倍像素需要缩小。实现过（流式捕获 + 5:2 box 降采样），视野没变宽，代价是三个新故障，驱动里因此没有 800 宽路径。

`[测试]` 整除性写成编译期断言（`ARRAY_WIDTH / EXTRACT_RATIO == POWER_ON_OUT_WIDTH`）。

## bins 决定视野，代价是帧率

`[实测]` `0x9b`–`0xa2`（`Sub_row_N1`…`Sub_col_N4`）指定每个抽取 bin 内保留哪几行哪几列：`0x00` 对整个 bin 求平均，`0x01`/`0x23` 每 bin 只取一个固定偏移。

| bins | 视野 | 帧率 | DMA |
| --- | --- | --- | --- |
| `0x01`/`0x23` | 约 1/5，**明显放大** | 10 fps | 1558 KB/s |
| `0x00` | **整个阵列** | 4.5 fps | 691 KB/s |

**满视野和帧率是同一个开关的两面。** 本仓写 `0x00`。`[据称]` 为什么平均 5×5 bin 比取一点贵一倍，缺 DSP 资料。

`[实测，2026-12-24]` 表中帧率是 `0xfa = 0x10` 旧分频下的测量；`0xfa` 最终写 `0x00` 后整屏传感器约 10 fps，见下文与文末节。

## 读出窗口边距：纵向 +8、横向 +16

`[实测]` `0x09`–`0x10` 是读出窗口起点与尺寸，器件**把边距计入自己的行时序**，程序写的尺寸要加上它。取值来自 `esp32-camera` 的 `set_framesize`：`0x0d = H8(win_h + 8)`、`0x0f = L8(win_w + 16)`。

曾用 `+16`，理由是数据手册给这两个寄存器的复位值是 1216 而非 1208；**那是器件坐在默认窗口上的状态**，不是被程序设成 320×240 的状态。改回 `+8` 后视野正常。横 16 纵 8 不对称不是笔误，就是官方驱动写进 QVGA 的两个值。

## 各 ratio 的实测吞吐

| ratio | 读出窗口 | DMA | 每行不同取值数 |
| --- | --- | --- | --- |
| 5 | 1600×1200 | 1558 KB/s | 186 |
| 3 | 976×736 | 3444 KB/s | — |
| 2 | 656×496 | 3474 KB/s | — |
| 1 | 336×256 | 4641 KB/s | 0（无帧） |

`[实测]` **ratio 1 完全不出帧**；3 能出帧但每行只有 ratio 5 约一半的不同取值——帧对、像素欠采样。ratio 5 是唯一读满整个阵列的档。`[据称]` 寄存器层面无从解释。

## 标量模式：帧率翻倍，视野更窄

`[实测，旧 0xfa = 0x10]` `0xfd`（bit 0 行标量、bit 1 列标量）打开后帧率 5→10 fps，其他寄存器不变。但画面比它替代的抽取路径**更窄**：`0x95`–`0x98` 指认读出窗口上的一个矩形，320 宽压在 1616 宽上，两种模式都是阵列 1/5。

所有参考驱动都把它和 `out_win` 配对，仿佛能让输出尺寸独立于读出窗口。**本驱动不写 `0xfd`**，留在上电表 `0x00`，但读回（`WindowGeometry::scalar`）确认它确实是关的。

## `0x9a` 两个值无可测差异

`[实测]` `0x06`（数据手册复位值）与 `0x0e`（`esp32-camera` 上电表）在视野、字节率、帧率上全部一致，唯一差别是 bit 3（Y 插值）。本驱动取 `0x06`。

## `0x95`–`0x98` 的单位仍未确认

`[据称]` 数据手册只说 `Out window height/width`，不说传感器像素还是输出像素，三份参考驱动给出相反答案。`[实测]` 区分实验**无法区分**：写 `320×240` 与 `1600×1200`，DMA 字节率相同。所以参数从 API 移除，只保留「写输出尺寸」，代码注明单位未确认。

## 环形描述符链此芯片不走

`[实测]` 环形链（最后一个指回第一个）实测 **28 KB/s，线性链 645 KB/s**——外设不走完第一圈就停。**已撤回，保留线性链。**

`[实测]` 线性链空窗确实丢字节：ring 61 KB 时 DMA 645 KB/s，恢复到一帧 153 KB 时 1558 KB/s。**丢一个字节后每行错开一行，画面表现为移动的水平条带。** 所以 ring 必须是整帧大小；320×240 整帧 153,600 B，`camera-probe` 每 2 s 报 10–11 次 re-arm（约 5.2 fps）。76,800 B 底带曾实测 9.5–10 fps，已撤回。

## 内部 DRAM 不是内存不够，是 DMA 打不进去

`[实测]` ring 必须在内部 DRAM。ESP32-S3 有 8 MB PSRAM，但：

- Espressif `ll_cam.c` 把接收描述符与数据 burst 位放在 `//internal SRAM only` 之下，两者对 PSRAM 保持清零；
- esp-hal **无法表达这个区分**：`set_descr_burst_mode` 每次 receive 都以字面量 `true` 调用，`BurstConfig::is_burst_enabled` 在 PSRAM 路径恒为真。

所以 PSRAM ring 永远停在官方明确拒绝的配置上，器件写进去的数据是**乱的**；**没有任何设置能到达官方那个状态**。描述符列表也不能指向 PSRAM。内部 DRAM 对齐约束是 32 字节 cache line（`DMA_ALIGNMENT_BYTES`）。

## 150 KB 环曾就是面板帧缓冲（2026-12-30 起已拆分）

`[实测]` 当时产品里这 150 KB 是**面板帧缓冲本身**（2026-12-30 起改为独立 38,400 B 相机 ring + 15,360 B 面板条带，见文末节）。`FRAME_ARENA`（原 `FRAME_RING`）无条件在 `.bss`，`camera` 已并入板 feature，`--gc-sections` 不再能丢它——150 KB 从「取决于一次链接期 GC」变成链接期确定事实。`cargo check` 不链接、`check-s3` 看不见，只有 `moon run iot:image` / `build-s3` 能证伪。

省下的是每帧 150 KB 的 memcpy（约 4.5 ms/次），不是 DRAM：面板原来的 `Vec` 变成这个静态 arena，尺寸相同，`.bss` 净增 14,336 B。差别在 CPU 时间与所有权耦合。

## 相机占满整屏，读数反色叠在画面上（2026-12-30 前的 320×240 源形态）

`[测试]`（编译期断言）当时相机画面就是面板整帧：`dvp::FRAME_WIDTH/HEIGHT` 与面板同为 320×240，`RING_BYTES` 等于 `FRAME_ARENA` 的 153,600 B；页面不再保留顶部黑底。传感器 `set_window(320, 240, 5)`：读窗 1600×1200、寄存器读回 1616×1208、输出 320×240；描述符按整帧切 40 段，每段 3,840 B 且 32 B 对齐。当前 160×120 ratio 10 形态见文末节。

`[实测]` 整屏 `[PROBE] painted` 每 2 s 10–11 个新帧、`691`–`844 KB/s`，即 **5.0–5.5 fps**；产品直入 Camera 页 `11 repaints in 2119 ms`。画面已由人眼确认：整屏 320×240，顶部读数反色叠在画面上，无黑色页眉。

`[测试]` Camera 页在时面板拒绝 CPU 填充（`FrameOwner::Camera`）；相机路径在 `advance` 报帧后、下一次 re-arm 前把读数写进同一帧并整帧下发；此时 DMA 空闲。指纹在写字形之前对整帧折叠，读数不会让指纹每帧变化。

## 底带方案：实现过、已撤回

`[实测]` 曾把相机缩到面板底部 120 行（320×120，76,800 B，20 个描述符），顶部留给黑底和读数；传感器 `set_window(320, 120, 5)` 读 1600×600 垂直居中——是阵列上更宽的一条，不是旧画面裁剪。

底带 **9.5–10 fps**（每帧减半，字节率与整屏几乎相同），进页空窗约 100–105 ms。`[据称]` 画面质量未及人眼确认就撤回。撤回原因是产品要整屏画面：底带只剩 8:3 一条且把 FPS 挤到第 4 行。上面的数字只作「帧大小决定帧率」的对照，不是当前产品值。

## 描述符 TX 列表吃掉过主栈

`[实测]` 整屏把每帧从 76,800 增到 153,600 B 后，产品在扬声器 bring-up 处挂死。根因是 `dma_descriptors_chunk_size!` 第二个参数（TX 总大小）：传 `RING_BYTES` 会额外静态分配一份用不到的 TX 描述符列表（484 B）。相机只收不发；整屏增长后主栈区从 66,360 B 掉到 65,848 B，扬声器初始化时不够。

改成三参数 `dma_descriptors_chunk_size!(RING_BYTES, 0, CHUNK_BYTES)` 后 TX 列表为 0，主栈区恢复 66,360 B。这条与 `RING_BYTES` 一样是链接期事实，`check-s3` 看不见。

`[测试]` `CHUNK_BYTES` 保持 3,840：改成 7,680 触发 esp-hal 的 `chunk size must be <= 4095`（描述符 size 字段 12 位），整帧只能切 40 段。

## 像素时钟不能改；帧率曾归因于数据量（2026-12-24 更正）

`[实测]` `PIXEL_CLOCK_HZ` 固定 24 MHz：改成 20 MHz 时传感器 PLL 不锁，此后**持续输出帧结构完全正确但内容全是噪声的画面**——寄存器读回一切正常，只有肉眼看见坏点。

`[实测]` 帧率**不**由 AEC 曝光锁死：`sensor exposure 486 lines`，整帧读出约 1200 行，曝光低于窗口。rockchip 的帧率档（`0x27`–`0x2e`）在上电表写了（page 1，写两次）；读曝光走 page 0 的 `0x03`/`0x04`，上电表值 `0x04`/`0x62` = 1122 行。

`[实测，旧 0xfa = 0x10]` 帧率由数据量定死：整屏 `691`–`844 KB/s` 即 5.0–5.2 fps，而 153,600 B/帧正是这个数；底带 76,800 B/帧实测 9.5–10 fps——**字节率没变，帧率翻倍只因每帧小一半**。

手册公式 `Ft = VB + Vt + 8` 推出 11.9 fps，与实测 5.2 fps 差 **2.29 倍**（等效行时钟 ~10.5 MHz）。消隐值与上电表一致，差距**不在寄存器里**；要么公式不适用这一版，要么 `0xf7`/`0xf8`（PLL 模式）使实际行时钟与 `PIXEL_CLOCK_HZ` 不一致。**未定位。**

**旧结论（2026-12-24 已推翻）**：想更快只能换更小的读出窗口（与视野同一开关）或换芯片。**不存在与视野正交的寄存器旋钮。**

`[实测，2026-12-24]` 手册公式与实测的 2.29 倍差来自 PCLK 与像素的换算：8-bit DVP 上 RGB565 每像素要 2 个 PCLK，24 MHz ÷ 2 = 12 M 像素/s；`Hb = 280`、`Sh_delay = 46` 得 `row_time = 1,946` PCLK，`Ft = VB + win_height = 1,254`，12 M ÷ (1,946 × 1,254) = 4.92 fps，与旧分频下 5.0–5.2 fps 实测一致。此前「未定位」的是换算与分频，不是 PLL 失配。

`[实测，2026-12-24]` 上电表最后一条 `0xfa` 从 `0x10`（`0xfa[7:4] divide_by = 1`）改为 `0x00`（divide_by = 0）后，读出窗口、像素与其余寄存器不变，整屏从约 5.0 fps 翻到约 10.5 fps。**`0xfa` 就是与视野正交的帧率旋钮**；`[测试]` `power_on_table_pins_the_entries_that_decide_the_picture` 断言最后一条 `0xfa = 0x00`。`PIXEL_CLOCK_HZ` 仍固定 24 MHz（20 MHz 时 PLL 不锁）。

## 帧缓冲持有者是一个值，不是两个标志

`[测试]` 面板与摄像头曾共用 153,600 B 帧缓冲，谁在写必须只有一个持有者；2026-12-30 起两者存储已独立，但 `FrameOwner` 仍负责相机预览/释放门控。曾记成两个标志（「摄像头是否在跑」+「CPU 有没有待画颜色」），于是有一种领域里不成立的组合：摄像头在跑**且**没有颜色待画。

那一组合出不来，是因为解除它的路被自己守着：`consume()` 只在「有颜色待画」时重绘，而释放摄像头的是 `paint()`；进 Camera 页时颜色被清成「没有」，于是**离开页面时唯一能释放摄像头的调用被自己的守卫挡住**——标志永远为真，屏幕停在最后一帧摄像画面上。

修复是 `FrameOwner`（`iot-core::drivers::camera`）：`NeedsPaint` / `Painted { fill, color }` / `Camera` 三个变体各对应一种合法状态，第四种组合不可表示。`a_released_camera_lets_the_next_fill_through` 走的正是当年出不去的那条序列；`host-smoke` 的 `HostLight` 用同一类型。

配套：`LightRenderer` 曾同时存 `camera_page: bool` 与 `page: Option<Page>` 记同一件事，删掉前者；面板侧 `owner` 字段**不**按 camera feature 门控——颜色的那一半也是无摄像头面板判断填充值不值得下发的依据。

## 反复进出 Camera 页会重建 DMA 链，而且建起来就堵

`[实测]` 启动直入 Camera 页（`IOT_BOOT_PAGE=camera`）与用触摸反复进出是两个成本：

| | 启动直入 | 反复进出（183 次页切换） |
| --- | --- | --- |
| 重绘 / 窗口 | 11 / 2119 ms（5.2 fps） | 25–29 / 2100 ms |
| render 侧占用 | 188 ms = **8%** | **626–754 ms = 29–36%** |
| 链重装 | 0 | **140 次** |

「反复进出」的 fps 不可直接采信（140 次重建期间每次都可能交出一帧被记成「新的」），但 render 侧 8% → 29–36% 是实打实的。

机制：离开 Camera 页时 demand 的 camera 变 `Off`，`Screen::consume` 调 `pause()` 并交还缓冲；回来时 `paint_camera` 发现缓冲不属于相机，调 `resume()`——而 `resume` 是**重建整条链**（`camera.receive(ring)`），不是恢复。36 次进入、140 次重装，约每次进入后立刻停滞数次：**进一次相机页，链建起来就堵。**

`[实测]` 进入相机页还能突破单次持有界：00:00:06 `worst single hold 31 ms`（界 30），Camera 页在 00:00:04.68 进入。`[据称]` 成因未定位，候选是 `resume` 重建后 ring 未填满就被 `check_stall` 判停（`STALL_MS` 420 ms）。

## 进 Camera 页有约 192 ms 空窗

`[实测，旧 0xfa = 0x10]` 单缓冲下第一帧必须等 DMA 填满整帧，所以从三击到看见画面有一段固定空窗：整屏 5.2 fps ⇒ 约 **192 ms**；底带 9.5–10 fps ⇒ 约 100–105 ms（由帧率推得）。

处置是过渡帧：进页面那一拍画 `CAMERA WAIT / ----`，不留上一页颜色（原实现留上一页冻在屏上，像卡死）。**这是缓解不是消除**——空窗时长由传感器出一帧要多久决定。过渡帧顺带跳过指纹计算（那一刻缓冲里是填充色）。

空窗由传感器出一帧的时长决定；旧分频下整屏约 5.2 fps 的预览并非固定上限，`0xfa = 0x00` 后传感器约 10 fps（见上节），新空窗未单独复测。

## 传感器能读回，面板不能

`[实测]` GC2145 走 I²C，`read_window_geometry()` 读的是**器件实际持有的**寄存器，不是写下去的字节——「写没落地」立刻可见。

**被否**：只读 `0x95`–`0x98`。那报的是**被要求的**尺寸，对读出窗口和抽取比一个字都不说；抽取比写错时画面被拉伸，却会通过「尺寸正确」这关。

面板侧相反：**没有 MISO**，任何寄存器读回都是 `0x00`（悬空输入的样子）。曾试图读回 `COLMOD` 验证 `MADCTL`，读到的 0 就在刚写下的 `0x55` 旁边，于是这条路线被排除；窗口几何只能靠已知图案目视确认。

`[实测]` 面板 320×240，`MADCTL = MADCTL_LANDSCAPE (0x60)`，320×240 缓冲原样送出、不转置。控制器自身尺寸是面板转置（240×320），两者不可混淆。**弄错的症状是截断而不是旋转**：地址窗口随 `MADCTL` 转置，`CASET` 写 0..319 越过 240 宽 RAM，画面被切掉。那些给出 `(0x60, 320, 240, 0, 0)` 的方向表是给 240×320 面板的。

## GC2145 没有官方广角支持

`[据称]` Espressif FAQ 推荐 BF3005 和 OV2640，GC2145 不在其中；低分辨率裁切在 espressif/esp32-camera issue #845 有人提过，无官方回应。结合「视野是算术」：**视野窄若换传感器配置无效，剩下的就是镜头与传感器本身。**

## 传感器没起来时相机页不消失

`Gc2145Capture::pending()` 把启动期 `receive` 的结果和传感器一起交给 capture：DMA 没起来就把 `(camera, ring)` 留在 `parked`，传感器没起来就留下原因。页面打开期间 `ensure_ready()` 每 5 s 重试；`FrameSource::fault()` 把原因交给 `CameraReadout.fault`，页面画 `NO CAM`、原因和 `RETRYING`，而不是从轮播里消失。

DMA 链在 `rearm`/`resume` 失败也走同一条路：留回 `parked`、记下原因，下一轮从页面重试，不再只打一行 "going dark" 然后永久静默。

`[实测]` 临时让第一次传感器 bring-up 失败、`IOT_BOOT_PAGE=camera`：2.17 s 打 `sensor deferred, retrying while the page is open`，8.25 s 打 `sensor id 0x2145`、`sensor answered, capture running`、`first frame arrived`。

## 主时钟是 2.4 GHz 的干扰源，只在取帧时路由

`[实测]` 传感器的 XCLK 是 GPIO5 上由 LCD_CAM `CAM_CLK` 输出的 24 MHz 方波。它从开机起一直被路由时，S3 站点链路空闲丢包 **20%**、RTT 200–900 ms；同一时刻 C6 与网关都是 0%，RSSI −51…−56 dBm。把这根时钟从引脚上摘掉，链路立刻变成 **0–5%**、13–40 ms。产品链路比探针差一截的根因就在这里：**探针没有摄像头**。

`[实测]` 24 MHz 方波在 2.4 GHz 上每 24 MHz 一枚谐波，ch11（2462 MHz）正落在第 102 与第 103 枚之间。原来的 `Camera::with_master_clock` 用默认 **20 mA** 驱动，且从不关断。

处置：

- `MasterClock` 持有这个引脚（`Output`，5 mA 驱动、初始低电平）：只在取帧时 `connect_to(CAM_CLK)`，`pause()` 时 `disconnect_from` 再拉低。断开后 GPIO 输出寄存器接管，引脚保持低而不是浮空。
- 开流后每取到一帧就 `gate()`：先停 DMA 再停 XCLK，帧与帧之间时钟是关的；下一条到期的帧 `wake()` 重开。Camera 页自己的预览仍按面板节奏跑，离开该页或没有拍照需求时才关钟。
- 时钟停过再起，传感器从冻结处继续：`wake()` 只重写窗口寄存器（`restart`，不 settle），不重跑复位与上电表，也不重写镜像；`pause()` 仍清 `ready`，下次预览走完整 `bring_up`。`set_window` 的 100 ms settle 只服务于 `bring_up` 的读回，不跟在每条流帧后面。

`[实测，2026-12-14]` 产品固件按流取帧、帧间关钟（3 fps 请求，160×120 彩色 4:2:2 JPEG，质量 40；彩色改动之后同一路径仍按此节奏，色度 2:1 横采样只让单帧多约一成字节）：

- 一次取帧从 `sensor clock routed` 到 `sensor clock gated` 实测 160–260 ms；`wake()` 时传感器若已推完一帧，首帧 20–26 ms 就出。
- 三次独立会话 18–19 帧 / 16.2–16.7 s = 1.11–1.14 fps，音频 9.2–9.4 kB/s；期间每次 7 个 HTTP 探测全 200（1.9–7.4 s），没有 `no descriptor completed`，也没有视频帧被发送门限丢掉。
- 空闲（Menu 页）ping 0% 丢包、avg 15.7–17.9 ms；停在 Camera 页预览时 avg 273 ms（预览必须开钟）；切回 Menu 后回到 17.9 ms。
- 停钟恢复失败的兜底：`restart` 写窗口失败就清 `ready` 并记原因，下一次轮询走完整 `bring_up`，不再每 500 ms 开满 1 s 钟把链路打死。
- 流式期间本地面板不画整页：`WANT_VIDEO && !WANT_REMOTE` 时 `paint_camera` 只 `capture()` 编码、不 `present`（`CameraPaint::Stream { remote: false }` 直接返回 false），用户在板子前看到的内容区仍是自己那一页；采集与编码照常。相机占用帧缓冲期间通过 `ScreenPainter::paint_footer` 只重画底部 12 行状态带并只传 `footer_damage()`（`overwritten` 强制补回，保留 CPU 上次 `ground`），所以 `CAM`、活动图标与波形在流式输出时继续更新，而面板内容区不被相机画面覆盖。`2026-12-24` 起 `capture()` 返回 `CapturePass`：采集活跃的 `Running` 拍不调用 `paint_footer`，只在传感器已门控的 `Gated` 拍绘制（见文末 footer 修复节）。`WANT_VIDEO | WANT_REMOTE` 同时开时仍按时间节拍采集并叠浏览器画面；仅 `WANT_REMOTE`（`RemoteOnly`）不碰传感器，只按浏览器帧 generation 每帧画一次并 park，见下节。

`[实测]` 取帧的时间账必须用真实时钟：协调器的帧时钟在迟到的一趟里会跳过 `STEP_MS` 直接补到墙钟，`capture` 开始 31 ms 后就被算成 1500 ms，触发一次假的 `no descriptor completed` 并丢掉那一帧。`CameraFeed` 因此自己持有 `Instant` 起点，`camera_due`、捕获预算与 DMA stall 判定都读它，不读帧时钟。

`[实测]` `camera-probe` 每 15 s 停 5 s 的对照（临时改动，验完已回滚）：`sensor clock gated` → 5 s 内无轮询 → `sensor clock routed` → `sensor id 0x2145`、`sensor answered, capture running`，同一秒内恢复出帧（5 帧/6 s 窗口，之后 10–11 帧/2 s，与停前一致）。

`[实测]` 产品固件（时钟仅取帧时路由）：开机日志没有 `sensor clock routed`；`settle.sh 192.168.1.136 8` 八块 0% 丢包、avg 19–31 ms（刚开机头两块曾见 10%，之后稳定 0%）。


## 开机在 `Camera::receive` 里读到越界的 DMA 通道号

`[实测，2026-12-14]` 升到 esp-hal 1.3 / esp-radio rc.0 之后，`codegen-units = 1` 的产品镜像每次开机都在同一处 panic（崩满 5 次进安全模式）：

```
[00:00:01.265] INFO - [CAM] chain verified: 40 descriptors, ending at null
panicked at esp32s3-0.38.0/src/dma.rs:25:10:
index out of bounds: the len is 5 but the index is 116
```

`n` 来自 `ChannelInfo::channel`（`l8ui a10, [info], 28`），而 `&DMA_CH2::INFO` 是 flash 里的常量、`INFO+28` 的字节恒为 `0x02`；`AhbGdmaRxChannel` 的两个字正好是 `[info, state]`，所以 `n` 越界说明 **`Camera` 里存的 `info` 指针不是 `&DMA_CH2::INFO`**。`.noinit` 探针读到的坏值是 `0x3c016834`——正确值 `0x3c066834` 的低 16 位、配上 `0x3c01` 的高 16 位，于是 `[坏值+28]` 落在某条字符串里，读成 `'n'`(110) / `'c'`(99) / `'u'`(116)。

`[实测]` 坏在 `new_dvp` 的**返回值**，不在 `receive` 前后：`new_camera` 入口、`new_sensor_capture` 入口、`receive` 之前三个探针读到同一份坏值，连地址都一致（`new_camera` 的 `0x3fce0b20`、参数拷贝的 `0x3fce06d8`）。`new_dvp` 的收尾把 20 B 的 `Camera` 按字段写进返回槽，`info` 那 4 字节被拆成两次 `s8i` 加一次 `s16i`：

```
4227eac1:  l32r   a8, <lit>          ; a8 = 0x3c066834 (&DMA_CH2::INFO)
4227eac4:  s8i    a8, a10, 0         ; [0] = 0x34
4227eac7:  srli   a8, a8, 8
4227eaca:  s8i    a8, a10, 1         ; [1] = 0x68
4227eacd:  retw.n
4227ea61:  s16i   a4, a10, 2         ; [2..4] = a4
4227ea68:  l16ui  a4, a8, 2          ; a4 = *(u16 *)(INFO + 2) = 0x3c01
```

即 `s32i` 该写的那一个字被拆成「低 16 位来自字面量、高 16 位从 `INFO + 2` 读」，而 `INFO + 0` 指向 `0x3c0143a0`、高半字也是 `0x3c01`——编译器把「同一页」的假设套到了两个不同页的对象上。这是 xtensa 后端的代码布局敏感 bug，同族的 `s16i`/`s32i` 混用在 `esp-rs/rust#278` 里也记着。

`[实测]` 判据与处置：

- `codegen-units = 1` → 连续 3 次开机 3 次崩、坏值恒为 `0x3c016834`；`codegen-units = 16`（LTO 仍开）→ 同一份源码连续 3 次开机全干净，去掉全部探针再编一次仍是 3/3。
- 只把 `new_sensor_capture` 标 `#[inline(never)]` 无效（3/3 照崩），所以触发点不在「大函数被内联」上，就是 CGU 划分本身。
- 代价是 app 分区占用 3,822,896 B → 3,969,056 B、60.76% → 63.09%（`iot:image` 报的数）。
- **复发判据**：任何源码改动都可能把布局挪回去。再见到 `receive` 里 `index out of bounds` 且 index 不是 0–4，先按上面的三个探针夹区间，不要从 panic 反推。
- `@/records/iot/aec.md` 的 CPU 数字是在 cgu=1 下测的；换档后没重测，`aec-probe` 的绝对值可能差一两个百分点。

`[实测]` `camera-probe` 在同一套依赖下从来不复现：它的 `Camera` 五个字是 `[3c005400, 3fcc5908, 00050001, 00000000, 00000001]`（`info`、`state`、config、两个 niche 字节），说明踩不踩中取决于整个镜像的布局，与相机代码本身无关。

安全模式会挡住产品路径：崩满 5 次后，复位与重烧都不清 `store0`（`@/records/iot/hardware-constraints.md`），探针期间靠在报告块里写一次 `store0 = 0` 维持正常启动，验完全部删掉。

## 画面与 Camera 页解耦

旧规则是“Camera 页在绘制才开流”，于是浏览器看到的画面依赖用户停在哪个页；UI 只能打开视频时顺手发一条 `page` 把用户强行切过去，离开后设备又停在最后一帧摄像画面上。

现在的判据是媒体 lane，不是页面：`ScreenRenderer` 用 `media::WANT_VIDEO | WANT_REMOTE` 判断“相机占用画面”，`on_frame` 只有在 `!camera.mode.is_collecting() && !live` 时才 `release_camera`，`step` 见到 `live` 变假时 `forget_color` + `present` + `paint_due(force)`，把用户所在页画回去。页面静止时协调器本会 park，`WS` 的 `media` 消息因此调 `wake_render()`，经 `Signal` 让这一 tick 走 `RenderSet::wake()`。

`[测试]` `the_lane_pulls_frames_on_a_page_that_is_not_the_camera`（Input 页 + `WANT_VIDEO` 仍出帧）、`a_lane_that_ends_puts_the_users_page_back`（`want(0)` 后重画用户页）。

`[实测，S3 2026-12-15]` `iot-tool media video` 在 Menu 页得 4 帧、1.8–2.2 fps、`160×120`、色度离群 0%；`media page` 先切 Menu 再开流，2 帧、state 报 `page menu`。C6 无摄像头，命令以非零退出。

## 仅浏览器摄像头时不再逐拍重绘

旧实现在只开浏览器摄像头时 `media::wanted()` 只有 `WANT_REMOTE`、没有 `WANT_VIDEO`，`Screen::paint_camera` 走预览分支 `camera.advance`；`Gc2145Capture::advance` 对缓存的 `latest` 每拍都返回 `Fresh`，于是 20 ms tick 连续整屏 `overlay_remote` + 整屏绘制 + DMA 刷新，执行器与网络被饿死，表现为打开浏览器摄像头后画面能显示但设备卡死。

修复按策略落地：`iot-core::drivers::media::CameraPaint` 按 `wanted` 分 `Preview` / `Stream { remote }` / `RemoteOnly`，`touches_sensor()` 与 `overlays_remote()` 把分支写成常量供测试；`bsp-esp` 的 `CameraFeed::readout()` 只读传感器缓存、不 `resume`/`advance`，`RemoteOnly` 若发现缓冲仍归传感器先 `pause()` 并 `owner.released()`，`overlay_remote()` 返回 `blit_remote` 成功与否、暂未到达新图时放弃本帧不画；`ScreenRenderer::step` 在只有 `WANT_REMOTE` 时只于刚进入或浏览器帧 `generation` 变化时 `paint_camera` 一次并返回 `Drive::Idle`（帧间 park），`WANT_VIDEO` 仍按原时间节拍；`ws::serve()` 在 `media::release` 后补 `watch.wake_render()`，释放该 lane 时把用户页画回。`[测试]` `the_remote_only_lane_leaves_the_sensor_untouched`、`the_remote_only_lane_paints_once_per_picture_and_parks_between_them`、`releasing_the_remote_only_lane_puts_the_users_page_back`；`cargo test -p iot-core drivers::media` 14 项与 `cargo test -p iot-app --lib --no-default-features --features host,localpage render::screen` 53 项通过。

`[实测，S3 2026-12-18]` Playwright 只开浏览器摄像头持续上行 `13.54 s / 13` 帧（`fps=1`）期间，独立 Node HTTPS 探针每 500 ms 取 `/api/v1/state` 得 30/30 个 200（中位 310 ms、最大 1,915 ms；探针全程 62 次里 6 次超时均在页面打开/首屏握手、该窗口之前），预览 `320×240 readyState=4`；两路同开后释放并重开设备摄像头，1.2 s 内画布收到新帧；串口无 panic/栈溢出。设备摄像头本身在 `/ws/video` 的二进制回调恢复后持续出帧（画布 `320×240`、`68,799/76,800` 合法像素、1.2 s 前后亮度总和变化）。

## 色度错的是字节序，灰的是场景

`[实测，S3 2026-12-15]` 花屏（整幅椒盐色块、看不出物体）的根因是 RGB565 的两个字节顺序：`rgb565` 用 `from_be_bytes` 解传感器送来的高字节在前，而浏览器上行回面板的 `blit_gray565` 用 `to_be_bytes` 写，两处看着对称、实际把高低字节对调，颜色就成了噪声。`[测试]` `the_sensors_high_byte_is_the_red_half`（`0xf8 0x00` 必须是纯红，反读是暗蓝绿）、`the_browser_picture_reaches_the_glass_in_the_panels_byte_order`（`0x11` 半字节展宽后高字节在前）、`a_five_six_five_picture_decodes_to_the_colour_it_carried`（左红右蓝半幅各自解码出 `>120` 且压过对方 60）。

修好之后画面有真实结构，但仍可能是灰的——那是场景，不是链路。`[实测，S3 2026-12-15]` 同一场会话里 `[CAM] colour: gain 0x55, awb r/g/b 0x4f/0x40/0x7d, saturation auto 0x40 cb/cr 0x30/0x30`：全局增益 `0x55` 离开单位值 `0x40`（AEC 在动）、蓝增益 `0x7d` ≈ 1.95×（灯是暖光，AWB 在补）、饱和 `0x30` 对单位值 `0x20` 是 1.5×（没被自动压掉）。所以“灰”是这块暗场景本身近乎无彩，不是 AEC/饱和被关。读回走 `read_colour()`：page 2 取自动饱和与 Cb/Cr、page 0 取增益与 AWB，读完必须回 page 0，窗口写入在那里；`[测试]` `the_colour_registers_read_back_across_their_two_pages` 钉住这两页往返。

`iot-tool media video` 的判据随之换掉：`colour`（平均色度）与 `seam`（块缝）在暗场景里会误判，只作为数字打印；判失败的是 `colour-over-brightness`——近邻像素**色度步进大于亮度步进而亮度几乎不动**的比例，正常画面里颜色跟着明暗走，字节序错时每个像素都在跳色。`[实测]` 坏帧 9.5–13.7%、好帧（含极暗帧）0.0%，阈值 `> 0.04` 判失败；`[测试]` `a_picture_moves_its_colour_where_it_moves_its_brightness` / `colour_that_steps_at_every_pixel_reads_as_a_swapped_sample`。`luma < 24` 时明确打出“太暗无法判色”，不再拿亮度低当缺点。

## 流式上行参数（2026-12-23）

`[实测，S3 当时构建（旧固定帧率模型）]` 设备摄像头流 320×240 彩色 JPEG、质量 80、当时 `CAMERA_MIN_MS = 320`：`media video --secs 8 --fps 3` 24 帧 / 3.00 fps 稳态，单帧均值 11,401 B（10,967–12,675 B；另一次静态场景 7,673–35,433 B，均在当时的 40 KiB 上限内），帧间隔 333 ms 均值 / 583 ms 最大，色度离群 0%；`--fps 2` 12 帧 / 6 s = 2.03 fps，与请求节拍一致。浏览器上行当时改为 320×240 JPEG、2 fps 上限。2026-12-24 起改为资源档位/预算模型（见文末节），这些数字保留作旧模型历史对照，见 `https-ws.md` 同名日期节。

## 可选 JPEG 输出预设（2026-12-23）

`[测试]` 设备输出几何取 `160×120`/`256×192`/`320×240`（均为 16×8 的整倍数，JPEG 4:2:2 MCU 对齐），质量夹到 30..100（UI 选项 40/60/80/100，默认设备 80、浏览器 60），每帧上限 256 KiB，格式可选 4:2:2 彩色或单分量灰度；`encode_jpeg565_scaled` 从固定的 320×240 传感器帧缩到所选几何，灰度写 DQT/SOF/SOS 单分量头。`publish_remote_jpeg` 接受同一组上行几何，解码到共用 RGB888 工作区后最近邻缩放到 320×240 面板 RGB565；灰度 JPEG 也走同一路径。`media video` 探针显式请求设备默认值（320×240、质量 80、彩色），`video` lane 释放时相机设置复位，避免上一次会话的选择粘到下一次。

`[实测，S3 最终构建]` 实时切换 `0x13` 输出：`160×120` 灰度 q40 单分量约 1.05–1.14 KB/帧，`256×192` 彩色 q60 三分量约 3.7–4.8 KB/帧，`320×240` 灰度 q40 约 2.6–3.0 KB/帧、彩色 q80 约 9.6–10.2 KB/帧（同一直播场景）；非法几何 `200×150` 被忽略，几何保持原预设而同一消息里的格式字段照常生效。当时固定帧率模型下 `CAMERA_MIN_MS = 320` 仍夹住设备上行；2026-12-24 起改为资源档位/预算模型（见文末节），较小分辨率只减少编码/解码与链路字节，不改变档位语义。浏览器上行交替发送 `160×120` 彩色与 `256×192` 灰度 JPEG 时 lane 保持打开；玻璃上的最终显示未经人眼确认。

## 摄像头提速、资源档位与 footer 泄漏修复（2026-12-24）

`[实测]` 传感器上电表 `0xfa` 写 `0x00`（divide_by = 0）后整屏约 10 fps（见上节）；`PIXEL_CLOCK_HZ` 仍 24 MHz，20 MHz 会让 PLL 不锁。帧率提升不改读出窗口与视野：仍 ratio 5 读 1616×1208 阵列、输出 320×240 满视野，复位日志 `[CAM] sensor reports 320x240 out, read 1616x1208 at 0,0 ratio 5:5`。

`[测试]` 摄像头流改为板无关的 `ResourceTier::{Low, Medium, High, Unlimited}`（ID `low`/`medium`/`high`/`unlimited`，默认 `medium`）与 `StreamBudget { bytes_per_second, work_ms_per_second }`，不再有固定 fps 上限或 `fps` 请求字段：账本按时间累积，按实际 JPEG 字节与编码/解码耗时扣费，余额由负转正才允许下一帧，首帧直接允许，正余额封顶 1 秒，`Unlimited` 不设软件预算。`/ws/video` 的 `videoTier`/`remoteTier` 分别选择设备流与浏览器上行档位（未知 ID 忽略，缺省保持当前值）；`iot-tool` 的 `--tier` 和 UI 的两个下拉（`Device resource tier`/`Uplink resource tier`）只传档位 ID/名称，不承诺实际 fps；UI 移除 fps 控件、展示与 `DEVICE_FPS_MAX`/`UPLINK_FPS_MAX`，`MediaOptions`/`VideoAsk` 改传 `videoTier`/`remoteTier`。浏览器与工具按固定 100 ms 探测节拍发帧，由设备端 `upload_budget`/`StreamLedger` 按档位拒绝超预算帧。BSP `S3_BUDGETS`（与 `DEFAULT_BUDGETS` 相同）标定：设备流 `low` 5,000 B/s + 60 ms/s、`medium` 10,000 + 120、`high` 18,000 + 200；上行 `low` 4,000 + 50、`medium` 8,000 + 100、`high` 16,000 + 200；`Unlimited` 不设上限。对应测试：`tiers_round_trip_their_ids_and_the_unlimited_tier_has_no_ceilings`、`the_first_frame_is_allowed_and_a_later_one_waits_for_its_debt`、`both_budget_axes_gate_and_unconstrained_axes_are_ignored`、`unused_credit_is_capped_at_one_second_and_cannot_bank_idle_time`、`a_zero_charge_still_waits_for_the_measured_work_axis`、`a_media_message_selects_each_direction_tier_independently`、`the_camera_requests_carry_only_the_selected_tier_id`、`the_remote_probe_uses_a_fixed_neutral_cadence`，以及 UI `offers resource tiers and probes the uplink at a neutral cadence`、`gives each camera direction its own resource tier`。

`[实测，S3 最终构建，320×240 彩色 JPEG 质量 80，亮场景 luma 92–94]` 复位后用 `iot-tool media video --secs 8 --tier ...` 顺序实测四档：

| 档位 | 帧数 / 观测帧率 | JPEG 均值（范围） | 帧间隔均值 / 最大 | colour-over-brightness |
| --- | --- | --- | --- | --- |
| `low` | 4 / 0.49 fps | 10,661 B（9,265–11,602） | 2,039 / 2,078 ms | 0% |
| `medium` | 9 / 0.98 fps | 11,513 B（11,218–12,217） | 1,022 / 1,265 ms | 1% |
| `high` | 15 / 1.77 fps | 11,430 B（11,332–11,670） | 566 / 692 ms | 1% |
| `unlimited` | 31 / 3.87 fps | 11,437 B（11,317–11,691） | 259 / 515 ms | 1% |

观测帧率只作实测结果，不是任何档位的承诺；实际节奏由帧字节和编码耗时对预算的扣费决定。浏览器上行并发与固定 100 ms 探测节拍的入站负载限制见 `https-ws.md` 同日期节。

### footer 泄漏进 JPEG

`[实测]` 症状是浏览器查看设备摄像头时，JPEG 底部约 12 行间歇出现设备侧 UI 状态带（时间、`CAM`、波形等）。机制：ESP32-S3 的内部 DRAM 不经 D-cache（`soc_internal_memory_cached = false`），`FrameRing`/`SpiDma` 对内部 DRAM 帧缓冲做的 cache invalidate/writeback 是 no-op；面板与相机共用 153,600 B 的 `FRAME_ARENA`（内部 DRAM，`RING_FRAMES = 1`），`CONTENT_BOTTOM = 228` 以下 12 行（320×12 = 7,680 B）正是 40 个 3,840 B 描述符的最后两个。旧 `screen/camera.rs` 的 Stream 分支在 `FrameAdvance != Fresh` 时仍调用 `paint_footer` 写这 12 行，与传感器 DMA 正在填最后两个 descriptor 竞争；下一次 `Fresh` 编码从共享 buffer 逐像素读，便把刚写进去的 footer 编进 JPEG。

`[测试]` 修复把「采集活跃期间不得写 footer」抽成 `iot-core` 的 `CapturePass::{Running, Gated { readout, touched }}` 与 `footer_safe()`：`CameraFeed::capture` 在等待传感器帧（`Running`）时返回 `Running`，`Screen::paint_camera` 的 Stream 分支遇到 `Running` 立即返回，不调用 `paint_footer`；只在时钟已 `gate()` 的 `Gated` 拍允许 `paint_footer`，Fresh 路径先门控再编码发布，超时门控后也返回 `Gated { touched: true }` 强制重绘。回归测试 `a_running_capture_forbids_writing_the_footer_into_the_dma_buffer` 钉住 `Running.footer_safe().is_none()` 与 `Gated` 才可画。2026-12-30 起面板条带与相机 ring 已分开，`paint_footer` 只写面板条带，`CapturePass` 门控保留且独立 ring 的表面 `touched` 为 `false`。

`[实测]` 旧固件泄漏帧底部 12 行出现高亮像素（max 255、相邻像素 edge 20.5）；2026-12-24 最终构建在四档全部保存帧上检查底部 320×12（y = 228..239，亮场景）：max 209.8–232.0、mean 77.3–111.7、edge 2.48–4.54，无 footer 文字/图标。本地状态带仍在 `Gated` 拍经 `paint_footer` 更新（逻辑与原有 `FooterPrint`/`footer_damage` 测试不变）。

### 画质 100%、256 KiB 帧上限与 WebSocket 大帧修复

`[测试]` 质量范围由 30..80 开放到 30..100，UI 质量选项为 40/60/80/100，设备默认仍 80、浏览器默认仍 60。320×240 彩色 4:2:2 q100 的最坏随机噪声帧在 host 编码为 203,602 B，超过旧 128 KiB 候选；因此 `CAMERA_MAX_BYTES`、`REMOTE_JPEG_MAX`、`UPLINK_JPEG_MAX` 与两侧 WS 帧/接收缓冲统一按 256 KiB（262,144 B）设置。`a_full_size_quality_100_frame_fits_the_camera_cap` 用 320×240 随机 RGB565 断言 q100 帧 >128 KiB 且 ≤256 KiB，防止以后再把上限调回容纳不下完整画质的大小。

`[测试/实测]` 真机首次开 q100 时设备流 WS 被关闭。根因在 `web/ws.rs`：帧体 >65,535 B 时 `frame_in_place` 返回 `None`，`stream_video` 因此结束会话（q80 帧最大约 35 KB，从未触及）。修复把 `FRAME_HEAD` 从 4 增到 10，`frame_in_place` 与 `send_split` 对 >65,535 B 的 payload 使用 RFC 6455 的 64-bit 长度（127）格式；`web::ws` 的 `a_frame_is_laid_out_before_its_body_in_one_buffer` 覆盖 65,536 B 大帧的 10 字节头与完整 payload。

`[实测，S3 最终构建，unlimited 档，320×240 彩色 JPEG q100]` 修复后连续 10 s 出 17 帧，JPEG 字节 min 62,869 / mean 约 90,291 / max 189,512 B（全部 <256 KiB），帧间隔均值约 515 ms，首帧 1,613 ms；保存帧均解码为 320×240、3 分量 baseline。场景很暗（luma 约 10/255），所以帧字节低于随机最坏帧 203,602 B；q100 仍逐帧按 `StreamLedger` 档位预算扣费，不承诺实际 fps。

### 采集 stall 的传感器重置自恢复

`[实测日志]` stall 时串口出现 `[CAM] no descriptor completed in 420 ms, stalled at 0 of 40, peripheral running (re-arm 95..101)`，随后 `media: no camera frame reached the lane`。旧逻辑只 `rearm()` DVP 链，传感器本身仍不出帧；需要让传感器带电重新走软复位与完整上电表。

`[测试]` `SensorStart` 新增 `recover`，S3 板级实现调用 `Gc2145::reinit`（置 `running = false` 后重跑 probe、软复位与整张 `POWER_ON_REGS` 上电表），再重写窗口/镜像并重新读出 ID、几何与颜色。`check_stall` 在 `STALL_MS = 400 ms` 超时后按 `SENSOR_RETRY_MS = 5_000 ms` 冷却触发 `recover()`：成功清 fault/geometry 并 `rearm()`，失败置 `ready = false` 与 fault 并交由页面重试；每帧号前进（`pick.finished > self.finished`）清零冷却时间。`reinit_replays_the_reset_and_power_on_table_on_a_running_part` 钉住重置先于上电表重放且最终回到 RGB565。

`[未验证]` 本轮真机测的是正常运行与 q100 连续出帧，未再次诱发真实 stall 以观察 `[CAM] sensor reinitialized after a stalled stream` / `sensor did not recover from the stall` 日志；恢复链路目前由 `Gc2145::reinit` 单测与代码审查覆盖，真实停流后的复现仍留待台架触发。

## 160×120 源 + 独立 38,400 B ring + 面板条带（2026-12-30）

`[测试]` 相机源改为 **160×120 RGB565**、`FRAME_RATIO = 10`：读窗仍覆盖 1600×1200 阵列（160×120 是 1600×1200 的 1/10 抽取，算术上不裁视野），`FRAME_BYTES = 38,400 B`、`RING_FRAMES = 1`、`RING_BYTES = 38,400 B`、描述符 10 段（每段 3,840 B）。板级 `boards/lckfb_szpi_esp32s3/camera.rs` 用编译期断言钉住 `FRAME_WIDTH/HEIGHT × 2 == 面板 320×240`；`FRAME_ARENA` 是独立内部 SRAM 静态区 38,400 B，面板不再共享它。传感器 `set_window(160, 120, 10)` 的几何与画面 **待真机验证**（本节之前所有 320×240 ratio 5 的实测保留为历史对照）。

`[测试]` 面板改用 `boards/lckfb_szpi_esp32s3/mod.rs` 的 `PANEL_STRIP`（320×24×2 = **15,360 B** 内部 SRAM），`BAND_ROWS = 24`、10 带/帧；`Screen::new` 接受任意整行条带并断言 `strip.len() % stride == 0 && strip.len() / stride <= height && strip.len() > 0`。`ScreenSurface::flush_frame` 逐带调用 `ScreenPainter`，`ScreenTarget.band_top` 指定当前带，`Screen::paint_camera` 排队 pending 后由 `flush_pending` 用 `scale_rgb565_into_band` 把 160×120 放大 2× 到当前 320×24 条带、叠加读数/页脚，再经 ST7789 `write_band` 带窗口裁剪按 damage 下发。两块静态区合计 53,760 B，较原 153,600 B 少 99,840 B。

`[测试]` 条带目标下 `paint_measured` 跳过整屏 clear/set_damage，每带从 ground 整带重绘，`AppPainter` 只在最后一个带提交 `last`/`print`/`layout`/`footer` 并以同一整帧级 damage 让 `flush_pending` 判断发送区域；滚动路径不做 `scroll_blit`（`Source::Diff` + `scroll_damage` 的 `ship` 集合），整帧 host/offscreen 路径保留原 scroll blit。`RemoteOutput` 在条带目标下懒分配整帧聚合各带后才交付 capture/remote（相机资源优先原始 sensor 像素），避免把单条带当整帧。

`[实测，2026-12-30 本机构建验证]` 新静态区尺寸由链接产物确认：`moon run iot:tool -- elf symbol FRAME_ARENA` 报 `+0x9600`（38,400 B），`PANEL_STRIP` 报 `+0x3c00`（15,360 B）；`moon run iot:tool -- elf stack` 报主栈 165,656 B、floor 57,344 B、headroom 108,312 B（旧 153,600 B 布局下为 65,328 B / 余量 7,984 B）。链接通过（`moon run iot:image-s3`，App/part. size 5,793,776/6,291,456 B）；`moon run iot:check-s3`、`iot:check-c6`、`iot:check-host` 通过，`cargo test`：iot-core 168 + 10 integration、iot-app lib 820、test-bsp 112、test-nopage 222 全过。**本条不是台架测量**：硬件帧率/画面/条带 SPI 计时、160×120 ratio 10 视野与 `camera-probe` 真机输出均未复测，留待下一轮烧录。
