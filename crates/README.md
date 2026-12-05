# crates

Rust workspace crates. Created in MVP-03. Planned (see [ARCHITECTURE §3](../ARCHITECTURE.md#3-repository-layout-phase-2-target)):

| Crate | Responsibility |
|---|---|
| `aworld-core` | Shared types: IDs, A-SOUL model, A-LINK envelope, errors |
| `aworld-mind` | `LlmProvider` trait, providers, prompts |
| `aworld-realm` | `Action`/event types and realm rules (pure, no I/O) |
| `aworld-runtime` | Agent loop, SQLite store, memory retrieval, link client |
| `aworld-server` | Axum server: realm host, WebSocket gateway, A-LINK relay |
