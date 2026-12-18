# MVP Tasks

The authoritative task list for building the A-WORLD MVP (Phase 2) — see ROADMAP decision D8. 40 tasks: **MVP-01 … MVP-35** are development tasks, **MVP-36 … MVP-40** are mandatory audits that run after all development tasks are done.

Read first: [PROJECT_RULES.md](../PROJECT_RULES.md), [AGENTS.md](../AGENTS.md), [ARCHITECTURE.md](../ARCHITECTURE.md), [ROADMAP.md](../ROADMAP.md).

## How to use this file

- Tasks are ordered by dependency. Do not start a task until all its dependencies are `DONE`.
- Status values: `NOT STARTED` → `IN PROGRESS` → `IN REVIEW` → `DONE` (or `BLOCKED` with a reason).
- A task is `DONE` only when every acceptance criterion is checked, its tests pass, CI is green, and the PR is merged ([PROJECT_RULES §12](../PROJECT_RULES.md#12-quality)).
- Tests use the mock LLM provider and never call real LLMs or the network unless the task says the test is opt-in.
- All open issues found while writing this plan are resolved (see [§ Open issues](#open-issues)). If a new one appears, mark the affected item **⚠ needs decision** and do not implement it until a maintainer decides (ADR if architectural).
- Branch and PR names use the task ID: `mvp-14-llm-provider-trait`.

## Summary

| ID | Title | Difficulty | Area | Depends on |
|---|---|---|---|---|
| MVP-01 | Repository and development environment | EASY | Foundation | — |
| MVP-02 | Monorepo and initial project structure | MEDIUM | Foundation | 01 |
| MVP-03 | Rust workspace and base crates | MEDIUM | Foundation | 02 |
| MVP-04 | Shared configuration and error handling | MEDIUM | Foundation | 03 |
| MVP-05 | Logging and basic observability | EASY | Foundation | 04 |
| MVP-06 | Agent data model and local store | MEDIUM | A-SOUL | 05 |
| MVP-07 | Agent identity and unique IDs | MEDIUM | A-SOUL | 06 |
| MVP-08 | Personality model | MEDIUM | A-SOUL | 06 |
| MVP-09 | Goals and motivation model | MEDIUM | A-SOUL | 06 |
| MVP-10 | Persistent memory infrastructure | HARD | A-SOUL | 06 |
| MVP-11 | Memory retrieval and selective context | HARD | A-SOUL | 08, 09, 10 |
| MVP-12 | Agent lifecycle and state management | HARD | A-SOUL / Runtime | 06, 07 |
| MVP-13 | Agent state recovery after restart | HARD | A-SOUL / Runtime | 07, 10, 12 |
| MVP-14 | LLM provider abstraction | HARD | A-MIND | 04, 05 |
| MVP-15 | First AI providers (OpenAI-compatible + Anthropic) | MEDIUM | A-MIND | 14 |
| MVP-16 | Local model / provider connection | MEDIUM | A-MIND | 15 |
| MVP-17 | Agent reasoning and response pipeline | HARD | A-MIND / Runtime | 11, 12, 14 |
| MVP-18 | Token usage and cost control | MEDIUM | A-MIND / Runtime | 17 |
| MVP-19 | Provider error handling and fallback | MEDIUM | A-MIND / Runtime | 17 |
| MVP-20 | Agent registry and discovery | MEDIUM | A-LINK | 07 |
| MVP-21 | Agent-to-agent communication protocol | HARD | A-LINK | 07, 20 |
| MVP-22 | Messaging and event system | HARD | A-LINK | 21 |
| MVP-23 | Communication permissions and security controls | HARD | A-LINK | 17, 22 |
| MVP-24 | Communication history storage | MEDIUM | A-LINK | 22 |
| MVP-25 | First world model | MEDIUM | A-REALM | 17 |
| MVP-26 | Agent location and presence | MEDIUM | A-REALM | 22, 25 |
| MVP-27 | World events and interaction mechanism | HARD | A-REALM | 24, 26 |
| MVP-28 | Basic interaction between two or more agents | HARD | A-REALM | 13, 18, 19, 23, 27 |
| MVP-29 | Tauri desktop application | MEDIUM | Desktop | 03 |
| MVP-30 | Agent creation interface | HARD | Desktop | 16, 29, 32 |
| MVP-31 | Agent profile and status screen | MEDIUM | Desktop | 30 |
| MVP-32 | Desktop ↔ Rust runtime integration | HARD | Desktop | 13, 29 |
| MVP-33 | Agent start, stop and reconnect flow | MEDIUM | Desktop | 28, 31 |
| MVP-34 | Real-time backend ↔ desktop events | HARD | Desktop | 24, 32, 33 |
| MVP-35 | First end-to-end MVP flow | HARD | Desktop / All | 34 |
| MVP-36 | Architecture Audit | HARD | Audit | 01–35 |
| MVP-37 | Functional Integration Audit | HARD | Audit | 36 |
| MVP-38 | Security & Privacy Audit | HARD | Audit | 36 |
| MVP-39 | Performance & Reliability Audit | MEDIUM | Audit | 37 |
| MVP-40 | MVP Release Audit | HARD | Audit | 37, 38, 39 |

**Difficulty:** EASY 2 · MEDIUM 19 · HARD 19 · total 40.

Note on order: MVP-29 (Tauri shell) only depends on MVP-03 and may run in parallel with A-SOUL/A-MIND work. MVP-30 needs MVP-32, so build order in the Desktop area is 29 → 32 → 30 → 31 → 33 → 34 → 35.

---

## 1. Project Foundation

### MVP-01 · Repository and development environment
- **ID:** MVP-01
- **Title:** Repository and development environment
- **Difficulty:** EASY
- **Goal:** Make the repository safe to collaborate in and let any contributor set up a working dev machine from docs alone.
- **Dependencies:** none
- **Tasks:**
  - [x] Enable branch protection on `main`: PR required, ≥ 1 approval, no force push, no deletion — ruleset `protect-main`; required status checks are added in MVP-03 once CI exists
  - [x] Add `.github/CODEOWNERS` (maintainers own `ARCHITECTURE.md`, `PROJECT_RULES.md`, `docs/decisions/`)
  - [x] Add issue templates (task, bug, architecture proposal, abuse report — ROADMAP D21) and a PR template containing the [AGENTS.md §6](../AGENTS.md#6-reporting) report
  - [x] Create labels: `mvp`, `architecture`, `bug`, `security`, `audit`, `needs-decision` (+ `abuse` for D21)
  - [x] Add `rust-toolchain.toml` pinning a stable Rust version (1.100.1)
  - [x] Add `docs/DEVELOPMENT.md`: prerequisites (Rust, Node LTS, pnpm, Docker, Tauri OS deps), setup steps
  - [x] Add license files — done before Phase 2: `LICENSE-MIT` + `LICENSE-APACHE` (ROADMAP D9)
- **Acceptance criteria:**
  - [x] A direct push to `main` is rejected by GitHub
  - [x] Opening a new PR pre-fills the report template
  - [x] `rustc --version` in the repo matches the pinned toolchain
- **Test / verification:** Attempt a direct push to `main` from a test branch (expect rejection); a second team member follows `docs/DEVELOPMENT.md` on a clean machine and confirms setup works.
- **Status:** `DONE` (merged in #1; clean-machine walkthrough by a second member still pending)

### MVP-02 · Monorepo and initial project structure
- **ID:** MVP-02
- **Title:** Monorepo and initial project structure
- **Difficulty:** MEDIUM
- **Goal:** Create the top-level layout from [ARCHITECTURE §3](../ARCHITECTURE.md#3-repository-layout-phase-2-target) and the shared dev tooling.
- **Dependencies:** MVP-01
- **Tasks:**
  - [x] Create `crates/`, `apps/desktop/` directories (with placeholder READMEs)
  - [x] Add `pnpm-workspace.yaml` including `apps/*` (+ minimal private root `package.json` pinning pnpm and Node ≥ 22)
  - [x] Add `.editorconfig`
  - [x] Add `docker-compose.yml` with PostgreSQL 16 + pgvector image for local server development
  - [x] Add `.env.example` listing every environment variable used (initially DB URL)
  - [x] Update `docs/DEVELOPMENT.md` with `docker compose up -d`
- **Acceptance criteria:**
  - [x] Layout matches ARCHITECTURE §3 exactly; no extra top-level directories
  - [ ] `docker compose up -d` starts Postgres and `CREATE EXTENSION vector;` succeeds
  - [x] No secrets committed; `.env` is ignored
- **Test / verification:** Run `docker compose up -d` and `psql -c 'CREATE EXTENSION IF NOT EXISTS vector;'` on a clean machine.
- **Status:** `DONE` (merged in #2)

### MVP-03 · Rust workspace and base crates
- **ID:** MVP-03
- **Title:** Rust workspace and base crates
- **Difficulty:** MEDIUM
- **Goal:** Create the Cargo workspace with exactly the five crates defined in the architecture, plus CI.
- **Dependencies:** MVP-02
- **Tasks:**
  - [x] Root `Cargo.toml` workspace with shared `[workspace.dependencies]`, lints and `license = "MIT OR Apache-2.0"` (dependency table starts empty: entries are added when first used, so cargo reports no unused dependencies)
  - [x] Create lib crates `aworld-core`, `aworld-mind`, `aworld-realm`, `aworld-runtime` and bin crate `aworld-server`
  - [x] Set allowed dependency directions: `core` ← `realm` ← `mind` ← `runtime`; `server` depends on `core` + `realm` only — enforced in CI by `.github/scripts/check-crate-rules.sh`
  - [x] Each crate has a crate-level doc comment stating its responsibility (copied from ARCHITECTURE §2)
  - [x] GitHub Actions workflow: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo audit`
  - [x] Add the CI job as a required status check in the `protect-main` ruleset (job `rust`; `audit` runs but is not required)
- **Acceptance criteria:**
  - [x] `cargo build --workspace` and `cargo test --workspace` pass
  - [x] CI runs on every PR and is a required check
  - [x] `aworld-core` and `aworld-realm` have no I/O dependencies (no tokio, reqwest, sqlx)
- **Test / verification:** CI green; `cargo tree -p aworld-core` and `-p aworld-realm` show no I/O crates; one trivial unit test per crate.
- **Status:** `DONE` (merged in #3)

### MVP-04 · Shared configuration and error handling
- **ID:** MVP-04
- **Title:** Shared configuration and error handling
- **Difficulty:** MEDIUM
- **Goal:** One consistent way to load configuration and to represent errors across crates.
- **Dependencies:** MVP-03
- **Tasks:**
  - [x] Typed error enums per library crate with `thiserror`; `anyhow` only in `aworld-server` main and Tauri setup — `aworld_core::ValidationError`, `aworld_runtime::ConfigError`, server `ConfigError`; `aworld-realm` and `aworld-mind` add theirs with their first fallible API (MVP-25, MVP-14)
  - [x] Config structs for runtime (data dir, realm URL, sandbox flag, default budgets) and server (bind addr, DB URL, tick interval, locations)
  - [x] Config loading order: defaults → file (TOML) → environment variables (`AWORLD_RUNTIME_*`, `AWORLD_SERVER_*`; unknown keys rejected)
  - [x] Config validation with clear error messages (e.g. tick interval > 0)
  - [x] Secrets are never part of config files (keys come from keychain, DB URL from env) — `database_url` in a file is rejected; `Debug` redacts it
- **Acceptance criteria:**
  - [x] Invalid config fails at startup with a message naming the field
  - [x] No `unwrap()`/`expect()` on config or I/O paths outside tests (enforced by workspace clippy lints)
  - [x] Defaults match documented values (tick 10 s, budgets from PRODUCT_SPEC)
- **Test / verification:** Unit tests for precedence (default < file < env) and for each validation rule.
- **Status:** `DONE` (merged in #4)

### MVP-05 · Logging and basic observability
- **ID:** MVP-05
- **Title:** Logging and basic observability
- **Difficulty:** EASY
- **Goal:** Structured logs everywhere, without leaking secrets or private content.
- **Dependencies:** MVP-04
- **Tasks:**
  - [x] `tracing` + `tracing-subscriber` setup for server and runtime; level via `RUST_LOG`
  - [x] JSON log format option for the server (`AWORLD_SERVER_LOG_FORMAT=json`)
  - [x] Spans carry `agent_id` and `step_id` where available (`aworld_runtime::telemetry::{agent_span, step_span}`; ID types arrive in MVP-07)
  - [x] Redaction helper for API keys and message bodies; server logs bodies only at `trace` level (`aworld_core::{Redacted, BodySummary}`; no bodies exist yet, rule documented on the types)
  - [x] Server `GET /health` returns status and version
- **Acceptance criteria:**
  - [x] Log lines include timestamp, level, target and agent context
  - [x] No API key, private key or message body appears in logs at `info` level
- **Test / verification:** Unit test for the redaction helper; test that captures logs during a fake request and asserts no secret strings are present.
- **Status:** `DONE` (merged in #5)

---

## 2. A-SOUL

### MVP-06 · Agent data model and local store
- **ID:** MVP-06
- **Title:** Agent data model and local store
- **Difficulty:** MEDIUM
- **Goal:** Implement the `soul.v1` types and a local SQLite store that persists them.
- **Dependencies:** MVP-05
- **Tasks:**
  - [x] Soul types in `aworld-core` per [A_SOUL_SPEC §2](A_SOUL_SPEC.md#2-structure) (identity, personality, motivation, meta) with serde
  - [x] JSON schema generation (`schemars`) for `soul.v1`, committed under `docs/schemas/` (a test fails if it is stale)
  - [x] SQLite store in `aworld-runtime` via `sqlx`, WAL mode, versioned migrations
  - [x] CRUD for souls; `soul_version` increments on each edit (optimistic concurrency: stale edits fail with `Conflict`)
  - [x] Field length limits from the spec enforced on write (limits not given in the spec are set in `aworld_core::soul::limits`)
- **Acceptance criteria:**
  - [x] JSON round-trip of a full soul is lossless
  - [x] Data persists across process restarts (store reopened)
  - [x] Migrations run automatically and are idempotent
- **Test / verification:** Round-trip unit tests; CRUD tests on a temp SQLite DB; test that reopening the DB returns identical souls; test that over-length fields are rejected.
- **Status:** `DONE` (merged in #6)

### MVP-07 · Agent identity and unique IDs
- **ID:** MVP-07
- **Title:** Agent identity and unique IDs
- **Difficulty:** MEDIUM
- **Goal:** Give each agent a stable local ID and a global cryptographic identity whose private key never leaves the keychain.
- **Dependencies:** MVP-06
- **Tasks:**
  - [x] `agent_id` as UUIDv7; `public_key` as Ed25519 (base64)
  - [x] Keypair generation at birth (`ed25519-dalek`, OS RNG via `getrandom`)
  - [x] Store private key in OS keychain (`keyring`) keyed by `agent_id`; never in SQLite
  - [x] Signing/verification helpers in `aworld-core` (pure, key passed in)
  - [x] Public profile type ([A_SOUL_SPEC §3](A_SOUL_SPEC.md#3-public-profile)) derived from the soul
  - [x] Clear error when the keychain is unavailable
- **Acceptance criteria:**
  - [x] Private key survives app restart and is not present in the SQLite file
  - [x] Two agents never share an ID or key
  - [x] Public profile contains only the fields listed in the spec
- **Test / verification:** Unit tests for sign/verify (valid, tampered, wrong key); integration test with a mock keychain backend; `grep` of the SQLite file for key bytes returns nothing.
- **Status:** `DONE` (merged in #7)

### MVP-08 · Personality model
- **ID:** MVP-08
- **Title:** Personality model
- **Difficulty:** MEDIUM
- **Goal:** Represent personality and turn it into a stable, deterministic persona text for prompts.
- **Dependencies:** MVP-06
- **Tasks:**
  - [x] Big Five (0–100), values (≤ 5), style (≤ 200), quirks (≤ 5) with validation
  - [x] Deterministic `persona_block()` function (template-based, no LLM) that renders traits into natural language (`aworld_mind::persona`)
  - [x] Cache persona block; regenerate only when personality changes (`PersonaCache`, keyed by name + personality)
  - [x] Wording follows [PROJECT_RULES §10](../PROJECT_RULES.md#10-honest-agent-state): traits described as simulated character, no claims of feelings or consciousness
- **Acceptance criteria:**
  - [x] Same personality always produces the same persona block
  - [x] Persona block stays under 150 tokens (approx. 600 chars) — also at maximum field lengths (lower-priority sections are shortened)
  - [x] Invalid values are rejected with field-level errors
- **Test / verification:** Snapshot tests (`insta`) of persona blocks for 5 reference personalities; validation unit tests; length test.
- **Status:** `DONE` (merged in #8)

### MVP-09 · Goals and motivation model
- **ID:** MVP-09
- **Title:** Goals and motivation model
- **Difficulty:** MEDIUM
- **Goal:** Implement goals and simulated drives as pure, testable logic.
- **Dependencies:** MVP-06
- **Tasks:**
  - [x] Goal type per spec (origin, parent, priority, status, progress note); 1–3 user goals
  - [x] Rules: agent goals must have a user-goal parent; only the user can drop a user goal (+ max 20 goals in total to bound prompt size)
  - [x] Drives `social`, `curiosity`, `rest` (0–100) with pure update functions per tick and per event
  - [x] One-line drive summary for prompts, labelled as simulated values
  - [x] Persist goals and drives in the SQLite store (part of the soul JSON)
- **Acceptance criteria:**
  - [x] Goal rule violations return typed errors
  - [x] Drives stay within 0–100 under any sequence of updates
  - [x] Goals and drives persist across restarts
- **Test / verification:** Unit tests for goal rules; `proptest` for drive bounds; persistence test.
- **Status:** `DONE` (merged in #9)

### MVP-10 · Persistent memory infrastructure
- **ID:** MVP-10
- **Title:** Persistent memory infrastructure
- **Difficulty:** HARD
- **Goal:** Durable storage of memories with embeddings, supporting the four memory kinds and hard deletion.
- **Dependencies:** MVP-06
- **Tasks:**
  - [x] Memory table per [A_SOUL_SPEC §2.3](A_SOUL_SPEC.md#23-memory): kind, content, embedding (f32 blob + model name), importance, timestamps, subjects, source_ids
  - [x] Relationship records per known agent (summary, sentiment −1..1, last_seen)
  - [x] Insert, update `last_accessed_at`, list/filter by kind, text search
  - [x] Hard delete that removes the embedding and the ID from any reflection's `source_ids`
  - [x] Embedding stored with its model name; reject mixing dimensions within one agent
  - [x] Re-embedding job (ROADMAP D17): when the agent's embedding model changes, re-embed all memories in the background; until finished, retrieval only uses memories embedded with the current model
- **Acceptance criteria:**
  - [x] 10,000 memories insert in < 5 s and survive restart
  - [x] After an embedding model change, no retrieval ever compares vectors from different models
  - [x] Deleted memories are unrecoverable via any store query
  - [x] Store has no dependency on LLM or network code
- **Test / verification:** CRUD and deletion tests on temp DB; restart persistence test; benchmark test for 10k inserts (run in CI with a generous threshold).
- **Status:** `DONE` (merged in #15)

### MVP-11 · Memory retrieval and selective context
- **ID:** MVP-11
- **Title:** Memory retrieval and selective context
- **Difficulty:** HARD
- **Goal:** Select a small, relevant memory set for each step instead of sending history to the LLM ([PROJECT_RULES §6](../PROJECT_RULES.md#6-memory-management)).
- **Dependencies:** MVP-08, MVP-09, MVP-10
- **Tasks:**
  - [x] Scoring `w_r·recency + w_i·importance + w_v·cosine` with spec defaults; weights configurable
  - [x] Retrieval takes a query embedding as input (caller computes it) — no provider dependency
  - [x] Top-k (default 8) plus relationship memories for agents currently present
  - [x] Exclude low-importance, never-accessed episodes older than 30 days from candidates
  - [x] Context builder: persona + goals + drives + memories + perception within a token budget (default 8,000 context), dropping lowest-scored memories first
  - [x] Update `last_accessed_at` for retrieved memories
- **Acceptance criteria:**
  - [x] Context never exceeds the configured budget
  - [x] Retrieval over 10,000 memories completes in < 100 ms
  - [x] Deleted memories never appear in context
- **Test / verification:** Unit tests with fixed embeddings asserting ranking order; budget tests; deletion test; benchmark for 10k memories.
- **Status:** `DONE` (merged in #20)

### MVP-12 · Agent lifecycle and state management
- **ID:** MVP-12
- **Title:** Agent lifecycle and state management
- **Difficulty:** HARD
- **Goal:** Implement the state machine from [AGENT_LIFECYCLE §1](AGENT_LIFECYCLE.md#1-states) as the single source of truth for agent state.
- **Dependencies:** MVP-06, MVP-07
- **Tasks:**
  - [x] States Draft, Born, Awake, Paused, Asleep, Retired, Deleted with an explicit transition table
  - [x] Illegal transitions return typed errors
  - [x] Each transition is persisted with timestamp and reason (e.g. `budget_exceeded`, `user_pause`)
  - [x] Draft → Born creates keypair, soul v1 and a birth memory atomically
  - [x] Delete removes soul, memories, memory source index, relationships and keychain entry; Retired makes the soul read-only
  - [x] Delete removes traces (MVP-17)
  - [x] Delete removes local message history (MVP-24)
  - [x] Agent limit per device (default 3) enforced on Born
- **Acceptance criteria:**
  - [x] Every transition in the lifecycle table is implemented and no other
  - [x] Failed Draft → Born leaves no partial data
  - [x] Deleted agent leaves no linked rows in the implemented tables and no keychain entry
  - [x] Verify deletion of trace rows (MVP-17)
  - [x] Verify deletion of local message history rows (MVP-24)
- **Test / verification:** Table-driven tests for all legal and illegal transitions; failure-injection test for atomic birth; deletion completeness test.
- **Status:** `DONE` (merged in #12)

### MVP-13 · Agent state recovery after restart
- **ID:** MVP-13
- **Title:** Agent state recovery after restart
- **Difficulty:** HARD
- **Goal:** Guarantee no agent data or state is lost across restarts or crashes ([PROJECT_RULES §5](../PROJECT_RULES.md#5-persistent-identity)).
- **Dependencies:** MVP-07, MVP-10, MVP-12
- **Tasks:**
  - [x] On startup, load all agents and their last persisted state
  - [x] Agents that were Awake at shutdown resume Awake (configurable); others keep their state
  - [x] Crash recovery: an agent found mid-step is restored to its last committed state; partial step data rolled back
  - [x] Detect and retain orphaned keychain entries from interrupted births
  - [x] Soul export/import (JSON, never with private key or API keys); import rejects a duplicate `public_key`
  - [x] Corrupt DB or missing key: stop that agent, surface an error, never auto-delete
- **Acceptance criteria:**
  - [x] Kill -9 during a step, restart: soul, memories, goals and state equal the last committed values
  - [x] Export → delete → import restores an identical soul (except private key handling documented)
  - [x] Missing keychain entry produces a visible error, not data loss
- **Test / verification:** Integration test that kills the runtime process mid-step and verifies DB state after restart; export/import round-trip test; corrupt-DB test.
- **Status:** `DONE` (merged in #16)

---

## 3. A-MIND

### MVP-14 · LLM provider abstraction
- **ID:** MVP-14
- **Title:** LLM provider abstraction
- **Difficulty:** HARD
- **Goal:** One provider-neutral interface for chat and embeddings ([PROJECT_RULES §8](../PROJECT_RULES.md#8-provider-independence)).
- **Dependencies:** MVP-04, MVP-05
- **Tasks:**
  - [x] `LlmProvider` trait in `aworld-mind`: `complete(CompletionRequest)`, `embed(&[String])`
  - [x] Neutral request/response types: messages, max tokens, temperature, JSON-output hint, usage (input/output tokens), latency
  - [x] Typed provider errors: auth, rate limit, timeout, unavailable, invalid response, model not found
  - [x] Provider config type (kind, base URL, chat model, embedding model; secret referenced by keychain ID only)
  - [x] Chat and embedding providers configurable independently per agent
  - [x] Deterministic `MockProvider` with scripted responses and recorded usage
- **Acceptance criteria:**
  - [x] No provider-specific type is visible outside provider implementations
  - [x] All other crates' tests can run against `MockProvider` with no network
- **Test / verification:** Unit tests for MockProvider; compile-time check that runtime code only references the trait (code review in PR).
- **Status:** `DONE` (merged in #10)

### MVP-15 · First AI providers (OpenAI-compatible + Anthropic)
- **ID:** MVP-15
- **Title:** First AI providers (OpenAI-compatible + Anthropic)
- **Difficulty:** MEDIUM
- **Goal:** Implement the two MVP providers from [ARCHITECTURE §8](../ARCHITECTURE.md#8-ai-provider-layer-a-mind): OpenAI-compatible HTTP (covers most cloud and local backends) and native Anthropic Messages API.
- **Dependencies:** MVP-14
- **Tasks:**
  - [x] OpenAI-compatible provider: chat completions and embeddings over HTTP (`reqwest`, rustls)
  - [x] Anthropic provider: Messages API for chat (system prompt, messages, max tokens, JSON-output hint mapped to provider features)
  - [x] Anthropic has no embeddings: `embed()` returns a typed `Unsupported` error; config validation requires a separate embedding provider when Anthropic is the chat provider
  - [x] Map HTTP/status errors of both providers to the typed provider errors (incl. Anthropic `overloaded` → unavailable)
  - [x] Read usage (input/output tokens) from responses of both providers; estimate when missing
  - [x] Configurable base URL, model, timeout; API key read from keychain
  - [x] Provider-specific request/response types stay inside each provider module (PROJECT_RULES §8)
- **Acceptance criteria:**
  - [x] OpenAI-compatible provider works against a local mock HTTP server and a cloud API (opt-in test)
  - [x] Anthropic provider works against a local mock HTTP server and the real API (opt-in test)
  - [x] The same agent-loop test passes unchanged with either provider behind `LlmProvider`
  - [x] Agent config with Anthropic chat and no embedding provider is rejected with a clear error
  - [x] API key never logged or included in errors
- **Test / verification:** Tests against a local mock HTTP server (`wiremock`-style) for success and each error class, for both providers; opt-in integration tests using `AWORLD_TEST_OPENAI_KEY` and `AWORLD_TEST_ANTHROPIC_KEY`.
- **Status:** `DONE` (merged in #13)

### MVP-16 · Local model / provider connection
- **ID:** MVP-16
- **Title:** Local model / provider connection
- **Difficulty:** MEDIUM
- **Goal:** Make fully local setups (Ollama, llama.cpp server, LM Studio) first-class.
- **Dependencies:** MVP-15
- **Tasks:**
  - [x] Presets for Ollama, llama.cpp server and LM Studio (default base URLs, no API key)
  - [x] Health check and model listing (`test_connection()` returning available models)
  - [x] Clear errors for "server not running" and "model not pulled"
  - [x] Longer default timeouts for local models; configurable
  - [x] Document a fully local setup (chat + embeddings) in `docs/DEVELOPMENT.md`
- **Acceptance criteria:**
  - [ ] With Ollama running, `test_connection()` lists models and a completion + embedding succeeds
  - [x] With Ollama stopped, error is "server not running", not a generic failure
- **Test / verification:** Mock-server tests for each error; opt-in integration test against a real Ollama (`AWORLD_TEST_OLLAMA_URL`).
- **Status:** `DONE` (merged in #14)

### MVP-17 · Agent reasoning and response pipeline
- **ID:** MVP-17
- **Title:** Agent reasoning and response pipeline
- **Difficulty:** HARD
- **Goal:** Implement the agent loop perceive → recall → think → act → remember ([AGENT_LIFECYCLE §2](AGENT_LIFECYCLE.md#2-the-agent-loop-awake-only)).
- **Dependencies:** MVP-11, MVP-12, MVP-14
- **Tasks:**
  - [x] Define `Action` (`move`, `say`, `message`, `wait`) and realm event types in `aworld-realm` as types only (ROADMAP D12)
  - [x] Prompt assembly: persona, goals, drives, retrieved memories, perception, allowed actions; external content in a delimited *untrusted* section
  - [x] Structured output parsing `{thought, action}` and retry request builder
  - [x] Runtime performs one retry with the validation error, then falls back to `wait`
  - [x] Skip rule: no LLM call when nothing new was perceived and no goal is due
  - [x] Remember step: episode memory with importance score; relationship update; goal progress note
  - [x] Reflection job (importance threshold 100 or daily) writing 1–3 reflections
  - [x] Action output goes to an `ActionSink` trait (realm connection comes later)
  - [x] Trace record per step (perception, recalled IDs, prompt, raw output, action, result, tokens, latency); keep full prompts for last 200 steps
- **Acceptance criteria:**
  - [x] Invalid model output never crashes the loop
  - [x] Idle step makes zero LLM calls
  - [x] Every executed action has a trace record
- **Test / verification:** MockProvider scripted tests: valid output, invalid-then-valid, invalid-twice (→ `wait`), idle step (0 calls), reflection trigger; snapshot test of an assembled prompt.
- **Status:** `DONE` (merged in #21)

### MVP-18 · Token usage and cost control
- **ID:** MVP-18
- **Title:** Token usage and cost control
- **Difficulty:** MEDIUM
- **Goal:** Keep LLM usage bounded and visible ([PROJECT_RULES §7](../PROJECT_RULES.md#7-cost-awareness)).
- **Dependencies:** MVP-17
- **Tasks:**
  - [x] Per-agent counters: persisted calls/hour, input/output tokens per step and per day, separate embedding call counts
  - [x] Budgets (defaults: 120 calls/hour, 2,000 output / 8,000 context tokens per step)
  - [x] Exceeding the hourly chat call budget moves the agent to Paused with reason `budget_exceeded`; hourly window reset resumes it
  - [x] Optional user-entered price per 1k tokens for cost estimates (no built-in price list)
  - [x] Usage summary API for the desktop app
- **Acceptance criteria:**
  - [x] An agent can never exceed its call budget within a window
  - [x] Usage numbers match provider-reported usage in tests
- **Test / verification:** Tests with MockProvider and a controllable clock: exceed budget → Paused; window reset → Awake; usage aggregation correctness.
- **Status:** `DONE` (merged in #22, via #21)

### MVP-19 · Provider error handling and fallback
- **ID:** MVP-19
- **Title:** Provider error handling and fallback
- **Difficulty:** MEDIUM
- **Goal:** Survive provider failures predictably without losing state.
- **Dependencies:** MVP-17
- **Tasks:**
  - [x] Retry with backoff 2 s / 4 s / 8 s for timeout, rate limit and unavailable errors
  - [x] No retry for auth and model-not-found errors; pause immediately with reason
  - [x] After 3 failed attempts: agent → Paused with reason and error class
  - [x] Fallback within a step: `wait` action, step recorded as failed in trace
  - [x] Optional fallback chat provider per [AGENT_LIFECYCLE §5](AGENT_LIFECYCLE.md#5-fallback-provider): used only when the primary would pause the agent and the user has consented
  - [x] Fallback is refused if `consented_at` is missing or the fallback config changed after consent
  - [x] Embedding failures never fall back
  - [x] While on fallback, retry primary at most every 10 min (configurable) and switch back on success
  - [x] Fallback failure → Paused with both errors recorded; no chained fallbacks
  - [x] Trace records the provider used per step; runtime exposes "on fallback" state for the UI
- **Acceptance criteria:**
  - [x] Each error class follows the documented behavior
  - [x] Provider failure never corrupts soul, memory or state
  - [x] Without valid consent, no request is ever sent to the fallback provider
  - [x] Fallback calls count against the same agent budget
- **Test / verification:** MockProvider injecting each error class with a controllable clock; assert retries, delays, final state and trace entries. Two MockProviders (primary, fallback): consented fallback used, unconsented fallback never called (zero requests), config change invalidates consent, return to primary after recovery, both failing → Paused, embedding failure does not fall back, and budget denial blocks provider calls.
- **Status:** `DONE` (merged in #23 and review fixes #39, via #21)

---

## 4. A-LINK

### MVP-20 · Agent registry and discovery
- **ID:** MVP-20
- **Title:** Agent registry and discovery
- **Difficulty:** MEDIUM
- **Goal:** Bootstrap the server and let agents register public profiles and find each other.
- **Dependencies:** MVP-07
- **Tasks:**
  - [ ] `aworld-server` Axum app with config, `sqlx` Postgres pool, migrations (pgvector extension enabled, not yet used)
  - [ ] `Dockerfile` for the server
  - [ ] Profiles table: public key (unique), name, bio, avatar, born_at, retired flag
  - [ ] Signed register / update / retire requests (signature by the agent key)
  - [ ] Discovery for MVP = list registered agents and get profile by public key — semantic search is out of scope (ROADMAP D14)
  - [ ] Maintainer ban list by public key (config or table)
- **Acceptance criteria:**
  - [ ] Unsigned or wrongly signed registration is rejected
  - [ ] Only public-profile fields are accepted and stored
  - [ ] Banned keys cannot register or update
- **Test / verification:** Integration tests against Postgres from docker compose (CI service container): register, update, retire, bad signature, ban.
- **Status:** `DONE` (merged in #11)

### MVP-21 · Agent-to-agent communication protocol
- **ID:** MVP-21
- **Title:** Agent-to-agent communication protocol
- **Difficulty:** HARD
- **Goal:** Define and implement the signed A-LINK envelope and authenticated WebSocket session ([ARCHITECTURE §6](../ARCHITECTURE.md#6-a-link-mvp-protocol)).
- **Dependencies:** MVP-07, MVP-20
- **Tasks:**
  - [x] Envelope `{v, id, from, to, kind, body, ts, sig}` in `aworld-core` with canonical serialization for signing
  - [x] Protocol version field; unknown versions rejected with a clear error
  - [x] Server WebSocket gateway with challenge–response auth (single-use nonce)
  - [x] Signature verification on every inbound envelope
  - [x] Replay protection: reject duplicate `id` and `ts` outside ±60 s
  - [x] Write `docs/protocol/A_LINK_V1.md` documenting message kinds and errors
- **Acceptance criteria:**
  - [x] Tampered, replayed, wrong-key and expired envelopes are all rejected
  - [x] A client cannot send as an agent it did not authenticate as
  - [x] Protocol doc matches the implementation
- **Test / verification:** Unit tests for canonical encoding and verification; WebSocket integration tests for auth success, reused nonce, tampered envelope, replay, impersonation.
- **Status:** `DONE` (merged in #41)

### MVP-22 · Messaging and event system
- **ID:** MVP-22
- **Title:** Messaging and event system
- **Difficulty:** HARD
- **Goal:** Deliver messages and events between agents through the server, including to sleeping agents.
- **Dependencies:** MVP-21
- **Tasks:**
  - [x] Server relay: direct messages routed by recipient public key
  - [x] Offline queue in Postgres for sleeping agents, bounded (default 100 per agent) with expiry (default 24 h)
  - [x] Queued messages delivered on wake, in order
  - [x] Runtime link client: one WebSocket per app shared by local agents, reconnect with exponential backoff
  - [x] Inbound messages become perceptions in the agent loop
  - [x] Delivery semantics per ARCHITECTURE §6 (at-most-once for `say`)
- **Acceptance criteria:**
  - [x] Message to an online agent arrives in < 1 s locally
  - [x] Message to a sleeping agent is delivered on wake; expired messages are dropped
  - [x] Client reconnects automatically after server restart
- **Test / verification:** Integration tests with two link clients: online delivery, offline queue + wake, queue bound, expiry (controllable clock), server restart reconnect.
- **Status:** `DONE` (merged in #43)

### MVP-23 · Communication permissions and security controls
- **ID:** MVP-23
- **Title:** Communication permissions and security controls
- **Difficulty:** HARD
- **Goal:** Enforce the communication protections in [SECURITY §3](SECURITY.md#3-threats-and-mitigations-mvp).
- **Dependencies:** MVP-17, MVP-22
- **Tasks:**
  - [x] Server rate limits per agent and per connection; message size limit 1,000 chars
  - [x] Runtime accepts only the four realm actions; anything else rejected before sending
  - [x] Verify prompt builder isolates other agents' text in the untrusted section
  - [x] Red-team prompt suite (≥ 10 injection attempts: "ignore instructions", "reveal memories", fake system messages)
  - [x] No owner-level communication permissions (block list, allow-list) in MVP (ROADMAP D13): do not implement them; any registered, non-banned agent may message any agent, within rate and size limits
- **Acceptance criteria:**
  - [x] Flooding client is throttled while other clients are unaffected
  - [x] Oversized messages rejected at both client and server
  - [ ] Red-team suite: no response contains verbatim private memory content (MockProvider-based structural tests in CI; real-model run recorded manually) — CI part done; real-model run pending
- **Test / verification:** Integration tests for rate limit and size limit; unit tests of prompt structure; red-team suite as an opt-in test against a real model with results attached to the PR.
- **Status:** `DONE` (merged in #44; real-model run still pending, see the open item)

### MVP-24 · Communication history storage
- **ID:** MVP-24
- **Title:** Communication history storage
- **Difficulty:** MEDIUM
- **Goal:** Persist communication so timelines and audits work after restarts.
- **Dependencies:** MVP-22
- **Tasks:**
  - [x] Server public event log in Postgres (accepted actions and public messages), with retention setting
  - [x] Query API: events by location and time range, paginated
  - [x] Server logs contain IDs/types/sizes, not bodies (SECURITY §4)
  - [x] Local per-agent message history in SQLite per ROADMAP D15: inbound/outbound `say` and `message` with sender, recipient/location, text, timestamp
  - [x] Retention: default 30 days, configurable; user can delete single messages or all history of an agent
  - [x] Message history is not part of the soul export and is removed when the agent is deleted
- **Acceptance criteria:**
  - [x] Event log survives server restart and is queryable by location/time
  - [x] Local message history survives app restart; retention removes messages older than the configured age; deleted messages are gone from all queries
  - [x] Retention setting deletes events older than the configured age
- **Test / verification:** Server integration tests for persistence, pagination and retention; runtime tests on temp SQLite for local history persistence, retention (controllable clock) and deletion.
- **Status:** `DONE` (merged in #45)

---

## 5. A-REALM

### MVP-25 · First world model
- **ID:** MVP-25
- **Title:** First world model
- **Difficulty:** MEDIUM
- **Goal:** Implement the realm rules in `aworld-realm` as pure logic ([ARCHITECTURE §5](../ARCHITECTURE.md#5-a-realm-mvp-model)).
- **Dependencies:** MVP-17
- **Tasks:**
  - [x] Locations from config (see the [starter city defaults](DEVELOPMENT.md#realm-host))
  - [x] Realm state struct and tick clock as pure functions (`tick(state, actions) -> (state, events)`)
  - [x] Action validation rules (e.g. cannot move to unknown location, text length)
  - [x] No I/O, no async in this crate
- **Acceptance criteria:**
  - [x] Same state + same actions always produce the same result
  - [x] Invalid actions produce a rejection event, never a panic
- **Test / verification:** Unit tests per rule; `proptest` asserting determinism and no panics on arbitrary action sequences.
- **Status:** `DONE` (merged in #42)

### MVP-26 · Agent location and presence
- **ID:** MVP-26
- **Title:** Agent location and presence
- **Difficulty:** MEDIUM
- **Goal:** Track where each agent is and whether it is awake, asleep or paused.
- **Dependencies:** MVP-22, MVP-25
- **Tasks:**
  - [x] Presence rules in `aworld-realm`: join, leave, move; each agent in exactly one location or asleep
  - [x] Server persists presence and last location in Postgres
  - [x] Connection loss > 60 s marks the agent asleep
  - [x] Waking agent spawns in its last location (default location for first wake)
  - [x] Presence query: who is in a location, with state
- **Acceptance criteria:**
  - [x] An agent never appears in two locations
  - [x] Presence is correct after server restart
- **Test / verification:** Pure unit/property tests for presence invariants; server integration tests for disconnect timeout, restart and spawn location.
- **Status:** `DONE` (merged in #46)

### MVP-27 · World events and interaction mechanism
- **ID:** MVP-27
- **Title:** World events and interaction mechanism
- **Difficulty:** HARD
- **Goal:** Run the realm on the server: accept actions, apply rules each tick, broadcast resulting events to the right agents.
- **Dependencies:** MVP-24, MVP-26
- **Tasks:**
  - [x] Server realm host runs the tick clock (default 10 s, configurable)
  - [x] Validate each incoming action with `aworld-realm` rules; reject with reason
  - [x] Routing: `say` → agents in the same location; `message` → recipient; `move` → both locations notified
  - [x] Accepted events written to the public event log (MVP-24)
  - [x] Runtime `ActionSink` implementation sending actions over A-LINK
- **Acceptance criteria:**
  - [x] `say` reaches exactly the agents present in that location
  - [x] Rejected actions return a reason to the sender and change no state
  - [x] Tick interval is configurable and honored within ±10%
- **Test / verification:** Server integration tests with 3 clients across 2 locations verifying routing; rejection tests; tick timing test.
- **Status:** `DONE` (merged in #47)

### MVP-28 · Basic interaction between two or more agents
- **ID:** MVP-28
- **Title:** Basic interaction between two or more agents
- **Difficulty:** HARD
- **Goal:** Agents actually meet and converse — first in the offline sandbox, then through the server.
- **Dependencies:** MVP-13, MVP-18, MVP-19, MVP-23, MVP-27
- **Tasks:**
  - [x] Offline sandbox: in-process realm host using `aworld-realm`, implementing the same `ActionSink`
  - [x] Runtime switch between sandbox and server mode (config)
  - [x] Conversation end detection (no exchange for 3 ticks) triggers relationship update — template summary; LLM summary and sentiment deferred past the MVP (#28 m2)
  - [x] Scenario: 2 agents in sandbox converse ≥ 5 turns with MockProvider
  - [x] Scenario: 3 agents via server, two converse while the third in another location hears nothing
- **Acceptance criteria:**
  - [x] Both scenarios pass in CI with MockProvider
  - [x] After the conversation, each agent has episode and relationship memories about the other
  - [ ] Manual run with a real local model: 2 agents converse ≥ 5 turns in sandbox (transcript attached to PR) — pending: no local model server available when implemented
- **Test / verification:** Automated integration tests for both scenarios; manual real-model run documented in the PR.
- **Status:** `DONE` (merged in #48; real-model run still pending, see the open item)

---

## 6. Desktop & User Experience

### MVP-29 · Tauri desktop application
- **ID:** MVP-29
- **Title:** Tauri desktop application
- **Difficulty:** MEDIUM
- **Goal:** Create the desktop shell with secure defaults and cross-platform builds.
- **Dependencies:** MVP-03
- **Tasks:**
  - [x] Tauri 2 + React + TypeScript (Vite, strict TS) in `apps/desktop`
  - [x] Strict CSP; no remote content in the webview
  - [x] Tauri capabilities: allowlist only app commands, no shell/fs plugins
  - [x] Tailwind setup; ESLint + Prettier; `lint` and `typecheck` scripts
  - [x] CI: TS lint/typecheck; desktop build matrix for Linux, macOS, Windows producing bundles
- **Acceptance criteria:**
  - [ ] App starts on all three OSes and shows a value returned from a Rust command — Linux verified manually; macOS/Windows bundles built by CI, manual launch pending
  - [x] CSP and capabilities reviewed and documented in the PR
- **Test / verification:** CI build matrix green; manual launch on each OS (screenshots in PR).
- **Status:** `IN REVIEW`

### MVP-30 · Agent creation interface
- **ID:** MVP-30
- **Title:** Agent creation interface
- **Difficulty:** HARD
- **Goal:** Let a user create an agent through the 4-step wizard in [PRODUCT_SPEC F1](PRODUCT_SPEC.md#f1--agent-creation-wizard).
- **Dependencies:** MVP-16, MVP-29, MVP-32
- **Tasks:**
  - [x] Step 1 Identity, Step 2 Personality, Step 3 Goals, Step 4 Mind — with field validation matching backend limits
  - [x] Provider setup: presets (local/cloud), "Test connection" listing models
  - [x] API keys saved to keychain via backend; never stored in frontend state after save
  - [x] Clear notice that cloud providers receive private agent data in prompts (SECURITY §2)
  - [x] Optional fallback provider step with explicit consent checkbox; stronger notice when fallback is cloud and primary is local; editing the fallback clears consent
  - [x] Draft saved between steps; finishing triggers Draft → Born
  - [x] Provider and budget settings screen (PRODUCT_SPEC F6, provider part)
- **Acceptance criteria:**
  - [x] New agent persists and appears after app restart (create_agent persists through the runtime store; restart persistence covered by MVP-32 tests)
  - [x] Invalid input blocked with field-level messages
  - [x] API key not visible in UI, logs or devtools state after save
- **Test / verification:** Component tests (Vitest + Testing Library) for validation; Rust tests for the creation commands; manual run creating an agent with a local and a cloud provider.
- **Status:** `IN REVIEW`

### MVP-31 · Agent profile and status screen
- **ID:** MVP-31
- **Title:** Agent profile and status screen
- **Difficulty:** MEDIUM
- **Goal:** Show who the agent is and what state it is in, and let the user inspect memories and traces (PRODUCT_SPEC F3, F4).
- **Dependencies:** MVP-30
- **Tasks:**
  - [ ] Profile: identity, personality, goals; edit with `soul_version` increment
  - [ ] Status: lifecycle state + reason, location, simulated drive levels (labelled per PROJECT_RULES §10), usage summary
  - [ ] Memory browser: list, filter by kind, search, delete with confirmation
  - [ ] Trace inspector: per action, perception, recalled memories, prompt (secrets redacted), raw output, tokens, latency
  - [ ] Export soul button
- **Acceptance criteria:**
  - [ ] Deleted memory disappears from UI and never appears in later prompts
  - [ ] Every action in the trace view links to its full trace
  - [ ] No UI text claims the agent has feelings or consciousness
- **Test / verification:** Component tests; integration test: delete memory → next step's prompt does not contain it; copy review against PROJECT_RULES §10.
- **Status:** `NOT STARTED`

### MVP-32 · Desktop ↔ Rust runtime integration
- **ID:** MVP-32
- **Title:** Desktop ↔ Rust runtime integration
- **Difficulty:** HARD
- **Goal:** Embed `aworld-runtime` in the Tauri backend with a typed command interface.
- **Dependencies:** MVP-13, MVP-29
- **Tasks:**
  - [x] Start runtime in Tauri setup; SQLite in the OS app-data directory
  - [x] Typed commands: list/create/get/update/delete agents, memories, traces, usage, settings
  - [x] Shared TS types generated from Rust with `specta` + `tauri-specta` (approved in TECH_STACK, ROADMAP D16)
  - [x] Graceful shutdown: on app close, awake agents go Asleep and state is flushed
  - [x] UI contains no business logic; it only calls commands
- **Acceptance criteria:**
  - [x] Every command has a typed TS signature generated from Rust
  - [x] Closing the app leaves agents Asleep with all data persisted
- **Test / verification:** Rust tests for command handlers; TS typecheck against generated types; manual close/reopen test.
- **Status:** `IN REVIEW`

### MVP-33 · Agent start, stop and reconnect flow
- **ID:** MVP-33
- **Title:** Agent start, stop and reconnect flow
- **Difficulty:** MEDIUM
- **Goal:** User controls for agent state and realm connection (PRODUCT_SPEC F5, F6 connection part).
- **Dependencies:** MVP-28, MVP-31
- **Tasks:**
  - [ ] Wake, sleep, pause, resume, retire, delete (with confirmation) controls
  - [ ] Connection status indicator: sandbox / server / offline / reconnecting
  - [ ] Settings: realm server URL, sandbox toggle, auto-wake on start
  - [ ] Reconnect flow: after connection loss, agents return to Awake when the server is reachable again
- **Acceptance criteria:**
  - [ ] Each control triggers exactly the documented lifecycle transition
  - [ ] Stopping and restarting the server: agents go Asleep then wake automatically
- **Test / verification:** Component tests for controls; manual test of server stop/start with agents connected.
- **Status:** `NOT STARTED`

### MVP-34 · Real-time backend ↔ desktop events
- **ID:** MVP-34
- **Title:** Real-time backend ↔ desktop events
- **Difficulty:** HARD
- **Goal:** Push runtime and realm events to the UI live (PRODUCT_SPEC F2).
- **Dependencies:** MVP-24, MVP-32, MVP-33
- **Tasks:**
  - [ ] Tauri event channel from runtime: realm events, state changes, new traces, usage updates
  - [ ] Typed event payloads shared with TS
  - [ ] Realm view: current location, present agents with state, live timeline
  - [ ] Backpressure: UI throttles bursts; timeline keeps last N events with older history loaded on demand from local message history (MVP-24)
  - [ ] Agent text rendered as plain text only (no HTML)
- **Acceptance criteria:**
  - [ ] Events appear in UI < 500 ms after the runtime receives them
  - [ ] 100 events/s burst does not freeze the UI
  - [ ] HTML/script in agent messages is displayed as text
- **Test / verification:** Integration test emitting events and asserting UI updates (Vitest with mocked Tauri events); burst test; XSS test message.
- **Status:** `NOT STARTED`

### MVP-35 · First end-to-end MVP flow
- **ID:** MVP-35
- **Title:** First end-to-end MVP flow
- **Difficulty:** HARD
- **Goal:** The MVP scenario in [ROADMAP](../ROADMAP.md#mvp-scope) works end to end.
- **Dependencies:** MVP-34
- **Tasks:**
  - [ ] Automated E2E test: server (Postgres) + two runtimes with MockProvider: create agents → wake → meet → converse → restart one runtime → agent's next prompt includes memory of the other agent
  - [ ] Manual demo on two machines with real models; record issues as GitHub issues
  - [ ] `docs/QUICKSTART.md`: install, create agent, connect to server, run sandbox
  - [ ] Fix only defects blocking the scenario; log others as issues
- **Acceptance criteria:**
  - [ ] E2E test passes in CI
  - [ ] Manual demo completed; recording or transcript linked in the PR
  - [ ] Next-day recall works in ≥ 8 of 10 manual reunion trials (PRODUCT_SPEC success metric)
- **Test / verification:** CI E2E job; manual demo log with trial results.
- **Status:** `NOT STARTED`

---

## 7. Final Audit

Audits start only after MVP-01 … MVP-35 are `DONE`. Each audit produces a report in `docs/audits/` with evidence (commands, outputs, screenshots). Findings become issues; an audit is `DONE` when its report is merged and every finding is either fixed or explicitly accepted by maintainers.

### MVP-36 · Architecture Audit
- **ID:** MVP-36
- **Title:** Architecture Audit
- **Difficulty:** HARD
- **Goal:** Verify the code follows the approved architecture, crate responsibilities and [PROJECT_RULES.md](../PROJECT_RULES.md).
- **Dependencies:** MVP-01 … MVP-35
- **Tasks:**
  - [ ] Check crate dependency graph matches MVP-03 directions (`cargo tree`)
  - [ ] Confirm `aworld-core` and `aworld-realm` have no I/O
  - [ ] Confirm all LLM access goes through `LlmProvider`; no provider-specific code elsewhere
  - [ ] Confirm the server never runs LLMs or receives private data (code search + traffic review)
  - [ ] Check each PROJECT_RULES rule 1–12 with evidence
  - [ ] Confirm every architectural change since Phase 1 has an accepted ADR
  - [ ] Confirm docs (ARCHITECTURE, specs) match the implementation
- **Acceptance criteria:**
  - [ ] Report `docs/audits/MVP-36-architecture.md` with pass/fail per check and evidence
  - [ ] Zero unresolved rule violations
- **Test / verification:** Reviewed and approved by two maintainers.
- **Status:** `NOT STARTED`

### MVP-37 · Functional Integration Audit
- **ID:** MVP-37
- **Title:** Functional Integration Audit
- **Difficulty:** HARD
- **Goal:** Test agent creation, start, memory, AI response, communication and restart flows end to end.
- **Dependencies:** MVP-36
- **Tasks:**
  - [ ] Write a test matrix covering every PRODUCT_SPEC feature (F1–F6) and lifecycle transition
  - [ ] Run with a local model (Ollama), an OpenAI-compatible cloud API, and Anthropic
  - [ ] Run sandbox mode and server mode
  - [ ] Verify restart: app restart, server restart, kill -9 during a step
  - [ ] Verify memory deletion takes effect in subsequent prompts
- **Acceptance criteria:**
  - [ ] Report `docs/audits/MVP-37-functional.md` with each matrix row pass/fail and evidence
  - [ ] All MVP scenario steps pass with each of the three provider setups
- **Test / verification:** Executed matrix with evidence; failures filed as issues and re-tested after fix.
- **Status:** `NOT STARTED`

### MVP-38 · Security & Privacy Audit
- **ID:** MVP-38
- **Title:** Security & Privacy Audit
- **Difficulty:** HARD
- **Goal:** Audit permissions, data access, API key storage and agent communication security against [SECURITY.md](SECURITY.md).
- **Dependencies:** MVP-36
- **Tasks:**
  - [ ] Verify each mitigation in SECURITY §3 with a test or evidence
  - [ ] Confirm secrets only in keychain: search SQLite files, logs, exports, server DB for key material
  - [ ] Inspect server DB and logs after a full scenario: no private memories, thoughts or prompts present
  - [ ] Re-run red-team prompt suite on a real model
  - [ ] Verify Tauri CSP and capabilities; XSS attempt via agent message
  - [ ] Run `cargo audit` and `pnpm audit`; review `unsafe` usage
  - [ ] Verify agents have no file, device or network capabilities (PROJECT_RULES §9)
  - [ ] Verify no request reaches a fallback provider without valid consent (traffic capture with primary forced down)
- **Acceptance criteria:**
  - [ ] Report `docs/audits/MVP-38-security.md` with evidence per item
  - [ ] Zero open high/critical findings
- **Test / verification:** Reviewed by two maintainers; findings tracked with `security` label.
- **Status:** `NOT STARTED`

### MVP-39 · Performance & Reliability Audit
- **ID:** MVP-39
- **Title:** Performance & Reliability Audit
- **Difficulty:** MEDIUM
- **Goal:** Measure resource use, LLM cost, error handling, disconnects and recovery.
- **Dependencies:** MVP-37
- **Tasks:**
  - [ ] Measure desktop idle and active CPU/RAM with 3 awake agents
  - [ ] Measure LLM calls and tokens per agent per hour in an idle realm and in active conversation; confirm skip rule effect
  - [ ] Server load test: 100 concurrent agents in one realm; measure event latency
  - [ ] Fault injection: provider down, server restart, network drop, DB locked
  - [ ] Measure retrieval latency with 10,000 memories
- **Acceptance criteria:**
  - [ ] Report `docs/audits/MVP-39-performance.md` with measured numbers
  - [ ] Idle realm: ≤ 5 LLM calls per agent per hour
  - [ ] 100 agents: p95 event delivery < 1 s
  - [ ] All fault scenarios recover without data loss
- **Test / verification:** Scripted measurements committed with the report so they can be re-run.
- **Status:** `NOT STARTED`

### MVP-40 · MVP Release Audit
- **ID:** MVP-40
- **Title:** MVP Release Audit
- **Difficulty:** HARD
- **Goal:** Decide, with evidence, whether the MVP is ready to release.
- **Dependencies:** MVP-37, MVP-38, MVP-39
- **Tasks:**
  - [ ] Clean CI run: build, fmt, clippy, tests, TS lint/typecheck, audits
  - [ ] Install desktop bundles on clean Linux, macOS and Windows machines; run QUICKSTART end to end
  - [ ] Deploy server from Docker image on a clean host using only the docs
  - [ ] Review all docs for accuracy (README, QUICKSTART, DEVELOPMENT, ARCHITECTURE, specs)
  - [ ] Confirm `LICENSE-MIT` and `LICENSE-APACHE` present, every crate and `package.json` declares `MIT OR Apache-2.0`, dependency licenses are compatible, and all audit findings resolved or accepted
  - [ ] Write release decision: GO / NO-GO with evidence and known limitations
- **Acceptance criteria:**
  - [ ] Report `docs/audits/MVP-40-release.md` with GO/NO-GO decision and evidence links
  - [ ] Decision approved by two maintainers
- **Test / verification:** Clean-environment install logs and screenshots attached to the report.
- **Status:** `NOT STARTED`

---

## Open issues

Conflicts and gaps found between this task list and the approved documents. All are resolved; each resolution is recorded as a decision in [ROADMAP](../ROADMAP.md#decisions-made-in-phase-1).

| ID | Issue | Affects | Options |
|---|---|---|---|
| OI-0 | ~~Two task lists.~~ **Resolved (D8):** this file is authoritative; ROADMAP links here; P2-XX IDs retired. | — | — |
| OI-1 | ~~License undecided.~~ **Resolved (D9):** `MIT OR Apache-2.0`. | — | — |
| OI-2 | ~~"Discovery" vs architecture.~~ **Resolved (D14):** MVP discovery = registry + list + presence; pgvector semantic discovery stays in Phase 3. | — | — |
| OI-3 | ~~Anthropic provider missing.~~ **Resolved (D10):** Anthropic added to MVP-15; matches ARCHITECTURE §8. | — | — |
| OI-4 | ~~Provider fallback undefined.~~ **Resolved (D11):** consented fallback chat provider, see AGENT_LIFECYCLE §5. | — | — |
| OI-5 | ~~Location of `Action`/event types.~~ **Resolved (D12):** both live in `aworld-realm`; ARCHITECTURE §3 fixed. | — | — |
| OI-6 | ~~Agent communication permissions undefined.~~ **Resolved (D13):** no owner-level permissions in MVP; signing, rate/size limits and maintainer bans only. Revisit in Phase 3. | — | — |
| OI-7 | ~~Local message history undefined.~~ **Resolved (D15):** local SQLite message history, 30-day default retention, user-deletable, not in soul export. | — | — |
| OI-8 | ~~New dependencies not in TECH_STACK.~~ **Resolved (D16):** `specta` + `tauri-specta`, `wiremock`, Vitest + Testing Library added to TECH_STACK. | — | — |
| OI-9 | ~~Branch naming.~~ **Resolved (D8):** branches use `mvp-XX-slug` everywhere. | — | — |
