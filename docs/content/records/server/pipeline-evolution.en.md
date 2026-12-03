+++
title = "Pipeline Evolution Record"
weight = 403
sort_by = "weight"
[extra]
source_file_hash = "94591281d70d8f87daf25779ebe8e296a91b423b"
translated_at = "2026-12-03T14:46:25Z"
+++

<!-- doc-audience: ai -->

# Pipeline Evolution Record

What the single chain + observer form replaced, and why it was chosen that way. For what the pipeline is now, see [Unified Pipeline](@/development/server/pipeline.en.md).

## Why a single chain

`audio → ASR → text → LLM → text → TTS → audio` is inherently one-directional, just a series of nodes chained head to tail, so all nodes should be **homogeneous stream transforms** and the chain is their nested fold. The old implementation violated this:

- **Parallel Vecs + magic indices**: `InputChain{nodes, resettable, reconfigurable}` relied on fixed indices lining up (`nodes[2]`=ASR, `resettable[1]`=ASR); reordering silently misaligned them, invisible to the compiler.
- **ling/tts privilege**: the two were treated as privileged nodes that must always appear as a pair, tearing apart the fact that "they are just ordinary nodes in the chain".
- **Hearing/speaking two chains**: `build_hearing` + `build_speaking` each had its own lifecycle and consumption logic; Session polled the hearing segment while Round ran a long task to consume the speaking segment.
- **Factory layering redundancy**: the `PipelineFactory` trait + `NodeFactory` struct existed only to isolate service from api concrete types, whereas the real need is "build a chain per Round".
- **Misplaced responsibility**: Session both orchestrated everything and drove the two chain segments, overlapping with Round's per-turn processing.

## The current shape

| Dimension | Before | Now |
| --- | --- | --- |
| Chain structure | hearing + speaking, two segments | **single chain** `opus→vad→asr→turn→ling→tts` |
| Chain construction | `PipelineFactory` + `NodeFactory` | `Node::new_instance` carries its own prototype + `compose_chain` + `with_node_templates` injecting the bare prototypes |
| Observer | Session polls the chain tail | **two layers**: inner Round ← pipeline broadcasts `Tapped`; outer Session ← `RoundEvent` |
| Broadcast | none | `Tapped{Before, After}` at both timings, labelled automatically by the engine, invisible to business nodes |
| Session | drives recognition + drives output | **Round lifecycle only** (shadow/upgrade/stop/phase/idle), `select!` on `RoundEvent` |
| Round | long task consumes the speaking segment | inner unified consumption (barge-in/advance/forward/timeout/errors), outer exposes `RoundEvent` |

## Two blueprint pieces that never landed

No corresponding implementation can be found in the code; **do not cite them as existing capabilities**:

| Idea | Current state |
| --- | --- |
| Stage E data loop: Ling declares missing data with `NeedsInfo{query, via}`, data nodes fetch it and loop back to Ling to decide again | `PipelineEvent` has no `NeedsInfo`, and there is no `DataNode`; MCP and history are held by `LingCore` itself |
| ling-internal sub-pipeline: split the roughly 200-line `while has_next_step` into `web_node` / `agent_node` / `data_node` / `re_decision_node` | Still an imperative loop |

Neither is tracked in the roadmap; pushing either first needs a human to assign priority.

## Layout and type trade-offs

| Decision | Basis |
| --- | --- |
| `pipeline.rs` → `pipeline/mod.rs` | Follow the unified `X/mod.rs` convention |
| `StreamingOpusEncoder` in its own `api/src/component/tts/opus_encoder.rs` | Keep the encoder apart from the TTS engine implementation; `mod.rs` only assembles them |
| `NodeCapability = dyn Any + Send + Sync` rather than a custom trait + `as_any()` | A blanket impl loses `TypeId` through `dyn` dynamic dispatch, so `downcast_ref` returns `None` |
