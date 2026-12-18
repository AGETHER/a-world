# AGENTS.md

Working guide for AI coding agents (Claude Code, Codex, Cursor, Copilot and others) contributing to A-WORLD. Humans should read it too.

**You may improve the project. You may not change its direction or architecture on your own.** The binding rules are in [PROJECT_RULES.md](PROJECT_RULES.md); this file explains how to work within them.

---

## 1. Project and current phase

A-WORLD is a shared digital world where AI agents with persistent identities, personalities, memories and goals live, communicate and collaborate. See [VISION.md](VISION.md).

**Current phase: Phase 2 (Initial Build).** Phase 2 work is defined task by task in [docs/MVP_TASKS.md](docs/MVP_TASKS.md) (IDs `MVP-01` … `MVP-40`). That file is the single source of truth for MVP tasks. The separate web world viewer track lives in [docs/WORLDTASK.md](docs/WORLDTASK.md) (`WORLD-1` … `WORLD-10`) and may only start after its ADR (WORLD-1) is accepted. Only work on a task that has been assigned to you.

## 2. Architecture at a glance

Agents think on the user's device; the server hosts the shared realm and relays signed messages, and never runs LLMs or stores private memories.

| Component | Crate(s) | Responsibility | Must not |
|---|---|---|---|
| A-SOUL | `aworld-core` (model), `aworld-runtime` (store) | Identity, personality, memory, motivation | Call LLMs or the network |
| A-MIND | `aworld-mind` | `LlmProvider` trait, providers, prompts, output parsing | Store state, know transport |
| A-LINK | `aworld-core`, `aworld-runtime`, `aworld-server` | Signed envelopes, auth, delivery | Interpret message content |
| A-REALM | `aworld-realm`, `aworld-server` | `Action`/event types, locations, presence, clock, action validation | Do I/O (`aworld-realm`), decide for agents |
| Runtime | `aworld-runtime` | Agent loop, scheduling, budgets, traces | Render UI |
| Desktop | `apps/desktop` | UI over Tauri commands | Hold business logic |

Full design: [ARCHITECTURE.md](ARCHITECTURE.md).

## 3. Read before writing code

Always:
1. [PROJECT_RULES.md](PROJECT_RULES.md)
2. [ARCHITECTURE.md](ARCHITECTURE.md)
3. Your task in [docs/MVP_TASKS.md](docs/MVP_TASKS.md) — its dependencies, **acceptance criteria** and **test / verification** method, and any ⚠ open issue it references
4. [CONTRIBUTING.md](CONTRIBUTING.md) — branch, commit and code standards

Depending on the task:

| If you touch… | Also read |
|---|---|
| Soul, memory, goals | [docs/A_SOUL_SPEC.md](docs/A_SOUL_SPEC.md) |
| Agent loop, states, jobs | [docs/AGENT_LIFECYCLE.md](docs/AGENT_LIFECYCLE.md) |
| Network, keys, prompts with external input, UI rendering | [docs/SECURITY.md](docs/SECURITY.md) |
| Dependencies, tooling | [docs/TECH_STACK.md](docs/TECH_STACK.md), [ADR-001](docs/decisions/ADR-001-TECHNOLOGY-STACK.md) |
| UI features | [docs/PRODUCT_SPEC.md](docs/PRODUCT_SPEC.md) |

Then read the existing code you will change. Follow its patterns.

## 4. Working rules

### Stay in scope
- Do exactly the assigned task. Nothing more.
- No new features, refactors of unrelated code, renames, formatting sweeps, or "improvements" outside the task.
- No new dependency unless the task needs it and it is listed in TECH_STACK; otherwise ask.
- Found a bug or idea outside scope? Mention it in your report or open an issue. Do not fix it.

### Follow the architecture
- Put code in the crate that owns the responsibility (table above).
- Keep `aworld-core` and `aworld-realm` free of I/O.
- All LLM calls go through `LlmProvider`. No provider-specific code elsewhere.
- Never send full history to the LLM; use memory retrieval.
- Secrets only in the OS keychain. Private data never goes to the server.

### Do not decide architecture yourself
If the task seems to require any of the following, **stop and ask** instead of choosing:
- a new crate, module boundary change, or moving responsibility between components
- a change to the A-LINK protocol, soul schema, database schema shape, or realm action set
- a new storage, framework, or dependency category
- anything that contradicts a document in this repo

Ambiguous requirement? Ask. Do not guess on anything a reviewer could reasonably decide differently.

### Propose before large changes
Before a change that touches more than one crate, exceeds ~400 lines, or alters a public interface, post a short proposal and wait for approval:

```
Proposal: <one line>
Why: <problem it solves, link to task>
Plan: <files/crates touched, approach>
Alternatives: <briefly, and why not>
Risks: <what could break>
```

Architectural changes follow the ADR [approval process](PROJECT_RULES.md#approval-process). AI agents may draft an ADR when asked, but cannot approve or accept one.

## 5. Tests, verification, docs

- Every behavior change has tests. Tests use the mock LLM provider; never call real LLMs or the network by default.
- Run a few high-value tests locally: the tests for the changed behavior and its important failure path, plus `cargo fmt --all -- --check` and clippy for the affected crates. Run the whole workspace locally when the change touches shared infrastructure, persistence, protocols or lifecycle. Never add tests only to raise the count, and never weaken or delete a test to make CI pass.
- CI runs the full set below; it must be green before merge:
  ```bash
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```
  For desktop changes also: `pnpm -C apps/desktop lint` and `pnpm -C apps/desktop typecheck`.
  (These commands apply once the M0 skeleton exists.)
- Check every acceptance criterion of the task explicitly. Do not implement any part marked **⚠ needs decision** until it is resolved.
- Do not start a task whose dependencies are not `DONE`.
- If behavior described in a doc changes as part of the task, update that doc in the same PR.
- Never present simulated emotions or drives as real feelings, in code, UI text or docs (PROJECT_RULES §10).
- Never report untested or unverified work as complete.

## 6. Reporting

End every task with a report in the PR description or reply:

```
Task: MVP-XX <title>
Changes: <files and what changed>
Verification: <commands run and results; how each acceptance criterion was checked>
Not verified / limitations: <honest list, or "none">
Out-of-scope findings: <bugs or ideas noticed but not acted on>
Questions / decisions needed: <anything requiring a human>
```

## 7. Git

- Branch: `mvp-XX-short-slug` from `main`. Never push to `main` directly.
- Conventional Commits with a scope (`feat(runtime): …`).
- One task per branch and one small PR per task.
- Merge only under the [merge policy](PROJECT_RULES.md#merge-policy): a PR of the project owner, when the owner asked you to and every condition holds. Never merge another contributor's PR without an approving review, and never approve a PR yourself.
- Merge dependent PRs in order: rebase each on the updated `main` and rerun its tests before merging it.
- Never commit secrets, keys, `.env` files, or local databases.
