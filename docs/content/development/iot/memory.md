+++
title = "内存核算"
weight = 35
sort_by = "weight"
+++

# 内存核算

`iot-tool elf ram` 把固件的内部 RAM 占用拆成静态段、主栈与芯片预留，并可用日志与基线检查改动影响。它只读 ELF、`nm` 和宿主机日志，不要求设备在线。

## 静态核算

```sh
moon run iot:tool -- elf ram
moon run iot:tool -- elf ram --elf target/riscv32imac-unknown-none-elf/release/vanling
moon run iot:tool -- elf ram --top 20
```

默认读取 S3 产品镜像。芯片由 ELF 的 `e_machine` 推断（Xtensa → S3，RISC-V → C6），也可用 `--chip s3|c6` 指定；指定值必须与 ELF 架构一致。

内部 DRAM 窗口由 `_stack_end_cpu0` 到 `_stack_start_cpu0` 加上芯片 profile 里的 ROM boot stack 组成：

- 起始地址、ROM 栈（8 KiB）、data cache（32 KiB，在可链接窗口之外）以及 PSRAM 窗口来自芯片 profile；S3 另有 32 KiB reclaimed DRAM，C6 无。
- 主栈跨度是 `_stack_start_cpu0 - _stack_end_cpu0`；下限取自 `apps/iot/.cargo/config.toml` 的 `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM`，报表给出高于下限的余量。
- 窗口内所有 `SHF_ALLOC` 且位于 `[起始地址, _stack_end_cpu0)` 的 ELF 段求和为静态占用；段和与窗口底之间的空隙单列为 alignment。
- `nm` 符号按地址落在静态区间内且大小非零来归属；profile 里登记的内部堆符号（C6 为 `iot_chip_esp::heap::esp32c6::DRAM_HEAP`）单列为 internal heap，其余按大小排序列出最大的固定静态符号。

报表用彩色条形图展示窗口组成、各段与最大符号的占比，并单列 `available RAM`：

- `window free` 是 linkable 窗口内未占用的字节；窗口恰由固定静态、内部堆、主栈与 ROM 栈之和构成，所以通常为 0，行内写出各项之和。
- `stack above floor` 是主栈高于下限的余量，只能通过调低栈下限回收，不是运行时可分配的堆。
- `PSRAM free` 在 ELF 里只有窗口大小；`--log` 的 `[HEAP]` 行给出运行时已用与剩余字节并画出占比。
- `--color auto|always|never` 控制 ANSI 颜色（默认只在终端且未设 `NO_COLOR` 时上色）；条形宽度取 `COLUMNS`，限制在 20–60 列。

芯片 profile 的常量与链接脚本、esp-hal 内存布局一一对应，新增芯片时先补 profile：

- `apps/iot/crates/app/linker/esp32s3-main-stack.x` / `esp32c6-main-stack.x`
- `apps/iot/crates/chip-esp/src/heap/esp32c6.rs`
- `apps/iot/crates/chip-esp/src/chips/`

## 基线与阈值

```sh
moon run iot:tool -- elf ram --baseline old.elf --check
moon run iot:tool -- elf ram diff old.elf new.elf --top 20
moon run iot:tool -- elf ram --min-stack 65536
```

- `--baseline <old.elf>` 在本次报表后追加与旧镜像的差异：固定静态、内部堆、主栈、栈下限，以及增大的段与按变化量排序的符号增减。`elf ram diff <old> <new>` 直接给出同一份差异，两个镜像的芯片必须一致。
- `--min-stack <bytes>` 在主栈跨度低于给定值时以非零码退出；`--check` 用清单里的栈下限作为阈值，`--check <bytes>` 等价于显式阈值。
- 与 `--log` 同用时，`--check` 还会在日志出现栈溢出时失败。

## 运行时日志

```sh
moon run iot:tool -- log s3 --out /tmp/boot.log
moon run iot:tool -- elf ram --log /tmp/boot.log
```

`--log <file>` 从设备日志提取运行期数据并与 ELF 对照：

- `[DISPLAY] main stack <bytes>`、`[DISPLAY] stack peak <used> B of <total> B`、`[STACK] core 1 peak ...` 取最高峰值；主栈行与 ELF 主栈跨度对照，display 峰值同时给出日志总量与当前 ELF 下的余量。
- `[VOICE] encode base <used> B of <total> B` 给出主栈在编码入口的已用高度，以及当前 ELF 主栈在该点之上还剩多少字节。
- `[HEAP] <bytes> B ... in PSRAM, of a <window>-byte window` 记录运行期 PSRAM 堆；ELF 中的 PSRAM 只是窗口大小。
- 带 `panicked at` 与 `Stack overflow detected` 的行会单独计数。

## 边界

ELF 只能反映静态链接进镜像的内部 RAM。运行期 malloc/堆分配、任务栈高水位和 PSRAM 堆的实际占用来自设备日志或 `/api/v1/state` 的 `health` 字段，不能从 ELF 推出。C6 的 `DRAM_HEAP` 在 ELF 里是一块预留数组，报表列出的是它的预留总量而非剩余量。内部 RAM 的精确峰值需要设备通过栈高水位日志实测；PSRAM 不可放任务栈或 DMA 描述符，也不能在 flash/cache 关闭时访问。
