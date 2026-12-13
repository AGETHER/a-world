# Implementation Report — research-informed reliability work (R1–R3)

> **Date:** 2026-12-12. **Branch:** `feat/research-r1-r3-reliability`, stacked on `research/open-source-integration` (PR #84).
> **Inputs:** [CODE_REUSE_AUDIT.md](CODE_REUSE_AUDIT.md), [docs/ROADMAP.md](../docs/ROADMAP.md) §3.
> **Scope:** R1–R3 from the roadmap. R4 needs a real model and is not done. R5–R10 need an accepted ADR and were not started.

## 1. Summary

| Item | Area checked | Result |
|---|---|---|
| R1 | Message idempotency across app restart | **New code.** Inbound direct messages are recorded by envelope ID before the agent perceives them; a redelivery after restart is dropped. |
| R2 | World state recovery | **New code + bug fix.** Pure event replay in `aworld-realm`; host tests replay the public event log against the live realm, persisted presence and a restarted host. The tests found that a restart silently relocated agents whose location had been removed from the configuration. Fixed. |
| R3 | Agent lifecycle and memory consistency | **New tests.** A real `AgentLoop::step` is interrupted in recall, think and act; recovery and the next step are checked against AGENT_LIFECYCLE §2. No defect found. |
| R4 | Real-model runs for MVP-23 and MVP-28 | **Not done.** Requires a live LLM provider; tests must use the mock provider (AGENTS.md §5). |

No external source code was copied. Three technical approaches from Clockgrove (MIT) were re-implemented as original Rust code and tests. No new dependency, crate, migration, protocol message or realm action was added.

## 2. Integrations and their sources

| A-WORLD change | Source project | Licence | Approach taken | Code copied |
|---|---|---|---|---|
| R1 `LinkRealm::admit` | Clockgrove — perception inbox deduplicated by activation key; turn keys make duplicates harmless (`apps/runtime/src/actor-agent.ts`, `docs/protocols/conversation-fibers.md`, commit `dd268e6`) | MIT, © 2026 Clockgrove | Make the durable record, not process memory, decide whether an activation is new. A-WORLD uses the existing `message_history` primary key (envelope ID). | None |
| R2 `aworld_realm::replay_positions` and host replay tests | Clockgrove — "the PostgreSQL journal of events is the one durable truth"; history replay (`apps/runtime/src/history-replay.ts`, `README.md`, commit `dd268e6`) | MIT, © 2026 Clockgrove | Fold recorded events with the pure realm rules and require the result to equal the live and persisted state. | None |
| R3 phase-boundary tests | Clockgrove — turn fibers checkpoint every phase and resume or retry at any phase boundary (`docs/protocols/conversation-fibers.md`, commit `dd268e6`) | MIT, © 2026 Clockgrove | Enumerate the loop's phase boundaries and test a stop at each one. A-WORLD does not resume; it checks the existing commit rules. | None |

The attribution is in the module doc of `crates/aworld-realm/src/replay.rs` and in this report. Because no code was copied, no `THIRD_PARTY_NOTICES.md` entry is needed (CODE_REUSE_AUDIT §5). Emergence World (CC BY-NC 4.0), agent-world and AWorld were not used for this work.

## 3. Comparison with the existing Rust code

| Topic | External implementation | A-WORLD before | Gap found | Action |
|---|---|---|---|---|
| Duplicate deliveries | Clockgrove: 256-entry inbox + durable turn key | `RecentIds` ring of 4,096 envelope IDs in `LinkClient`, memory only. The client sends `received` as soon as the app takes the envelope. `message_history.record` already ignored a repeated ID but nothing called it for inbound messages, and `IncomingMessage` has no ID. | After a restart, an envelope whose `received` frame was lost is delivered again and would be perceived twice. | R1 |
| World state from the log | Clockgrove: full replay of the journal | Pure `aworld-realm`; server persists presence rows and appends a public event log. No check that the two agree. | Restart with a removed location moved agents to the default location without any logged event. | R2 + fix |
| Interrupted steps | Clockgrove: checkpointed, resumable phases | Two-transaction step (intent, result); tests for a pause during a completion, a hanging dispatch (`interrupted_dispatch_leaves_a_pending_trace_that_recovery_keeps`) and a killed result transaction. | No test for a stop during recall or think, and the hanging-dispatch test did not check memories, soul, budget or the next step. | R3 |
| Memory retrieval, reflection, relationships | agent-world (Generative Agents), AWorld long-term memory | Implemented to A_SOUL_SPEC | None for the MVP | No change (not rewritten) |

## 4. Changes

### R1 — message idempotency (`aworld-runtime`)

- `MessageHistory::record` now returns `Ok(true)` when it stored the row and `Ok(false)` when the envelope ID was already present (`message_history.rs`). New `MessageHistory::has_inbound(agent, id)`.
- `Delivered::to_history_entry(agent_id, at)` builds the inbound history row for a direct message, keyed by the envelope ID (`link.rs`).
- `LinkRealm::admit(history, agent_id, delivered, at)` records the message, then buffers it for the agent's next step. A redelivered envelope returns `false` and is not buffered. Non-message envelopes are ignored (`runner.rs`).
- If the same envelope ID is already stored for *another* local agent or direction (sender and recipient in the same app), the message is still delivered, unrecorded, with a warning. See §6.
- The server end-to-end conversation test now wires deliveries through `admit` (`aworld-server/src/realm_e2e.rs`), which is the intended production wiring for MVP-32/33.

### R2 — world state recovery (`aworld-realm`, `aworld-server`)

- New pure module `aworld_realm::replay` with `replay_positions(start, events)` and `ReplayError` (`AlreadyPresent`, `NotPresent`, `WrongLocation`, each with the event index).
- **Fix** in `aworld-server/src/world.rs` (`start_host`): an agent persisted as awake or paused at a location that is no longer configured is now logged as `left` at that location and persisted as asleep. It wakes at the default location on reconnect and that arrival is logged. Before, it was restored at the default location with no event, so the public log, other agents' perception and replay all disagreed with the realm.
- Doc updates: module doc of `world.rs`; `docs/protocol/A_LINK_V1.md` (presence on authentication).

### R3 — agent lifecycle and memory consistency (`aworld-runtime`, tests only)

`agent_loop/tests/phase_crash.rs` stops a real step while one phase is blocked, drops it, runs `recover_startup`, and then runs the next step with a fresh `AgentLoop`:

| Stop point | Checked after recovery |
|---|---|
| Recall (query embedding) | Soul, memories and lifecycle state unchanged; no trace; 0 chat calls; next step is step 1 and succeeds |
| Think (chat completion) | Same, plus the chat budget slot stays counted (committed before the call) |
| Act (dispatch) | Same, plus exactly one `dispatch_pending` trace and one counted step; next step is step 2, sends only its own action, and the pending trace is kept unchanged |

## 5. Verification

All commands run in `/home/yigitos/Projects/a-world-reliability`:

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | no issues |
| `cargo test --workspace` | **412 passed, 0 failed, 5 ignored** (baseline on `main`: 399 passed, 5 ignored) |

New tests (13):

| Test | Proves |
|---|---|
| `runner::tests::admit_records_a_direct_message_once_and_buffers_it_once` | R1, same process |
| `runner::tests::admit_drops_a_message_redelivered_after_an_app_restart` | R1, file-backed store reopened |
| `runner::tests::admit_ignores_envelopes_that_are_not_direct_messages` | R1, scope |
| `runner::tests::admit_delivers_an_envelope_already_stored_for_another_local_agent` | R1, local sender and recipient |
| `message_history::tests::redelivered_message_is_stored_once` (extended) | `record` return value, `has_inbound` |
| `replay::tests::arrivals_moves_and_departures_fold_into_positions` | R2 fold |
| `replay::tests::replay_continues_from_a_snapshot` | R2 start state |
| `replay::tests::inconsistent_sequences_name_the_first_bad_event` | R2 errors |
| `replay::tests::emitted_events_replay_to_the_live_positions` (proptest) | Every event sequence the realm rules emit — joins, leaves, pauses, ticks with random actions — replays to the live positions |
| `world::tests::event_log_replays_to_the_live_and_persisted_realm_across_a_restart` | R2 on the real host: live = persisted = replayed, before and after restart and expiry |
| `world::tests::restart_with_a_removed_location_keeps_the_event_log_replayable` | R2 regression test for the fix; failed before it |
| `phase_crash::crash_during_recall_leaves_no_trace_and_no_chat_usage` | R3 |
| `phase_crash::crash_during_think_keeps_the_committed_chat_slot_and_nothing_else` | R3 |
| `phase_crash::crash_during_act_leaves_one_pending_trace_and_never_resends` | R3 |

`realm_e2e::conversation::two_agents_converse_through_the_server_while_a_third_elsewhere_hears_nothing` passes with the new `admit` wiring.

## 6. Not verified / limitations

- **R4 not done.** MVP-23 and MVP-28 still need a run against a real model.
- **Loss window remains.** The link client confirms `received` as soon as the app takes the envelope, and the inbox is in memory. A crash after `admit` but before the agent's next step loses the message for the agent; it stays visible in the history. Closing this needs a durable "perceived" marker (a migration) or confirming after persistence (A-LINK client change). Needs a maintainer decision.
- **History key.** `message_history.id` is the envelope ID alone, so a message between two agents of the same app can only be stored once (outbound or inbound). R1 handles it by delivering without recording. Fixing it means a key of `(id, agent_id, direction)`, which is a schema change. Needs a maintainer decision.
- **Production wiring.** No desktop/runtime host connects `LinkClient` deliveries to a `LinkRealm` yet (MVP-32/33). `admit` is ready for that work; only the e2e test uses it today.
- **Replay after retention.** The server prunes event log rows older than the retention period (default 30 days), so a full replay from an empty realm only works within that window. The tests replay complete logs.
- **R3 stop model.** Stops are modelled by dropping the step future at a blocked await, plus the existing process-kill test for the result transaction. A kill during the intent transaction itself is covered only by SQLite atomicity, not by a dedicated test.
- Postgres-backed stores were not exercised; host tests use the in-memory presence store and event log, as the existing tests do.

## 7. Out-of-scope findings

- This branch is stacked on PR #84 (`docs/ROADMAP.md`, `CODE_REUSE_AUDIT.md`); merge PR #84 first.
- Embedding usage after an interrupted recall was not asserted (the counter semantics for an unfinished request are not specified in AGENT_LIFECYCLE §3).

## 8. Decisions needed

1. Close the R1 loss window: durable perceived marker (migration) or confirm-after-persist (client change)?
2. Re-key `message_history` to `(id, agent_id, direction)`?
3. Which of R5–R10 to open as `architecture` issues / ADRs.
