# Code Reuse Audit — open-source agent-world projects

> **Document type:** research output. No architecture, schema or scope decision is made here.
> **Date:** 2026-12-12. **Branch:** `research/open-source-integration`.
> **Scope:** four external repositories were read at source level to find agent runtime, lifecycle, memory, scheduler, communication, world simulation and event-system code that A-WORLD could reuse.
> **Rules applied:** [PROJECT_RULES.md](../PROJECT_RULES.md) (§1 architecture protection, §2 no scope creep, §11 MVP discipline) and the dual `MIT OR Apache-2.0` licence of A-WORLD (ROADMAP D9).

---

## 1. Result in one paragraph

**No external code was copied into A-WORLD.** *Update 2026-12-12:* three technical approaches (Clockgrove, MIT) are now ported as original Rust code and tests for R1–R3; see [IMPLEMENTATION_REPORT.md](IMPLEMENTATION_REPORT.md). All four projects are written in Python or TypeScript, and A-WORLD's Rust crates already implement the equivalent MVP features (Generative-Agents-style retrieval, reflection, relationship memories, budgets, recovery, a tick-based realm with signed message relay). Every component that would add *new* behaviour changes the soul schema, the realm action set or the A-LINK protocol, which needs an accepted ADR first ([PROJECT_RULES §3](../PROJECT_RULES.md#3-decision-control)). The useful output is therefore a set of **reference designs**, ranked and mapped to roadmap items in [docs/ROADMAP.md](../docs/ROADMAP.md). One source (Emergence World) is CC BY-NC 4.0 and may only ever be used as a cited reference.

## 2. Sources examined

| Repository | Commit read | Language | Licence | Compatible with `MIT OR Apache-2.0`? |
|---|---|---|---|---|
| [EmergenceAI/Emergence-World](https://github.com/EmergenceAI/Emergence-World) | `a7aa4bb` (2026-10-02) | none (docs, profiles, datasets only) | **CC BY-NC 4.0**, "Research-Only License Notice" | **No.** Non-commercial clause; content may not be redistributed in an MIT/Apache project. Reference and citation only. |
| [sbenodiz/agent-world](https://github.com/sbenodiz/agent-world) | `13d62db` (2026-03-07) | Python (Django, Daphne) | Apache-2.0 | Yes, with NOTICE/attribution. `reverie/` is upstream Stanford Generative Agents code with its own terms and is unused by the project; it was not considered. |
| [clockgrove/clockgrove](https://github.com/clockgrove/clockgrove) | `dd268e6` (2026-12-12) | TypeScript (Cloudflare Workers, PostgreSQL) | MIT (REUSE 3.3 annotated; third-party files in `provenance.json`) | Yes, with copyright notice. |
| [inclusionAI/AWorld](https://github.com/inclusionAI/AWorld) | `bef598f` (2026-11-09) | Python | MIT | Yes, with copyright notice. |

Licence texts were read from each repository's `LICENSE` file (and `REUSE.toml` for Clockgrove), not inferred from GitHub metadata. GitHub reports Emergence World as `NOASSERTION`; the file itself is CC BY-NC 4.0.

## 3. Component inventory

Status values: **Reference** (design idea only, no code taken) · **Not applicable** (A-WORLD already has it, or it conflicts with a rule) · **Integrated** (code or algorithm adapted into A-WORLD). No component reached *Integrated*.

### 3.1 Agent runtime and lifecycle

| Component | Source | Licence | What it does | A-WORLD today | Status | Reason |
|---|---|---|---|---|---|---|
| Turn fibers with per-phase checkpoints | Clockgrove `docs/protocols/conversation-fibers.md`, `apps/runtime/src/actor-agent.ts` | MIT | Each turn is resumable at any phase boundary; a PostgreSQL key makes retries never duplicate a message or commit | MVP-13 recovery after restart; trace per step (`aworld-runtime/src/recovery`, `trace.rs`) | **Integrated** (approach, R3) | Phase-boundary interruption tests in `aworld-runtime/src/agent_loop/tests/phase_crash.rs`. No code taken. |
| Perception inbox deduplicated by activation key | Clockgrove `actor-agent.ts` (last 256 activations) | MIT | Duplicate deliveries join the existing turn instead of starting a new one | In-memory ring of recent envelope `id`s drops repeats (`RecentIds`, `aworld-runtime/src/link.rs`) | **Integrated** (approach, R1) | `LinkRealm::admit` (`aworld-runtime/src/runner.rs`) keys inbound direct messages by envelope ID in the existing `message_history` table, so a redelivery after restart is perceived once. No code taken. |
| Checkpoint repository (session snapshot, versioned) | AWorld `aworld/checkpoint/` | MIT | Generic key-value checkpoint of agent session state | SQLite soul store + lifecycle state (MVP-12/13) | Not applicable | Duplicates existing store; Pydantic/Python-specific. |
| Long-poll agent loop over MCP (`wait_for_event` → `get_world_context` → `act`) | agent-world `mcp_server/`, `world/events.py` | Apache-2.0 | External LLM agents join the world through MCP tools | Agents think on-device and talk A-LINK over WebSocket (D1, D4) | Not applicable | An MCP entry point is a new protocol/integration category → ADR. Also conflicts with "agents have no tools in the MVP" (PROJECT_RULES §9). Listed as a Phase 3 question. |
| Per-turn tool-call budgets by turn type (regular 30, reaction 2, …) | Emergence World `docs/ORCHESTRATION.md` | CC BY-NC | Caps work per turn type | Calls/hour and tokens/step budgets (MVP-18, `budget.rs`) | Reference only | Licence. Idea of a separate, smaller budget for *reactive* steps is noted for Phase 3. |

### 3.2 Memory

| Component | Source | Licence | What it does | A-WORLD today | Status | Reason |
|---|---|---|---|---|---|---|
| Recency × importance × relevance retrieval, reflection | agent-world `reverie/` (Generative Agents, Park et al. 2023) | upstream terms | Original Smallville memory stream | Already implemented to spec: `retrieval.rs` (`0.995^hours`, weights 1.0/1.0/1.5), `aworld-mind/src/reflection.rs` | Not applicable | A-WORLD's implementation is the same algorithm in Rust, with budgets and redaction. |
| Long-term extraction ("agent experience", "user profile") with importance/message-count triggers | AWorld `aworld/memory/longterm/default.py` | MIT | LLM extracts durable facts from short-term history | `fact` memory kind; reflection triggered by importance sum ≥ 100 or daily | Reference | Overlaps reflection. A separate extraction pass would add LLM calls (PROJECT_RULES §7). |
| Tool-call / tool-result compaction | AWorld `aworld/memory/tool_*_compaction.py` | MIT | Shrinks tool traces in context | No tools in MVP | Not applicable | No tool calls exist to compact. |
| Tiered consolidation: memories → summaries → archive, token ceilings | Emergence World `docs/MEMORY.md` | CC BY-NC | Self-care job batches 500 memories into a summary | MVP has no auto-forgetting; old low-importance episodes are excluded from candidates | Reference only | Licence; and summarisation that replaces memories changes A-SOUL behaviour → spec change. |
| Idempotent consolidation jobs keyed by SHA-256 of the cadence slot, frozen manifests (≤ 512 items) | Clockgrove `packages/kernel/src/cognition/consolidation.ts`, `docs/protocols/consolidation.md` | MIT | Guarantees one consolidation job per actor per time slot, replayable inputs | Reflection eligibility is tracked per agent in SQLite, survives restart (AGENT_LIFECYCLE §3) | Reference | Equivalent guarantee exists. The frozen-manifest idea (record exactly which memory IDs a reflection read) is already covered by `source_ids`. |

### 3.3 Relationships

| Component | Source | Licence | What it does | A-WORLD today | Status | Reason |
|---|---|---|---|---|---|---|
| Typed relationship edges (trust, affection, familiarity, fear) in basis points with per-type cap and time decay, evidence table per event kind | Clockgrove `packages/kernel/src/cognition/relationships.ts` (`decayIntervalMs` 7 days, e.g. fear decays 500 bp/step) | MIT | Deterministic relationship maths, policy versioned per world | One `relationship` memory per known agent: LLM summary + sentiment −1..1 + `last_seen` (A_SOUL_SPEC §2.3) | Reference | Best design found, but new fields = soul schema change (`soul.v*`) → ADR. Strong Phase 3 candidate because it moves work from the LLM to local rules (PROJECT_RULES §7). |
| Pairwise score −100..100, threshold-crossing events (rival / acquaintance / friend …), co-location counter | agent-world `world/relationships.py` | Apache-2.0 | Simple symmetric score updated by emotes | Same as above | Not applicable | Simpler than A-WORLD's model; symmetric scores contradict per-agent private relationship memories. |

### 3.4 Scheduler, world simulation and events

| Component | Source | Licence | What it does | A-WORLD today | Status | Reason |
|---|---|---|---|---|---|---|
| Deterministic kernel; every change is a typed, validated command; the PostgreSQL journal is the single durable truth; replay | Clockgrove `packages/kernel`, `apps/runtime/src/history-replay.ts`, `docs/protocols/runtime-world-commands.md` | MIT | Full re-computation of world state from the journal | `aworld-realm` is pure (no I/O); server keeps a public event log (Postgres) | **Integrated** (approach, R2) | `aworld_realm::replay_positions` (`crates/aworld-realm/src/replay.rs`) plus a property test and host-level replay tests. Found and fixed a restart inconsistency. No code taken. |
| Named, recorded RNG streams (xoroshiro128+ seeded by FNV-1a of `[version, seed, stream]`); no implicit reseed | Clockgrove `packages/kernel/src/random.ts`, `deterministic-id.ts` | MIT | Reproducible randomness across replays | `aworld-realm` uses no randomness | Not applicable now | Becomes relevant only if the realm gains random rules; would also add an RNG dependency. |
| Overhearing and reaction turns (up to 4 listeners, 2 actions each) | Emergence World `ORCHESTRATION.md` | CC BY-NC | Speech triggers bounded reactions from nearby agents | `say` reaches agents at the same location at apply time; each agent decides on its next tick | Reference only | Licence. A-WORLD already delivers `say` to co-located agents; a faster reactive step is a lifecycle change. |
| Round-robin, one agent at a time, paid "boost" turns | Emergence World `ORCHESTRATION.md` | CC BY-NC | Turn order for viewing | All awake agents step per tick on their owner's device (D1) | Not applicable | Contradicts the on-device model; boost turns need an economy (out of MVP scope). |
| Per-agent async event queue with long-poll + heartbeat | agent-world `world/events.py` | Apache-2.0 | In-memory queue per agent | Server delivery queue, bounded, with expiry and overflow recovery (MVP-22, #70) | Not applicable | Weaker than what A-WORLD ships (no bound, no persistence). |
| Event manager with in-memory/Redis back ends | AWorld `aworld/events/` | MIT | Pub/sub for runner events | Tokio channels in runtime; Postgres event log on server | Not applicable | New storage/broker category (Redis) is excluded by ARCHITECTURE §10. |
| Governance: proposals, 70 % acceptance, auto-reject when threshold unreachable | Emergence World `docs/GOVERNANCE.md`, `ORCHESTRATION.md` | CC BY-NC | Agent self-government | None | Reference only | Licence; and governance is not in the MVP (PROJECT_RULES §11). Ties to the governance-gap finding in [AGETHER_RESEARCH.md](AGETHER_RESEARCH.md). |
| Needs that decay (energy, knowledge, influence), death at 0 energy for 48 h | Emergence World `ORCHESTRATION.md` | CC BY-NC | Pressure to act | Drives `social`, `curiosity`, `rest` 0–100, prompt-only bias (A_SOUL_SPEC §2.4) | Not applicable | Equivalent drives exist; agent death contradicts persistent identity (PROJECT_RULES §5). |

### 3.5 Observability

| Component | Source | Licence | A-WORLD today | Status | Reason |
|---|---|---|---|---|---|
| OTEL logging of world actions | agent-world `world/otel_logging.py` | Apache-2.0 | `tracing` + local per-step traces (MVP-05, `trace.rs`) | Not applicable | OpenTelemetry export would be a new dependency category; see AGETHER_RESEARCH on OTel GenAI conventions. |
| Run/step evidence, journal inspector | Clockgrove `docs/protocols/runs.md`, `apps/runtime/src/journal-inspector.ts` | MIT | Trace inspector planned in desktop (MVP-31/34) | Reference | UI guidance only. |

## 4. Why nothing was integrated as code

1. **Language.** The four projects are Python or TypeScript. "Reuse" would mean porting an algorithm to Rust. Every candidate algorithm was either already present in A-WORLD or tied to a schema/protocol change.
2. **Architecture rules.** Candidates with real value (typed relationship edges with decay, consolidation tiers, MCP entry point, reaction turns) change the soul schema, the lifecycle or the protocol. PROJECT_RULES §1/§3 require an ADR approved by two maintainers before any implementation; AI agents cannot approve one.
3. **Scope.** Phase 2 work is defined by `MVP-01 … MVP-40`. No MVP task asks for these features. PROJECT_RULES §2 forbids adding them speculatively.
4. **Licence.** Emergence World is CC BY-NC 4.0 and cannot be included in an `MIT OR Apache-2.0` project in any form beyond citation.

## 5. If a component is integrated later

Follow this order for each item listed as *Reference*:

1. Open an `architecture` issue, then an ADR (`docs/decisions/ADR-NNN-*.md`) when the item changes a schema, protocol or component boundary.
2. Port the algorithm into the owning crate (relationship maths → `aworld-core`, rules → `aworld-realm`, jobs → `aworld-runtime`); never vendor Python/TypeScript code.
3. For MIT or Apache-2.0 sources, keep the copyright line in a comment at the top of the ported file and add an entry to a `THIRD_PARTY_NOTICES.md` at the repository root (Apache-2.0 also requires carrying any `NOTICE` text; agent-world has no `NOTICE` file at `13d62db`).
4. Record the move here: change *Status* to **Integrated**, add the A-WORLD path, the source commit and the PR number.
5. Never port from Emergence World. Cite it, as required by its licence: *"Emergence World" by Emergence AI, licensed under CC BY-NC 4.0. Source: https://github.com/EmergenceAI/Emergence-World*.
