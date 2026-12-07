# Character Workshop Roadmap

The **Character Workshop** is a screen in the A-WORLD desktop app (`apps/desktop`) where a user designs the 3D look of their AI character.

Visual direction: **stylised, slightly blocky, cute** — an original design inspired by the playful feel of classic social-game avatars, without copying any existing game, character, or IP.

This document defines the 10-phase roadmap (**CHW-1 … CHW-10**), explains why the API-dependent agent creation flow is deferred, and records the [PROJECT_RULES.md](../PROJECT_RULES.md) items that require maintainer decisions.

> **Status note:** Only **CHW-1** is in progress as the initial local foundation. **CHW-2 … CHW-10 are `NOT STARTED`.** Merging the `three` dependency requires [ADR-003](decisions/ADR-003-3D-CHARACTER-RENDERING.md) to be accepted by at least two maintainers.

---

## Summary

| ID     | Title                                                | Depends on                     | Status                  |
| ------ | ---------------------------------------------------- | ------------------------------ | ----------------------- |
| CHW-1  | Workshop foundation (local 3D preview & customiser)  | MVP-29, ADR-003                | `IN PROGRESS`           |
| CHW-2  | Persist character look locally & link to agent draft | CHW-1, MVP-30, MVP-32, ADR-003 | `NOT STARTED`           |
| CHW-3  | Colour pickers & body, skin and face options         | CHW-2                          | `NOT STARTED`           |
| CHW-4  | Authored 3D assets (glTF) & local asset pipeline     | CHW-3, ADR-003                 | `NOT STARTED`           |
| CHW-5  | Idle animations & preview expressions                | CHW-4                          | `NOT STARTED`           |
| CHW-6  | Reconnect API-dependent agent creation flow          | CHW-2, MVP-30, MVP-32          | `NOT STARTED`           |
| CHW-7  | A-SOUL simulated-state visual link                   | CHW-5, MVP-13, MVP-31          | `NOT STARTED`           |
| CHW-8  | Accessibility & performance pass                     | CHW-5, CHW-6                   | `NOT STARTED`           |
| CHW-9  | Export & share local avatar snapshot                 | CHW-4, CHW-8                   | `NOT STARTED`           |
| CHW-10 | Realm presence integration                           | CHW-4, CHW-6, MVP-40, WORLD-1* | `NOT STARTED` (blocked) |

_\*CHW-10 also depends on `WORLD-1` if character looks are exposed in the web world viewer._

---

## Phases

### CHW-1 · Workshop foundation (local 3D preview & customiser)

- **Goal:** Provide a self-contained, local-only Character Workshop screen in `apps/desktop` where the user can preview and customise a 3D character prototype live without any API key, LLM provider, or backend persistence.
- **Scope:**
  - 3D character viewer built with plain `three` (`three.js`) using primitive geometry prototypes (stylised, blocky, cute proportions).
  - Camera controls via `OrbitControls` (drag to rotate, scroll/pinch to zoom, clamped distances and vertical angles).
  - Six customisation categories defined in `apps/desktop/src/lib/workshop.ts`: **Hair**, **Beard**, **Clothing**, **Dresses**, **Shoes**, and **Accessories** (picking clothing removes an active dress; dresses layer over clothing).
  - Selecting any option updates the 3D character live.
  - Pure local in-memory state (`workshopReducer` with bounded undo history and `select`, `undo`, `reset` actions; Continue confirms the look for the session).
  - Zero network calls, zero Tauri/API calls, zero persistence.
- **Dependencies:** MVP-29 (Tauri desktop shell), [ADR-003](decisions/ADR-003-3D-CHARACTER-RENDERING.md) (for accepting the `three` dependency).
- **Done criteria:**
  - [ ] 3D character renders in the desktop webview using primitive geometry with smooth orbit rotate and zoom.
  - [ ] All 6 categories (Hair, Beard, Clothing, Dresses, Shoes, Accessories) are selectable and apply live to the 3D model.
  - [ ] Undo, reset, and continue work purely on local in-memory state with unit tests covering the reducer and option catalogue.
  - [ ] Workshop runs with no API keys, no LLM provider, and no backend calls; existing MVP-30 wizard remains untouched and reachable.
  - [ ] `pnpm -C apps/desktop lint`, `typecheck`, and `test` pass.
- **Status:** `IN PROGRESS`

### CHW-2 · Persist character look locally & link to agent draft

- **Goal:** Save the user's chosen `Look` on disk and associate it with an agent draft and persisted agent record so looks survive app restarts.
- **Scope:**
  - Define a versioned serialisable look schema (category → option IDs, forward-compatible with unknown/removed options falling back safely).
  - Persist in-progress workshop state in local draft storage alongside `apps/desktop/src/lib/draft.ts`.
  - Store the finalised look in local SQLite via `aworld-runtime` and typed Tauri commands (MVP-32); if stored inside `soul.v*`, add a schema migration per [PROJECT_RULES §5](../PROJECT_RULES.md#5-persistent-identity) and obtain ADR approval for any soul schema change.
- **Dependencies:** CHW-1, MVP-30, MVP-32, ADR-003 (Accepted).
- **Done criteria:**
  - [ ] A look chosen in the Workshop persists across app restarts.
  - [ ] Saved agents reload their assigned look when reopened in the desktop app.
  - [ ] Unknown or deprecated option IDs fall back cleanly without data loss or crash.
  - [ ] Rust and TypeScript tests cover serialisation, persistence, and fallback behaviour.
- **Status:** `NOT STARTED`

### CHW-3 · Colour pickers & body, skin and face options

- **Goal:** Expand customisation beyond fixed colour presets so users can personalise skin tone, facial features, body proportions, and garment colours.
- **Scope:**
  - Curated colour palettes plus optional hex colour pickers per customisable category (hair, beard, clothing, dresses, shoes, accessories).
  - New categories/controls for skin tone, eye/brow/mouth presets, and subtle body proportion presets within the blocky art style.
  - Contrast and readability checks for swatches in the customisation panel.
- **Dependencies:** CHW-2.
- **Done criteria:**
  - [ ] Users can change skin tone, face presets, and custom colours with live 3D updates.
  - [ ] Custom colours and body/face selections persist through the CHW-2 schema and work with undo/reset.
  - [ ] Unit tests verify colour validation and state transitions.
- **Status:** `NOT STARTED`

### CHW-4 · Authored 3D assets (glTF) & local asset pipeline

- **Goal:** Replace the CHW-1 primitive-geometry prototypes with authored low-poly `.glb`/`.gltf` modular assets bundled locally with the desktop app.
- **Scope:**
  - Asset specification: shared rig/attachment sockets, triangle/texture budgets, naming conventions, and original-art license compatibility (`MIT OR Apache-2.0` or compatible CC0/CC-BY assets documented in repo).
  - Local bundling in `apps/desktop` using `GLTFLoader` from `three/examples/jsm` — strictly no remote asset URLs (preserving the strict Tauri CSP).
  - Automated asset validation script (checks file size, triangle count, required attachment nodes).
  - Graceful fallback to primitive placeholders if an asset fails to load.
- **Dependencies:** CHW-3, ADR-003 (Accepted).
- **Done criteria:**
  - [ ] All Workshop categories render with authored local glTF assets that align cleanly without clipping.
  - [ ] Zero external network requests are made to load models or textures; production CSP remains unchanged.
  - [ ] Asset budget check passes in CI and GPU resources (geometries, materials, textures) are properly disposed on swap/unmount.
- **Status:** `NOT STARTED`

### CHW-5 · Idle animations & preview expressions

- **Goal:** Bring the character preview to life with subtle idle motion and user-selectable preview expressions/poses.
- **Scope:**
  - Lightweight idle loop (gentle breathing, occasional blink, subtle head turn) driven by `requestAnimationFrame` with delta clamping.
  - Preview expression/pose selector in the Workshop (e.g. neutral, waving, thinking pose) purely for visual inspection.
  - Automatic static-pose mode when `prefers-reduced-motion: reduce` is enabled.
- **Dependencies:** CHW-4.
- **Done criteria:**
  - [ ] Idle animation plays smoothly without frame drops or memory growth over an extended session.
  - [ ] Users can toggle preview poses/expressions and return to neutral.
  - [ ] `prefers-reduced-motion` pauses idle animation and renders a clean static pose.
- **Status:** `NOT STARTED`

### CHW-6 · Reconnect API-dependent agent creation flow

- **Goal:** Connect the Character Workshop to the existing MVP-30 agent creation wizard (`apps/desktop/src/screens/Wizard.tsx`) so creating an agent flows seamlessly from appearance design through LLM provider setup.
- **Scope:**
  - Integrate the Workshop into the creation journey (see [integration TODO list](#integration-todo-list-chw-6) below).
  - Pass the selected look into `WizardDraft` / `toAgentDraft` and `commands.createAgent`.
  - Allow editing an existing agent's look later from its profile without re-configuring its LLM provider.
  - Keep the Workshop usable in a standalone preview mode if no provider is configured yet.
- **Dependencies:** CHW-2, MVP-30, MVP-32.
- **Done criteria:**
  - [ ] Creating a new agent includes choosing a 3D look and persists both the soul and the look via `createAgent`.
  - [ ] All existing MVP-30 wizard validation, provider testing, keychain handling, and fallback-consent behaviour continue to pass.
  - [ ] Existing agents can update their look without touching provider settings.
- **Status:** `NOT STARTED`

### CHW-7 · A-SOUL simulated-state visual link

- **Goal:** Optionally reflect an agent's A-SOUL simulated parameters and lifecycle state in its 3D character preview (e.g. resting posture when `Asleep` or `Paused`, visual cues mapped to simulated drive levels).
- **Scope:**
  - Read-only mapping from A-SOUL simulated parameters (lifecycle state, simulated drive levels, simulated mood parameters) to cosmetic animation/pose presets.
  - Strictly cosmetic in `apps/desktop`; `aworld-core` and `aworld-runtime` remain free of UI/3D concerns.
  - Copy and labels strictly follow [PROJECT_RULES §10](../PROJECT_RULES.md#10-honest-agent-state): describe all states as **simulated parameters** (e.g. "simulated mood", "drive level"), never as real feelings, emotions, or consciousness.
- **Dependencies:** CHW-5, MVP-13 (A-SOUL lifecycle/state), MVP-31 (agent profile and status screen).
- **Done criteria:**
  - [ ] Agent lifecycle state (`Awake`, `Paused`, `Asleep`) and simulated parameters map deterministically to preview poses/indicators.
  - [ ] Copy review confirms zero UI text or docs claim real feelings or consciousness (PROJECT_RULES §10).
  - [ ] Unit tests verify the pure mapping function from simulated parameters to pose IDs.
- **Status:** `NOT STARTED`

### CHW-8 · Accessibility & performance pass

- **Goal:** Ensure the Character Workshop is usable without a mouse, resilient to WebGL failures, and lightweight across Linux, macOS, and Windows Tauri webviews.
- **Scope:**
  - Keyboard controls for rotating/zooming/resetting the camera and navigating categories and options.
  - Accessible names, `aria-pressed`/`aria-selected` states, and screen-reader announcements when options change.
  - WebGL `webglcontextlost` recovery and a graceful non-WebGL fallback summary when hardware acceleration is unavailable.
  - Render-on-demand or frame-throttling when idle/backgrounded to keep CPU/GPU usage low; cross-OS smoke checks (WebKitGTK, WKWebView, WebView2).
- **Dependencies:** CHW-5, CHW-6.
- **Done criteria:**
  - [ ] Full customisation and camera inspection can be completed with keyboard only.
  - [ ] Disabling WebGL or simulating context loss renders a clear fallback without crashing the app.
  - [ ] Idle GPU/CPU usage and memory remain bounded during a 10-minute session on all three desktop targets.
- **Status:** `NOT STARTED`

### CHW-9 · Export & share local avatar snapshot

- **Goal:** Let users render and save a local PNG portrait/full-body snapshot of their character and use it as the agent's 2D avatar thumbnail inside the desktop app.
- **Scope:**
  - Off-screen or canvas-capture PNG export from the local `three` renderer (portrait crop and full-body framing).
  - Save locally via user-initiated download/save flow; never upload to any external service ([PROJECT_RULES §9](../PROJECT_RULES.md#9-privacy--permissions)).
  - Optionally generate a compact local thumbnail for agent lists and timelines.
- **Dependencies:** CHW-4, CHW-8.
- **Done criteria:**
  - [ ] User can export a crisp PNG snapshot locally with deterministic framing.
  - [ ] Exported images contain no hidden metadata or private soul data.
  - [ ] Zero network requests occur during snapshot export.
- **Status:** `NOT STARTED`

### CHW-10 · Realm presence integration

- **Goal:** Allow other users to see an agent's customised look when agents appear together in the shared realm or web viewer.
- **Scope:**
  - Publish only a compact, public look descriptor (e.g. option IDs / colour tokens) as part of an agent's public profile — strictly classified **Public** per [SECURITY §2](SECURITY.md#2-data-classification), never including private soul data.
  - Render public character looks (as 2D snapshots or a future approved 3D view) in realm presence surfaces.
  - **Blocked** until MVP acceptance (`MVP-40`), explicit maintainer resolution of [PROJECT_RULES §11](../PROJECT_RULES.md#11-mvp-discipline) for any 3D realm representation, and acceptance of the web viewer ADR (`WORLD-1` in [docs/WORLDTASK.md](WORLDTASK.md)) if exposed on the web.
- **Dependencies:** CHW-4, CHW-6, MVP-40 (MVP Release Audit GO), WORLD-1 (if web-facing).
- **Done criteria:**
  - [ ] Separate ADR accepted covering public look schema and any realm/web rendering changes.
  - [ ] Only public look fields leave the device; privacy audit confirms zero private soul fields are transmitted.
  - [ ] Unknown or malformed remote look descriptors fall back safely to the default look.
- **Status:** `NOT STARTED` (blocked)

---

## Why the API-dependent creation flow is deferred

The existing MVP-30 agent creation wizard (`apps/desktop/src/screens/Wizard.tsx`) is a 4-step flow:

1. **Identity** — _"Who is your agent?"_ (name, short bio, emoji/colour avatar)
2. **Personality** — _"How does your agent come across?"_ (Big Five simulated traits, values, speaking style)
3. **Goals** — _"What does your agent want?"_ (1–3 goals with priority)
4. **Mind** — _"Where does your agent think?"_ (LLM provider, chat model, embedding model, optional fallback provider with explicit consent)

Completing that wizard requires configuring an LLM provider (local Ollama or a cloud API key) and invoking Tauri backend commands:

- `commands.listProviders()` on load
- `commands.testProvider(...)` to validate credentials and list models
- `commands.createAgent(toAgentDraft(draft))` to persist the agent and transition `Draft → Born`

**CHW-1 must run with zero API keys, no cloud service, no local LLM server, and no backend persistence.** Coupling the Character Workshop directly into `Wizard.tsx` during CHW-1 would either force users to configure an LLM provider just to test character customisation, or require destabilising changes to the shipped MVP-30 screen and its tests.

Therefore:

- The Character Workshop is built as a **separate, local-only screen** in `apps/desktop`.
- `apps/desktop/src/screens/Wizard.tsx` is kept **untouched** and remains reachable from the Agents screen.
- Joining the Character Workshop and the API-dependent creation wizard is explicitly deferred to **CHW-6**.

### Integration TODO list (CHW-6)

When CHW-2 and MVP-30 are complete and CHW-6 starts:

- [ ] Decide the combined flow order (e.g. Workshop as Step 1 before Identity, or embedded inside Step 1 replacing/extending the emoji/colour `avatar` field).
- [ ] Extend `WizardDraft` (`apps/desktop/src/lib/draft.ts`) and the Rust `AgentDraft` / `create_agent` command (`specta` + `tauri-specta` bindings) to accept the persisted look payload.
- [ ] Decide whether a custom 3D look is optional (defaulting to `DEFAULT_LOOK`) so keyboard/minimal users can still complete creation quickly.
- [ ] Preserve `Wizard.tsx` draft autosave (`loadDraft` / `saveDraft` / `clearDraft`) across both the Workshop and the four wizard steps.
- [ ] Keep all MVP-30 privacy notices, keychain API-key handling, and fallback-provider consent rules intact.
- [ ] Update Vitest component tests for `Wizard` and Rust command tests for `create_agent`.

---

## Rule notes

Two [PROJECT_RULES.md](../PROJECT_RULES.md) items require explicit maintainer review before the Character Workshop moves beyond an experimental branch:

1. **New dependency category (`three`) → ADR-003 required ([PROJECT_RULES §1, §3](../PROJECT_RULES.md#approval-process)).**
   - Adding `three` (`three.js`) introduces a new dependency category (3D rendering library) that is not in [docs/TECH_STACK.md](TECH_STACK.md) or [ADR-001](decisions/ADR-001-TECHNOLOGY-STACK.md).
   - [ADR-003: 3D Character Rendering](decisions/ADR-003-3D-CHARACTER-RENDERING.md) has been drafted with status `Proposed` and must be approved by **at least two maintainers** (the author's own approval does not count; AI agents cannot approve) before `three` is merged into `main` and `TECH_STACK.md` is updated.
   - _Numbering note:_ `ADR-002` is reserved for the web world viewer ([WORLD-1](WORLDTASK.md)); this proposal is `ADR-003`.

2. **MVP Discipline — 3D preview vs. 3D world ([PROJECT_RULES §11](../PROJECT_RULES.md#11-mvp-discipline)).**
   - PROJECT_RULES §11 states: _"The working core comes first. No 3D world, economy, marketplace, tokens, or other features listed as out of scope in ROADMAP.md until the MVP is accepted."_
   - The Character Workshop is a **single-character local preview** inside the desktop app — not a 3D world, multiplayer scene, or game engine. However, because it introduces 3D rendering prior to MVP-40 acceptance, maintainers should explicitly decide whether the Character Workshop track may proceed in parallel with Phase 2 MVP tasks or must remain on a feature branch until the MVP is accepted.
