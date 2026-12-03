+++
title = "管道演进记录"
weight = 403
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 管道演进记录

单链 + 观察者形态取代了什么、为什么这么选。管道现在是什么样，见[统一管道](@/development/server/pipeline.md)。

## 为什么是单链

`audio → ASR → text → LLM → text → TTS → audio` 天生单向，只是一串首尾相接的节点，所以所有节点应是**同构的流变换器**，链是它们的嵌套折叠。旧实现违反了这一点：

- **平行 Vec + 魔法索引**：`InputChain{nodes, resettable, reconfigurable}` 靠固定下标对齐（`nodes[2]`=ASR、`resettable[1]`=ASR），换顺序即静默错位，编译期不可见。
- **ling/tts 特权**：两者被当成必须成对出现的特权节点，割裂了「它们只是链中普通节点」。
- **听/说两段链**：`build_hearing` + `build_speaking` 各有生命周期与消费逻辑，Session 轮询听段、Round 长 task 消费说段。
- **工厂层级冗余**：`PipelineFactory` trait + `NodeFactory` struct 只为隔离 service 与 api 具体类型，实际只需求「按 Round 建链」。
- **职责错位**：Session 既总调度又驱动两段链，与 Round 的 per-turn 处理重叠。

## 现在的形状

| 维度 | 替换前 | 现在 |
| --- | --- | --- |
| 链结构 | 听段 + 说段两条 | **单条链** `opus→vad→asr→turn→ling→tts` |
| 建链 | `PipelineFactory` + `NodeFactory` | `Node::new_instance` 自带原型 + `compose_chain` + `with_node_templates` 注入裸原型 |
| 观察者 | Session 轮询链尾 | **双层**：内层 Round ← pipeline 广播 `Tapped`；外层 Session ← `RoundEvent` |
| 广播 | 无 | `Tapped{Before, After}` 双时机，引擎自动贴标签，业务节点无感 |
| Session | 驱动识别 + 驱动输出 | **只做 Round 生命周期**（shadow/upgrade/stop/phase/空闲），在 `RoundEvent` 上 `select!` |
| Round | 长 task 消费说段 | 内层统一消费（barge-in/推进/转发/超时/错误），外层暴露 `RoundEvent` |

## 蓝图里没落地的两块

代码里找不到对应实现，**不要当既有能力引用**：

| 设想 | 现状 |
| --- | --- |
| Stage E 数据回路：Ling 以 `NeedsInfo{query, via}` 声明缺数据，数据节点取数后绕回 Ling 再决策 | `PipelineEvent` 没有 `NeedsInfo`，也没有 `DataNode`；MCP 与历史由 `LingCore` 自己持有 |
| ling 内部 sub-pipeline：把约 200 行 `while has_next_step` 拆成 `web_node` / `agent_node` / `data_node` / `re_decision_node` | 仍是命令式循环 |

两项都不在 roadmap 跟踪；要推进先由人给优先级。

## 布局与类型取舍

| 决定 | 依据 |
| --- | --- |
| `pipeline.rs` → `pipeline/mod.rs` | 统一 `X/mod.rs` 惯例 |
| `StreamingOpusEncoder` 独立成 `api/src/component/tts/opus_encoder.rs` | 编码器与 TTS 引擎实现分开，`mod.rs` 只留装配 |
| `NodeCapability = dyn Any + Send + Sync`，不用自定义 trait + `as_any()` | blanket impl 经 `dyn` 动态分派会丢 `TypeId`，`downcast_ref` 返回 `None` |
