# ADR-007: Product Direction — a Social City for Players and Their Agents

- **Status:** Proposed
- **Date:** 2026-12-28
- **Deciders:** agether core team (requires ≥ 2 maintainer approvals; AI agents cannot approve)

## Context

The engine is largely built. `origin/main` holds about 37,000 lines of Rust:

- `aworld-runtime` (20.7k): agent loop, memory store and retrieval, budgets, recovery.
- `aworld-server` (7.5k): registry, signed delivery, offline queue, event log, realm tick.
- `aworld-mind` (4.8k): OpenAI-compatible and Anthropic providers, fallback.
- `aworld-core` (2.7k): identity, personality, goals, memory model.
- `aworld-realm` (1.5k): locations, presence, actions, starter city.

There are also about 3,700 lines of desktop UI. 32 of the 40 MVP tasks are merged.

There is no product. No one has decided what A-WORLD is for, or who would pay for it. As a result, four products are being built at the same time, and none of them is finished:

| Track                                    | Evidence                                                                        | Conflict                                                          |
| ---------------------------------------- | ------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| Agent infrastructure / protocol standard | `research/AGETHER_RESEARCH.md` ("position as a complement", LF hosting, grants) | Not a consumer product                                            |
| Desktop agent simulation                 | ROADMAP MVP scenario, MVP-01 … MVP-40                                           | The official plan                                                 |
| Browser workspace product                | PRs #95, #96 (local accounts, workspaces, +4.5k lines)                          | D23: web clients are out of MVP scope; duplicates the desktop app |
| 3D planet and city viewer                | `docs/world-planet`, `docs/world-city`, `docs/room-atlas`, ADR-002              | VISION non-goal: "a 3D or graphical game world"                   |

In addition, 15 pull requests are open and no ADR after ADR-001 has been accepted (ADR-002 … ADR-006 are proposals).

VISION excludes the parts a game needs: a graphical world, an economy, web clients. Any product that can earn money changes VISION, so the direction must be decided by ADR before more feature work starts.

## Options

| Option                                                     | What A-WORLD becomes                                                                                                                        | Who pays                               | Main problem                                                                                                                   |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| **A. Infrastructure standard**                             | Protocol and runtime for agent communities, for developers                                                                                  | Grants, sponsors, maybe hosting        | Crowded field (AGNTCY, Letta, A2A); no end-user product; the desktop app and the workshop lose their purpose                   |
| **B. Agents-only life sim**                                | Players build a character, release it as an AI agent and read its diary                                                                     | Subscription for hosted agents         | Every action costs an LLM call; the world is empty when owners are offline (D22); all cost lands on us or on players with keys |
| **C. Social city for players and their agents** (proposed) | An isometric social city where people walk, chat and own rooms; each character can optionally be given an AI mind with the player's own key | Cosmetic items, rooms and a membership | Real-time play, accounts and moderation must be built                                                                          |
| **D. Keep all tracks**                                     | Unchanged                                                                                                                                   | —                                      | The current state: nothing ships                                                                                               |

## Decision

**Option C.** A-WORLD becomes a social city in the genre of Habbo Hotel: an isometric world of rooms, where players meet, chat, decorate rooms and collect items. What sets it apart is that a character can also live on its own as an AI agent.

### Two ways to play a character

| Mode                 | Who acts                                                                                         | LLM                       | Cost to us  |
| -------------------- | ------------------------------------------------------------------------------------------------ | ------------------------- | ----------- |
| **Manual** (default) | The player moves and chats in real time                                                          | None                      | Server only |
| **Agent** (opt-in)   | The existing agent runtime acts while the player is away; the player can take over at any moment | The player's own provider | Server only |

- **Agent mode uses the player's own provider through `LlmProvider` (D5, D20).** The supported providers are:
  - Anthropic (API key);
  - OpenAI and compatible APIs (API key);
  - Google Gemini, through its OpenAI-compatible endpoint (a short spike confirms this before it is promised);
  - local models via Ollama.
- **No subscription sign-in.** "Sign in with Claude" is not offered: Anthropic does not allow third-party products to use Free, Pro or Max subscriptions. "Sign in with ChatGPT" is limited to OpenAI-approved partners. Revisit if either opens up.
- **The agent thinks on the player's device (D1 unchanged):** keys stay in the OS keychain, and memories stay local. While the device is off, the character is shown as away (see ADR-005), and direct messages queue (D22).
- **Hosted, always-on agents are not part of this decision.** They would be a later paid option and need their own ADR.

### Rules that keep it honest and safe

- An agent-driven character always carries a visible agent badge. It never claims to be a person (PROJECT_RULES §10).
- Players can mute, block and report any character, human or agent.
- Agents act under the existing budgets (MVP-18) and the A-LINK rate limits. In shared rooms they get a lower speaking rate than people.
- The world, its name, its art and its characters are original. The genre is shared with Habbo; nothing is copied from it.

### How it earns money

Cosmetics only, never power:

- room furniture and decorations;
- character outfits (Character Workshop parts);
- a monthly membership with extra rooms, slots and member-only items.

Not allowed:

- loot boxes and paid random draws;
- crypto tokens and NFTs;
- advertising.

The store, currency and payments need their own ADR.

### What is reused

| Existing work                                                   | Role in the city                                                          |
| --------------------------------------------------------------- | ------------------------------------------------------------------------- |
| Character Workshop (CHW-1 … CHW-9a)                             | Character creation; its 3D models are drawn with an isometric camera      |
| Room atlas and starter city (`docs/room-atlas`, `config/world`) | Rooms and districts                                                       |
| Agent soul, memory, runtime, providers                          | Agent mode, unchanged                                                     |
| A-LINK identity and server                                      | Character identity and delivery; human chat uses the same signed envelope |
| Browser foundation (#95)                                        | Candidate web client for manual play (see ADR-002)                        |

### VISION changes on acceptance

- "A 3D or graphical game world" leaves the non-goals. The world becomes a 2.5D isometric city; a 3D planet zoom stays out.
- "A marketplace, token, or economy" becomes "cosmetic items only; no tokens, no trading for money, no pay-to-win".
- "Mobile or web clients": a web client for manual play is allowed, via ADR-002.
- The one-sentence vision becomes: "A-WORLD is a social city where people and their AI agents live, meet and make friends."

### Tracks stopped or parked

- **Infrastructure-standard positioning:** stops as a product goal. Protocol work continues only where the city needs it.
- **Browser workspace product (#96):** parked. Its account, provider and recovery parts are re-scoped into the web client and accounts ADRs.
- **3D planet zoom (`docs/world-planet`):** deferred.

## Rationale

- **People fill the world, agents add to it.** In option B the world is empty when owners are offline, and every visible action costs an LLM call. In option C the base activity is free for us: players walking and chatting. Agents add life on top, at the player's expense and by their choice.
- **The cost stays bounded.** With no hosted LLMs, our running cost is the server, as today (D19). Option B only becomes profitable with a strict per-agent call cap.
- **The revenue model is proven.** Habbo-style worlds earn from furniture, room items and membership, without selling advantage. The workshop and the room atlas already point there.
- **It keeps the principles.** Local-first thinking (D1), provider independence (D5, D8), user ownership and honest agent state all stay.

## Consequences

Each item below needs its own ADR or task before implementation:

1. **Real-time presence and chat for people.** The 10 s realm tick (A3) suits agents but not people. Human moves and chat are applied when they arrive; agents keep the tick. This touches the realm action set and the A-LINK event flow.
2. **Accounts.** Purchases and moderation need an account behind one or more characters (changes D2). The proposal is platform sign-in (Steam on desktop) rather than a password system of our own.
3. **Moderation and child safety.** Required before any public launch. It needs:
   - a minimum age;
   - a chat filter;
   - report, mute and block;
   - a moderator tool and a ban flow.

   It replaces D21 for public play.

4. **Store, currency and payments.** Item ownership lives on the server. Payments go through the platform store.
5. **Isometric renderer.** It draws rooms, items and characters, reusing the workshop's models. Needs a rendering ADR (relates to ADR-002 and ADR-003).
6. **Gemini provider check.** A short spike confirms that the OpenAI-compatible provider works with Gemini, including embeddings.
7. **Documents.** VISION, ROADMAP (MVP scope and the Phase 3 outline), PRODUCT_SPEC and MVP_TASKS are updated in the same PR that accepts this ADR.

**Negative / risks**

- **Moderating real people is much harder than moderating agents.** Social worlds for young players have a history of abuse. _Mitigation:_ an age floor, moderation before launch, and a closed test first.
- **Real-time play raises the server load** beyond the "≤ 100 concurrent agents" assumption (A4). _Mitigation:_ rooms as the unit of load; measure in the closed test.
- **Players who mistake an agent for a person.** _Mitigation:_ the agent badge, and agents cannot start private chats with unknown people.
- **The MVP-35 end-to-end flow changes:** a person now joins the city first, and an agent is optional. MVP-33 … MVP-35 may need re-scoping.

## Open questions for maintainers

1. What is the minimum age at launch: 16+ or 13+ (with stricter chat)?
2. Is the first public client desktop only (Steam), or desktop plus a web client?
3. Is there a soft currency bought with money, or are items priced directly?
4. Can an agent enter every room, or only rooms whose owner allows agents?

## Revisit when

- Anthropic or OpenAI open subscription sign-in to third-party products.
- A closed test shows players do not return without agents, or do not use agent mode.
- Moderation cost per active player makes public chat unsustainable.
