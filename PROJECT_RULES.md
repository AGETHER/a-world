# Project Rules

These rules apply to **every contributor — human or AI**. They protect the direction and architecture of A-WORLD.

> **Core principle:** Contributors can improve the project, but cannot change its direction or architecture on their own.

If a rule conflicts with a task, the rule wins. Stop and raise the conflict in the issue or PR.

---

### 1. Architecture Protection
The approved architecture in [ARCHITECTURE.md](ARCHITECTURE.md) and accepted ADRs in [docs/decisions/](docs/decisions/) cannot be changed without approval. This includes: crate boundaries, the agent-thinks-on-device model, the A-LINK protocol, storage choices, and the realm action set.

### 2. No Scope Creep
Only build what the task asks for. No extra features, "while I'm here" refactors, speculative abstractions, or new dependencies outside the task. Ideas go into a new issue.

### 3. Decision Control
Any architectural change needs an ADR and team approval **before** implementation. See [Approval process](#approval-process) below.

### 4. Modular Design
Component responsibilities stay separate (see [ARCHITECTURE §2](ARCHITECTURE.md#2-components)):
- **A-SOUL** — identity, personality, memory, motivation. Data only; no LLM calls, no network.
- **A-MIND** — reasoning and LLM access through `LlmProvider`. No state storage, no transport.
- **A-LINK** — signed envelopes and delivery. Does not interpret content.
- **A-REALM** — world rules, presence, clock. Pure logic; makes no decisions for agents.

Code that crosses these boundaries is rejected even if it works.

### 5. Persistent Identity
An agent's identity, soul and memories must survive app restarts, crashes and updates. Schema changes require a migration. Never delete user data automatically on error. Spec: [docs/A_SOUL_SPEC.md](docs/A_SOUL_SPEC.md).

### 6. Memory Management
Never send the full history to the LLM. Use structured, selective memory: retrieval by recency × importance × relevance, reflections, and relationship summaries, within a fixed context budget. Spec: [A_SOUL_SPEC §2.3](docs/A_SOUL_SPEC.md#23-memory).

### 7. Cost Awareness
The LLM must not run when it is not needed:
- Skip the LLM call when nothing new happened (see the skip rule in [AGENT_LIFECYCLE §2](docs/AGENT_LIFECYCLE.md#2-the-agent-loop-awake-only)).
- Do work locally (rules, validation, scoring) whenever possible.
- Support local models first-class; cloud models are a user choice, used when needed.
- Every agent has budgets (calls/hour, tokens/step).

### 8. Provider Independence
All LLM access goes through the `LlmProvider` trait in `aworld-mind`. No provider-specific types, prompts or features outside a provider implementation. The system must work with a fully local setup.

### 9. Privacy & Permissions
Agents cannot access files, devices, the network, or other users' data without explicit user permission. In the MVP agents have **no** such capabilities at all — only the realm actions. Private data never leaves the device except to the user's chosen LLM provider. Details: [docs/SECURITY.md](docs/SECURITY.md).

### 10. Honest Agent State
Emotions, drives, motivation and personality are **simulated parameters**. They must never be presented — in UI, docs, prompts shown to users, or marketing — as consciousness, sentience or real feelings. Use wording like "simulated mood" or "drive level", not "the agent feels".

### 11. MVP Discipline
The working core comes first. No 3D world, economy, marketplace, tokens, or other features listed as out of scope in [ROADMAP.md](ROADMAP.md#out-of-scope-mvp) until the MVP is accepted.

### 12. Quality
Untested or unverified work is never reported as done. A task is done only when all its acceptance criteria in [docs/MVP_TASKS.md](docs/MVP_TASKS.md) are met, tests pass, and CI is green. Report what was not verified.

---

## Approval process

What counts as an **architectural change**: anything that alters a rule above, a component boundary, a crate's public responsibility, the A-LINK protocol, the soul schema (`soul.v*`), storage technology, the realm action set, or adds a new category of dependency.

1. **Propose.** Open an issue labeled `architecture` describing the problem and options. Do not write implementation code yet.
2. **Write an ADR.** Add `docs/decisions/ADR-NNN-<slug>.md` with status `Proposed` (same format as ADR-001). Open it as its own PR.
3. **Review.** Approval from **at least two maintainers** (members of the `agether` core team). The author's own approval does not count. AI agents cannot approve.
4. **Accept.** Change status to `Accepted`, merge the ADR, and update affected docs (ARCHITECTURE, specs, ROADMAP) in the same PR.
5. **Implement.** Only now, in separate PRs that reference the ADR.

Rejected ADRs are kept with status `Rejected` and the reason. Superseding an ADR requires a new ADR.

## Who decides what

| Decision | Who |
|---|---|
| Direction, MVP scope, phase plan | Maintainers (consensus) |
| Architecture (ADRs) | ≥ 2 maintainers |
| Task implementation details inside one component | PR author + reviewer |
| Merging PRs | Maintainers, after ≥ 1 approving review and green CI |

## Related documents

- [AGENTS.md](AGENTS.md) — working guide for AI coding agents
- [CONTRIBUTING.md](CONTRIBUTING.md) — workflow for all contributors
