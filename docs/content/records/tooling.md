+++
title = "宿主工具记录"
weight = 60
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 宿主工具记录

`apps/devtool`（通用）与 `apps/iot/crates/tool`（IoT 专属）的分工、入口与命令表见[速查](@/roadmap/cheatsheet.md#devtool)。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

## 停表逻辑有两份，改一处要改两处

`[测试]` devtool 的 `tail`/`run` 与 iot-tool 的 `log` 各持一份 `Stop`/`Watch`/`emit`：`run`/`tail` 在 `apps/devtool/src/{run,tail}.rs`，串口在 `apps/iot/crates/tool/src/device.rs`。没有抽公共 crate，是因为让 iot-tool 依赖 devtool 会把一个通用 bin 拖进固件工具链；反过来 devtool 依赖 iot-tool 更荒唐。两边的三个停表条件（见 `--until`、静默 `--idle`、到时限）与大小写不敏感子串语义必须同步，各自测试各钉一份。

## 退出码不是装饰

`[测试]` `0` 满足、`1` 跑完但条件确定为假、`2` 用法、`3` 前置失败（缺命令/缺文件/缺 `curl`）、`124` 超时。`run` 正常结束时透传子进程码，因此 `--until` 未命中而子进程退出 0 仍是 `1`——脚本不能把"跑完了"当成"等到了"。

## `run` 的进程组是必需的

`[测试]` macOS 没有 GNU `timeout`；`run` 以 `process_group(0)` 起子进程，超时后 `killpg` 先 TERM 再 KILL。只 `child.kill()` 会留下孙进程继续占端口/串口，下一轮构建看到的是旧进程。

## 全量输出永远落盘

`[测试]` 控制台只回 `--max-bytes`（默认 64 KiB）并自报截断，全量写到 `.devtool/run-<pid>.log` 或 `--out`。截断而不报会把"没看到 panic"变成假阴性；`.devtool/` 已在 `.gitignore`。
