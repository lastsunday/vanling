+++
title = "I²C 传感器、Env 页、Clock 页与 RTC 校时"
description = "BMP180、DS3231、PCF8591、DHT12 共享产品 100 kHz 总线：四驱动、2 秒轮询 worker、12 个物理槽位、Env/Clock 设备页、固定 UTC 偏移与本地时间、Web 可用性/写入状态；附台架读数与未验证项。"
weight = 86
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# I²C 传感器、Env 页、Clock 页与 RTC 校时

四个台架 I²C 模块的驱动、板级装配、轮询 worker、设备 Env 页和 Web 控制。驱动在 `crates/bsp-esp/src/components/`，共享总线装配在 `crates/bsp-esp/src/boards/lckfb_szpi_esp32s3/sensors.rs`，worker 在 `crates/app/src/runtime/workers/sensors.rs`。

## 总线、地址与数量上限

| 模块 | 地址 | 上限 | 说明 |
| --- | --- | ---: | --- |
| BMP180 | `0x77`、`0x76` | 2 | 气压/温度，芯片 ID `0x55`；两个槽位都轮询 |
| DS3231 | `0x68` | 1 | RTC，BCD 时间 + 温度；只提供时钟，不并入环境温度 |
| PCF8591 | `0x48`..`0x4F` | 8 | 8 位 ADC + DAC，标准模式器件 |
| DHT12 | `0x5C` | 1 | 温湿度，5 字节连读（不与 DHT20 的 `0x38` 冲突） |

- **共享产品总线，不另开 I²C 实例**：S3 产品 feature 启用 `sensors` 后，`I2C_FREQ_HZ = 100_000`；其他不启用传感器的构建保持 400 kHz。`Board::new` 把 `SensorSet` 挂到产品 `I2C0/GPIO1/GPIO2` 共享总线，`new_sensor_only()` 只给独立探针用。PCF8591 只保证 100 kHz 标准模式，因此以整条总线降速换取不需要运行时切频或 mux。100 kHz 下产品原有 I²C 设备仍能启动（见下）。
- **固定地址的上限**：DHT12 和 DS3231 每条总线各只能有一个；BMP180 最多两个（`0x76/0x77`），PCF8591 最多八个（`0x48..0x4F`）。超过上限或同地址重复需要 I²C mux 或第二条总线，本轮不做。
- **模块供 3.3 V**：模块常见 5 V 上拉，接到 S3 的 3.3 V I²C 会抬高 SDA/SCL。
- 每个驱动一个 Cargo feature，另有聚合 `sensors`；`lckfb-szpi-esp32s3` 产品 feature 引入 `sensors`。`sensor-probe` 是独立 bin，`required-features = ["lckfb-szpi-esp32s3", "sensors"]`，由 `check-s3` 单独检查、`probe-sensor-s3` 构建。

## 驱动与协议陷阱

### PCF8591

控制字节低两位选 `AIN0..AIN3`；`write_dac` 发 `0x40` + 值。读通道时**第一次单字节读返回上一次转换结果**，同时启动本次转换；芯片约 100 µs 出结果，所以驱动先写通道、读 1 字节丢弃、等 1 ms、再读 1 字节取值。测试钉住写控制字节、两次单字节读和丢弃第一个字节。`SelfCheck` 只写一次通道控制字节，不依赖读时序。产品里只读取通道，不把未接线的 ADC 原始值当成有效环境读数：PCF 在线时 Web 可用性为“硬件存在但无有效数据”，Env 页显示“芯片在线，通道未配置”。

### DS3231

`read_time` 校验 BCD 范围、12 小时制 AM/PM 与完整日历（含闰年），年份世纪位覆盖 `2100+`；`set_time` 按同一格式写回。状态寄存器 `OSF` 置位表示振荡器停过，轮询把它标为 `Invalid`，不把时间当作可信日历；Web 可用性显示“存在但无效”。温度按 `0.25 °C` 分辨率返回百分之一摄氏度，只作驱动能力，Env 页不把它当环境温度。

### DHT12

从 `0x00` 连读 5 字节：湿度整数 + 湿度十分位、温度整数 + 温度十分位、校验和（前四字节和）。温度符号位是字节 2 的 bit 7，对整段温度值生效；校验失败或格式/范围错误标 `Invalid`，总线错误先标 `Fault`，连续两次失败后转 `Absent`。两次读取至少间隔 2 秒，worker 以 2 秒周期调用；探针装配时的首读也在启动前完成，首轮前等 2 秒。

### BMP180

`init` 读芯片 ID（`0x55`）并读 22 字节校准系数，默认标准过采样；`read` 用数据手册整数补偿公式，测试覆盖算例（`150` = `15.0 °C`、`69964 Pa`）。产品轮询必须复用同一个已 `init` 的实例：重新 `new` 会丢掉校准并返回 `Uncalibrated`，首次产品联调曾因此把 `0x77` 显示成 `absent`，改为持有实例后恢复 `ready`。初始化失败的槽位保持 `Absent` 并每次轮询重试，热插后可恢复。

## 轮询、状态与共享模型

- `SensorSet::poll()` 每次读 12 个物理槽位（2×BMP180 + DHT12 + DS3231 + 8×PCF8591），缺硬件的槽位也保留为 `Absent` 并继续重试，因此重新插上模块不需要重启。状态变化只在 `Absent/Ready/Invalid/Fault` 翻转时打一条 `[SENSOR] ...` 日志。
- `sensor_task` 独占阻塞 I²C 调用：启动即发布一次快照，之后每 2 秒 `poll()` 并发送 `SystemIntent::Sensors(SensorSnapshot)`；页面和协调器不碰 I²C。RTC 写入走独立的一槽通道 `SensorClock`，由 worker 串行执行，写命令不阻塞协调器；写入结果由 worker 通过 `SystemIntent::ClockWrite` 发布为 `Saving/Confirmed/Failed`，页面显示结果而不是只写日志。
- `SensorSnapshot` 由 `SensorEntry` 组成：`kind/address/state/[u8;8]` 各 11 字节，最多 12 条。打包是为了让 `Intent` 环在音频捕获窗口预算内（见 `packed_entries_keep_the_intent_ring_inside_its_budget`）。
- Web 状态暴露 `env_availability` / `clock_availability`：`0` 不支持，`1` 板卡支持但无硬件，`2` 硬件存在但无效/无有效数据，`3` 有效；带完整 `clock_year/month/date/hour/minute/second`（按 `timezone_minutes` 换算后的本地时间）、`timezone_minutes`（默认 `480`）与 `clock_write`（`0/1/2/3` 空闲/保存中/成功/失败）。`env_sensors` 按物理槽位列出非 `Absent` 的环境传感器（`kind/address/state` 及适用的 `temperature_c10/humidity_rh_x10/pressure_pa`，不含 DS3231 和 PCF 原始 ADC），读数变化也推动 diff。`sensors` 是 JSON 字段组（`FIELD_SENSORS = 1 << 19`），整组参与 diff。
- Env 设备页是滚动页：只显示温度、湿度、气压、ADC，按物理槽位逐行列出芯片名 + 地址和该槽位自己的状态/值；同一物理量的多个来源分行列出，不平均、不覆盖。默认隐藏 `Absent` 槽位，页内“显示缺失槽位”开关只切换本页本地视图状态，默认关闭、不持久化也不同步；打开后列出全部物理槽位，缺失行显示“暂无硬件”，存在但无效/故障的槽位在两种模式下都保留。DS3231 不属于环境槽位，只出现在 Clock 页。
- Clock 设备页是独立滚动页：显示本地日期时间、`UTC±HH:MM`、RTC 可用性（可用/无效/不支持/无硬件）与写入结果（空闲/保存中/已确认/失败）；时区左右按钮按 15 分钟步进并可在无 RTC 时保存；`Date`/`Time` 按钮复用现有 Picker 弹窗（日期月历/滚轮与时间滚轮），`OK` 只更新本地草稿、`Cancel` 放弃，写入时再换算为 UTC；无 RTC 时仍可打开弹窗调整草稿和保存时区，但写入按钮禁用并显示无硬件说明。
- Web 集成：设备卡片“功能区域”按可用性显示环境/时钟 section（`1` 暂无硬件、`2` 无效、`3` 就绪），点击展开内联 `EnvironmentPanel`/`ClockPanel`，支持固定、折叠与排序。`EnvironmentPanel` 按温度/湿度/气压/ADC 分组显示固定物理槽位，默认只显示非 `Absent` 行，缺失槽位复选框是组件本地状态；没有“打开环境页”按钮；列表视图只保留只读能力徽标，不再提供 Env/Clock 弹窗入口。

## 时钟显示与校时

- 固定 UTC 偏移 `UtcOffset` 范围为 `-720..=840` 分钟、步进 15 分钟、默认 `+480`（`UTC+08:00`）；没有 IANA 时区或夏令时。`CivilTime::valid()` 与 BSP `set_clock()` 都校验月份、日长和闰年。
- 设备内部与 RTC/DS3231 一律保存 UTC；展示和日历输入经 `CivilTime::to_utc`/`from_utc` 按设备偏移转换，改时区只改变显示、不改 RTC。页脚/本地时钟、Web `clock_*` 字段与设备/Web 页面使用同一偏移。旧固件写入 RTC 的本地墙上时间升级后按 UTC 解释，用户重新对时一次即可。
- 时区存入现有 credentials store（版本升到 v2，兼容 v1 记录并在缺失时默认 `480`），不新增分区或依赖。Web `{"op":"timezone","minutes":...}` 与设备 Clock 页分别发出 `SystemIntent::SetTimezone`，再走 `NetworkCommand::SetTimezone` 持久化。
- RTC 有效时是权威时间源；SNTP 仅在没有有效 RTC 且没有挂起的手动写入时作为后备，不覆盖手动 RTC。写入路径：Web 本地日期时间 → `{"op":"clock", ...}` 按状态时区转 UTC → `SystemIntent::SetClock(CivilTime)` → `SystemCommand::SetClock` → `SensorClock` 一槽通道 → sensor worker → BSP `SensorSet::set_clock()`；BSP 写完整日期时间（含星期）、清 `OSF`、回读比对，worker 经 `SystemIntent::ClockWrite` 发布 `Confirmed/Failed`。`SystemService` 拒绝非法 `CivilTime`。
- Web `ClockPanel` 显示本地日期时间和可用性；时区选择与保存独立于校时，写入结果单独反馈；无 RTC 时仍可保存时区但禁用校时。`使用当前时间` 用浏览器当前瞬间换算到设备固定偏移后填入本地时间输入框。

## 台架实测与当前状态

2026-12-30 外部四个模块接入后重测（S3 产品靶，100 kHz 共享总线）：

- **独立探针基线**：扫描到 `0x18 0x19 0x38 0x41 0x48 0x57 0x5C 0x68 0x6A 0x77`；连续读取 `bmp180 temp=19.1C pressure=100726..100732Pa`、`ds3231 time=2000-01-01 02:34:48 weekday=1`、`pcf8591 ain0..3=128`、`dht12 temp=19.3C humidity=37.0%`。
- **产品固件启动**：`[SENSOR]` 首轮记录 `Bmp180 0x77 ready`、`0x76 absent`、`Dht12 0x5C ready`、`Ds3231 0x68 invalid`（`OSF` 置位）、`Pcf8591 0x48 ready`、`0x49..0x4F absent`；Wi-Fi 联网，`/api/v1/hello` 与 `/api/v1/state` 可访问，无 panic。BMP180 `0x77` 的首次联调失败就是上面“重新 new 丢校准”问题，修复后稳定 `ready`。
- **Web 状态**：`env_availability = 3`，`env_sensors` 按来源包含 `kind=0,address=0x77,state=1,temperature_c10=188,pressure_pa=100733`、`kind=1,address=0x5C,state=1,temperature_c10=188,humidity_rh_x10=387`、`kind=3,address=0x48,state=1`；DS3231 与 PCF 原始 ADC 不在 `env_sensors` 中。写入时钟前 `clock_availability = 2`，写入后变 `3`。
- **设备自带页面的内联面板**（无头 Chromium 打开设备实际提供的 SPA）：“功能区域”显示 `环境 · 在线`、`时钟 · 在线`；点击环境后直接显示分组读数：温度 `BMP180 0x77 18.8 °C`、`DHT12 0x5C 18.8 °C`，湿度 `DHT12 0x5C 39.1 %`，气压 `BMP180 0x77 1007.3 hPa`，模数输入 `PCF8591 0x48 芯片在线 / 通道未配置`；没有“打开环境页”按钮，只有区域标题的固定/折叠控件。时钟区域显示 `2027-03-01 12:37:18 · 在线`、日期时间输入框、`使用当前时间` 和 `设置时间`。
- **DS3231 写入与回读**：`POST /api/v1/action` 的 `op=clock` 拒绝 `2027-02-29` 与 `2027-02-30`（HTTP 400），接受闰日 `2028-02-29`；写入 `2027-03-01 12:34:56` 后日志 `[SENSOR] Ds3231 0x68 ready`，状态回读日期时间并继续走秒，`OSF` 已清。重启设备后首轮日志仍为 `Ds3231 0x68 ready`，时间保持且继续走秒（如 `2027-03-01 12:35:19`）。Web 时钟面板内写入 `2028-02-29 12:00:00` 后回读 `2028-02-29 12:00:02 · 在线`；清空输入提交显示“日期时间格式无效”；随后“使用当前时间”写入并回读 `2026-12-30 21:08:51`。

**未验证项 / 限制**：

- 本轮没有实际拔插模块，物理热插拔的 `absent/ready` 翻转日志未在台架上直接观测；轮询对缺失槽位持续重试的代码路径与模拟测试在，不能把本轮重烧录当作热插拔证据。
- PCF8591 的四个输入没有接已知电压源，`128` 不能当作校准或通道已正确切换的证据；Web/Env 只标“芯片在线 / 通道未配置”。
- BMP180、DS3231、DHT12 的温湿度/气压未与独立校准仪器比对；DS3231 温度未并入环境温度。
- 固定地址重复（多个 DHT12/DS3231）需要 I²C mux 或第二条总线，本轮不支持。
- 时区持久化、Clock 页本地时间写入与 Env 缺失槽位开关尚未在最新固件的 S3 台架上做物理验收；本轮只有宿主单元/UI/编译检查通过。
- 固定偏移不支持夏令时；旧 RTC 本地时间没有可恢复的时区信息，升级后只能按 UTC 解释并重新对时一次。
- 缺失槽位开关是本地视图状态，不持久化、不同步。

## 运行与检查

```sh
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-probe-sensor-s3
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:tool -- log s3 --secs 10 --idle 8 --out /tmp/sensor-probe.log
```

两块板都插着时必须带 `IOT_PORT`。`probe-sensor-s3` 只编译不烧录；`check-s3` 单独检查 `sensor-probe` feature 组合。宿主侧：`moon run iot:test-bsp` 含四个新 feature，`moon run iot:check-features` 把四个组件列入 `HOST_COMPONENTS`；产品/UI 相关验证命令见 `apps/iot/moon.yml`。
