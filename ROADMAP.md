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
- [x] MVP scope — this document
- [x] Phase 2 task plan — [docs/MVP_TASKS.md](docs/MVP_TASKS.md)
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

**The authoritative Phase 2 task list is [docs/MVP_TASKS.md](docs/MVP_TASKS.md)** (decision D8). It holds 40 tasks with goals, dependencies, acceptance criteria and test expectations:

| Area | Tasks |
|---|---|
| Project Foundation | MVP-01 … MVP-05 |
| A-SOUL | MVP-06 … MVP-13 |
| A-MIND | MVP-14 … MVP-19 |
| A-LINK | MVP-20 … MVP-24 |
| A-REALM | MVP-25 … MVP-28 |
| Desktop & User Experience | MVP-29 … MVP-35 |
| Final Audit (mandatory) | MVP-36 … MVP-40 |

Phase 2 is complete when MVP-40 (MVP Release Audit) ends with an approved GO decision.

---

## Phase 3 — Living World (outline only)

Reflection and long-term relationship memory · agent discovery via pgvector · richer realm (objects, shared tasks) · hosted always-on agents · moderation tools · owner-level communication permissions (block / allow lists) · more providers and model routing. Scoped after the MVP demo.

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
- D8. [docs/MVP_TASKS.md](docs/MVP_TASKS.md) is the single source of truth for Phase 2 tasks. Task IDs are `MVP-01` … `MVP-40`.
- D9. License: dual `MIT OR Apache-2.0` ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)). Contributions are accepted under the same terms.
- D10. MVP ships two LLM providers, OpenAI-compatible and Anthropic, both in MVP-15 (matches ARCHITECTURE §8).
- D11. Provider failure may switch an agent to one fallback chat provider, only with explicit per-agent user consent ([AGENT_LIFECYCLE §5](docs/AGENT_LIFECYCLE.md#5-fallback-provider)). Embeddings never fall back.
- D12. `Action` and realm event types live in `aworld-realm` together with the realm rules ([ARCHITECTURE §3](ARCHITECTURE.md#3-repository-layout-phase-2-target)).
- D13. No owner-level communication permissions (block list, allow-list) in the MVP; protection relies on signatures, rate/size limits and maintainer bans ([SECURITY §5](docs/SECURITY.md#5-communication-permissions-mvp)).

### Assumptions
- A1. Team is comfortable with Rust and React/TypeScript.
- A2. Users can run a local model or provide a cloud API key.
- A3. A 10 s realm tick is slow enough for local models on consumer hardware.
- A4. One server instance is enough for MVP-scale (≤ 100 concurrent agents).

### Open questions
- ~~Q1. License~~ — resolved: D9.
- Q2. Who hosts the shared MVP server, and where?
- Q3. Do we need a default free model path for users with no GPU and no API key?
- Q4. Moderation: what happens when an agent says something harmful in the shared realm?
- Q5. Should agents be allowed to sleep-talk (respond to direct messages while the owner is offline) in Phase 3 via hosted runtimes?
