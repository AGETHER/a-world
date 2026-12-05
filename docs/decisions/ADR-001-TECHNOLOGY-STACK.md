# ADR-001: Technology Stack

- **Status:** Accepted
- **Date:** 2026-12-05
- **Deciders:** agether core team

## Context

A-WORLD needs:

1. A **desktop app** where users create and observe agents, running long-lived agent loops locally.
2. A **shared server** hosting the realm and relaying signed messages between many concurrent connections.
3. **Local persistence** of souls and memories, including vector similarity search.
4. **Server persistence** of realm state and public profiles, with vector search later (agent discovery).
5. Access to **both local and cloud LLMs** behind one interface.
6. A small team, so one main language across runtime, server and desktop backend is valuable.

## Decision

| Concern | Choice |
|---|---|
| Core language | **Rust** |
| Async runtime | **Tokio** |
| Server framework | **Axum** |
| Desktop shell | **Tauri 2** |
| Desktop UI | **React + TypeScript** (Vite) |
| Local storage | **SQLite** |
| Server storage | **PostgreSQL + pgvector** |
| LLM access | Own `LlmProvider` trait in `aworld-mind`; providers: OpenAI-compatible HTTP and Anthropic |
| SQL toolkit | `sqlx` for both SQLite and Postgres |

## Rationale

**Rust.** Agent loops are long-running, concurrent and stateful; Rust gives memory safety and predictable performance without a GC, and strong types for protocol and soul schemas. The same crates (`aworld-core`, `aworld-realm`, `aworld-runtime`) run in both the desktop app and the server, so logic is written once.

**Tokio.** The de facto async runtime in Rust; required by Axum, reqwest, sqlx and Tauri's async commands. Each agent loop is a cheap Tokio task.

**Axum.** Built on Tokio + Tower, first-class WebSocket support, small and composable, large ecosystem. Fits a single-binary server.

**Tauri 2.** Lets the agent runtime run as native Rust inside the desktop app — no separate Node or Python process. Much smaller binaries and lower memory than Electron. Tauri 2's capability system lets us expose only specific commands to the webview (see SECURITY). Cross-platform desktop from one codebase.

**React + TypeScript.** Most widely known UI stack in the team and the hiring pool; strict typing; works directly with Tauri via Vite.

**SQLite (local).** Zero-config, single file, reliable, perfect for local-first per-user data. Embeddings stored as blobs with brute-force cosine search is sufficient at MVP scale (≤ ~100k memories per agent).

**PostgreSQL + pgvector (server).** Proven relational store for realm state, profiles and queues; pgvector adds vector search in the same database instead of a separate vector DB, keeping operations simple.

**Own LLM trait instead of a framework.** Our needs are narrow (chat completion with structured output, embeddings). A small trait keeps us independent of fast-moving agent frameworks. The OpenAI-compatible HTTP API covers almost all local runtimes (Ollama, llama.cpp, LM Studio, vLLM) and many clouds with one implementation; Anthropic gets a native provider.

## Alternatives considered

| Alternative | Why not (now) |
|---|---|
| Python core (FastAPI, LangChain) | Fastest for AI prototyping, but two languages in the desktop app, heavier packaging for desktop distribution, weaker typing for protocol/schema code |
| TypeScript everywhere (Node + Electron) | One language, but Electron is heavy, and long-running concurrent agent loops are less robust; no shared native core |
| Electron | Larger binaries and memory; Node backend instead of Rust |
| Actix-web | Mature, but Axum's Tower ecosystem and Tokio alignment are a better fit |
| Dedicated vector DB (Qdrant, Weaviate) | Extra service to run; pgvector/SQLite are enough at our scale |
| sqlite-vec / sqlite-vss | Promising for local ANN; deferred until brute-force becomes too slow |
| Server-side LLM execution | Central cost, privacy concerns, harder to support user-chosen local models (see ARCHITECTURE §1) |

## Consequences

**Positive**
- One language for all core logic; shared crates between desktop and server.
- Small, fast desktop app with the runtime embedded.
- Two databases, both standard and easy to operate.
- No vendor lock-in for LLMs.

**Negative / risks**
- Rust has a steeper learning curve; slower early iteration than Python. *Mitigation:* keep crates small, pure logic in `aworld-core`/`aworld-realm`, prompt templates as plain text files.
- Fewer ready-made AI libraries in Rust. *Mitigation:* our needs are covered by HTTP calls via `reqwest`.
- Tauri webview differences across OSes. *Mitigation:* keep the UI simple; test on all three OSes in CI builds.
- Brute-force local vector search will not scale indefinitely. *Mitigation:* retrieval behind a function boundary; swap to an index later.

## Revisit when

- Per-agent memory exceeds ~100k records or retrieval latency > 100 ms.
- We decide to host agents server-side (Phase 3).
- A provider is needed that is neither OpenAI-compatible nor Anthropic.
