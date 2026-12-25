+++
title = "芯片自身诊断记录"
description = "芯片温度、CPU 负载估算、复位原因、连续崩溃次数、S3 第二核栈水位与芯片修订号；真机读数与阈值校准。"
weight = 73
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 芯片自身诊断记录

`apps/iot` 与 `apps/iot-ui` 的芯片自身诊断：数据来源、真机读数、阈值校准与限制。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 只用芯片自身能力

不接外设、不改 ADC/GPIO、不接电压分压，所以**没有电压字段**，也不拿引脚读数伪造电压。温度只标为「芯片温度」并明确说明是芯片内部传感器，不写成环境温度。CPU 负载是协调器循环的估算值，只展示，不进入告警。字段缺失或旧固件不提供能力时，UI 一律显示 `—`，不显示 `0`。

## 数据路径与边界

- `apps/iot/crates/core/src/diagnostics.rs`：跨芯片模型 `ChipDiagnostics`、`ChipRevision`、`StackPeak`、`ResetReason`（稳定码 `0..6`：未知/上电/软件/看门狗/欠压/深度睡眠/其他）、`tenths_from_celsius()` 与 `LoadWindow`。
- `apps/iot/crates/chip-esp/src/diagnostics.rs`：`ChipDiagnosticsSampler` 的 C6 路径使用 `esp_hal::tsens`（`Config::default().with_range(MeasurementRange::Plus20To100C)`），只接受 `to_celsius()` 的校准结果，缺失校准返回 `None`，不使用 `to_uncalibrated_celsius()`。S3 由 `TemperatureSensor::new` 持有外设/时钟 guard 并配置量程 DAC，但每次采样前经 `SENS` 重新打开 TSENS 时钟与电源、等待 20k 个 TSENS 时钟周期稳定，再以 10 ms 超时轮询 `sar_tsens_ready`，超时返回 `None`；因为 Wi-Fi PHY 初始化会经 `phy_xpd_tsens()` 清掉 TSENS 电源位，而 `esp-hal` 1.3.0 的 S3 `get_temperature()` 对该等待没有超时。校准值取自 `esp_hal::efuse::temperature_sensor_calibration()`，换算沿用 Plus20To100C 公式（`raw * 0.4386 + 27.88 - 20.52 - calibration / 10`）。修订号来自 `esp_hal::efuse::chip_revision()`；S3 复用第二核栈水位，C6 返回 `None`；复位原因与连续崩溃次数来自 `boot.rs` 在 `note_boot()` 后保存的全局值。
- `apps/iot/crates/bsp-esp`：只在板模块接线 `TSENS` 并实现 `HasDiagnostics`，业务层不接触引脚或外设。
- `apps/iot/crates/app`：`WebSystem` 每 2 秒采样一次写入 `DeviceState.diagnostics`；`WebHealth` 将诊断字段写入 `health` JSON，可选字段可为 `null`，最坏情况缓冲 `STATE_BYTES = 1920`。CPU 负载由协调器主循环按实际经过时间统计一秒窗口。
- `apps/iot-ui`：`temperatureC10` 是整数十分之一摄氏度，显示为 `42.7 °C`；旧固件缺失字段时 Monitor 隐藏曲线，System 与 Overview 仍显示诊断行/卡片并落到 `—`。

## 真机读数

构建指纹：基于 `8bcb9de7` 的 2026-12-25 未提交工作树（含 S3 TSENS 重上电与超时修复），分别烧录 S3 与 C6 后从局域网 `/api/v1/state` 读取（真机标识不写入仓库）。

| 板卡与场景 | 读数 |
| --- | --- |
| S3 连续复位 3 次 | 每次启动日志均为 `[BOOT] reset reason Some(CoreUsbUart) (6); 0 crashed boot(s) in a row; Normal start`，约 2.98 s 出现 `[WATCHDOG] the first frame was shown and the network path settled; this boot is healthy`，无 5 s 看门狗复位 |
| S3 菜单页空闲 18–23 s | 温度 **43.4 → 47.3 °C**；CPU 负载 **1–5%**；第二核栈 **3328 / 8192 B**；修订号 **0.2** |
| S3 Camera 页持续 60 s（2026-12-22 工作树） | 温度 **46.4 → 47.3 °C**；进入页面后 CPU 负载升至 **28–33%**；第二核栈仍为 **3328 / 8192 B** |
| S3 看门狗复位校验（2026-12-22 工作树） | 人为 `watchdog-reset` 后 `resetReason=3`、`crashedBoots=1`；随后正常软件重启恢复 `resetReason=2`、`crashedBoots=0` |
| C6 启动（headless） | 日志 `[BOOT] reset reason Some(CoreUsbUart) (6); 0 crashed boot(s) in a row; Normal start`，约 2.1 s 出现 healthy；API `resetReason=6`、`crashedBoots=0`，`stackUsed=null`、`stackTotal=null` |
| C6 启动后 43 s 空闲 | 温度 **62.0 °C**；CPU 负载 **9%**；修订号 **0.2** |

C6 这块板只有 WS2812 与 Boot 键、没有产品负载路径，因此没有 C6 加压温升读数。C6 空闲芯片温度比 S3 高约 15 °C，是当前板卡实测事实，不能反推环境温度。

## 阈值校准

UI 阈值仍为 **70.0 °C 警告**、**85.0 °C 严重**（`CHIP_TEMP_WARN_C10 = 700`、`CHIP_TEMP_CRITICAL_C10 = 850`）。

- 实测最高正常空闲温度是 C6 的 62.0 °C，距警告线 8.0 °C、距严重线 23.0 °C；S3 加压峰值 47.3 °C，距警告线 22.7 °C。当前读数不会触发误报。
- 这是界面预警分级，不是芯片厂给出的结温上限；CPU 负载估算不参与告警。
- 未测项：C6 带载温升、环境温度与芯片内部读数的差值。若 C6 在更高环境温度下接近警告线，应先补测再调阈值。

## 测试与复现

- `[测试]` `core/src/diagnostics.rs` 覆盖复位码往返、温度取整与负载窗口；`shared/snapshot/web/tests.rs` 覆盖诊断 JSON、空值 `null`、diff 与最坏情况缓冲；UI 的 `deviceHealth.spec.ts` 覆盖 70/85 分级与 CPU 负载不告警，`deviceOverview.spec.tsx`、`monitorPanel.spec.tsx`、`systemPanel.spec.tsx`、`telemetry.spec.ts` 覆盖缺失字段显示 `—` 与曲线。
- `[实测]` `moon run iot:check-s3`、`check-c6`、`check-host`、`check-features`、`iot:test`、`iot:test-nopage`；`moon run iot-ui:typecheck`、`iot-ui:test`、`iot-ui:build`。烧录与读状态命令见[烧录文档](@/development/iot/flashing.md)；读 `/api/v1/state` 需设备自己的 `X-Device-Key`。
