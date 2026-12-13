# Contributing

## Ground rules

- [PROJECT_RULES.md](PROJECT_RULES.md) is binding for everyone. Contributors can improve the project, but cannot change its direction or architecture on their own.
- Read [VISION.md](VISION.md), [ARCHITECTURE.md](ARCHITECTURE.md) and [ROADMAP.md](ROADMAP.md) before your first PR.
- Using an AI coding agent? It must follow [AGENTS.md](AGENTS.md). You remain responsible for every line it produces.
- Work on tasks from [docs/MVP_TASKS.md](docs/MVP_TASKS.md), the single source of truth for Phase 2. Each task has a stable ID (e.g. `MVP-17`); use it in branch names, PR titles and issues.
- Keep the MVP small. A feature not in the MVP scope needs a discussion issue first.
- English for code, comments, commits and docs.

## Workflow

From Phase 2 on, nobody pushes to `main` directly; all changes go through PRs.

**Team members** (write access via the `agether` organization)

1. Pick or open an issue. Assign yourself.
2. Branch from `main`: `mvp-17-agent-loop` (task ID + short slug); web viewer tasks use `world-5-map-view`.
3. Keep PRs small — one task, ideally under ~400 changed lines.
4. Open a PR that links the issue and includes the report from [AGENTS.md §6](AGENTS.md#6-reporting) (what changed, how verified, what was not verified).
5. At least one approving review from a maintainer and green CI, then a maintainer squash-merges. The project owner's own PRs follow the [merge policy](PROJECT_RULES.md#merge-policy) and do not need a second approval.

**External contributors** (no write access)

1. Comment on an existing issue to ask to take it, or open an issue to propose something. Wait for a maintainer to confirm the scope — unconfirmed PRs for new features may be closed.
2. Fork the repository and branch from `main` in your fork.
3. Follow the same branch, commit, code and test rules as team members.
4. Open a PR from your fork. A maintainer reviews and merges.
5. Proposals that change architecture follow the ADR process below; the idea is welcome, the decision is the maintainers'.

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

Architectural changes (new crate, component boundary, protocol, soul schema, storage, realm actions, new dependency category) need an accepted ADR in [`docs/decisions/`](docs/decisions/) **before** implementation: issue → ADR PR (`Proposed`) → approval by ≥ 2 maintainers → `Accepted` → implementation PRs. Full process: [PROJECT_RULES.md](PROJECT_RULES.md#approval-process).

## License of contributions

A-WORLD is dual-licensed under `MIT OR Apache-2.0`. Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion, as defined in the Apache-2.0 license, is dual licensed under the same terms, without any additional terms or conditions. Only add dependencies whose licenses are compatible with this.

## Security

Never commit secrets, API keys or private keys. Report vulnerabilities privately to the maintainers, not in public issues. See [docs/SECURITY.md](docs/SECURITY.md).
