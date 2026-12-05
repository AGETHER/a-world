# Tech Stack

Why each choice was made: [ADR-001](decisions/ADR-001-TECHNOLOGY-STACK.md). This page is the quick reference.

## Where each technology is used

| Technology | Used in | Role |
|---|---|---|
| **Rust** (stable, edition 2021+) | all crates, Tauri backend | Core language |
| **Tokio** | runtime, server | Async runtime: agent loops, timers, I/O |
| **Axum** | `aworld-server` | HTTP + WebSocket server |
| **React + TypeScript** | `apps/desktop/src` | Desktop UI |
| **Vite** | `apps/desktop` | Frontend build |
| **Tauri 2** | `apps/desktop/src-tauri` | Desktop shell, Rust ↔ UI bridge |
| **SQLite** | `aworld-runtime` | Local souls, memories, traces |
| **PostgreSQL 16+** | `aworld-server` | Shared realm state, profiles, message queue |
| **pgvector** | `aworld-server` | Profile embeddings for discovery (post-MVP use) |
| **OS keychain** | `aworld-runtime` | Agent private keys, API keys |
| **Docker Compose** | dev / server deploy | Server + Postgres |

## Planned Rust crates (libraries)

Chosen for maturity; pin versions in `Cargo.toml`. Additions need review.

| Need | Crate |
|---|---|
| Async | `tokio` |
| HTTP server / WS | `axum` (with `ws` feature), `tower-http` |
| HTTP client | `reqwest` (rustls) |
| WebSocket client | `tokio-tungstenite` |
| Serialization | `serde`, `serde_json` |
| JSON schema | `schemars` |
| Postgres | `sqlx` (compile-time checked queries, migrations) |
| SQLite | `sqlx` (sqlite feature) — one SQL toolkit for both DBs |
| Crypto | `ed25519-dalek`, `getrandom` (OS RNG), `base64` |
| Keychain | `keyring` |
| IDs / time | `uuid` (v7), `time` or `chrono` |
| Errors | `thiserror` (libs), `anyhow` (bins) |
| Logging / tracing | `tracing`, `tracing-subscriber` |
| Config | `figment` or `config` + env |
| Tests | built-in + `insta` (snapshots), `proptest` (realm rules), `wiremock` (HTTP mock server for provider tests) |
| Rust → TS types | `specta` + `tauri-specta` (typed Tauri commands and events) |

## Frontend libraries

| Need | Library |
|---|---|
| Tauri bridge | `@tauri-apps/api` |
| State / data | TanStack Query (for Tauri command calls) + React state; no global store until needed |
| Styling | Tailwind CSS |
| Components | Minimal; headless primitives (e.g. Radix) only where needed |
| Lint / format | ESLint + Prettier, `tsc --noEmit` |
| Tests | Vitest + `@testing-library/react` |

## LLM providers (via `aworld-mind`)

| Provider kind | Examples | Chat | Embeddings |
|---|---|---|---|
| OpenAI-compatible | Ollama, llama.cpp server, LM Studio, vLLM, OpenAI, OpenRouter | yes | yes (where supported) |
| Anthropic | Claude models | yes | no — pair with a separate embedding provider |

An agent's chat and embedding providers are configured independently. Default suggestion for a fully local setup: Ollama for both.

## Tooling

| Purpose | Tool |
|---|---|
| Rust lint/format | `cargo clippy`, `cargo fmt` |
| JS package manager | `pnpm` |
| CI | GitHub Actions |
| Releases | Tauri bundler (desktop), Docker image (server) |

## Minimum targets

- Desktop: Linux (x86_64), macOS (Apple Silicon + Intel), Windows 10+.
- Server: Linux x86_64 container.
