+++
title = "Development Records"
weight = 50
sort_by = "weight"
[extra]
source_file_hash = "dbfaf92b8864c23008c078bd7261734a54478a33"
translated_at = "2026-12-03T14:46:25Z"
+++

<!-- doc-audience: ai -->

# Development Records

**Every judgement here is produced by AI and has not been reviewed by a human.** This chapter keeps only **current conclusions, traps that fail silently, and rejected approaches**; the dated narrative of how things unfolded belongs to git history.

## The criterion

If a paragraph cannot change an LLM's next action, delete it. Four classes are kept:

- **Current hard constraints and budgets** — numbers, ceilings, directions that cannot be traded away
- **Traps that fail silently** — look right but go wrong, with no error
- **Rejected approaches likely to be raised again** — write the reason with them so they are not debated again
- **Re-checked current names and reproduction commands** — the code has changed, and old names mislead

## What not to write

- The image size, test count and date of each iteration (see `git log`)
- Questions the code or tests answer directly
- Unverified observations; where a trace is genuinely needed, write it as "reported" and mark it unreproduced

## Sections

| Section | Contents |
| --- | --- |
| [IoT implementation records](@/records/iot/_index.en.md) | Current constraints, traps and rejected approaches for each firmware domain |
| [Server records](@/records/server/_index.en.md) | The TTS stutter root cause, pipeline evolution, TODO triage and the dropped conclusions |
