+++
title = "TODO 分流记录"
weight = 401
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# TODO 分流记录

`development/server/TODO.md` 曾是服务端开工入口，但它与 `roadmap/_index.md` 是同一根轴的两份副本：两边都有优先级列且互相打架，路径列在重构后腐烂，18 条「建议: 新 crate」写在无人裁决的表里等于隐形批准。**文档不是状态机**：待办该由能自动报告状态的东西承载。

## 现在只有一处优先级权威

- 待办只读 [`roadmap/_index.md`](@/roadmap/_index.md)；不再有第二张表。优先级由人给，代理不自行推断。
- **能被断言的行为缺陷**用 `#[ignore = "原因"]` 测试承载，测试会随重构报告 bug 还在不在。
- **「为什么放弃」**进本页，不进 roadmap。
- **新依赖**先过[依赖候选](@/discussions/dependency-candidates.md)，由人批准后才动 `Cargo.toml`。

## 被丢弃的方案

| 项 | 丢弃原因 |
| --- | --- |
| Hann 窗 crossfade 防 click（512 samples） | 输入 PCM 本身连续，chunk 边界不产生不连续；加窗只会改变能量包络 |
| 首包静音裁剪 + 40 ms preroll | 与两阶段流式架构不兼容：首包在 token 到达时立即发出，裁剪要等后续音频，等于把首包推迟到句末 |

## 已过期、不再成立的缺陷

这些若还挂在待办里会误导：

| 项 | 核查结果 |
| --- | --- |
| MCP 认证缺失 | 已实现：`component/mcp/mod.rs` 的 `/mcp` 挂了 `get_auth_layer()`，security 另有 per-principal 限流 |
| 音频热路径克隆 | 原 `default_listener.rs` 已删除；现 `OpusDecodeNode` 每 20 ms 解码一次、每 VAD 窗 `to_vec` 一次，不是原描述的热路径 |
| 时钟溢出 | `service/src/session/` 已无 `Local::now()` 参与超时计算 |
| VAD 拿到非 16 kHz | `OpusDecodeNode` 把所有配置采样率经 rubato FFT 统一到 16 kHz，链上没有第二个音频入口 |
| MCP 锁顺序 ABBA | 原 `api/src/mcp/mcp_host.rs` 已不存在，现组件没有跨实例锁；「重新引入多端聚合前复查」已进 roadmap，不再保留为缺陷行 |

## 唯一留下的守门测试

`opus_configure_zero_sample_rate_does_not_panic`（`api/tests/pipeline_nodes_test.rs`，`#[ignore]`）：`Configure(sample_rate = 0)` 会在 `ropus::Decoder::new(0, …)` 的 `unwrap` 处 panic，测试断言「不应 panic」。修好后去掉 `#[ignore]`。

VAD 非 16 kHz 不成立，没有可断言的失败路径；TTS 尾部 hold buffer 是功能缺失而非行为缺陷，留在 roadmap，不写 ignored 测试。
