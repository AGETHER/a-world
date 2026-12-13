# Technical Roadmap — research-informed work order

> **Status: proposal.** This page orders technical work using the open-source research in [research/CODE_REUSE_AUDIT.md](../research/CODE_REUSE_AUDIT.md). It does **not** change scope or architecture.
> The authoritative roadmap, phase plan and decisions D1–D23 stay in [ROADMAP.md](../ROADMAP.md). Phase 2 tasks stay in [MVP_TASKS.md](MVP_TASKS.md) (D8).
> Items marked **ADR** need an accepted ADR approved by ≥ 2 maintainers before implementation ([PROJECT_RULES](../PROJECT_RULES.md#approval-process)).
> Date: 2026-12-12.

## 1. Where A-WORLD stands

| Area | Tasks | State on `main` |
|---|---|---|
| Foundation, A-SOUL, A-MIND, A-LINK, A-REALM | MVP-01 … MVP-28 | `DONE` (MVP-23 and MVP-28 still need a real-model run) |
| Desktop & UX | MVP-29 … MVP-35 | MVP-29, -30, -32 `IN REVIEW`; MVP-31, -33, -34, -35 `NOT STARTED` |
| Final audit | MVP-36 … MVP-40 | `NOT STARTED` |

The research found that A-WORLD's core already matches or exceeds the four reference projects on the MVP features (memory retrieval, reflection, budgets, recovery, signed relay, bounded delivery queue). The open work is the desktop path, the audits, and then Phase 3.

## 2. Dependency graph

```
Phase 2 (MVP)                                   Phase 3 (each needs scoping; ADR where marked)

MVP-29/30/32 ─► MVP-31 ─┐                       R5 relationship edges (ADR) ─► R7 memory consolidation (ADR)
                MVP-33 ─┼─► MVP-35 ─► MVP-36..40 ─►  R6 reactive steps (ADR)
                MVP-34 ─┘      ▲                      R8 governance primitives (ADR, after MVP acceptance)
                               │                      R9 external-agent bridge (ADR)
        R1, R2, R3 feed the audits (no ADR)
```

## 3. Phase 2 — finish the MVP

These items add no feature. They turn research findings into checks inside tasks that already exist.

| # | Work | Lands in | Depends on | Reference | ADR |
|---|---|---|---|---|---|
| R1 | **Duplicate delivery across app restart.** The link client already drops repeated envelope `id`s with an in-memory ring (`RecentIds` in `aworld-runtime/src/link.rs`). Check what happens after an app restart, when the ring is empty and the server redelivers queued messages: one perception per envelope must still hold. Add a test either way. | MVP-33, MVP-34 (`aworld-runtime/src/link.rs`) | MVP-32 | Clockgrove perception inbox keyed by activation; turn keys make duplicates harmless | No |
| R2 | **Realm replay test.** Re-apply the server's public event log with the pure `aworld-realm` rules and assert the same presence/location state. Proves the log is a sufficient record. | MVP-39 (`aworld-server` tests) | MVP-35 | Clockgrove "journal is the one durable truth", `history-replay.ts` | No |
| R3 | **Phase-boundary crash list.** Enumerate each agent-loop phase (perceive, recall, think, act, remember) and test a crash after each one: no lost memory, no duplicate action, budget slot still counted. | MVP-39 (`aworld-runtime` recovery tests) | MVP-13, MVP-35 | Clockgrove turn fibers checkpoint every phase | No |
| R4 | Complete the real-model runs open for MVP-23 and MVP-28. | MVP-23, MVP-28 | — | — | No |

Order: R4 any time; R1 with MVP-33/34; R2 and R3 during MVP-39.

**Progress (2026-12-12):** R1, R2 and R3 are implemented with tests on branch `feat/research-r1-r3-reliability` ([research/IMPLEMENTATION_REPORT.md](../research/IMPLEMENTATION_REPORT.md)). R4 needs a run against a real model and stays open.

**Progress (2026-12-12, delivery reliability):** confirm-after-persist, the durable `message_inbox` (received vs processed) and the `(envelope_id, agent_id, direction)` history key are implemented on `feat/alink-durable-inbox`. R4: opt-in real-model tests exist for MVP-23 (passes with `qwen2.5:3b`/`7b`) and MVP-28 (fails with local models up to 7B). See Part 2 of the implementation report. R5–R10 not started.

## 4. Phase 3 — candidates from research

Start only after MVP-40 ends with GO. Ordered by dependency and by value per LLM call saved.

| # | Work | Owning crate | Depends on | Reference (licence) | ADR |
|---|---|---|---|---|---|
| R5 | **Typed relationship edges with local maths.** Keep the LLM-written summary, add numeric dimensions (e.g. trust, familiarity) in basis points with caps and time decay, updated by local rules from realm events. Moves work from the LLM to rules (PROJECT_RULES §7). | `aworld-core` (model), `aworld-runtime` (job) | MVP-40 | Clockgrove `cognition/relationships.ts` (MIT) | **Yes** — soul schema `soul.v*` change + migration |
| R6 | **Reactive steps.** A small, separately budgeted step when an agent hears a `say` addressed to its location, instead of waiting for the next tick. | `aworld-runtime` | MVP-40 | Emergence World reaction turns (CC BY-NC, idea only) | **Yes** — lifecycle change (AGENT_LIFECYCLE §2) |
| R7 | **Memory consolidation tiers.** Summarise old low-importance episodes into cited summaries; originals stay user-visible. Keep `source_ids` as the citation. | `aworld-mind` (prompt), `aworld-runtime` (job) | R5 | Clockgrove consolidation manifests (MIT); AWorld long-term extraction (MIT); Emergence World tiers (CC BY-NC, idea only) | **Yes** — A_SOUL_SPEC §2.3 forgetting rule |
| R8 | **Governance primitives** (proposal, vote, threshold, auto-reject, dissent record) as realm actions. | `aworld-realm` | MVP-40, ROADMAP out-of-scope review | Emergence World governance (CC BY-NC, idea only); governance gap in [AGETHER_RESEARCH](../research/AGETHER_RESEARCH.md) | **Yes** — realm action set |
| R9 | **External-agent bridge** (e.g. MCP entry point to the realm) for agents not running in A-WORLD Desktop. | new seam, to be decided | R6, security review | agent-world MCP long-poll loop (Apache-2.0) | **Yes** — protocol + permissions (PROJECT_RULES §9) |
| R10 | **Deterministic RNG streams** — only if a realm rule ever needs randomness. | `aworld-realm` | R8 or any random rule | Clockgrove `random.ts` (MIT) | Yes if a dependency is added |

## 5. Explicitly not planned

| Idea | Source | Why not |
|---|---|---|
| Round-robin "one agent acts at a time" scheduler, paid boost turns | Emergence World | Contradicts D1 (agents think on-device); needs an economy (out of scope). |
| Agent death when a need reaches zero | Emergence World | Contradicts persistent identity (PROJECT_RULES §5). |
| Neural-link full memory transfer between agents | Emergence World | Private memories never leave the device (D1, PROJECT_RULES §9). |
| Redis event back end | AWorld | New storage category; ARCHITECTURE §10 excludes brokers. |
| Python/TypeScript code vendored into the repo | all | Rust workspace; port algorithms instead (CODE_REUSE_AUDIT §5). |

## 6. Keeping this page current

When an R-item becomes an MVP task, an ADR or a Phase 3 issue, link it in the table. When it is implemented with external code, update [CODE_REUSE_AUDIT.md](../research/CODE_REUSE_AUDIT.md).
