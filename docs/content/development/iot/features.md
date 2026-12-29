+++
title = "Cargo Feature 判据与内聚"
weight = 20
+++

# Cargo Feature 判据与内聚

## 背景

`apps/iot` 曾定义过一组"能力 feature"：`iot-core` 的 `led`/`button`、`iot-app` 的 `breath`/`button`。它们在 `drivers/mod.rs`、`state.rs`、`render.rs`（双 render 循环）、`main.rs`、`bsp` 里以 `#[cfg(feature=...)]` 散射，最终被整体删除。

删除不是权宜之计，而是发现它们不满足任何引入判据：vanling 单产品、单板，每种 build 需要的能力集由**板**（硬件轴）完全决定，软件轴从未存在过"两种配置"。

`page-model` / `remote` / `raster` 是落在软件轴上的 feature：S3 是带面板的完整产品档，C6 是无面板、无帧缓冲的按钮+灯珠与远程场景投影档，同一套服务既要能画页，也要能在没有光栅化与物理面板时用页面模型投影场景与命中，还要能在没有页面模型时只跑业务。它们不是芯片别名，也不改变任何硬件接线，只决定页面模型、像素渲染与远程运行时是否存在。

## 硬 feature vs 软 feature

Cargo 没有官方的硬/软分类，但生态实践（esp-hal、embassy、bevy、smithy-rs RFC-0015）划出的两类 feature 用例正好对应我们说的两个轴：

| | 硬 feature（硬件轴） | 软 feature（能力/行为轴） |
|---|---|---|
| 含义 | 选中目标：chip / board / ABI / toolchain | 同一块固定硬件上，编译进哪些可选能力/行为/依赖 |
| 语义 | 互斥，一次只开一个（由物理现实决定） | 加法式（union），任意组合应合法 |
| 例 | `esp32c6`、`esp32c6-devkitc-1` | `wifi`、codec、`bt-stack`；esp-radio 的 `wifi`/`ble`/`csi` |
| 生态参照 | esp-hal chip feature、embassy 按芯片拆分、cargo #2980 | Cargo Book "Features examples"、bevy profiles、pyo3 `std`/`abi3` |

判定：**换芯片/换板/换 ABI 才变 = 硬 feature；同一硬件上换产品档/换体积目标才变 = 软 feature 候选**。

## 软 feature 引入四判据（全中才引入）

1. **可选依赖门控** —— 省下一个完整后端/驱动栈的编译、flash、RAM（如 tls、codec、radio 栈）。
2. **官方 SKU 档位** —— 同一硬件出真实变体（lite/free），下游连 API 都不该见。
3. **大幅二进制瘦身** —— 可选大表/算法（如 unicode 表、编解码格式）真占 flash。
4. **运行支持开关** —— std/no_std、`rt`、日志通道、`unstable`/nightly 门控。

尤其注意：行为开关若在 opt-level≥2 下与常量折叠等价、且只有一个配置在售，就不该用 feature（编译器验证参考 nullderef *Why you shouldn't obsess about Rust features*）。反模式清单见文末。

## 内聚六规则

Cargo feature 是**加法语义**（union，开启一个不应关闭另一个），且是**库级全局**的（同一依赖图内无法"此实例开、彼实例关"）。因此内聚即把每个 feature 当作**可裁剪的模块轴**，而不是散落的 ifdef：

1. **一个 feature = 一个模块**：cfg 只在 `mod` 声明处门控一次，能力代码全部住在 owning 文件；off 即文件不存在。触碰多个文件的 feature 不内聚，把该层抽成一个模块。
2. **消费者零 cfg**：关闭时以 stub/no-op 提供同一 API，或把能力经 trait 在组合点注入；任何调用点出现 `#[cfg(feature=...)]` 即内聚泄漏。
3. **单一事实源在 Cargo.toml**：声明 + `dep:` 命名 + 组合关系都写在 `[features]`；bin/test 用 `required-features` 整体跳过。
4. **分层金字塔不平铺**：叶子 = 能力或 `dep:`；集合 feature 只组合叶子；元 feature（`full`/default）只写 `["..."]`，绝不直接门控代码。
5. **矩阵强制合法组合**：新增/改动软 feature，必须保证每个子集独立编译且测试通过（`cargo hack --feature-powerset` / `cargo fc`）；子集单独无意义 = 该 feature 不是独立单元。
6. **命名与文档承载角色**：能力/集合/硬件用不同词根；feature 清单与用途集中到文档页；禁用空的"假 feature"（优先 `dep:` 或模块背书）。

## 反面清单（本次删除项即反例）

- `led = []`、`button = ["led"]`、`breath = []`：空 feature，纯 cfg 开关，无依赖、无模块背书（违反 3/6）。
- cfg 同时出现在 `drivers/mod.rs`、`state.rs`、`render.rs`（双 render 循环）、`main.rs`、`bsp`（违反 1/2）。
- 唯一消费者是单产品单板，软件状态不存在（不满足四判据；参考常量折叠等价论证）。
- 无任何 feature 组合矩阵验证（违反 5）。

## 现状

`apps/iot` 的 feature 分两个轴：

```
iot-core     — 无 [features]
iot-bsp-esp  — 元件 feature（backlight / button / pca9557 / qmi8658 / es7210 / es8311 /
                             ft6336 / gc2145 / ws2812 / st7789 / wifi / screen / audio / audio-out / camera）
               板 feature（esp32c6-devkitc-1 / lckfb-szpi-esp32s3）＝ 元件聚合
iot-chip-esp — 芯片 feature（esp32c6 / esp32s3）+ 元件 feature（radio：Wi-Fi 驱动链接的 C 堆与
                它依赖的调度器集成，由 S3 的芯片别名捎带）
iot-app      — esp32c6（chip 别名）/ esp32c6-devkitc-1（default，聚合 wifi/tls/remote）
               / lckfb-szpi-esp32s3（聚合 wifi/localpage/tls/remote）
               软 feature：page-model（页面模型/页面声明/snapshot 编解码，无像素缓冲、无面板输出）
               软 feature：raster = page-model + 屏幕光栅化/离屏帧目标
               软 feature：panel = raster + 物理面板输出 sink
               软 feature：remote = page-model（场景投影；镜像像素另需 raster）
               软 feature：localpage = page-model + raster + panel（完整本地栈聚合）
```

- **元件 feature 是模块轴**：一个 feature = 一个元件模块（`components/` 里 `mod` 处门控一次、off 即文件不存在），板 feature 只聚合接线所需的元件，不散装依赖。空 feature（如 `button = []`）靠模块背书合法化（判据 rule 1/6 的「模块背书」），不属于当初删除的纯 cfg 开关。
- **虚拟元件 feature 必须自足**：`screen` / `audio` / `audio-out` 由实际元件装配而成，故须把自己读到的一切列进依赖，而不是依赖板聚合恰好也开了它——`screen` 曾 import `backlight` 而自身不依赖它，只因每块板都同时开了两者才一直编得过。`moon run iot:check-features` 逐个单独编译每个 feature 来守这条。
- **两轴命名判别**（rule 6「不同词根」的落地）：硬件轴用芯片/板产品名作词根（`esp32c6`、`esp32s3`、`esp32c6-devkitc-1`、`lckfb-szpi-esp32s3`），模块轴用元件裸名（`button`、`ft6336`、`pca9557`、`st7789`、`ws2812`、`screen`）。二者从名称即可分明互斥/加法语义，不加 `cmp-`/`board-`/`chip-` 前缀；真撞名后（如「板名恰等于元件名」）才考虑前缀。
- **板 feature 是硬件轴**：互斥，一次只开一个，由物理板型决定；`iot-core` 仍零 cfg，能力经组合点（板接线）经 trait 注入。
- CI 固定 `--no-default-features --features <board>`，构建的即该板全功能固件；元件 feature 的单独可编译性由 `check-features` 覆盖。
- **`page-model` / `raster` / `panel` 是渲染管线软 feature**：`page-model` 只编译页面模型、快照与服务页表（模块背书 `services/localpage.rs`、`shared/{page,surface,snapshot/page}`、`render/engine/projection`），不含像素缓冲或面板输出；无 `raster` 时场景投影由 `SnapshotRenderer` 在有远程需求时用 `surface::measure_into` 计算与光栅绘制同一几何的 `Layout` 并发布命中，零像素分配。`raster` 叠加光栅化与逻辑屏渲染器（`render/screen`、离屏帧目标），`panel` 再叠加物理面板输出接线；`remote = ["page-model"]` 的镜像像素依赖 `raster`，无 `raster` 的构建不暴露 `remote-mirror`。逻辑屏、策略与输出 sink 由运行时状态决定，物理面板不在场或 `RemoteOnly` 时页面仍可光栅化到按需分配的离屏目标，无本地/远程消费者时零重绘、零捕获、零编码。物理面板存在（`DeviceState::has_panel()`，来自 `SurfaceRole::Screen`）与页面模型可用（`Services::PAGES`）是两件事：落地页、按钮翻页与导航只受 `Services::PAGES` 与板子能力约束，服务器自动恢复与网络守门动作仍按物理面板判断。门控落在 `mod` 声明处（`render/mod.rs`、`render/screen/mod.rs`、`render/wire.rs`、`services/mod.rs`），关闭态由同签名 stub 或空表提供；`NetworkService` 仍处理 `LinkIntent`。`localpage = ["page-model", "raster", "panel"]` 保留为完整本地栈的兼容聚合：S3 板聚合开启（含 `remote`），C6 板聚合只开启 `remote`（经 `page-model` 投影场景），不开 `raster`/`panel`/`localpage`。矩阵由 `check-features` 与 `moon.yml` 钉住：`test`/`smoke-host`/`check-host` 显式 `host,localpage`，`test-nopage`/`check-host-nopage` 用 `host`（page-model + remote，无 raster/panel）覆盖场景投影路径，`check-features` 覆盖 `page-model`、`host`、`host,raster`、`host,panel`、`host,localpage` 以及显式关闭 `remote` 的 C6 page-less 编译路径。
- **`remote` 是远程屏运行时软 feature**：模块背书是 `runtime/feature/remote/`（`hub`/`wire`/`mirror`/`scene` 与 `simulation`）；镜像/场景两通道仍有独立页面、通道、会话与协议，但共享同一个 `remote` feature 与 `RemoteHub` 组合点，不再拆成多个没有独立组合意义的空 feature。`remote` 依赖 `page-model`（场景投影与页面模型），镜像像素依赖 `raster`；`lckfb-szpi-esp32s3` 与 host 聚合开启（S3 同时有 `localpage` 全栈），`esp32c6-devkitc-1` 聚合开启但无 `raster`/`panel`/`localpage`，manifest 只发 `remote-scene` 不发 `remote-mirror`；无 `remote` 的构建由显式 page-less 组合与 `check-features` 钉住。门控落在 `remote/mod.rs`、`network/mod.rs` 与 `input/mod.rs` 的 `mod` 声明处，关闭态由 `remote/off.rs` 的同签名 `RemoteHub` stub、网络侧不挂载远程路由与输入侧空仲裁接管，消费者没有 feature `cfg`。`test`/`check-host`/`test-nopage`/`check-c6` 与 `check-features` 覆盖开启和关闭两条路径。
