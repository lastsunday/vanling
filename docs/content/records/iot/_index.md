+++
title = "IoT 实现记录"
weight = 10
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# IoT 实现记录

Vanling 自有 ESP32 固件（`apps/iot`）的当前约束、陷阱与被否方案。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。系统说明在[开发文档 / IoT 固件](@/development/iot/_index.md)。

## 发现速查

结论优先；数字只在它就是结论时保留。依据标注沿用正文：`[测试]` 有单测，`[实测]` 有硬件测量，`[据称]` 未复现。

### 摄像头（GC2145 + ST7789）

| 发现 | 结论 |
| --- | --- |
| 视野怎么算 | **输出宽 ÷ 阵列宽，与寄存器取值无关**；已实测 ratio 5 下 320×240 读满 1600×1200；当前固件输出 160×120、ratio 10（算术上仍读满阵列，待真机验证） |
| bins 与帧率 | 同一个开关的两面：本仓写 `0x00`（满视野；旧 `0xfa = 0x10` 下 4.5 fps，`0xfa = 0x00` 后约 10 fps）；`0x01` 帧率高但视野窄 |
| ratio 档位 | 已实测 ratio 5 读满整个阵列；ratio 1 不出帧，3 欠采样；ratio 10 待真机验证 |
| 标量模式 `0xfd` | 帧率翻倍但视野更窄；不写，留在上电表 `0x00`，只读回确认它是关的 |
| `0xfa` 分频 | 上电表最后一条从 `0x10` 改 `0x00` 后整屏 5.0→10.5 fps，视野与像素不变；`0xfa[7:4]` 是 divide_by |
| 环形描述符链 | **已撤回，保留线性链**：外设不走完第一圈就停 |
| 线性链丢字节 | 丢 1 字节后每行错开一行（移动条带），所以 ring 必须整帧大小（当前 160×120×2 = 38,400 B） |
| PSRAM ring | **永远写乱**：esp-hal 无法表达 `internal SRAM only` |
| 相机 ring / 面板缓冲 | **已拆开**：`FRAME_ARENA` 38,400 B（160×120 ring）+ `PANEL_STRIP_A/B` 各 15,360 B（320×24 双条带，10 带/帧），合计 69,120 B，比旧 153,600 B 共享 arena 少 84,480 B；双条带乒乓，规划帧按 damage 只画命中条带、不做 `scroll_blit`，远程按 damage 聚合整帧；Widgets 页实测 50 fps（held 48%，worst render 11–13 ms） |
| 媒体资源档位 | 设备流与浏览器上行各有 `low`/`medium`/`high`/`unlimited` 四档，档位只给每秒 JPEG 字节与执行器工作毫秒预算，不承诺实际 fps；`Unlimited` 不设软件预算，S3/默认标定为设备流 5,000/60、10,000/120、18,000/200，上行 4,000/50、8,000/100、16,000/200 |
| 像素时钟 | 固定 24 MHz（RGB565 每像素 2 PCLK）；改 20 MHz 时 PLL 不锁，画面结构对、内容全是噪声且寄存器读回正常 |
| 反复进出 Camera 页 | 链每次重建且建起来就堵；render 侧占用 8% → 29–36% |
| 进页空窗 | 旧分频实测约 192 ms；`0xfa = 0x00` 后新空窗未单独复测，用过渡帧 `CAMERA WAIT` 缓解 |
| 面板读回 | **面板没有 MISO**，寄存器读回全是 `0x00`，只能目视验证 |
| 帧缓冲持有者 | `FrameOwner` 三变体，第四种组合不可表示（曾用两个标志导致永久卡死） |
| 流式 footer 泄漏 | 曾因面板与相机共用内部 DRAM 帧缓冲，DMA 活跃时写底部 12 行会被编进 JPEG；现两者独立存储，`paint_footer` 只写面板条带，`CapturePass` 仍只在门控后的 `Gated` 拍绘制 |
| 面板双缓冲 | **否决**：PSRAM 暂存换 +16% 帧率，核心占用 40%→84%，Wi-Fi 关联窗口出现 674 ms 一帧 |
| 呼吸重绘 | **已解耦**：整屏重绘的触发者是灯呼吸而不是页面；普通页 40% → 0–1% |

### 音频（ES7210 + ZTS6216）

| 发现 | 结论 |
| --- | --- |
| 采集路径可否节流 | **不可**：环只有 `sample()` 排空，批到 30 s 就是环撞满 + I2S 停机 |
| `Off` 的实现 | 必须在消费端主动 park 链，不能只是不 poll |
| 静音判定 | 必须读作「没变化」，否则整条 diff 链空转 |
| 设备边际代价 | 差分得的是「这个设备在这个场景里的增量」，不能当固定代价引用 |
| 节流的效果 | 不省设备总量，只是把执行器从一处搬到另一处 |
| poll 侧缩放 | 按实际节奏缩放才与实测对上 |
| 量化噪声 | 会喂出 **65 dBA 的假底噪**，dBA 表需对原始表换算 |
| SPL 标定 | `0 dBFS = 102 dB SPL` 是这一颗麦克风的值 |

### 运动（QMI8658A）

| 发现 | 结论 |
| --- | --- |
| tap engine | **不可用**，敲击判定改在 core 侧；能力集不声明 `TAP` |
| 敲击门限 | 用**原始幅值**，不减重力估计 |
| aLPF 滤波器 | **实测无关，关掉**；改回打开必须同时重标门限 |
| No-Motion | 是**电平不是事件**，只发布 0→1 上升沿 |
| 摇晃判据 | 比较矢量残差并数**过零次数**，不是门限之上的时间 |

### I²C 传感器

| 发现 | 结论 |
| --- | --- |
| 总线 | 产品共享 100 kHz 总线（启用 `sensors` 时整条降速）；PCF8591 只保证标准模式 |
| PCF8591 读 | 第一次单字节读是上一次结果，等 1 ms 后再读一次 |
| DS3231 OSF | OSF 置位只报 degraded，不挡读数；日期要自行对时并清标志 |
| DHT12 | 5 字节帧校验，温度符号位在字节 2 bit7，读取间隔 ≥2 s |
| 台架扫描 | 100 kHz 扫到 `0x48`/`0x5C`/`0x68`/`0x77`；PCF8591 四路均 `132`，输入未接已知源 |

### 输入与触摸

| 发现 | 结论 |
| --- | --- |
| 页面循环 | 硬件上正确；**`[DISPLAY]` 的 2 秒窗口看不出页序**，据此判断「页面在乱跳」是错的 |
| 四路轮询 | 只有 capture 可关；交互路径按设计不可关 |
| 交互地板 | 与需求无关的理论下限，不是调优空间 |
| I2C 速率 | 100 → 400 kHz，输入侧持有砍半 |
| 触摸坐标 | 必须过一次转置 + 镜像；`IDENTITY` 一直是错的 |
| 抬手后立刻落下 | 不是同一根手指：漏拍用更小的重获半径，页面在 Release 清 latch |

### 回声消除

| 发现 | 结论 |
| --- | --- |
| 公开验证录音 | **没有。**乐鑫录音、AEC-Challenge、G.168 都不可用 |
| ERLE | **不是**那份数据集的指标 |
| G.168 | 方向对但誊录不可验证 |
| 验收基准 | **同一条路径上的离线最优**（当场解最小二乘） |
| 15 dB 那道闸 | **是对路径说的，不是对算法说的** |
| 生成的路径 | 必须有直达反射，否则延迟搜索锁不住 |
| 冻结 | 拦得住持续损伤，拦不住起始 |
| CPU | **先量时钟**：当时整块板跑在 80 MHz，不是 240 |
| 分块自适应 | 每 4 个样本更新一次系数，过了 |
| 频域 MDF | 量完就删：变换一项就超预算 1.8 倍 |
| 第二核 | 数字逐位相同，瓶颈是两个核共享的 |
| IRAM | 也不是，取指不是瓶颈 |
| 剩下的 | 内存系统本身 |
| 延迟搜索 | 能单独撑爆 30 ms 的界；栅格抽稀已否 |
| 240 MHz | 跑通，控制台全程正常 |
| 数据缓存 | 走不通，esp-hal 无 API |
| FPU | 这个 target 的 FPU 是关的，浮点走软件模拟 |
| 代价 | 3,040 B RAM（板上） |

### 硬件约束

| 发现 | 结论 |
| --- | --- |
| 电源管理 | **还没有 PM，所以没有时钟源锁是对的**；但顺序不能反 |
| light-sleep | 外设被时钟门控且不产生中断，依赖外设中断的驱动必须持 `NO_LIGHT_SLEEP` |
| 共用 MCLK | 发送单元驱动引脚、采集被强制从属，方向不可交换 |
| 主任务栈 | 随摄像头进产品而变，以链接 ELF 符号为准；下限由 `ENSURE_MAIN_STACK_MINIMUM` 钉住 |
| esp-hal 栈溢出 watchpoint | 会误触发，不能当溢出判据 |
| 冻结/崩溃重启 | RWDT 分启动、运行两次武装；连续第 5 次崩溃复位后进安全模式，仍提供 Wi-Fi 只读诊断页 |
| 数据缓存 | 默认 64 KiB ⇒ reclaimed 区为空；压到 32 KiB 换回 32 KiB |

### 网络（Wi-Fi）

| 发现 | 结论 |
| --- | --- |
| 本世代有无 TCP/IP 栈 | **没有 lwIP/esp-netif**；替代物是 `esp-radio`（L2）+ `embassy-net`（smoltcp） |
| 「连上」的定义 | **拿到地址才算**，关联 ≠ 连上 |
| 三个阶段的预算 | 扫描/关联/DHCP 是三份，合并成「连接中」就看不出哪段慢 |
| 连接默认值的坑 | 快速扫描取第一个匹配 ⇒ 强的同名 AP 一次认证失败就被换成弱的 |
| **DRAM 预算** | `dram_seg` 只能再拿 12,344 B；驱动堆 8 KiB + 32 KiB reclaimed |
| **PHY 标定恢复** | S3 上是 `todo!()`，但实测这条路走不到；`phy_init` 分区**保留**，驱动首次开机在此写标定 |
| 分区表 | espflash 默认 factory 1 MB 不够；两块板的 factory **都是 6 MB** |

### HTTPS、WebSocket 与媒体

| 发现 | 结论 |
| --- | --- |
| 为什么是 `vanling.local` | `getUserMedia` 只认 secure context；证书签不了 DHCP 地址，所以站点用域名，固件自带 mDNS 回答 A |
| 媒体通道 | 两条 WebSocket 上 `0x11`–`0x15` 五条二进制 lane；设备视频是 320×240 彩色基线 JPEG（默认质量 80、30..100，256 KiB 上限，可选 160×120/256×192 与灰度），浏览器上行是 320×240 JPEG（256 KiB 上限，设备解码缩到 320×240 面板），两条方向各有独立的 `low`/`medium`/`high`/`unlimited` 资源档位（按每秒 JPEG 字节与执行器工作毫秒预算扣费，不承诺 fps），音频是 16 kHz Opus（实时 24 kbit/s，20 ms 一包约 61 B ≈ 3 KB/s），文件播放走 `0x15` 批量（文件 48 kbit/s、每批 ≤200 包且整帧 <32 KiB，S3 控制 RX 33 KiB）；每控制连接有独立 live/file 混音通道，提示音与任意流独立完成 |
| 扬声器可观测 | `{"t":"speaker","query":true}` 除 `samples`/`dropped`/`flushes` 外还报 `rejected_batches`（整批被拒的 file 批次）与 `pcm_underruns`/`pcm_underrun_ms`（中途断供后恢复的 PCM 缺口，不含尾部释放与 flush 丢弃） |
| 设备摄像头何时出帧 | **由 `WANT_VIDEO`/`WANT_REMOTE` 决定，与当前页无关**；流结束重画用户页，音频也不受页面约束；`iot-tool media page` 在 Menu 页实测出帧 |
| 证书私钥 | 所有构建共用一把，仅限局域网；上游 `rustls-rustcrypto` 自己声明不能用于生产 |

### 日志

| 发现 | 结论 |
| --- | --- |
| 默认级别 | `info` 只留**事件**，稳态可以长时间零行，静默不是死机 |
| 一个旋钮 | `IOT_LOG_LEVEL`，认不出的名字退回 `info` 而不是静音 |
| 周期遥测 | 帧成本、栈水位、feed 节奏、链路心跳、扫描列表全在 `debug`；`[PLAY] cadence` 带窗口内 `PCM underruns`（次数与 ms），晚到 gap/新欠载/节奏 <95% 时升为 `warn` |
| 删行买到什么 | **不是 CPU，是读的人的时间** |
| 标签 | **一个模块一个标签**，不是一种外设一个 |
| 系统日志落盘 | 固定 8 KiB 行环 → `logs/system-YYYYMMDD.log`（无时钟 `system-uptime.log`），完整行、默认 512 KiB 分段、30 s（5..600 可调）或 4 KiB 刷盘、WARN/ERROR 完整行立即刷盘、30 天/2 MiB 保留（可调）；只处理 `logs/system-*.log`，活动文件经 `FilesHub::protect_writer` 保护；`LogConfig` 含 `enabled` 开关（默认开，关闭标志存 flush 高位，旧记录兼容），设置存 creds v2 并经 WebState/manifest/System 面板 UI 调整；关闭会 flush/关闭活动文件并排空行环、保留旧日志；阶段 4/5 原版 S3 真机落盘与 `/ws` 下载已测；后续 S3 ELF 真机确认默认 30 s/开关持久化（关闭后文件 10 s 不增长、跨复位保持）与既有 key 保持，WARN/ERROR 立即刷盘与缺 key 自动写盘未真机触发 |

### 存储（TF 卡）

| 发现 | 结论 |
| --- | --- |
| 裸读 | SDMMC 1-bit 20 MHz 多块 2.07 MB/s 贴近线速；单块 exFAT 452 µs/块、FAT32 470 µs/块 |
| 文件后端 | `exfat-embedded` 0.2.0 支持 exFAT 与 FAT32、长文件名；宿主测试同一套语义，真机台架卡先后验证 FAT32 与 exFAT（经一次性破坏性 `sdcard-format-probe` 格式化后复测） |
| 文件读写 | `Storage` 逐次 open/close：FAT32 追加 24.6 KB/s、读回 119 KB/s；exFAT 追加 165.5 KB/s、读回 489.7 KB/s（格式/分区/容量同时变化，非单变量对比）；TF 录音 4 KB 批量追加 16.8 KB 用 59.9 ms |
| 小操作与容量 | FAT32 建目录约 280 ms、小文件约 309 ms、首次 `space` 1.92 s；exFAT 145/174 ms、64 ms；按写入者追加长文件，不按事件建文件 |
| TF 录音 | 固定 8 槽 VLR1 容器 `recordings/recording-0..7.vlr`；卡不可用回退 flash；满槽/满卡拒写且不删旧；不迁移 flash 旧录音；探针 200 帧写 60 ms、逐帧读 641 ms、载荷读 54 ms |
| 文件管理 | 设备侧 `FilesHub` 经 `/ws` JSON `files` verbs + 二进制 lane `0x18`/`0x19`（2 KiB 块、8 KiB 窗口、全局 ≤1 上传 + 1 下载），上传 `.part` 暂存与显式 `overwrite`、活动录音/上传/日志写入者保护和隐藏点文件拒绝；设备端 `PageId::Files`（仅 `backed.files`，Devices 菜单紧邻 System）经 `FilesService`/`FilesSystem` 在协调器 tick 做列表/删除/新建目录/重命名/录音播放，渲染不碰 SD，3 行触控布局（44 px 行与按钮、56×44 重命名/删除）；iot-ui 文件页覆盖列表/网格、多选、拖放上传、`.vlr` 原件与 `.opus` 转换下载、预览、浏览器侧 ZIP 归档（可转换录音、分页递归、进度/取消、ZIP32 限制）与乐观更新，系统日志开关与四项设置移入 System 面板；宿主/前端测试通过，阶段 4/5 原版 S3 真机 `/ws` 端到端已测（列表/mkdir/上传/覆盖/零字节/下载/rename/递归删除）；后续 S3 真机通过 `/ws` 验证日志开关与状态读取，触控页、源 `.vlr`/ZIP 下载与日志设置 UI 未真机走查 |
| 系统日志 | 保留 `file_log` 的 `AppendFile`，删除 `CsvLog`/传感器 CSV；芯片固定 8 KiB 行环由协调器 tick 排空到 `logs/system-YYYYMMDD.log`（无时钟 `system-uptime.log`），完整行、默认 512 KiB 分段、30 s/4 KiB 刷盘、WARN/ERROR 立即刷盘、30 天/2 MiB 保留（可调），活动文件经 `FilesHub::protect_writer` 保护；`LogConfig.enabled` 开关默认开、存 creds v2 高位兼容旧记录，关闭时关闭活动文件并排空行环且保留已有日志；设置走 WebState/manifest 与 System 面板 Switch+四个 NumberInput；阶段 4/5 原版 S3 台架卡列出并下载 13,118 B/175 行日期日志与 1,994 B/24 行 uptime 日志，活动删除/重命名返回 `busy`，旧 `sensors.csv` 保留；无卡/满卡/跨天/30 天及立即刷盘为宿主测试；后续 S3 真机确认 `log-config` 关闭持久化到复位且日志文件 10 s 不增长、默认 30 s、重新开启恢复 |

## 探针

每个探针是独立 bin，把框架的一层单独接到真硬件上。改驱动之前先看这里——「哪个问题跑哪个探针」在这一层就该结束。

产品固件**产生不出**探针能产生的那些输入：整机五页四设备全是 `Continuous`，所以产品上永远拿不到 `(配置 × 节奏)` 矩阵里除默认格以外的任何一格。

| 探针 | 回答什么 |
| --- | --- |
| `demand-probe` | 运动设备每格配置 × 节奏，各值多少 |
| `camera-probe` | 相机取到帧、面板逐像素写出，画面有没有被替换 |
| `audio-probe` | 放音链路独占运行时的稳态 |
| `multicore-s3` | 启动第二核能否在主栈底下存活 |
| `aec-probe` | 线性回声消除跑一个音频 tick 要多少时间，L = 16/32/64/128 |
| `clock-probe` | 运行期切 CPU 频率要多少、切完谁还准、切完核 1 怎么样 |
| `wifi-probe` | 射频与 IP 栈能不能立起来，这块板的 DRAM 预算够不够 |
| `sensor-probe` | 四个台架 I²C 传感器在 100 kHz 总线上能否扫描、自检并连续出数；产品共用同一总线 |
| `sdcard-probe` | TF 卡在 SDMMC 1-bit 下能否识别、挂载 exFAT/FAT32，块/文件读写与元数据扫描代价多少 |
| `recording-probe` | TF 录音容器在 S3 exFAT 上的 start/批量 append/reopen/逐帧与载荷读/delete 耗时与数据校验 |
| `sdcard-format-probe` | **破坏性一次性台架准备**：擦除 S3 TF 槽的卡、格式化为 exFAT 后再跑验证 |

```sh
moon run iot:probe-demand-s3 && moon run iot:flash-probe-demand-s3
```

`probe-*-s3` 只构建，`flash-probe-*-s3` 才烧录；端口在 `moon.yml` 的命令里。`wifi-probe` 两个芯片都有（`-s3` / `-c6`）：C6 那条用**普通复位**而不是 `-a watchdog-reset`（原因见 `@/development/iot/flashing.md`）。

`wifi-probe` 的凭据是**构建期输入**：

```sh
IOT_WIFI_SSID=home IOT_WIFI_PSK=secret moon run iot:probe-wifi-s3
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-probe-wifi-s3
```

不设这两个变量它照样能跑，只是会说「这个构建没有让我连任何东西」——那是「扫描本身通不通」的答案，而**不会**假装自己是一次连接测试。两个名字在 `scripts/iot-xtensa.sh` 的 `FORWARDED_ENV` 里，宿主测试 `build_env.rs` 会在「读了却没转发」时失败构建。

**探针每次 `check-s3` 都编一遍，只编不链。** 没有编译它们的探针会烂在原地：每个都自己调 bring-up 或芯片 API，框架一改就编译失败，而没人会注意到，直到某天在台架上要用。**探针与产品的分界线会无声地被挪动**：两边各自都还能编译，所以编译期抓不到漂移。改动若触及探针调用的框架路径（`poll_plan_of`、`MotionConfig::for_mode`、驱动入口），把探针烧一次当作证据。

## 检查任务

`moon` 按内容哈希缓存。不写 `inputs` 时默认把**项目下的每个文件**都算进去；写了 `inputs` 是**替换**而不是叠加。所以经仓库根脚本编译的任务（`check-s3` / `check-features` / `probe-*-s3`）必须显式点名那个脚本，否则改分派脚本不会让缓存失效。详见[检查任务与缓存记录](@/records/iot/tasks.md)。

## 各记录正文

| 章节 | 内容 |
| --- | --- |
| [放音实现记录](@/records/iot/playback.md) | `Cp0Disabled`、总混音器通道与 3 秒淡出、被否方案、feed 节拍归属、ISR/协作侧拆分、音效配方 |
| [硬件约束记录](@/records/iot/hardware-constraints.md) | 共享 MCLK、栈容量、看门狗与安全模式、字模与面板度量 |
| [摄像头实现记录](@/records/iot/camera.md) | 视野算术、bins、PSRAM 不可用、面板接线、链重建 |
| [面板双缓冲记录](@/records/iot/panel-buffering.md) | 双缓冲实测与否决、呼吸重绘解耦 |
| [音频实现记录](@/records/iot/audio.md) | 静音判定、采集链、边际代价、标定、dBA |
| [Wi-Fi 实现记录](@/records/iot/wifi.md) | 无 lwIP、拿到地址才算连上、DRAM 预算、PHY 标定 `todo!()` 但走不到 |
| [运动实现记录](@/records/iot/motion.md) | 敲击判定的被否方案、门限来源、No-Motion 是电平 |
| [输入与触摸实现记录](@/records/iot/input.md) | 页面循环、四路轮询、触摸坐标变换、指针与滚动 |
| [滚动条三态、淡出与越界缩短记录](@/records/iot/scroll-bar.md) | 三态、600 ms 保持 + 300 ms 淡出、越界缩短、Scroll 演示页 |
| [HTTP 客户端与 HTTP 测试页记录](@/records/iot/http.md) | 词汇在 core、定长 URL、4 路并行与 socket 预算、标题行徽标 |
| [设备网页实现记录](@/records/iot/webui.md) | 多设备控制台与 manifest 导航、懒加载与 gzip 预算、开机持久化设备 key、AP/STA 服务、静态栈与路由表 |
| [HTTPS、WebSocket 与实时媒体记录](@/records/iot/https-ws.md) | 证书与 mDNS、rustls unbuffered、`describe`/manifest 与状态 diff、媒体帧、音量映射 |
| [回声消除实现记录](@/records/iot/aec.md) | 验收基准、延迟搜索、CPU 预算、被否方案 |
| [运行期改 CPU 频率记录](@/records/iot/clock.md) | 越界写寄存器、切频代价、表跟着芯片走 |
| [TF 卡（SD 卡）探针记录](@/records/iot/sdcard.md) | 1-bit 裸读、exFAT/FAT32 后端与实测、长文件名、空间扫描、TF 录音存储、文件管理、系统日志与设备 Files 页、读卡并发与保护、未测项 |
| [本地媒体实现记录（文本 / 音乐 / 视频）](@/records/iot/local-media.md) | 分区与解码器选型、文本阅读、WAV/Opus/MP3/FLAC 音乐、MJPEG 视频双缓冲与 10 fps 上限、仲裁与保护、真机读数与未测项 |
| [高级组件与 Feed](@/records/iot/widgets.md) | 组件/页面分层、`LocalPage`、手势与滚动、被否抽象 |
| [页脚时钟与 SNTP 记录](@/records/iot/time.md) | 时间来源降级、3 秒瞬时提示、页脚布局、SNTP 报文与实测 |
| [检查任务与缓存记录](@/records/iot/tasks.md) | moon 缓存键、`check-features`、C6 检查改宿主 |
| [日志实现记录](@/records/iot/logging.md) | 默认 `info`、单点持有、事件/遥测/越界三档、固定行环、系统日志轮转/保留/设置与实测 |
| [远程屏实现与测量记录](@/records/iot/remote.md) | 镜像/场景双通道隔离、共享 view/lease、Host 场景/镜像测量、2026-12-28 语义控件移除与 page-model 重命名、未实测项与延后项 |
| [I²C 传感器驱动、Env 页、Clock 页与 RTC 校时](@/records/iot/sensors.md) | 四个驱动与产品共享 100 kHz 总线、12 槽轮询、固定 UTC 偏移与本地时间、Env 缺失槽开关、Clock 页写入结果、DS3231 完整日期时间校验、台架读数与未验证项 |
