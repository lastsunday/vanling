+++
title = "TODO Triage Record"
weight = 401
sort_by = "weight"
[extra]
source_file_hash = "6896bad343966f7d1d120828235b3481ac8a9f05"
translated_at = "2026-12-03T14:46:25Z"
+++

<!-- doc-audience: ai -->

# TODO Triage Record

`development/server/TODO.md` used to be the server's work entry point, but it was a second copy of the same axis as `roadmap/_index.md`: both carried priority columns that contradicted each other, the location columns rotted after refactors, and 18 "suggested: new crate" entries sitting in a table nobody adjudicated amounted to silent approval. **A document is not a state machine**: a backlog should be carried by something that can report its state automatically.

## There is now only one priority authority

- The backlog reads only [`roadmap/_index.md`](@/roadmap/_index.en.md); there is no second table. Priorities are assigned by humans, and agents do not infer them.
- **Behavioural defects that can be asserted** are carried by `#[ignore = "reason"]` tests, so a refactor reports whether the bug is still there.
- **"Why it was abandoned"** goes on this page, not in the roadmap.
- **A new dependency** goes through [dependency candidates](@/discussions/dependency-candidates.en.md) first, and `Cargo.toml` changes only after human approval.

## Dropped approaches

| Item | Why it was dropped |
| --- | --- |
| Hann-window crossfade against clicks (512 samples) | The input PCM is itself continuous, so chunk boundaries produce no discontinuity; windowing only changes the energy envelope |
| First-packet silence trim + 40 ms preroll | Incompatible with the two-stage streaming architecture: the first packet is sent as soon as a token arrives, while trimming has to wait for later audio, which amounts to delaying the first packet to the end of the sentence |

## Expired defects that no longer hold

Leaving these in the backlog would mislead:

| Item | Finding |
| --- | --- |
| MCP authentication missing | Implemented: `/mcp` in `component/mcp/mod.rs` carries `get_auth_layer()`, and security separately adds per-principal rate limiting |
| Audio hot-path cloning | The old `default_listener.rs` is deleted; the current `OpusDecodeNode` decodes once per 20 ms and does one `to_vec` per VAD window, not the hot path the row described |
| Clock overflow | `service/src/session/` no longer uses `Local::now()` in timeout arithmetic |
| VAD receiving non-16 kHz | `OpusDecodeNode` unifies every configured sample rate to 16 kHz through a rubato FFT, and the chain has no second audio entry |
| MCP ABBA lock ordering | The old `api/src/mcp/mcp_host.rs` no longer exists and the current component has no cross-instance locks; "re-check before reintroducing multi-endpoint aggregation" has entered the roadmap and is no longer kept as a defect row |

## The only guard test left

`opus_configure_zero_sample_rate_does_not_panic` (`api/tests/pipeline_nodes_test.rs`, `#[ignore]`): `Configure(sample_rate = 0)` panics at the `unwrap` in `ropus::Decoder::new(0, …)`, and the test asserts "must not panic". Remove `#[ignore]` once fixed.

VAD at non-16 kHz does not hold, so there is no failing path to assert; the TTS tail hold buffer is a missing feature rather than a behavioural defect, so it stays in the roadmap and gets no ignored test.
