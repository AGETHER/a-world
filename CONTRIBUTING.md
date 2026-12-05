# Contributing

## Ground rules

- Read [VISION.md](VISION.md), [ARCHITECTURE.md](ARCHITECTURE.md) and [ROADMAP.md](ROADMAP.md) before your first PR.
- Work on tasks from the roadmap. Each task has a stable ID (e.g. `P2-14`); use it in branch names, PR titles and issues.
- Keep the MVP small. A feature not in the MVP scope needs a discussion issue first.
- English for code, comments, commits and docs.

## Workflow

1. Pick or open an issue. Assign yourself.
2. Branch from `main`: `p2-14-agent-loop` (task ID + short slug).
3. Keep PRs small — one task, ideally under ~400 changed lines.
4. Open a PR that links the issue and states how you tested it.
5. At least one approving review. CI must be green. Squash-merge.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/):

```
feat(runtime): add memory retrieval scoring
fix(server): reject replayed auth nonces
docs: update A-SOUL memory fields
```

Scopes: `core`, `mind`, `realm`, `runtime`, `server`, `desktop`, `docs`, `ci`.

## Code standards

**Rust**
- `cargo fmt` and `cargo clippy -- -D warnings` must pass.
- Library crates return typed errors (`thiserror`); binaries may use `anyhow`.
- No `unwrap()`/`expect()` outside tests and startup.
- `aworld-realm` and `aworld-core` stay free of I/O.

**TypeScript / React**
- Strict TypeScript. No `any` without a comment explaining why.
- UI holds no business logic; it calls Tauri commands and renders state.

**Tests**
- Every behavior change comes with a test.
- Tests never call real LLMs or the network by default; use the mock provider. Real-provider tests are opt-in via env vars.

## Architecture changes

Significant decisions (new dependency category, new crate, protocol change, storage change) need an ADR in [`docs/decisions/`](docs/decisions/). Copy the format of ADR-001, number sequentially, and get it reviewed in the same PR or before.

## Security

Never commit secrets, API keys or private keys. Report vulnerabilities privately to the maintainers, not in public issues. See [docs/SECURITY.md](docs/SECURITY.md).
