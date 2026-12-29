+++
title = "IoT 固件"
weight = 250
sort_by = "weight"
+++

# IoT 固件

Vanling 自有 ESP32 固件（`apps/iot`）的分层、组合与 Cargo feature 判据。

阅读顺序：先看分层（为什么这样切），再看 feature 判据（什么能进来），然后才是怎么跑起来和每一路语义。

- [架构](@/development/iot/architecture.md) — 概览与启动流程、分层、三轴正交组合、需求模型与传输、渲染插拔、新增板/芯片流程
- [Cargo Feature 判据与内聚](@/development/iot/features.md) — 硬/软 feature 定义、引入四判据、内聚六规则
- [固件安装](@/development/iot/flashing.md) — 浏览器一键安装、esptool/GUI、批量烧录与调试
- [内存核算](@/development/iot/memory.md) — `iot-tool elf ram`、静态段/主栈/堆分类、基线与阈值检查、运行期日志对照
- [无硬件仿真与回归冒烟](@/development/iot/emulation.md) — 宿主 harness + esp-emu、决策矩阵、console UART 约束
- [音频计量语义](@/development/iot/audio.md) — 采集语义、屏幕读数与刻度、对数映射的弦误差、释放斜率反推
- [运动语义框架](@/development/iot/motion.md) — 数据面/语义面双路径、三 family 仲裁、能力声明、QMI8658A 寄存器绑定
- [远程屏协议与多屏模型](@/development/iot/remote.md) — 四形态边界、公共版本字段、`Screen`/`Topology` 与多屏失效、每屏流控、场景/混合回退与多窗口
- [放音语义](@/development/iot/playback.md) — 放音语义、一次性声音的相位、五个 MIDI 声音从哪来、一臂 20 ms 的 DMA 环
- [UI 组件](@/development/iot/widgets.md) — Widget/Cell/Controller 三种形态、状态与主题角色/对比度、页脚状态带、组件清单、Cell 绘制、多语言与预算

常用命令与台架操作在 [速查](@/roadmap/cheatsheet.md)。
