+++
title = "Wi-Fi 实现记录"
weight = 45
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# Wi-Fi 实现记录

`apps/iot` 的 Wi-Fi 链路：从「扫到哪些网络」到「拿到一个地址」。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 这个世代没有 lwIP

`[据称，用两条独立途径查证]` esp-hal 1.2 / esp-rtos 0.4 这一代**没有 TCP/IP 栈 crate**：crates.io 上 `esp-netif`、`esp-lwip`、`esp-network` 都返回 404，`esp-hal` 仓库与 `CHANGELOG.md` 里没有 `netif` / `lwip`，示例全走 `embassy-net`。

| 层 | crate | 做什么 |
| --- | --- | --- |
| 射频 | `esp-radio` | Wi-Fi 驱动（L2），`esp-wifi-sys-<chip>` 装预编译 blob |
| 协议 | `embassy-net` | smoltcp：DHCPv4 / IPv4 / TCP / UDP / DNS |

`esp-radio` 的 `wifi` feature 自带 `embassy_net_driver::Driver` 实现，所以「拿到地址」是把两层接起来，不是写协议。版本钉死 `=1.0.0-rc.0`（2026-12-09），配 `esp-hal 1.3.0` / `esp-rtos 0.5.0`；rc.0 的默认 `ControllerConfig` 才与 ESP-IDF 对齐，并新增 `WIFI_TX_RETRY`（见下）。

## 内存：S3 三笔，C6 一笔

### 驱动的堆

`[实测]` `esp-radio` 是闭源 blob，通过 `malloc` 分配，符号必须落进最终镜像。两颗芯片**总数不同、分法不同**：

| 芯片 | 驱动堆 | 峰值用量 | 余量 |
| --- | --- | --- | --- |
| S3 | **48,640 B** = 15.5 KiB `dram_seg`（16 KiB − 512）+ 32 KiB reclaimed | 34,340 B | 14,300 B |
| C6 | **49,152 B** = 一块 `dram_seg` | 35,028 B | 14,124 B |

`[实测，2026-12-14，esp-radio rc.0]` S3 上 `driver heap 14300 B of 48640 B left after init`——峰值 34,340 B，比 beta.1 时代的 33,332 B 只多约 1 KiB，余量却从 7.6 KiB 翻到 14.3 KiB，靠的是把 `dram_seg` 那一半从 8 KiB 提到 15.5 KiB。

`esp-radio` 文档的 station 堆需求是 **47–57 KiB**（默认 `ControllerConfig`，6 个动态 RX buffer 正是本仓取值）；32 KiB 会让 `esp_wifi_init` 直接 `OutOfMemory`。调大 `DYNAMIC_RX_BUFFERS` 或 `STATIC_RX_BUFFERS` 是两颗板一起付账。

- **reclaimed 区**（`0x3FCF0000` 以上）是二段 bootloader 留给 flash cache 的 DRAM，esp-hal 把它留给堆；大小 = 64 KiB − 数据缓存，默认 64 KiB 缓存时**这段是空的**。`scripts/iot-xtensa.sh` 把缓存压到 `32KB`，换来 32 KiB。`ESP_HAL_CONFIG_DATA_CACHE_SIZE` **不能**进 `.cargo/config.toml`：esp-config 把对该芯片不生效的选项当未知选项直接失败，会把 C6 构建炸掉；它放在脚本里并**按 `--target` 判定**。
- **`dram_seg` 那一半只有 15.5 KiB**：blob 的 IRAM 代码（31,980 B）要在 `dram_seg` 里照它的大小再留一份镜像；静态量越过 `RWDATA` 时链接报 `stack.x:13 cannot move location counter backwards`。把 `INTERNAL_BYTES` 改回 32 KiB 可一行复现。`[实测，2026-12-14]` 15.5 KiB 是 rc.0 下能链接的上限：再往上 `esp-bootloader-esp-idf 0.7.0` 的 `dram2_seg` 起点下移，主栈被压到下限以下。
- 两块都标 `MemoryCapability::Internal`：驱动的 pbuf 池要走 MAC 的 DMA，那条路到不了 PSRAM。
- **代价**：面板与相机 DMA 在没有一半数据缓存的情况下跑。面板整帧是 DMA 写、渲染工作集在内部 DRAM，量过的路径不读它；但 `[INPUT]` 的 17–25 ms 与 AEC 数字是 64 KiB 缓存时代量的，换缓存后要重测。
- **`TX_QUEUE` 仍由这 48 KiB 决定**：一帧在驱动里要占一份约 1.5 KiB 的拷贝。rc.0 的 `WIFI_TX_RETRY`（默认开，`.cargo/config.toml` 显式钉住）把被拒的帧留在队列里等下次轮询，不再静默丢；beta.1 下同样的堆压力表现为「帧交出去了、线上没有」，只能靠 TCP RTO 重传，190 KB 的资源 60 s 只走 26 KB。`log-04` 对这条拒绝只多一句 `warn!`，但要 4.1 KB 静态 RAM，本板 `stack.x` 当场报 location counter 倒退，所以它是关的。`DYNAMIC_RX_BUFFERS` 同理：24 个按 1.6 KiB 一只要 38 KiB，正好把这 48 KiB 吃干，本仓保持 4。

### app 的堆

`[实测]` S3 的 64 KiB Rust 堆搬进 **8 MB octal PSRAM**，否则装不下 Wi-Fi。`chip_init_at` 顺带映射 PSRAM（`Psram::new(PSRAM::steal(), PsramConfig::default())`；`steal()` 拿到的是同一个 handle，绕开 partial move），`main` 再把堆指过去。映射完**必须自己验**：步长 7 的图案写读两端各 4 KiB。PSRAM 时序错了不 panic，是「十分钟后随机崩」；三种结果分开报（没有窗口 / 有窗口但读不回 / 可用），产品在第二种报错复位。`PsramConfig::default()` **不填 core clock**：S3 的 SPI0/SPI1 挂在 APB 上，钉一个不是源的时钟只会算错。

C6 **没有 PSRAM**（esp-hal 的 `psram` 按 `soc_has_psram` 编译），app 堆是芯片层一块 128 KiB `dram_seg` 静态量（2026-12-12 由 64 KiB 提上来：STA 页面服务器一笔 37,760 B 的分配在 64 KiB 下失败；主栈仍有 ~155 KiB，下限 57,344 B）。入口点只有一句 `init_heap`，窗口从哪来、`bytes` 是否超出、要不到时复位并留原因，都在芯片层。

### `ungate_radio`

`[实测]` esp-radio 1.0.0-rc.0 的射频初始化负责开 modem 时钟、给 WiFi 域上电、脉冲复位、取 RTC 唤醒锁，**全 crate 没有调用者**。本板实测停在 `APB_CTRL.wifi_clk_en = 0xfffce030`、`dig_pwc` bit 17（`wifi_force_pd`）= 1。`chip-esp::ungate_radio()` 代做这几条写，`take_wifi()` 之前调用，实测 `0xfffce030 → 0xffffdfdf`、`0x20000 → 0`。

**它没有让扫描变稳**（改前 0/0/1，改后 0/1/1/1/1/1 与 1/1/0/1/0/1），所以射频电源/时钟不是扫描抖动的成因。保留是因为谁也不该让驱动跑在上电状态没人设的射频上。

C6 上这个 arm 是**空函数**：`init_clocks()` 注释写着 `// done in esp-hal`、`reset_wifi_mac()` 空、`enable_wifi_power_domain()` 整段被 `cfg(not(any(soc_has_pmu, …)))` 去掉，而 C6 有 `soc_has_pmu`。剩下真正要写的时钟位由驱动自己写。

## 静态墙：装箱的是按值携带的大件

`[实测，2026-12-14，rc.0 + 新链接脚本]` 主栈跨度 `_stack_start_cpu0 − _stack_end_cpu0`，下限由 `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM` 钉住；当前 **65,328 B（`0x3fcd97e0..0x3fce9710`），下限 57,344 B，余量 7,984 B**，引导路径实测峰值 29,336 B。`esp-bootloader-esp-idf 0.7.0` 把 `dram2_seg` 上沿从 `0x3FCED710` 收到 `0x3FCEB710`，`ROM_BOOT_STACKS` 从 `0x4000` 改为 `0x2000`，跨度因此从 91,960 B 掉到 65,328 B；`_stack_start_cpu0` 未动。量它认 `_stack_end`，不认符号和（节对齐会让逐符号求和与位置计数器差几百字节）。Audio 页在旧跨度下的峰值是 38,152 B，换跨度后还没重测。细节见[硬件约束记录](@/records/iot/hardware-constraints.md)的「主任务栈容量」。

会撞墙的三类大件，修法都是**装箱一次**：

- `Store` 约 1 KB，被 `link` / `safe::run` 这些同一个任务的 `async fn` 按值携带时，每个帧都变成 `__embassy_main::POOL` 的静态量；改成 `Option<Box<Store<R>>>` 后只涨 976 B。
- 设置页四个循环的 future 连 socket 缓冲共 7,432 B，`Box::pin` 把它搬去堆。
- `ScanHistory` 约 700 B 同理。列表槽（`Retained<ApList>`）一度装箱，台架上以每轮一次的分配打死过 S3，现已回到静态量。

## 扫描：一次不是测量

`[实测]` 同一个镜像连刷三次，第一次扫描分别返回 0 / 0 / 1 个 AP；连扫 6 轮：开机 A `0,1,1,2,2,1`，开机 B `1,1,1,2,0,0`。**条数在同一次开机里就来回跳**，附近最强 AP 稳定在 −50 dBm，所以不是信号余量。曾写成「第一次扫描永远为空」，被开机 B 直接推翻。

| | 每信道驻留 | 一轮耗时 | 12 轮结果 |
| --- | --- | --- | --- |
| 驱动默认 | 10–20 ms | 135–160 ms | 1–2 个 |
| `CHANNEL_DWELL` 50–120 ms | 50–120 ms | 0.65–1.0 s | 1–6 个 |
| 同上，相机不启动 | 50–120 ms | 0.73–0.88 s | 无一为空 |
| 同上，相机在跑 | 50–120 ms | 0.65–1.0 s | 1 轮为空 |

**驻留时间决定扫得全不全**；**相机决定会不会整轮为空**，机制未知（持续 DVP DMA 与 WiFi 任务同核，抢总线/中断是最可能嫌疑）。产品按「空结果就继续扫」处理。

### 扫描节奏

产品**只在扫描列表真的在屏上时才问射频**（`PageId::Network`）。节奏放在 `iot-core::drivers::network`，因为它是「怎么问射频」的政策，不是循环细节：

| 常量 | 值 | 规则 |
| --- | --- | --- |
| `SCAN_PAUSE_MS` | 5,000 | 找到东西就歇满 5 s |
| `SCAN_EMPTY_PAUSE_MS` | 1,000 | 空轮 1 s 后重试 |
| `SCAN_EMPTY_RETRIES` | 3 | 连续三个空轮之后不再加急 |
| `SCAN_IDLE_PAUSE_MS` | 15,000 | 连续三轮没人碰面板，退到 15 s |
| `SCAN_IDLE_MAX_PAUSE_MS` | 30,000 | 再连续三次，退到 30 s |
| `SCAN_IDLE_ROUNDS` | 3 | 上述退避的步长 |

判据是 `scan_pause_after(empty_rounds, idle_rounds)`；`idle_rounds` 只被点击/滑动/换页清零。三条测试：`a_scan_that_found_something_rests_the_whole_pause`、`an_empty_place_stops_being_retried_every_second`、`a_room_nobody_acts_on_is_read_less_and_less_often`。上板抓到过的错：判据写成 `<= SCAN_EMPTY_RETRIES` 时，**非空**轮也落进快重试，日志变成每 1.8 s 一轮。

### 列表为什么不跳

`[实测]` 同一张列表相邻两轮会换行序：信道 11 的读数 σ≈3.1 dB（−81..−51），信道 1 是 2.4、信道 6 是 2.1。`rank_aps` 本来就按信号从强到弱排，所以「跳」不是排序错了，是**每轮拿一次性读数重排**。

`ScanHistory`（`core/src/drivers/network.rs`）：

| 规则 | 取值 | 为什么 |
| --- | --- | --- |
| 迟滞 | 越过 **4 dB** 才动位置（`LIST_HYSTERESIS_DB`） | `bars_for` 每格 10 dB，半格之内换位置在页面上看不出来 |
| 掉轮保留 | 留 **2 轮**（`LIST_MISSED_ROUNDS`） | 单次扫描不是测量；连两轮没扫到才当它走了 |
| 只在画出来变了才 publish | `observe()` 返回 `Some(list)` 才交给通道 | 读数一样就不该重画 |
| 满员顶掉最弱 | `MAX_LISTED_APS = 8`，新行要强过最弱行 4 dB | 新行挤掉旧行和行序抖动是同一件事 |
| 换网络就重来 | `setup` 每次关联前 `history.clear()` | 上一次的列表与这次链路无关 |

### 页面何时扫

`PageWatch`（`app/src/runtime/workers/network.rs` 的 `PAGE`）是页面状态的唯一共享读数：渲染循环每 pass 发布 `manager.state().page`，网络任务用 `wait_for(PageId::Network)` 等「列表在屏上」。

**「回到列表」必须是边沿，不能是电平**：第一版把 `wait_for_list()` 放在扫描间隔那个分支上，而列表本来就在屏上，电平检查第一次 poll 就满足，5 s 歇息被整段跳过——120 s 里 152 轮、相邻两轮相差 790 ms，退避一次没生效。修法是 `wait_for_return()`：先读当前页，再等它**变化**成列表页。`wait_for(PageId::Network)` 仍是电平，两个都在用；`a_rest_on_the_list_is_not_cut_short_by_the_list_being_up` 钉住区别。

### 热点模式与手机的入网探测

`[实测]` 2026-12-11 Android：面板切到热点 host、手机接入后，「登录到网络」约 19 s 才出现（前一轮记录 12 s，同一路径，量级随重试轮次）；配网页本身已是 3,495 B gzip、脚本内联的一个请求（见 `@/records/iot/webui.md`）。19 s 主要来自手机侧的判定预算，不是页面渲染：AOSP `NetworkMonitor` 的 `PROBE_TIMEOUT_MS = 3000`、`SOCKET_TIMEOUT_MS = 10000`，失败后按 `INITIAL_REEVALUATE_DELAY_MS = 1000` 翻倍重试，且只有收到 `302`/portal 页才弹通知，超时一律当「无互联网」；一轮落空约 13 s，加一次退避就是 13–21 s。Android 12+ 还有 `mPrivateIpNoInternetEnabled`：HTTP 探测的 DNS 结果若是私有地址，整轮判失败而不认成 captive portal——本机 DNS 把所有 `A` 答成 `192.168.4.1`，所以不同机型表现为「根本不弹」或「更晚才弹」。

能缩短窗口的只有「别在手机入网时丢包」：

- **AP host 先扫一轮再起热点**：`scans_on_entry(mode)` 让 `SetupHost::AccessPoint` 的 `pick` 只等命令；列表由 `setup_session` 在 `begin_setup` 之前扫好并发布，配网页打开时直接 `GET /scan` 拿到它。扫描期间电台不在 AP 信道上，压在 DHCP 或首个探测上就是一次连接超时，所以不能等热点起来再扫。`[测试]` `the_access_point_waits_for_the_page_before_its_first_scan`、`every_other_face_scans_on_entry`。
- **不发 DHCP option 114**：RFC 8910 要求 capport URI 是带可信证书的 https；原先的 `http://192.168.4.1/` 对 iOS 是一个不可用地址，而 Android 的 `DEFAULT_REQUESTED_PARAMS` 根本不请求 114。探测仍由 DNS + `302` 接住（`CAPTIVE_API = None`）。`[测试]` `the_setup_lease_names_no_captive_api`。
- **`[WIFI] DHCP:` 行**：`edge_dhcp` 的服务器一条日志都不打，谁没拿到地址就查不出来。`provision::leases` 用一层薄包装把收到的每个报文（字节数 + 来源）与每条租约（`yiaddr` + 目的地）报到 `debug`；`[实测]` 2026-12-11 手机报 `ERR_ADDRESS_UNREACHABLE` 时设备侧只有播放/输入噪声，`没关联`、`没请求`、`有请求没租约` 三者分不开。
- **已连接时也回答列表请求**：`hold` 的连接循环原先把 `ScanNow` 丢掉，而面板的 Network 页在 Link 相位画列表带、`snapshot.aps` 一直是 `None`，于是永远显示 `NOT SCANNED`。现在 Network 页只在列表槽还从未有过列表（`Scan::peek().is_none()`）时于打开边沿扫一轮——连接态每次进页都扫会把电台借走 0.6–1.6 s，是可疑的 deauth 成因；`ScanNow`（网页 `rescan`、面板 `SCAN`）仍然显式扫，`EspStation::scan` 在扫描前后保留原 phase，连接态不会被改回 `Off`。
- **`begin_setup` 失败不再 `park()`**：失败后回到面板 host、投递 `Failed` 状态，1 s 后允许重试；原先页面停在最后一次状态（通常正是 `NOT SCANNED`）且永不再更新。
- **面板的档位可等，不该丢**：`deliver` / `flush_mac` 原走 `IntentBus::try_send`，总线满时这一帧的 `LinkStatus` 就丢，而 AP 档不扫描、没有下一轮重投；现在走 `IntentBus::send` 等空位，MAC 先于状态发出，因为页面画接入点名用的正是这条地址。`[测试]` `a_full_ring_delays_a_send_instead_of_losing_it`。

`[实测]` 2026-12-11 启动页长按 Boot：面板停在 setup 之前的 Network 列表（`SCAN | AP`），手机也看不到接入点。boot-hold 不经过页面——`splash_setup` 收到 `SplashOver { setup: true }` 就把 `setup.host` 置成 `AccessPoint` 并直接 `begin_setup`——所以这不是「档位没投到」；旧代码 `park()` 把页面钉在前一档。

`[实测]` 同日用 C6 做见证者，排除「接入点没发 beacon」：两块板用同一个 `begin_setup` 各起一个接入点（S3 WPA2、C6 开放），上电后同时互扫，各自都在列表里看到对端 `vanling-probe-*`（约 -21 dBm）；AP 起后自扫看不到自己（S3 扫到 4 个 AP、自身不可见，C6 看到对端、看不到自身），所以「自扫 0 个 / 自身不可见」只是扫描口径，不能当成 AP 没起来。剩下未定的只有输入侧那一次按住：串口是否出现 `[WIFI] the splash asked for setup mode`，决定 `begin_setup` 有没有被调用（`[据称]`，未抓）。

## 「已连接」= 关联 **且** 拿到地址

`[据称，来自参考固件]` xiaozhi-esp32 的 `WIFI_EVENT_STA_CONNECTED` 处理函数是空的，连接位在 `IP_EVENT_STA_GOT_IP` 里置。本仓照这个口径：关联成功而没有地址的链路，产品做不了任何事。

`[实测]` 联上、拿到地址、40 秒报告全写 `phase Connecting`——**`Connected` 分支全仓没有赋值**。地址归 embassy-net 的 stack 所有，而 `Station` 上只有 `status()`，拿到地址的那层没有回说的接口。规则因此放进 core：`LinkStatus::with_address(Option<Ipv4>)`（有地址即 `Connected`；地址没了退回 `Connecting`；`Failed` 不被地址复活）+ `Station::note_address`，调用点是**每个报告窗口一次**，不只第一次——租约失效只有那个循环看得见。

## 连接策略

`[据称，来自 xiaozhi-esp32]` 本板是 ESP32-S3-WROOM-1-N16R8，与参考固件同一颗模组：

| 设置 | 参考固件的理由 | 本仓取值 |
| --- | --- | --- |
| `ScanMethod` | 默认 `Fast` 取第一个匹配，最强的同名 AP 一次认证失败就被换成弱的（实测连上 −79 dBm，而 −73 dBm 的同名 AP 就在范围内） | `AllChannels`；已存 hint 可走 `Fast` |
| `STRONGEST_RETRIES` | 重试够了才退到弱 AP | 3（默认 1），`.with_failure_retry_cnt` |
| `LISTEN_INTERVAL` | AP 可以在这多个信标间隔里跳过我们 | 1（原 10，默认 3），`.with_listen_interval`；本板市电供电，省电无收益 |
| 发射功率 | `esp-radio` 默认只发 5 dBm，本台上每个回复都丢 | STA 关联后与 setup AP 起来后都 `set_max_tx_power(16 dBm)`；驱动注释说约 65 以上会认证失败 |

`[实测]` 2026-12-11：没连过路由器、直接进 setup AP 的 S3，手机取配网页只有 1–2 KB/s。`esp-radio` 启动时把功率压到 5 dBm，抬功率原先只写在 `await_connected` 里，`begin_setup` 的 AP 路径没有调用，于是这一启动从未离开过默认值。现在两条路径共用 `tune_link()`（关省电 + 16 dBm），AP 起点的串口同样打印 `transmit power set`。

`[实测]` 上述两项都不是稳定性的证明：同一版固件在同一信道会从「ping 40/40、`state` 40/40」摆到「ping 0/30、160 KB 传到一半停」，RSSI 始终 −48…−58 dBm，设备连在路由器自己的 BSSID 上，Mac↔路由器全程 0 % 丢包。台架信道与邻居环境会变，复现时先看同一时刻的 ping 与 `ap_info().signal_strength`，不要把摆动记到固件头上。

`[实测]` 上面那种摆动里最大的一份不在链路，而在板上：摄像头 XCLK 的 24 MHz 方波（GPIO5）一直在辐射，产品空闲丢包 20%、RTT 200–900 ms；把它改成只在 Camera 页取帧时路由后，同一位置变成 0–5%、13–40 ms。排「链路差」时先确认有没有板载时钟/屏幕在跑，见 [`camera.md`](@/records/iot/camera.md)。

`[查证：ESP-IDF Wi-Fi driver guide]` **连接进行中不能扫**：`esp_wifi_scan_start()` 在连接时立即失败（连接优先级更高）。本仓结构天然满足：扫与连在同一个任务里，凭据一到手就离开扫描循环去 `hold`/`join`。

认证只有一个产品决定：有口令 → `Wpa2Personal`，没口令 → `Open`。**空口令不能塞进 `Wpa2Personal`**：空口令的 WPA2 配置是 AP 会拒绝的请求，不是它忽略的字段；`OPEN` 行免键盘直连在 bsp 层会走不通。`[未实测]` 台架上没有开放网络，这一支只有状态机测试与代码审读。

**WPA3-only 与 WPA(1)-only 不在支持范围**：`esp-radio 1.0.0-beta.1` 的 `AuthenticationMethodConfig` 只有 `Open` / `Wep` / `Wpa` / `Wpa2Personal` / `WpaWpa2Personal`，没有 WPA3 变体；WPA2/WPA3 混合模式协商到 WPA2。

## 掉线与重连

- **驱动的连接位要单独问**：`Station::status()` 是报告窗口写下的快照，驱动自己掉线时它仍写着 `Connected`，`embassy-net` 的地址在接口被判 Down 之前也还在。连接循环每个 `WINDOW_MS = 2 s` 窗口读一次 `WifiController::is_connected()`（`Station::is_connected`，由 `EspStation` 实现）；相位为 `Connected` 而驱动已不认时打 `[WIFI] the driver no longer holds the station; associating again`、把地址撤掉、立刻断开重连。原先只有 `AddressWatch` 连续 3 个窗口（≥6 s）才发现没地址，再加 `RETRY_MS`，真掉线到重新关联有 10 s 以上空窗。
- **掉线原因仍拿不到**：`esp-radio` 只暴露 `is_connected()`，断开原因只能经 `event::EventSubscriber`（占 pubsub 静态预算）。本节的探活回答「掉了没有」，不回答「为什么掉」；要归因再看 `[WIFI]` 行前后有没有扫描或写盘。

## 分区表

`[实测]` espflash 默认给 S3 factory 1 MB，不够；两张板的表现在都是 **factory 6 MB**，带 4 KiB `phy_init` 与 8 KiB `creds`（紧跟 factory 之后）。表按**板子**命名，`scripts/iot-image.sh` 按板名找 `partitions/<board>.csv`；6 MB 槽装不进 espflash 默认的 4 MB，所以 S3 烧录/镜像任务带 `--flash-size 16mb`。C6 的 8 MB flash 同样放得下。

**`phy_init` 保留**（曾故意不写）：esp-radio 的 Xtensa 构建把标定恢复钩子实现成 `todo!()`，而驱动看得见标定分区就会走那条路。`[实测]` **这条路走不到**——分区在场时 `esp_wifi_init` 不 panic、扫描正常；分区保留，它是驱动第一次开机写下标定数据的地方。C6 同用途。

## 凭据：`creds` 分区与双槽

`esp-hal` 的 `Flash` + 自控槽格式，不引 NVS：这一处要存的是**一个定长列表**，格式自己拿得住、能一行行读。

**分区**：`creds,data,undefined,,0x2000,`。`[实测]` 离线复验（`espflash partition-table --to-binary <csv> -o pt.bin` 再 `--to-csv pt.bin`）。两个 4 KiB 槽（8 KiB）是**双槽轮写**要的：一次保存只写「上次没写的那一槽」，读时取 `sequence` 大的那条；写到一半掉电留下的是另一条旧副本。子类型必须写**名字**（`undefined` = `DATA_UNDEFINED` 0x06）：写十六进制会让 `esp-idf-part` 在 `unwrap()` 上 panic。

**格式**（`core/src/drivers/credentials.rs`）：记录 = 250 B 头（`VLNC`、版本、条数、体长、`sequence`、8 B 设备 key、32 B CA 标量、名字表与 1 B `web` 位）+ 每条 `1 + 32 + 1 + 64 + 2 + 8` B + 4 B CRC；`VERSION = 1`、最多 10 条、`RECORD_BYTES = 1334`，`const _: () = assert!(...)` 钉住装得进一个扇区。旧版本记录不迁移，版本不等于 1 一律读成 `Opened::Blank`（`a_record_of_another_version_is_read_as_nothing`）。`web` 位存 STA 的 HTTP/HTTPS/跳转组合，同值不写盘（`the_web_configuration_survives_a_reset_and_only_a_change_writes`），全关或非法位被拒（`a_web_configuration_with_no_listener_is_refused`）。key 全 0 表示没存；`Store::set_key` 同值不写盘（`a_kept_key_survives_a_reset_and_only_a_change_writes`）。

**读与写**：

| 时机 | 在哪 | 规则 |
| --- | --- | --- |
| 开机读表 | `Board::new`，**在射频之前** | 读表要一帧 3 KiB 缓冲；读不到或没有 `creds` 只记日志并交 `None`（**读不到就不保存**，设备照常联网） |
| 开机试哪条 | `link`：先构建输入，再已存列表**第一条**，都没有才 `setup` | 已存那条被拒是 `GiveBack` 而不是 `Retry`：面板就在一次点击之外 |
| 写 | `hold`：**关联成功那一刻**，每条凭据一次 | 只写 `Origin::Build` / `Origin::Typed`；等 DHCP 会把「口令能不能用」和「下次开机能不能用」绑在一起 |
| 擦 | `Store::forget`：长按已存行、确认框答「忘记」那一刻，整条记录重写 | 不可逆，所以只有它问人 |
| 写 key | 配网页 `POST /api/v1/key` → `NetworkCommand::SetKey` → `setup::pick` / `link::hold` | 内存 key 在答复前已换；盘上写失败只影响下次开机 |

**库自己交出来的那份不写**（`Origin::Stored`：开机自读的第一条、点已存行那一条）：那份副本就是盘上这一条，写回去只是白烧一个扇区。代价是点已存行连上**不会**把它顶到最前（`remember` 的置顶只发生在面板重新打了一次口令那种场合）。

**`esp-storage` 的 `multicore_auto_park()` 在 esp-rtos 下会把两颗核一起卡死**（`[实测]`）：第一次保存凭据后几毫秒，`[PLAY]` / `[INPUT]` / `[DISPLAY]` 全部停在同一毫秒，无 panic、无看门狗复位，而 `creds` 里是一条完整有效的记录——写盘成功了，死的是写完之后。根因是 esp-rs/esp-hal#6438：它在每次 ROM 调用前后停/放另一颗核，两次停核之间本核中断开着；挂起的中断要拿 APP 核持有的东西时两边互等。esp-hal 1.3 的 `Flash`（`Config::default()` = `MultiCoreStrategy::AutoPark`）不再有这个窗口：`park_other_masked` 在停核的同时屏蔽本核中断，`ParkGuard` 退出时才放回。`bsp-esp` 的 `CredentialRegion::{erase, write}` 直接调它，自写的 `with_other_core_parked` 与 `esp-storage` 一并删除。代价是写入期间本核关中断约 10 ms（4 KiB 擦除 3,939 µs、124 B 写入 6,392 µs，旧包裹下量的）。

**保存后列表的已存标记是旧的**：从面板打字那条路是 `browse()` 拿到的凭据，`hold()` 在 browse 返回之后调用，手里的 `history` 是 `None`；写盘成功后若只按 `history.marked()` 发布，页面要等下一轮扫描才纠正（实测 0.8 s，浏览态最长 5 s）。点回那一行会读到 `saved = false` → 升键盘问口令。修法是 `Scan::remark` 把页面正在显示的那份列表按库重标再发；`a_save_marks_the_list_the_page_is_already_showing` 钉住。

**列表通道不能「满了就丢」**：`SCAN` 是容量 1 的槽，一轮扫描先发一次列表，紧接着「忘记后重标」再发一次；旧的 `try_send` 会丢掉**新的那一条**，页面留着已不存在的 `*`，而 `ScanHistory` 下一轮会说「列表没变」，永不纠正。现在是新值覆盖旧值的槽 + 独立唤醒信号；唤醒**不能取走列表**（渲染循环停泊在唤醒上，`take()` 是下一趟开头的事）。两条测试：`a_value_published_before_the_last_is_taken_replaces_it_rather_than_being_refused`、`the_wake_a_park_waits_on_does_not_take_the_value_it_woke_for`。

### fast_connect

每个存盘网络带 `LinkHint { bssid: [u8; 6], channel: u8 }`（`NONE` = 未知）。关联时 `Station::begin_connect_hinted` 把它交给驱动：`EspStation` 覆盖成 `config_for(credentials, hint)`，`ScanMethod::Fast` + `with_bssid`/`with_channel`，只去那个信道找那个 BSSID。**失败回退并重学**：hint 那轮失败就 `hint.take()` 并继续，下一次全扫；成功关联后用 `status().ap` 写回新的 BSSID/信道，只在值变了才写盘。AP 换信道、同名 mesh 换 BSSID 时，hint 是一次尝试而不是硬约束。

## 产品页：扫描列表 + 4×4 键盘

`PageId::Network` 四个互斥状态，由 `NetworkSetup.keyboard`、`LinkStatus.phase`、「有没有确认框」以及 `join_wait` / `setup_wait` 决定：

| 状态 | 画什么 | 手势 |
| --- | --- | --- |
| 列表态 | 三行表头：`NETWORK` + 本机 MAC / `AP <名字> ST <phase>` + 信号条 / `IP <addr>` + 所连 AP 的 MAC；列表 `n-m/8` 在工具条左角，下面 3 行 × 45 px（每行两行字：名字在上、该网络自己的 BSSID 在下；不是 UTF-8 时名字行就是地址；开放网络名右端 `OPEN`；已存网络名后 `*`；信号条右端；选中行整条反色），最下是工具条（有链路 `LEAVE`，否则 `SCAN`） | 点行 = 选中；**已存行不弹键盘**，交名字给网络任务用库里的口令；**开放行**空口令直交；其余升键盘。上/下滑 = 滑一行；长按 = 问是否忘记；点工具条 = 断开（问一次）或重扫（不问）。**有链路可离开时点行一律不接**，长按与滑动照旧（确认框挂着时也不接） |
| 打字态 | 同样三行表头（`PSK <草稿>` 占整行，不画本机 MAC）+ 4 列 × 4 行键盘（键 80 × 45 px） | 只有键：多击换候选、`123`/`#&?` 换层、Shift、退格、OK、X、SHOW/HIDE |
| 确认框 | 列表与工具条都不画，只画 256 × 118 px 模态框：`LEAVE "<name>"?` / `FORGET "<name>"?`，正文 `THE LINK GOES DOWN` / `THE SAVED KEY IS ERASED`，两答 `KEEP` / 动词 | 只有两个答案键；其余一切手势与点击都是取消 |
| 连接框 | 列表不画、工具条照画：同一条框，没有答案键，标题 `JOINING`/`JOINED` + 名字，正文 `WAIT FOR THE NETWORK` / `WAIT FOR AN ADDRESS` | 只有工具条；`LEAVE` 仍是唯一出口。问题与它同时在场时画问题；键盘升起时不画 |

键位（`apps/iot/crates/app/src/services/network/shape.rs` 的 `CELLS` 表，不是算出来的下标）：

```
1  2  3  | SH
4  5  6  | 123
7  8  9  | <-
X  0  OK | SHOW
```

`1 2 3 / 4 5 6 / 7 8 9` 是拇指记住的块，为此右列两个格子空着也值。右列四个键在**三层上是同一批 cell**（只有标签随层变）。

几何不写魔数，从 `core/ui/panel.rs` 的页脚推：`FOOTER_ROWS = 12`、`CONTENT_BOTTOM = PANEL_ROWS − FOOTER_ROWS = 228`，于是 `KEYBOARD_TOP = LIST_TOP = 47`、`KEY_H = (228 − 47)/4 = 45`、`KEY_W = 320/4 = 80`、`LIST_ROW_H = (184 − 47)/3 = 45`、`TOOLBAR_TOP = 184`、`TOOLBAR_H = 44`。列表态与打字态从同一个 y 起，键盘升起时上面的字不动。各控件的 `const _: () = assert!(...)` 把「页面到哪为止」钉在同一个数上。

| 决定 | 取值 | 为什么 |
| --- | --- | --- |
| 口令怎么显示 | 掩码全星、**尾部窗口**上限 30 字形（超长左侧 `+`）；回显态画原字符；`SHOW` 兼 `HIDE` | 刚敲的字符在末尾，要改的字符就近在末尾。一个写着 `SHOW` 而正在显示口令的键，字和做的不一致 |
| 多击 | 第一击立刻上屏；同键、候选数 > 1、`MULTITAP_WINDOW_MS = 800` 内再点 = 换候选；另一键/退格/层/Shift/过期 = 新字符；单候选重复点 = 新字符 | 第一击立刻上屏，打字没有等待；`00` 靠「单候选重复点」打得出来 |
| Shift | 单击一次性大写、窗口内双击锁定、锁定后再点解除；**属于整段多击 run，而不是第一次 push** | `Z` 是 `9` 的第四击、`S` 是 `7` 的第四击；只随首击落下时 3–4 击的字母永远打不出大写 |
| 已存行点一下就按库里的连 | `pick_row` 读到「`secured` 且掩码已存」就把 `JoinRequest::Held(name)` 落进 `DeviceState.join`（不升键盘、口令不经过页面）；网络任务用 `SavedNetworks::copy_of(name)` 查库，查到就用，查不到发 `NetworkIntent::NoCopy(name)` 让页面升键盘 | 库只有网络任务一个所有者；页面能说「哪个网络」而说不出「口令是什么」。掩码旧了的最坏结果是「又打了一遍」，不是「连错了网络」 |
| 断开从哪发起 | 工具条 `LEAVE`，点它弹确认框，答动词才置 `leave` 闩锁；`LinkStatus::is_leavable()` = `Connecting`/`Connected` | 点已连接行同时是「这个网络」和「离开它」，点错没有退路；工具条动作唯一且执行前问一次。`is_leavable()` 只看相位，`ap` 要关联成功才置上 |
| 打字态不画工具条 | `shape::Band::hidden` 里 `Controls` 多一个 `|| draft.keyboard`；命中侧 `controller` 读同一个 `draft.keyboard` | 工具条盒子（y 184–228）与键盘最后一行（y 182–227）是面板上同一条带；画了不该画的东西，不是 z 序问题 |
| 连上时点行不接 | `pick_row` 开头 `link.is_leavable()` 就直接返回（含 `OPEN` 行）；长按与滑动不过这道门 | 链路在飞时点一行有两个意思，而断开已经收了工具条一个入口 |
| 弹窗盖住列表 | `shape::Band`（`Header`/`Content`/`Controls`/`Overlay`，顺序 = 绘制顺序）+ `page::band`；`view::overlay` 的框用 `canvas.fill_rect` **写**实心 | 面板只有一种纸 = 地面翻过来的颜色，反色填充会把底下的字翻成地面色，缺的是实心而不是 z 序 |
| 失败分档 | `NetworkError` → `NOAP` / `AUTH` / `BUSY` / `NAME` / `MEM` / `DRV`；失败自动重开键盘并保留草稿 | 只认驱动枚举里能辩护的几种，其余落 `Driver`。错口令实测 `FourWayHandshakeTimeout` → `AUTH`，从交出凭据到被拒 **37.6 s**（驱动自己的四步握手机超时） |

状态层有四条不变量：`keyboard ⇒ entry.is_some()`（否则键盘画在空草稿上，整页点不到东西）、`entry.is_some() ⇒ selected.is_some()`、`confirm == Some(Leave) ⇒ link.is_leavable()`、`rescan_wait ⇒ !link.is_leavable()`。`state::tests::reachable::every_state_the_page_can_reach_keeps_its_invariants` 从开机态出发，用页面真收得到的动作做广度优先（上限 `SWEEP_CAP = 20_000`），对每个新状态查这四条。

工具条的 `WAIT` 是不可点的格子（`Strip::command` 对 `ControlKind::Wait` 返回 `None`），它等的三件事各有清零点：worker 每轮扫描结束都发 `LinkIntent::Scan`（列表变没变都发，`LinkWatch::note_round`），页面在 `note_scan` 里清 `rescan_wait`、不在 `Connecting` 时清 `join_wait`；状态变化仍由 `on_link` 清；离开页面（`collapse`）把三个 wait 全部复位。只靠 `LinkStatus` 变化清 `rescan_wait` 不够：浏览态每轮报告的状态完全相同，会被 `deliver` 的去重吞掉，`SCAN` 就永远停在 `WAIT`。`[测试]` `a_scan_round_ends_the_strips_wait`、`a_scan_round_ends_a_join_the_radio_never_reported`。

`TEST` 只在 `Connected` 且拿到地址时出现，`Connecting` 时右格是 `WAIT`：那时 `stack.config_v4()` 还是 `None`，进去只会得到 `ERR LINK`。`refused` 在新尝试开始时清（`pick_row` / `scan_now` / `switch_host` / `close_setup` / `leave_link`），离开页面保留，它仍是那条失败的解释；`joining()` 在 setup 档不出覆盖层，交出去的 join 不会把配网页遮住。

## 没有面板的板子：开放 AP + 配置页
**触摸事件只有 `Press` / `Drag` / `Tap`（抬指即发） / `Swipe` / `LongPress` / `Ghost`**：旧版把一次短抬存进 `chamber`，等 `DOUBLE_CLICK_WINDOW_MS = 250` 过期才发布，于是每一次点击都晚 250 ms 才被看见。多击窗口只留给硬件按钮（切页唯一的入口是硬件三连击）。`Tap` 带 `at_ms`，位置报**按下沿**而不是抬指坐标（面板粗糙，抬指会漂）。

**不用手指的验法**：`IOT_PANEL_BENCH` 构建（`bench/replay/mod.rs` 的 `PanelBench`，`state::env` 的 `BENCH` 让 `build_credentials()` 返回 `None`）在渲染循环里每 pass 发一个 tap，走真实的 `intent::translate` 与 `INTENT_BUS` 环，按面板自己的坐标把整条「点一行 → 输口令 → OK → 关联 → 断开 → 点回已存行 → 忘记 → 重扫」走完。复现：

```sh
IOT_WIFI_SSID=home IOT_WIFI_PSK=secret IOT_PORT=/dev/cu.usbmodem1422301 \
  moon run iot:flash-panel-typing-s3
```

它证明的是状态机与几何；**触摸手感与纯黑/背光仍要人点一次**。

## 没有面板的板子：开放 AP + 配置页

C6 只有 WS2812 与 Boot 键，`PageId::Network` 在这块板上既看不见也按不到。补上的是一扇前门：设备起**开放**接入点、DHCP 发地址、DNS 把**任何**名字都答成自己（手机「此网络无互联网」探测因此自己跳到配置页），HTTP 上放一张配置页。面板那扇门不动：S3 仍是「面板为主、页面同时在」。

> 2026-12-10：旧无 JS 配网页（`route` 模块与两张 `include_str!` HTML、`/scan`、`/rescan`、`/submit`、`/done`、`/favicon.svg`）已删除，页面改由设备 SPA（`apps/iot-ui`）提供；AP、DNS、扫描与结束 setup 的语义不变。下面「协议」行与路由段保留为删除前的记录，现行路由表见 `webui.md`。

| 层 | 位置 | 是什么 |
| --- | --- | --- |
| 协议 | `iot-core::provision`（`http` / `dns` / `route` / `scan` / `wire` + 两张 `include_str!` HTML 与图标） | 请求解析、路由、答复、名字怎么答、列表 JSON；**全程不分配**（表单解码进调用者的栈缓冲）。宿主机 53 条测试 |
| 设备 | `iot-app::provision` | DHCP 服务器 / 名字服务器 / 页面 / `embassy-net` runner 四个循环 |
| 接线 | `iot-app::network` 的 `setup_session` | 起 AP、把页面与面板 `select` 在一起、凭据交回 `JOIN` 通道 |

路由：`GET /`（与 `/index.html`）给页面（**带内嵌列表**）；`GET /scan` 给 JSON，第一轮完成前答 `503` + `Retry-After: 1`，完成后即使没有网络也是 `200 []`，两种完成答复都带 `X-Scan-Generation`；`GET`/`POST /rescan` 答 `202` 并带当前代次、唤醒一轮扫描，**不回答上一轮列表**；`POST /submit` 收凭据并**内联**回完成页；`GET /done` 给完成页；`GET /favicon.svg` 给图标、`/favicon.ico` 答 `204`；其余一律 302 回 `BASE_URL`——手机探测路径拿到的跳转正是把用户送到页面的那个答案。

射频：`Station` 的 `begin_setup`/`end_setup` 落成 `Config::AccessPointStation(StationConfig::default(), ap)`（**APSTA**，接入点开着时扫描照跑）与 `Config::Station(...)`。接入点名字来自板子地址（`vanling-<MAC 后两字节>`）而不是构建常量：同一个镜像刷两块板，一个屋子就是两个网络。**有屏板恒为 WPA2 + 随机 10 位**（`NO PASS` 可把这一轮改回开放），判据只有「这块板能不能把口令显示给人」；C6 无屏永远开放，那是它唯一的配网入口。

**`NO PASS` 拆掉 AP 再重起，不在位改安全档**：`[实测]` 2026-12-11 同一版固件两轮，热点起来 5.2 s 后才改开放的那轮页面能开；0.6 s 后改的那轮手机显示「已连接」却报 `ERR_ADDRESS_UNREACHABLE`，设备侧一条 HTTP 请求都没有。读作软 AP 在位重启正好吃掉手机那一侧正在进行的接入（关联或第一条 DHCP Discover），手机只能按退避重试，于是挂着「已连接」而没有可用地址。拆掉重起走的是首次进入的同一条路（`end_setup` 回站点、扫一轮、再 `begin_setup`）：热点先消失再出现，手机要么重新接入、要么看不到，不会停在半连状态。`Station::retune_setup` 因此保留但面板不用它。

### 答复先到手机，再结束设置模式

`provision::serve` 返回 `Infallible`，在 `setup_session` 里与面板那一路 `select` 竞争：**谁先说出一个凭据谁结束设置模式**，页面那一路随 `select` 一起被丢掉，AP 与 `Runner` 一起下线。凭据经已有 `JOIN` 通道走，`hold`、落盘、`Origin` 全部复用。

页面必须在**写答复并等到对端 ACK**（`TcpSocket::flush`）之后才把凭据投上 `JOIN`。投上 `JOIN` 就意味着 `select` 立刻解析、页面 future 与 AP 的 `Runner` 一起被丢掉，**没有下一次 `interface.poll`**——写进 socket 缓冲、还没上介质的字节会随栈消失，手机看到永不回的请求。`/submit` 因此把完成页内联在 200 里而不是 302 到 `/done`：跳转要第二个请求，而第二个请求要等的栈已经不在了。

**空闲退出**：`SETUP_IDLE_MS = 180_000`，从 AP 档起来时计时，页面每答一次请求就重置。有屏板到期回面板档；无屏板到期回已存网络；无屏且无存量网络的板子也收 AP，回离线 `browsing`。**`/exit` 不做**：页面上没有它的位置，面板的 `LEAVE`/`CLOSE`/`CANCEL` 是同一件事更完整的说法；C6 的入口是启动页上那一下。

**设置模式下扫描不再等面板**：设置模式的 `scan` 照常扫（节奏不变），暂停的第三个分支在 `mode.is_setup()` 时用 `wait_for_return` 而不是 `wait_until_away`，所以面板停在列表上不会把歇息吃掉。列表只有一个槽（`Network::scan` 的 `Scan`：`Retained<ApList>` + 代次），但有两个读者：渲染循环 `take()`，配置页 `peek()` / `generation()`；`/rescan` 等到代次前进，列表本身说不出这一轮跑没跑。

### 连接与缓冲：四个会静默失败的陷阱

- **一个 socket 就是一条连接，而手机不止一条**：`Connection: close` 时每次 fetch 都是新连接，手机后台还有连通性探测、`mmtls` 与预连接。设备网页的 S3 档 `PAGE_SOCKETS = 13`（esp-idf 的 captive portal 示例同数）、`STA_PAGE_SOCKETS = 6`（浏览器同 host 的上限）；C6 的通用堆 128 KiB、每条 socket 约 14 KB（4 段），取 3/3；`SETUP_SOCKETS = 3 + PAGE_SOCKETS`。第 N+1 条 SYN 找不到监听者时栈直接回 RST，应用层看不到。
- **一个 socket 一条 accept → answer 循环**（`join_array`）：一个在答复时，其余仍在 listen。旧串行实现用 `armable`/`can_recv` 在持有 socket 里挑一条处理，答复期间没有监听者，新 SYN 被丢。
- **读超时只有 `with_timeout` 能兑现，socket 超时不能用**：`embassy-net` 的 `read` 不带超时；`smoltcp::set_timeout` 按「收到任何报文」的 `remote_last_ts` 计时，空闲 keep-alive 到期也会 abort，并给对端发 RST。`[实测]` 13 条预连接在 accept 后 9,997 ms 全被自己置 `Closed`；慢窗口里 3,687 B 的答复走不完 10 s 就断成 `ERR_CONNECTION_RESET`。所以请求读取用 `embassy_time::with_timeout` 包住：AP 档首请求 10 s（`[实测]` Chrome 打字时预连接、2.9 s 后才发请求，3 s 关掉的正是它，手机报 `ERR_EMPTY_RESPONSE`）、STA 档 3 s（1 s 会在并发突发时关掉已连上的请求）、后续空闲 2 s（长于 SPA 的 1.2 s `/state` 轮询），到期走 `close()` + `flush()` 的 FIN 而不是 RST；对端停 ACK 由整段答复外的 `ANSWER_BUDGET = 30 s` 兜住。`KEEP_ALIVE_REQUESTS = 8` 只防「永远在问」的客户端，回收交给空闲超时。**不支持 pipelining**：同一段里多出来的第二个请求随缓冲丢掉。
- **答完就 `abort()` 会用 RST 丢掉手机还没读走的字节**：`close()` + `flush()` 只等到自己的 FIN 被 ACK；紧接着 `abort()` 时若 `remote_endpoint` 还在，栈发 RST，对端内核丢弃接收队列里未被应用读走的字节，浏览器报 `ERR_CONNECTION_RESET`。`close::settle` 现在给 `flush` 留 `DRAIN_BUDGET = 1 s`（还有未 ACK 字节时 abort 就是截断；10 s 让一条完不成的连接占住槽位太久），再等对端 FIN `FIN_BUDGET = 500 ms`，仍停在 FIN 交换中间才 `abort` 并留 debug 日志。`send` 的 `Ok(0)` 要记 `an answer stopped N B short`，否则对端中途 reset 是无声的。

**`REQUEST_BYTES = 2,048`**：Chrome Android 的请求头（UA + client hints + `sec-fetch-*`）700–1000 B；768 B 时装不下的请求被静默关掉，手机侧看到「转一下、白一页、再刷又好」。这块缓冲在设置模式的 future 里（堆），不占主栈。

**一次刷新只开一条连接**：图标内联成 `data:` URI、首屏列表内嵌进文档（`route::SEED_AT` 槽，发送时把 `network.scan.peek()` 的 JSON 写进去，`Content-Length` 由 `page_len(aps)` 现算，头与体两半都有测试）。页面不再对每次 `/scan` 都唤醒扫描：设置模式的 AP 是 APSTA，逐信道扫描会打断客户端；只在按下「重新扫描」时走 `POST /rescan`。**现行 SPA 沿用这条**：2026-12-11 它一度在挂载时 `rescan`，导致打开页面就把电台从 AP 信道带走；现在列表在 AP 起来前扫好，页面打开只 `GET /scan`。

**提交后 AP 要多留 2 秒**（`LEAVE_GRACE`）：答复到 AP 拆掉原本只有 68 ms，而 ACK 只是手机内核收下字节，不是浏览器画出来了。`page()` 在 `JOIN.publish` 之前停 2 s，之后 `pending().await`，这 2 秒里再点提交不会再塞第二个凭据。

### 与 ESP-IDF 的 provisioning 对照

| 事 | ESP-IDF | 本设备 | 代价 |
| --- | --- | --- | --- |
| 什么时候停服务 | **连上之后**才停，并让客户端读状态 | **收到凭据就停**（`select` 先到者胜） | 口令错时手机被踢下 AP，靠设备自己重回设置模式 |
| SoftAP 下怎么扫 | 文档提醒逐信道扫描会打断客户端，提供按信道分组的扫法（`[据称]`，未复现差别） | 逐信道扫（APSTA） | 台架几轮里手机没掉线；页面不再自己按扫描 |
| 凭据怎么传 | protocomm 会话 + PoP + 加密 | 明文表单；有屏板 AP 带 WPA2 | 同一 AP 下的客户端仍能读表单、替设备改一条；无屏板只能开放 |

## 设置模式：两档前端，一次只开一档

设置模式是面板上一档看得见、也退得出来的模式。**两档前端**是 `SetupHost::Panel` 与 `SetupHost::AccessPoint`，一次只开一档；`setup_session` 两档共用 `pick`、`ScanHistory`、列表、页面、`JOIN`/`FORGET`/`CANCEL`，`SetupHost` 只决定现在开着哪一档——拆成两条路径会让「切回来」变成第二次实现。

| 事 | 规则 |
| --- | --- |
| 有屏板进设置模式 | 先上面板档（`SetupHost::Panel`），AP 不开 |
| 想改用手机 | 工具条右格 `AP`：AP 起来，列表被框盖住；`CLOSE` 或 `PANEL` 回面板档 |
| 无屏板（C6） | 复位 + 启动页按住 BOOT 进 `SetupHost::AccessPoint`；无凭据开机是**离线**，不扫描、不广播 AP |
| AP 口令 | 有屏板每次进档 WPA2 + 随机 10 位（不记住），启动页入口也一样；`NO PASS` 拆掉 AP 按开放重起，只改这一轮；C6 永远开放 |
| 没人看页面 | 3 分钟没有页面请求就拆 AP、回面板 |
| 触摸坏了 | 设置模式下任意页 Boot 长按 = 切档 |

- **口令由站点生成并持有**：`begin_setup(ssid, secured)` 一次说清开哪一种，`status()` 读回 `setup_password`；日志只记位数不记值。`SetupPass` 是定长窄类型（`[u8; 10]`），不是 `Ssid`——链路状态每窗口都拷一份。字母表去掉 `0/o/1/l`（31 符号 × 10 位 ≈ 49.5 bit）。
- **`CLOSE` 与 `CANCEL` 不是一回事**：`CLOSE` 只把 AP 拆掉回面板档；`CANCEL` 是退出设置模式、回去连已存网络，只在有回头路（`NetworkMode::is_cancellable()`）时画。没有回头路时面板档左格换成 `SCAN`，接入点档整条只有 `PANEL`。
- **请求带上它是在哪一档发的**：`NetworkCommand::{LeaveSetup, SwitchHost, SetupOpen} { from: SetupHost }`，两档循环各自只接 `applies_to(自己的档)`。`NetworkCommand` 是 `Signal`，起 AP 要约 1 s，这期间再点一下会让陈旧请求被下一档读到——通道本身不记得对哪一档发的。
- **每轮扫描必须把档位写回**：`scan` 发布 `station.status().with_mode(mode)`。只发 `LinkStatus { setup: true, ..station.status() }` 时站点状态不知道自己在哪一档，`front` 回默认 `Panel`，框每轮扫描自己关一次。四处发布都走 `with_mode(front, cancellable)`。
- **离开链路回面板档，不是回手机档**：面板 `LEAVE` 回 build 的起始档（有屏 = 面板；无屏 = AP），被拒的凭据留当前档。
- **`LEAVE` 不写目的地**：有链路时那格上一轮写成 `SETUP`，藏起了「进设置模式就等于离开这条链路」的代价；现在写 `LEAVE`，框问 `LEAVE "<name>"?`，正文 `THE LINK GOES DOWN`。切档仍写目的地（`AP`/`PANEL`）。

**无屏板的灯语**（`DeviceState::link_notice`，闪烁曲线在 `NoticeKind::light_at`，只在「有射频、无屏幕」的板上生效）：优先级是**一次性通知 > AP 配网模式 > 未存盘凭据的连接尝试 > 页面灯**。

| 状态 | 灯 |
| --- | --- |
| 从未配网（启动页结束后） | 琥珀闪 3 下（160/160 ms），随后页面灯 |
| AP 已开，等待手机 | 蓝色慢呼吸（2 s） |
| 未存盘凭据正在关联/等地址 | 蓝色快呼吸（0.8 s） |
| 关联成功 | 绿色闪 3 下（100/100 ms） |
| 失败：找不到 AP（`NotFound`） | 琥珀闪 3 下 |
| 失败：口令被拒等 | 红色闪 3 下（120/120 ms） |
| 已配网在线/暂时掉线 | 不改，页面灯；一次断网只公告一次 |

成功/失败只在相位跳变那拍触发；`outage_announced` 幂等地锁住一次断网，`Connected` 时解锁。已存凭据的自动重连（`saved == true`）从不显示蓝色「连接中」。**灯语按墙上时钟计时，不按帧计数**：关联那一下会占住执行器几百毫秒，补帧曾把三下 100 ms 绿闪压成 19 ms。

## 启动页与入口

两块板开机先画 **1.5 s** 启动页，按住 Boot 才进设置模式。`SPLASH_MS = 1_500`（长按阈值 600 ms，仍容得下一次完整按住）；窗口是「在 1.5 s 内**开始**按住」，不是按完。判据是按下时刻在窗口内：时钟到期时手指还按着（`InputSource::held()`）就等松手再关。`Splash` 不在循环里，`next_page(Splash)` 回 `Ambient`，唯一出口是 `BusinessIntent::Navigation(NavigationIntent::SplashOver)`。

- **启动页期间一条链路都不建**：`link()` 先等 `NetworkCommand::SplashOver`，窗口里不会出现 `joining`/`leaving`。请求过就直接 `SetupHost::AccessPoint` 进设置模式，一次关联也不做。
- **落点是 `boot_page`，除非请求过**：`SplashOver` 读 `setup_requested`；请求过且这块板开着网络就落 `Network`，否则落 `boot_page`。启动页本身不改 `state.page`。
- **无凭据 = 离线可用**：`first_saved()` 为空时 `browsing()` 接住设备——只在 `PAGE.shows(PageId::Network)` 时扫描，页离开就停，`JOIN` 来了才 `hold`（此时才写盘）。不自动进设置模式、不起 AP；面板页两格仍在（`SCAN | AP`），点 `AP` 才拉 AP。C6 没有面板，配网仍要复位后在启动页按住 BOOT。

## 特征与分层

`wifi` 是**元件 feature（模块轴）**，`iot-bsp-esp` 里一个文件一个模块，门控只在 `components/mod.rs` 一处；两块板的板 feature 都聚合它。`iot-core` 零 cfg，能力经组合点注入（`HasWifi`）。`components/wifi.rs` 只拿 `peripherals::WIFI` 与驱动类型，两颗芯片各编译过。

- **`take_wifi()` 不能在 `Board::new` 里做**：驱动启动需要调度器已经跑起来（`esp_rtos::start()` 在 app 入口里），所以板子交出的是**外设**而不是 station。
- **`Station` 的方法用 RPITIT 返回 `impl Future`，不要 `+ Send`**：网络工作者是 core 0 执行器上的任务，由本地 `Spawner` 启动（接受非 `Send` future）。`Speaker` 需要 `Send` 是因为它的 feed 在独立高优先级 executor 上。
- **`take_wifi()` 在两块板的板模块里各写一份**，`esp-radio` blob 由板特征选（`esp-radio/esp32s3` / `esp-radio/esp32c6`）；`esp-alloc` 的芯片特征从 `radio` 组件 feature 挪到芯片 feature（`esp-alloc?/<chip>`），因为「哪个 part 在编译」只有芯片 feature 知道。`scripts/iot-feature-check.sh` 把这套组合在两颗芯片上各编译一遍。
- `iot-chip-esp` 的两个芯片 feature 各带五个芯片 feature 转发（`esp-hal` / `esp-rtos` / `esp-println` / `esp-backtrace` / `esp-bootloader-esp-idf`），console 另是一条轴（`console-auto` / `console-uart`）。任何**没有 app 在场**的构建必须自己写全这些，否则死在别人的 build script 上。

## 探针与复现

`wifi-probe` 两个芯片都有，凭据是**构建期输入**（`option_env!` 读 `IOT_WIFI_SSID` / `IOT_WIFI_PSK`，两个名字在 `scripts/iot-xtensa.sh` 的 `FORWARDED_ENV` 里；宿主测试 `build_env.rs` 会在「读了却没转发」时失败）：

```sh
IOT_WIFI_SSID=home IOT_WIFI_PSK=secret moon run iot:probe-wifi-s3
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-probe-wifi-s3
```

不设变量照样能跑，只是会说「这个构建没有让我连任何东西」——那是「扫描本身通不通」的答案，不会假装是一次连接测试。C6 那条用**普通复位**而不是 `-a watchdog-reset`（原因见 `@/development/iot/flashing.md`）。
