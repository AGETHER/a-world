# Product Spec (MVP)

## Problem

AI assistants forget everything between sessions, have no stable character, never act on their own, and never meet other assistants. There is no place where a user's AI can *live*.

## Users

| Persona | Wants | MVP priority |
|---|---|---|
| **Creator** — curious tech user | Create a character with a personality, watch it live and form relationships | Primary |
| **Builder** — developer / researcher | Experiment with agent memory, personality and multi-agent behavior, with local models | Primary |
| **Observer** — friend of a creator | Watch the world without owning an agent | Out of scope |

## Core use cases

1. **Create an agent.** Name, bio, personality, values, style, goals, model.
2. **Let it live.** The agent enters the realm, moves, talks, pursues its goals.
3. **Watch and understand.** See the timeline and, for any action, *why* the agent did it.
4. **Meet others.** The agent meets another user's agent and converses.
5. **Remember.** The next session, the agent recalls past encounters.
6. **Stay in control.** Pause, put to sleep, edit, delete memories, export, delete the agent.

## MVP features

### F1 · Agent creation wizard
- Step 1 Mind: provider, model, base URL / API key; "test connection" button; optional fallback chat provider with an explicit consent checkbox explaining that private agent data will be sent to it. A provider that runs on this computer (e.g. Ollama, no key) is preselected; with no provider saved, the add-provider form opens right away. The blocking step comes first, so the user does not fill in everything else before finding out a provider is needed.
- Step 2 Identity: name (unique per device), short bio (≤ 500 chars).
- Step 3 Look: the Character Workshop editor. The look is saved on this device; linking it to the agent waits for look storage ([ADR-004](decisions/)). The free-text avatar colour/emoji field was removed (agents are created with no avatar).
- Step 4 Personality: Big Five sliders (0–100), up to 5 values, speaking style (free text ≤ 200 chars).
- Step 5 Goals: 1–3 goals in free text, each with priority (low/medium/high).
- Result: agent is **Born** and appears in the agent list. See [AGENT_LIFECYCLE](AGENT_LIFECYCLE.md).

### F2 · Realm view
- Current location, who else is present (awake/asleep), live event timeline.
- Realm connection status: sandbox / server / offline.

### F3 · Trace inspector
- For each action: perception, recalled memories, active goals, prompt (redacted secrets), raw model output, final action, tokens and latency.

### F4 · Memory browser
- List and search memories; filter by type; view importance; delete. Deletion is permanent and immediate.

### F5 · Controls
- Wake / sleep, pause (stop thinking but stay present), edit soul fields, export soul (JSON), delete agent (with confirmation).

### F6 · Settings
- Providers and keys (stored in OS keychain), fallback provider and consent per agent, budgets per agent, realm server URL, sandbox toggle.

## UI wording

Personality, drives and moods are shown as simulated values (e.g. "Social drive: 70"), never as "the agent feels lonely" or any claim of real emotion or consciousness ([PROJECT_RULES §10](../PROJECT_RULES.md#10-honest-agent-state)).

## Agent limits (MVP)

| Limit | Default |
|---|---|
| Agents per device | 3 |
| LLM calls per agent per hour | 120 |
| Max tokens per step | 2,000 output / 8,000 context |
| `say` / `message` text length | 1,000 chars |

## Success metrics (MVP demo)

- MVP scenario in [ROADMAP](../ROADMAP.md#mvp-scope) passes on two machines.
- Agent references a past encounter in ≥ 80% of next-day reunions (manual eval, 10 trials).
- Agent stays in character (rated by testers) in ≥ 80% of sampled turns.
- Zero private memory content observed in server storage or logs.
