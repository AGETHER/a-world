# ADR-004: Character Look Storage

- **Status:** Proposed
- **Date:** 2026-12-07
- **Deciders:** agether core team (requires ≥ 2 maintainer approvals; AI agents cannot approve)

## Context

The Character Workshop ([CHARACTER_WORKSHOP_ROADMAP.md](../CHARACTER_WORKSHOP_ROADMAP.md)) lets a user design a 3D look: option ids per category plus optional custom colours. Today that look lives only in the desktop webview's local storage as a versioned record (`look` record version 2, CHW-3 and CHW-4). It is a single "look in progress", not tied to any agent.

CHW-7 needs each agent to keep its own look:

1. A look chosen while creating an agent must be stored with that agent, survive restarts, crashes and updates ([PROJECT_RULES §5](../../PROJECT_RULES.md#5-persistent-identity)), and reload when the agent is opened.
2. An existing agent's look must be editable without touching its provider settings.
3. Webview local storage is not a durable home for agent data: it is not migrated by the runtime, not covered by soul export/import, and can be cleared by the webview.

Storing the look with the agent changes either the soul schema (`soul.v1`) or the local database schema. Both are architectural changes under [PROJECT_RULES §1](../../PROJECT_RULES.md#1-architecture-protection), so this ADR is needed before CHW-7 is implemented.

> **Numbering:** `ADR-002` is reserved for the web world viewer ([WORLD-1](../WORLDTASK.md)); `ADR-003` is the 3D character rendering proposal on the Character Workshop branch. This proposal uses `ADR-004`.

## Options

| Option                            | Where the look lives                                 | Soul schema                                 | Leaves the device                       |
| --------------------------------- | ---------------------------------------------------- | ------------------------------------------- | --------------------------------------- |
| **A. Field in the soul**          | `identity.look` in `soul.v2`                         | Breaking bump to `soul.v2` with a migration | Only if made part of the public profile |
| **B. Own local table** (proposed) | `agent_looks` table in the runtime's SQLite database | Unchanged (`soul.v1`)                       | No                                      |
| **C. Webview storage per agent**  | `localStorage`, keyed by agent id                    | Unchanged                                   | No                                      |

## Decision

**Option B.** The runtime (`aworld-runtime`) stores each agent's look in a new local table, separate from the soul:

```sql
-- migrations/0005_agent_looks.sql
CREATE TABLE agent_looks (
    agent_id   TEXT PRIMARY KEY NOT NULL REFERENCES souls (agent_id) ON DELETE CASCADE,
    schema     TEXT NOT NULL,   -- "look.v2"
    data       TEXT NOT NULL,   -- the look record as JSON
    updated_at TEXT NOT NULL
) STRICT;
```

- **Format:** the same versioned look record the Workshop already writes (`{ version, look, colours }`, `apps/desktop/src/lib/lookStore.ts`). The runtime treats `data` as an opaque, size-limited JSON document: it validates shape and size (for example ≤ 4 KiB, string values only, bounded key count) but does not interpret option ids. The desktop app owns the catalogue and the fallback rules, as it does today.
- **Commands:** typed Tauri commands (MVP-32, `tauri-specta`): `get_agent_look(agent_id) -> Option<LookRecord>` and `set_agent_look(agent_id, LookRecord)`. `create_agent` accepts an optional look. No look means the default look.
- **Privacy:** the look is **Private** local data. It is not part of the public profile ([A_SOUL_SPEC §3](../A_SOUL_SPEC.md#3-public-profile)) and is never sent to the server or to an LLM provider. Publishing a public look descriptor is a separate decision (CHW-11, its own ADR).
- **Export/import:** soul export ([A_SOUL_SPEC §4](../A_SOUL_SPEC.md)) gains an optional top-level `look` field next to the memories, so a transferred agent keeps its look. Import accepts exports without it. This keeps `soul.v1` itself unchanged.
- **Deletion:** deleting or retiring an agent follows the soul's rules; `ON DELETE CASCADE` only removes the look when the soul row itself is removed.
- **The Workshop's local "look in progress"** stays in webview storage as a draft (like the wizard draft). It is copied into `create_agent` or `set_agent_look` when the user confirms.

## Rationale

- **No soul schema bump.** The look is cosmetic, changes often while the user experiments, and has its own versioning. Putting it in `soul.v1` would force a breaking `soul.v2` and a migration for every soul, and would couple soul validation (`aworld-core`) to a UI catalogue. Option A is rejected for that reason.
- **Durable and covered by the runtime's migrations.** A SQLite table survives restarts and updates, is backed up with the database, and can be migrated with the existing migration mechanism. Option C is rejected because webview storage is not durable agent data (PROJECT_RULES §5).
- **Clear ownership.** `aworld-core` and `aworld-realm` stay free of any look concept. `aworld-runtime` stores bytes it validates for size and shape. The desktop app interprets them. This keeps the component boundaries of [ARCHITECTURE §2](../../ARCHITECTURE.md#2-components).

## Consequences

- New migration `0005_agent_looks.sql`, store methods and tests in `aworld-runtime`; two new commands and an extended `create_agent` in `apps/desktop/src-tauri`, with regenerated bindings.
- Soul export/import handles an optional `look` field; tests cover exports with and without it.
- [A_SOUL_SPEC](../A_SOUL_SPEC.md) gets a short note that the look is stored next to the soul, not in it, and is private.
- The Workshop gains an "edit look for this agent" mode (CHW-7); the standalone draft mode stays.

## Open questions for maintainers

1. Is a 4 KiB size limit for the look record acceptable?
2. Should soul export include the look by default, or only when the user ticks an option?
3. Should retiring an agent keep its look (recommended: yes, like the rest of its local data)?
