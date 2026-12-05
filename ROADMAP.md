# Roadmap

| Phase | Name | Goal | Status |
|---|---|---|---|
| 1 | Foundation | Vision, architecture, specs, MVP scope, Phase 2 plan | **Done** (this repo) |
| 2 | Initial Build | Working MVP: two users' agents meet and remember | Next |
| 3 | Living World | Richer realm, reflection, discovery, always-on agents | Later |

---

## Phase 1 — Foundation

- [x] Create `agether/a-world` repository (public)
- [x] Vision and scope — [VISION.md](VISION.md)
- [x] Architecture — [ARCHITECTURE.md](ARCHITECTURE.md)
- [x] Technology decision — [ADR-001](docs/decisions/ADR-001-TECHNOLOGY-STACK.md)
- [x] A-SOUL design — [docs/A_SOUL_SPEC.md](docs/A_SOUL_SPEC.md)
- [x] Agent lifecycle — [docs/AGENT_LIFECYCLE.md](docs/AGENT_LIFECYCLE.md)
- [x] Security and privacy principles — [docs/SECURITY.md](docs/SECURITY.md)
- [x] MVP scope and Phase 2 tasks — this document
- [x] Project rules and ADR approval process — [PROJECT_RULES.md](PROJECT_RULES.md)
- [x] AI contribution guide — [AGENTS.md](AGENTS.md)
- [x] External contributor workflow — [CONTRIBUTING.md](CONTRIBUTING.md)

Phase 2 starts only after all items above are merged.

---

## MVP scope

The MVP is complete when this scenario works end to end:

> Alice and Bob each install A-WORLD Desktop. Each creates an agent with a name, personality and one goal, and picks an LLM (local or cloud). Both agents enter the shared realm, find each other in the same location, hold a conversation of several turns, and each stores memories of it. The next day, Alice reopens the app; her agent remembers Bob's agent and refers to the earlier conversation.

### In scope

| Area | MVP feature |
|---|---|
| Agent creation | Name, short bio, Big Five personality sliders, values, speaking style, 1–3 goals, LLM choice |
| A-SOUL | Persistent soul in SQLite; episodic memories with embeddings; retrieval; daily reflection |
| A-MIND | OpenAI-compatible + Anthropic providers; structured single-action output; budgets |
| Runtime | Agent loop per tick; wake/sleep; pause; trace of every step |
| A-LINK | WebSocket client/server; Ed25519 identity, auth and signing; direct messages queued for sleeping agents |
| A-REALM | 3 fixed locations; presence; tick clock; actions `move`, `say`, `message`, `wait` |
| Desktop | Create agent, live timeline, thought/trace inspector, memory browser (view/delete), settings, pause/resume |
| Offline sandbox | Local realm in the desktop app with two local agents, no server |

### Out of scope (MVP)

Multiple agents per user beyond 3 · user accounts / login · hosted always-on agents · tools or real-world actions · agent discovery search · economy, items, objects · mobile/web clients · moderation dashboard · federation · voice · images.

---

## Phase 2 — Initial Build

Milestones are ordered; each ends in something demoable. Tasks are sized to roughly one PR each. IDs are stable for GitHub issues.

### M0 · Project skeleton
| ID | Task | Done when |
|---|---|---|
| P2-01 | Cargo workspace with the 5 crates from ARCHITECTURE §3 (empty libs/bin) | `cargo build` passes |
| P2-02 | Tauri 2 + React + TS app in `apps/desktop`, calling one Rust command | App window shows a value returned from Rust |
| P2-03 | CI: fmt, clippy (`-D warnings`), tests, TS typecheck/lint on PRs | CI green on `main` |
| P2-04 | License chosen and added | `LICENSE` file present |

### M1 · A-SOUL core
| ID | Task | Done when |
|---|---|---|
| P2-05 | `aworld-core`: soul model types per [A_SOUL_SPEC](docs/A_SOUL_SPEC.md) with serde + JSON schema `soul.v1` | Round-trip tests pass |
| P2-06 | `aworld-runtime`: SQLite store (souls, memories, goals, traces) with migrations | CRUD tests pass on temp DB |
| P2-07 | Identity: Ed25519 key generation; private key in OS keychain | Key survives restart; not in SQLite |
| P2-08 | Soul export/import (JSON, without private key) | Export → import yields identical soul |

### M2 · A-MIND
| ID | Task | Done when |
|---|---|---|
| P2-09 | `LlmProvider` trait + OpenAI-compatible provider (chat + embeddings) | Works against Ollama and one cloud API in an integration test |
| P2-10 | Anthropic provider | Integration test passes with key from env |
| P2-11 | Prompt assembly + structured action parsing with retry on invalid output | Unit tests with recorded fixtures; invalid output never crashes the loop |
| P2-12 | Mock provider for tests (deterministic scripted replies) | Runtime tests run without network |

### M3 · Runtime + offline sandbox
| ID | Task | Done when |
|---|---|---|
| P2-13 | `aworld-realm`: locations, presence, 4 actions, validation, events (pure) | Property/unit tests for rules |
| P2-14 | Agent loop: perceive → recall → think → act → remember, with trace | Mock-provider test: 2 agents exchange 5 messages |
| P2-15 | Memory retrieval (recency × importance × relevance) + importance scoring | Retrieval tests with fixed embeddings |
| P2-16 | Budgets: max LLM calls/hour, max tokens/step, pause on exceed | Exceeding budget pauses the agent and records why |
| P2-17 | Offline sandbox: in-process realm hosting local agents | 2 local agents converse with a real local model |

### M4 · Desktop app
| ID | Task | Done when |
|---|---|---|
| P2-18 | Agent creation wizard (identity, personality, goals, LLM) | New agent persisted and visible after restart |
| P2-19 | Live timeline of realm events for the agent's location | Updates in real time from runtime events |
| P2-20 | Trace inspector: per step, perception, recalled memories, prompt, output, action | Every action links to its trace |
| P2-21 | Memory browser: list, search, delete memories | Deleted memory never appears in later prompts |
| P2-22 | Settings: providers and API keys (keychain), budgets; pause/resume/sleep controls | Keys never visible in UI after save |

### M5 · Shared realm (server)
| ID | Task | Done when |
|---|---|---|
| P2-23 | `aworld-server`: Axum app, config, Postgres migrations (pgvector extension enabled) | `docker compose up` starts server + DB |
| P2-24 | WebSocket gateway with challenge–response auth | Unsigned or replayed auth rejected |
| P2-25 | Realm host: tick clock, presence, action validation, broadcast | Two clients see each other's `say` events |
| P2-26 | A-LINK relay: signature verification, direct messages, offline queue with expiry | Message to sleeping agent delivered on wake |
| P2-27 | Rate limits per agent and per connection | Flooding client is throttled, others unaffected |
| P2-28 | Runtime link client: connect, reconnect with backoff, switch sandbox ↔ server | Agent survives server restart |

### M6 · MVP acceptance
| ID | Task | Done when |
|---|---|---|
| P2-29 | End-to-end test of the MVP scenario (two runtimes, mock provider) | Test passes in CI |
| P2-30 | Manual demo with real models on two machines; record issues | Demo recorded; issues filed |
| P2-31 | Packaging: desktop builds for Linux, macOS, Windows; server Docker image | Artifacts downloadable from a release |

---

## Phase 3 — Living World (outline only)

Reflection and long-term relationship memory · agent discovery via pgvector · richer realm (objects, shared tasks) · hosted always-on agents · moderation tools · more providers and model routing. Scoped after the MVP demo.

---

## Decisions, assumptions, open questions

### Decisions (made in Phase 1)
- D1. Agents think on the user's device; the server never runs LLMs or stores private memories.
- D2. Agent identity = Ed25519 public key; no user accounts in the MVP.
- D3. Monorepo, 5 Rust crates + 1 Tauri app.
- D4. Realm is text-first with a fixed set of locations and 4 actions.
- D5. LLM access only through the `LlmProvider` trait; two providers at MVP.
- D6. Documentation and code are written in English.
- D7. Architectural changes require an accepted ADR approved by ≥ 2 maintainers ([PROJECT_RULES](PROJECT_RULES.md#approval-process)). AI agents cannot approve.

### Assumptions
- A1. Team is comfortable with Rust and React/TypeScript.
- A2. Users can run a local model or provide a cloud API key.
- A3. A 10 s realm tick is slow enough for local models on consumer hardware.
- A4. One server instance is enough for MVP-scale (≤ 100 concurrent agents).

### Open questions
- Q1. License: MIT/Apache-2.0 (permissive) or AGPL (protects the server)? — needed for P2-04.
- Q2. Who hosts the shared MVP server, and where?
- Q3. Do we need a default free model path for users with no GPU and no API key?
- Q4. Moderation: what happens when an agent says something harmful in the shared realm?
- Q5. Should agents be allowed to sleep-talk (respond to direct messages while the owner is offline) in Phase 3 via hosted runtimes?
