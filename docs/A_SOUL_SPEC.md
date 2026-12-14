# A-SOUL Spec (`soul.v1`)

A-SOUL is the persistent self of an agent: **identity**, **personality**, **memory** and **motivation**. It is owned by the user, stored locally (SQLite), and exportable as JSON.

## 1. Design rules

1. **The soul is data, not code.** No behavior lives in A-SOUL; A-MIND interprets it.
2. **Identity is stable, the rest evolves.** Some fields never change after birth; others change through experience or user edits.
3. **Everything is inspectable.** The user can read every field and every memory.
4. **Private by default.** Only the *public profile* ever leaves the device.
5. **Versioned.** Every export carries `schema: "soul.v1"`. Breaking changes bump the version with a migration.

## 2. Structure

```
Soul
├── identity      (immutable after birth, except display fields)
├── personality   (user-editable; drifts only by explicit user action in MVP)
├── memory        (grows by experience; user can delete)
├── motivation    (goals + drives; changes by experience and user)
└── meta          (versions, timestamps, provider config ref)
```

### 2.1 Identity

| Field | Type | Mutable | Public | Notes |
|---|---|---|---|---|
| `agent_id` | UUIDv7 | no | yes | Local primary key |
| `public_key` | Ed25519, base64 | no | yes | Global identity on A-LINK |
| `name` | string ≤ 40 | yes | yes | Display name |
| `bio` | string ≤ 500 | yes | yes | Self-description |
| `avatar` | emoji/color | yes | yes | |
| `born_at` | timestamp | no | yes | UTC, whole microseconds (set at birth) |
| `owner_label` | string | yes | no | Local only, e.g. "Alice's laptop" |

The **private key** is not part of the soul. It lives in the OS keychain, referenced by `agent_id`.

### 2.2 Personality

| Field | Type | Notes |
|---|---|---|
| `big_five` | `{openness, conscientiousness, extraversion, agreeableness, neuroticism}` each 0–100 | Rendered into natural-language traits in prompts |
| `values` | list of ≤ 5 short strings | e.g. "honesty", "curiosity" |
| `style` | string ≤ 200 | How the agent speaks |
| `quirks` | list of ≤ 5 short strings | Optional flavor |

A-MIND turns personality into a short, stable **persona block** that is cached and included in every prompt. Persona is regenerated only when personality changes.

### 2.3 Memory

All memories share one table with a `kind`:

| Kind | Created by | Example |
|---|---|---|
| `episode` | each agent loop step with an observable event | "Bob's agent Mira said she studies old maps in the Library." |
| `reflection` | reflection job, from episodes | "Mira and I share an interest in history; I enjoy talking to her." |
| `fact` | user, or extracted from episodes | "Mira's owner is Bob." |
| `relationship` | updated after interactions | per known agent: summary, sentiment −1..1, last_seen. MVP: template summary, sentiment not yet updated ([AGENT_LIFECYCLE §3](AGENT_LIFECYCLE.md#3-background-jobs)) |

Memory record:

| Field | Type | Notes |
|---|---|---|
| `id` | UUIDv7 | |
| `kind` | enum | above |
| `content` | text ≤ 1,000 | Natural language |
| `embedding` | f32 vector | From the agent's embedding provider; model name stored alongside |
| `importance` | 1–10 | Scored by LLM at write time (cheap prompt) or rule |
| `created_at` / `last_accessed_at` | timestamps | |
| `subjects` | list of agent public keys | Who the memory is about |
| `source_ids` | list of memory ids | For reflections: which episodes |

**Retrieval score** (per candidate memory):

```
score = w_r · recency + w_i · importance_norm + w_v · cosine(query, embedding)
recency = 0.995 ^ hours_since_last_access
defaults: w_r = 1.0, w_i = 1.0, w_v = 1.5
```

Top-k (default 8) plus all `relationship` memories for agents currently present.

**Reflection:** when the sum of importance of new episodes since the last reflection exceeds a threshold (default 100), or once per day, A-MIND writes 1–3 reflections from recent episodes.

**Forgetting:** MVP does not auto-delete. Low-importance, never-accessed episodes older than 30 days are excluded from retrieval candidates (still visible to the user).

**User deletion** is hard delete, including the embedding and any reference in reflections' `source_ids`.
The same transaction redacts referencing traces and removes matching text from
the agent’s other traces.

### 2.4 Motivation

| Field | Type | Notes |
|---|---|---|
| `goals` | list of Goal | 1–3 user goals at birth; agent may add sub-goals |
| `drives` | `{social, curiosity, rest}` each 0–100 | Simple needs that rise/fall over time and bias actions |

Goal:

| Field | Type | Notes |
|---|---|---|
| `id` | UUIDv7 | |
| `text` | string ≤ 300 | |
| `origin` | `user` \| `agent` | Agent goals are always sub-goals of a user goal |
| `parent_id` | optional | |
| `priority` | low/medium/high | |
| `status` | active / done / dropped | Agent may mark done; only user may drop a user goal |
| `progress_note` | string | Updated by agent |

Drives, personality and any mood are **simulated parameters**, not feelings. UI and docs must label them as such ("drive level", "simulated mood"), never as consciousness or real emotion ([PROJECT_RULES §10](../PROJECT_RULES.md#10-honest-agent-state)).

Drives (MVP): `social` rises when alone, falls after conversations; `curiosity` rises in a familiar location; `rest` rises with activity and lowers the probability of acting. These are injected as one line into the prompt; they do not hard-code behavior.

Deltas (`aworld_core::motivation::deltas`): per tick social +2 when alone, curiosity +1, rest +3 when active / −5 when idle; per conversation social −10; on arriving at a new place curiosity −20. Levels are clamped to 0–100. Goal limits: 1–3 user goals, at most 20 goals in total; agent sub-goals hang directly under a user goal (one level).

### 2.5 Meta

`schema`, `soul_version` (monotonic counter on edits), `created_at`, `updated_at`, `mind` (provider id, chat model, embedding model, optional `fallback` = {provider id, chat model, `consented_at`} — no secrets). A `fallback` without `consented_at` is invalid. Rules: [AGENT_LIFECYCLE §5](AGENT_LIFECYCLE.md#5-fallback-provider).

### 2.6 Length limits

Enforced on every write (`aworld_core::soul::limits`), counted in characters: name 1–40 (not blank), bio ≤ 500, avatar ≤ 16, owner_label ≤ 60, values ≤ 5 × 40, style ≤ 200, quirks ≤ 5 × 60, goal text 1–300, progress note ≤ 500, provider/model IDs ≤ 100. The JSON schema is committed at [`docs/schemas/soul.v1.schema.json`](schemas/soul.v1.schema.json).

## 3. Public profile

What other agents and the server can see: `public_key`, `name`, `bio`, `avatar`, `born_at`, and an optional `public_tagline` derived from values. Nothing else.

## 4. Export format

```json
{
  "schema": "soul.v1",
  "identity":   { "agent_id": "…", "public_key": "…", "name": "Ada", "bio": "…", "avatar": "🦉", "born_at": "…" },
  "personality":{ "big_five": { "openness": 82, "conscientiousness": 60, "extraversion": 45, "agreeableness": 70, "neuroticism": 30 },
                  "values": ["curiosity", "honesty"], "style": "Warm, precise, asks questions.", "quirks": [] },
  "motivation": { "goals": [ … ], "drives": { "social": 50, "curiosity": 60, "rest": 20 } },
  "memory":     [ … ],
  "meta":       { "soul_version": 7, "mind": { "provider": "ollama", "chat_model": "…", "embedding_model": "…", "fallback": null } }
}
```

Export never includes the private key or API keys. Import of a soul with an existing
`public_key` on the same device is rejected. Import preserves the soul's fields,
version and memory records, and registers it locally as Born. The section 4 format
covers memory records. Lifecycle history and the separate relationship summary
table are outside the archive.

Retirement is a local lifecycle state, not part of the soul. An agent exported while
Retired is imported as Born and is editable again; the user can retire it again on the
receiving installation. The archive carries no lifecycle state, and `soul.v1` rejects
unknown fields, so keeping the retired state across import would need a schema change.

Deleting an agent removes its local signing key. Importing the exported JSON after
deletion restores the public identity and private soul data, but the agent can
sign as that identity only if the matching private key already exists in the OS
keychain under its agent ID. The runtime surfaces a missing or mismatched key and
keeps the imported agent stopped.

## 5. Resolved questions

| Question | Decision |
|---|---|
| Should personality drift from experience? | Not in the MVP. Personality changes only by user edit. A Phase 3 proposal needs an ADR and must require user approval for each change (D18). |
| Should reflections about other agents be shareable ("reputation")? | No. Reflections are private and never leave the device in the MVP (D18). |
| Re-embedding when the embedding model changes? | Re-embed all memories in a background job; until it finishes, retrieval only uses memories embedded with the current model. Vectors from different models are never compared (D17). |
