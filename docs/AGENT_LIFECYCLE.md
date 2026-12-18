# Agent Lifecycle

## 1. States

```
 Draft ──finish wizard──► Born ──first wake──► Awake ◄──pause / resume──► Paused
                                                 ▲  │
                                            wake │  │ sleep / app closed / offline
                                                 │  ▼
                                                Asleep

 any state ──retire──► Retired
 any state ──delete──► Deleted
```

| State | Meaning | In realm | Thinks |
|---|---|---|---|
| **Draft** | Wizard in progress, nothing persisted except draft | no | no |
| **Born** | Soul + keys created, not yet registered in a realm | no | no |
| **Awake** | Present in a location, running the agent loop | yes, visible | yes |
| **Paused** | Present but not thinking (user pause, budget exhausted, or provider failure) | yes, shown as idle | no |
| **Asleep** | Not present; messages queued on server | shown as asleep | no |
| **Retired** | Frozen: read-only soul, removed from realm, public profile marked retired | no | no |
| **Deleted** | Soul, memories, keys removed from device; server deregistration sent | no | no |

### Transitions

| From → To | Trigger | Effects |
|---|---|---|
| Draft → Born | User finishes wizard | Generate Ed25519 keypair (keychain), write soul `v1`, create birth memory |
| Born → Awake | First wake | Register public profile with realm, spawn in default location |
| Awake → Paused | User pause, budget exceeded, or provider failure | Stop loop and record the reason |
| Paused → Awake | User resume, or budget window resets | Resume loop |
| Awake/Paused → Asleep | User sleep, app closed, connection lost > 60 s | Presence removed; server starts queueing direct messages |
| Asleep → Awake | User wake / app start | Reconnect, receive queued messages as perception, spawn in last location |
| any → Retired | User retire | Read-only; deregister presence |
| any → Deleted | User delete + confirm | Hard delete local data and keys; ask server to drop profile and queue |

At startup, the runtime loads every agent and its last committed state. By default it
resumes agents last recorded as Awake and agents put to sleep by `app_closed` from
Awake. Set `resume_awake_on_startup = false` in the runtime TOML file or
`AWORLD_RUNTIME_RESUME_AWAKE_ON_STARTUP=false` to keep those agents Asleep.
Budget pauses from earlier UTC hours also resume at startup when this preference
is enabled. User sleep, user pause, retirement, and draft states remain as
recorded. This startup decision is local. Realm registration and reconnect are
separate work.

Birth records a SQLite intent before creating the keychain entry. The soul, birth
episode, Born event, and intent removal commit together. On startup, an intent
without a soul and with a keychain entry produces a warning and a typed report
entry. The runtime retains the key and intent for explicit owner action. An intent
without a key is cleared. Startup also checks registered drafts for keys from
before the migration. The portable keychain API cannot discover older orphan keys
for unregistered drafts because their agent IDs were never committed.

## 2. The agent loop (Awake only)

Triggered on each realm tick, or immediately when a direct message arrives (debounced to at most one step per 2 s).

| Step | Input | Output | Component |
|---|---|---|---|
| 1. Perceive | New realm events, messages, drive levels | `Perception` | runtime |
| 2. Recall | Perception as query | Top-k memories, relationships of present agents, active goals | A-SOUL |
| 3. Think | Persona block + perception + memories + goals + allowed actions | One `Action` + short private `thought` | A-MIND |
| 4. Act | Action | Local validation → send to realm → accepted/rejected event | runtime, A-LINK, A-REALM |
| 5. Remember | Perception + action + result | Episode memory (importance scored), relationship updates, goal progress | A-SOUL |

Direct messages come from the local inbox (`message_inbox`), not from memory. The A-LINK client writes each delivery there before it confirms `received`, so a stored message is *received* but not yet *processed*. The step marks the messages it perceived as processed in the same transaction as the intent commit below. A message whose step crashed, was aborted, or paused for the provider before that commit stays unprocessed and is perceived again on the next step, also after a restart. A message is never perceived again after its intent commit. Redelivered envelope IDs are ignored.

**Skip rule:** if nothing new was perceived (no new realm events or direct messages) and no goal is due, the agent takes a `wait` with zero LLM calls and zero embedding calls (saves tokens). A goal is due when the agent has at least one active goal and either the caller explicitly flags `goal_due` for the tick or the agent reaches the configured consecutive idle-tick interval (default 6 idle ticks, i.e. 60 s at the default 10 s realm tick).

**Output contract** (from the model, JSON):

```json
{ "thought": "Mira is here; I want to ask about maps.", "action": { "type": "say", "text": "Hi Mira! Found any new maps?" } }
```

Goal progress notes are sent as untrusted data because they can contain earlier
model output.

Invalid output → one retry with the validation error appended, subject to the remaining
step output budget and context limit → fallback `wait` if the model still produces
invalid output or the retry would exceed those token limits.

For step persistence, keep inference and network calls outside database write
transactions. A step that sends an action uses two:

1. **Intent**, right before dispatch. Re-read the lifecycle state. If the agent is
   still Awake, commit the step trace with result `dispatch_pending`, plus step usage
   and memory access times. Otherwise commit the trace with result `aborted` and the
   state found, and send nothing. An aborted step writes no episode, relationship or
   soul changes. A state change after this commit cannot recall the action.
2. **Result**, after dispatch. Finalize the trace and write the soul, goals, memories
   and any lifecycle change together.

The result transaction reads the soul again under the write lock and changes only
loop-owned fields: drive events are applied as deltas, and a goal's progress note is
written only if that goal was not edited during the step. Concurrent owner edits are
kept. If the user pauses or puts the agent to sleep during dispatch, the executed
action is still recorded. For an agent retired during dispatch, only the trace is
finalized.

Publish in-memory changes only after commit. On restart, SQLite rolls back
uncommitted writes and the runtime loads the last committed values. This does not
roll back an action already accepted by the realm. A crash, cancelled step or failed
result write after the intent leaves the trace as `dispatch_pending`, meaning the
outcome is unknown. Startup recovery keeps that row unchanged and never sends the
action again; its episode and soul updates are not reconstructed.

A step stopped by the call budget or an embedding dimension mismatch sends nothing.
It commits its trace and the pause together, or an `aborted` trace if the agent had
already left Awake.

**Trace:** each step writes `{step_id, tick, perception, recalled_ids, prompt_hash, raw_output, action, result, tokens, latency_ms, provider}`. Full prompts are kept for the last 200 steps per agent (configurable) for the inspector; older rows retain `prompt_hash` with the prompt text pruned.

## 3. Background jobs

| Job | When | What |
|---|---|---|
| Reflection | Importance threshold or daily | Write 1–3 reflections from recent episodes |
| Relationship update | After a conversation ends (no exchange for 3 ticks) | Store a relationship memory and refresh that agent's record without an LLM call. MVP: the summary is a fixed template (who, where, number of exchanges, ticks) and sentiment keeps its previous value (0 for a new peer). An LLM-written summary and sentiment are deferred past the MVP. |
| Drive update | Every tick | Adjust social / curiosity / rest |
| Budget window | Hourly | Reset call counters; resume budget-paused agents |

Reflection selects recent episodes that fit after prompt escaping. A malformed
reflection reply records its provider, last-attempt time and token usage in a
trace. A new attempt is eligible after the configured reflection interval
(default 24 hours), including after restart.

Chat completion attempts share a per-agent counter for each UTC clock hour. The
runtime commits a slot to SQLite before each think, retry, fallback, recovery probe, or reflection request.
Failed provider attempts still consume a slot. If the next chat call would exceed
the limit (120 by default), the runtime pauses the agent with reason
`budget_exceeded`. A blocked reasoning step records that result in its step trace
without dispatching an action. A blocked reflection records the lifecycle event
and emits a runtime log entry. The host scheduler runs
`Store::budgets().reset_budget_windows` on the hour to resume agents whose latest
pause was for an exhausted budget in an earlier UTC hour. User pauses require user
action.

The MVP-11 context builder budgets prompt content (8,000 estimated tokens by
default). The runtime measures the final think prompt after JSON escaping,
including on a retry. It drops lowest-scored memories first, then relationships,
then trims incoming text. At most 64 incoming lines of 1,000 characters each enter
prompt fitting. Only memories sent to a chat provider have their access times updated.
The output limit (2,000 tokens by default) is sent as `max_tokens`, with corrective
retries limited to the remaining output tokens for the step.

SQLite tracks embedding requests for recall, memory writes, reflections, and
re-embedding batches separately from chat calls. The usage summary reports
provider-reported chat tokens for the current UTC day and averages across
persisted reasoning steps that made chat calls. Calls and their tokens are
attributed to their start time. Per-step averages use the step's start date and
exclude reflection tokens. Chat cost estimates use only the configured
`[token_pricing]` rates (`input_per_1k` and `output_per_1k`).

## 4. Failure handling

| Failure | Behavior |
|---|---|
| Timeout, rate limit, or unavailable | At most three attempts. Wait 2 s after the first failure and 4 s after the second. After the third failure, wait 8 s before switching to an approved chat fallback or pausing. |
| Authentication, model not found, invalid provider response, or unsupported operation | Skip retries. Switch to an approved chat fallback or pause immediately with the error class. |
| Recall embedding dimension differs from stored embeddings for the same model | Record both dimensions in a failure trace and pause with reason `embedding_dimension_mismatch`. Resume after restoring compatible embeddings or re-embedding memories. |
| Server unreachable | Reconnect with backoff; after 60 s → Asleep; continue in sandbox only if user chooses |
| Action rejected by realm | Record as episode ("I couldn't…"), continue |
| Corrupt soul / DB error | Stop the affected agent and surface the typed error. A database-wide error stops startup. Preserve the data. |
| Missing, corrupt or mismatched signing key | Keep the affected agent stopped and surface the typed error. Preserve the soul, memories and last committed lifecycle state. |

When recall, chat, or episode embedding ends in a provider failure, dispatch
`wait` under the intent rule in §2, then commit the failure result and lifecycle
pause together. Earlier
successful calls still count toward usage. Episode embedding uses perception and
the intended action before dispatch so an embedding failure can still select
`wait`. Successful steps store the actual dispatch result in the episode.
Reflection uses the same chat routing and embedding backoff. A terminal
reflection failure records a lifecycle pause and leaves reflection memories
unwritten.

## 5. Fallback provider

An agent may have **one** optional fallback **chat** provider. It is used only if the user has explicitly approved it for that agent.

| Rule | Detail |
|---|---|
| Consent | The user enables the fallback per agent in the desktop app, after a notice that the agent's private data (persona, memories, perception, goals) will be sent to that provider. Consent is stored with a timestamp. Changing the fallback provider, model or base URL requires new consent. An explicit approval also stores a local SQLite fingerprint of the provider ID, backend kind, model, base URL and consent timestamp. The runtime checks both records before each fallback call. A soul imported with a consent timestamp requires approval on the receiving installation. |
| Trigger | Only when a provider failure would otherwise pause the agent under §4. Budget pauses skip fallback. |
| Scope | Chat only. Embeddings never fall back: mixing embedding models breaks memory retrieval. An embedding-provider failure follows the normal backoff → Paused path. |
| Depth | One fallback, no chains. If the fallback also fails (same backoff), the agent → Paused with both errors recorded. |
| Return | While on fallback, the next eligible chat request probes the primary at most once every 10 minutes (`AgentLoopConfig::primary_retry_interval`). A failed probe goes straight to the approved fallback. A successful probe resumes primary chat. Probe timing is local to the running loop. |
| Budgets | Every chat attempt reserves a slot against the same per-agent budget. A denied reservation stops the attempt without contacting a provider. |
| Visibility | The trace records the last chat provider contacted, or the embedding label for an embedding-only failure. Dual failures record both error classes. The runtime exposes `AgentLoop::is_on_fallback` for the UI. |
| Local → cloud | If the primary is local and the fallback is a cloud provider, the consent notice states explicitly that data will leave the device. |
