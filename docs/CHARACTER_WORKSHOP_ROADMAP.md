# Character Workshop Roadmap

The **Character Workshop** is a screen in the A-WORLD desktop app (`apps/desktop`) where a user designs the 3D look of their AI character.

Visual direction: **stylised, slightly blocky, cute** — an original design inspired by the playful feel of classic social-game avatars, without copying any existing game, character, or IP.

This document defines the 11-phase roadmap (**CHW-1 … CHW-11**), explains why the API-dependent agent creation flow is deferred, and records the [PROJECT_RULES.md](../PROJECT_RULES.md) items that require maintainer decisions.

> **Status note:** **CHW-1** … **CHW-5** are in review and **CHW-6** is in progress, as stacked pull requests (CHW-1 → CHW-2 → CHW-3 → CHW-4 → CHW-5a → CHW-5b → CHW-6). **CHW-9a** (the part of the accessibility pass that does not depend on CHW-7) is in progress as well. **CHW-7 … CHW-11 are `NOT STARTED`**; CHW-7 waits for [ADR-004](https://github.com/AGETHER/a-world/pull/67). Merging the `three` dependency requires [ADR-003](decisions/ADR-003-3D-CHARACTER-RENDERING.md) to be accepted by at least two maintainers.

---

## Summary

| ID     | Title                                                             | Depends on                     | Status                  |
| ------ | ----------------------------------------------------------------- | ------------------------------ | ----------------------- |
| CHW-1  | Workshop foundation (local 3D preview & customiser)               | MVP-29, ADR-003                | `IN REVIEW`             |
| CHW-2  | Body, face and skin options                                       | CHW-1                          | `IN REVIEW`             |
| CHW-3  | Persist the character look locally                                | CHW-2, ADR-003                 | `IN REVIEW`             |
| CHW-4  | Colour pickers                                                    | CHW-3                          | `IN REVIEW`             |
| CHW-5  | Authored 3D assets (glTF) & local asset pipeline                  | CHW-4, ADR-003                 | `IN REVIEW`             |
| CHW-6  | Idle animations & preview expressions                             | CHW-5                          | `IN PROGRESS`           |
| CHW-7  | Reconnect API-dependent agent creation flow & link look to agents | CHW-3, MVP-30, MVP-32          | `NOT STARTED`           |
| CHW-8  | A-SOUL simulated-state visual link                                | CHW-6, MVP-13, MVP-31          | `NOT STARTED`           |
| CHW-9  | Accessibility & performance pass                                  | CHW-6, CHW-7                   | `IN PROGRESS (CHW-9a)`  |
| CHW-10 | Export & share local avatar snapshot                              | CHW-5, CHW-9                   | `NOT STARTED`           |
| CHW-11 | Realm presence integration                                        | CHW-5, CHW-7, MVP-40, WORLD-1* | `NOT STARTED` (blocked) |

_\*CHW-11 also depends on `WORLD-1` if character looks are exposed in the web world viewer._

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
- **Status:** `IN REVIEW` (PR #59)

### CHW-2 · Body, face and skin options

- **Goal:** Let the user shape the character's body, face and skin, not only what it wears.
- **Scope:**
  - Seven new look categories: **Body** (slim, regular, sturdy, tall, short), **Face** shape, **Eyes**, **Brows**, **Nose**, **Mouth** and **Skin** tone, each with stable option ids and a default.
  - The 3D model scales the body from the feet and the head around its centre, applies the skin tone to every skin part, and builds the face parts separately.
  - The panel groups the five face categories under one Face tab and shows a small drawing for shape options.
- **Dependencies:** CHW-1.
- **Done criteria:**
  - [ ] Body, face and skin categories have options, defaults and stable ids.
  - [ ] The 3D model follows the skin tone, the body type and the face parts live.
  - [ ] The panel fits all tabs and works at 1024px and 1400px.
- **Status:** `IN REVIEW` (PR #60)

_Numbering note: this phase was delivered before the persistence phase, so the original CHW-2 … CHW-10 were renumbered to CHW-3 … CHW-11. Custom colour pickers stay in their own phase (CHW-4)._

### CHW-3 · Persist the character look locally

- **Goal:** Save the user's chosen `Look` on the device so it survives app restarts.
- **Scope:**
  - A versioned, serialisable look record (`{ version, look: category → option id }`) in `apps/desktop/src/lib/lookStore.ts`, stored in the webview's local storage like the MVP-30 wizard draft (`apps/desktop/src/lib/draft.ts`). It holds option ids only: no soul data, no secrets, nothing leaves the device.
  - Forward-compatible loading: unknown or removed option ids fall back to the category default one category at a time; categories written by a newer version are kept and written back unchanged.
  - A record that cannot be read (damaged, or from a newer schema version) is copied to a new backup key before it can be overwritten, and is left untouched if that copy fails, so an error never deletes the user's data ([PROJECT_RULES §5](../PROJECT_RULES.md#5-persistent-identity)).
  - CHW-4 raised the record to version 2 (custom colours). A version 1 record is migrated in place without a backup, since nothing in it is lost; only damaged records and records from a newer or unknown version are backed up.
  - The look is written only after the user changes it; the undo history stays session-only. If storage is unavailable or full, the Workshop says so and keeps working for the session.
  - **Not in this phase:** storing the look with an agent in SQLite via `aworld-runtime` and typed Tauri commands. That needs the agent record (and possibly `soul.v*`) to carry a look, which is a schema change requiring maintainer approval, so it moves to CHW-7 together with the creation-flow integration.
- **Dependencies:** CHW-2, ADR-003 (Accepted).
- **Done criteria:**
  - [ ] A look chosen in the Workshop persists across app restarts.
  - [ ] Unknown or deprecated option ids fall back cleanly without data loss or crash.
  - [ ] Damaged or newer-version records are backed up, never silently deleted.
  - [ ] TypeScript tests cover serialisation, persistence, fallback and storage failure.
- **Status:** `IN REVIEW` (PR #63)

### CHW-4 · Colour pickers

- **Goal:** Expand customisation beyond fixed colour presets so users can pick custom hair, beard and garment colours.
- **Scope:**
  - Curated colour palettes plus optional hex colour pickers per customisable category (hair, beard, clothing, dresses, shoes, accessories).
  - Contrast and readability checks for swatches in the customisation panel.
  - Implementation choices: one shared 12-colour palette for all six categories; `#rgb` and `#rrggbb` accepted and stored as lowercase `#rrggbb` (no alpha); a custom colour paints the main part only (accents such as soles or cuffs keep their colour) and survives a change of style; the system colour picker (`<input type="color">`) is an extra, the hex field is the guaranteed path.
- **Dependencies:** CHW-3.
- **Done criteria:**
  - [ ] Users can pick custom colours with live 3D updates.
  - [ ] Custom colours persist through the CHW-3 look record (as a new schema version with a migration from version 1) and work with undo/reset.
  - [ ] Unit tests verify colour validation and state transitions.
- **Status:** `IN REVIEW` (PR #64)

### CHW-5 · Authored 3D assets (glTF) & local asset pipeline

- **Goal:** Replace the CHW-1 primitive-geometry prototypes with authored low-poly `.glb`/`.gltf` modular assets bundled locally with the desktop app.
- **Scope:**
  - Asset specification: shared rig/attachment sockets, triangle/texture budgets, naming conventions, and original-art license compatibility (`MIT OR Apache-2.0` or compatible CC0/CC-BY assets documented in repo).
  - Local bundling in `apps/desktop` using `GLTFLoader` from `three/examples/jsm` — strictly no remote asset URLs (preserving the strict Tauri CSP).
  - Automated asset validation script (checks file size, triangle count, required attachment nodes).
  - Graceful fallback to primitive placeholders if an asset fails to load.
- **Dependencies:** CHW-4, ADR-003 (Accepted).
- **Done criteria:**
  - [ ] All Workshop categories render with authored local glTF assets that align cleanly without clipping.
  - [ ] Zero external network requests are made to load models or textures; production CSP remains unchanged.
  - [ ] Asset budget check passes in CI and GPU resources (geometries, materials, textures) are properly disposed on swap/unmount.
- **Delivery:** in two pull requests.
  - **CHW-5a**: the pipeline plus the hair and accessory models.
  - **CHW-5b**: the remaining categories (face and face parts, beard, body, neck and hands, clothing, dresses, shoes).
- **Asset source (decided by the task owner):** the models are original work, generated in code by `apps/desktop/scripts/models.ts` with plain `three` and its `GLTFExporter`. They are licensed like the rest of the repository (`MIT OR Apache-2.0`).
  - Free CC0 packs such as Kenney and Quaternius were reviewed. They ship whole characters or realistic base bodies, which do not fit the modular, blocky parts of this design.
  - No paid or third-party model is copied or used as a reference.
  - The generated `.glb` files are committed. A test fails when they no longer match the generator output byte for byte, so they can be rebuilt any time with `pnpm -C apps/desktop models`.
- **Asset specification:** `apps/desktop/src/lib/assetSpec.ts`.
  - One `.glb` per part style. The root node is `<category>-<style>`.
  - Variant groups are named `free` and (hair only) `under-hat`.
  - Head parts use the head frame of a reference head and are scaled to the real head at runtime.
  - Body parts (legs, neck and hands, clothes, dresses, shoes) use the body frame of the regular body; the body type scales them, as it scales the primitives.
  - **Arm rig (CHW-6):** in the body-frame models that carry arm pieces (`skin-base`, `clothing-*`, `dresses-*`) the pieces of one arm sit in the group `arm-left` and the pieces of the other in `arm-right`. The groups stand for the character's own sides: the character faces +z, so its left arm is at +x and its right arm at -x. The origin of a group is the shoulder pivot (`ARM_PIVOT`: x = ±0.56, y = 1.85, z = 0 in the body frame), so the meshes inside are placed relative to it and the whole arm turns at the shoulder. The models without arm pieces (`body-legs`, `shoes-*` and the head models) keep their shape.
  - The materials `main` and `main-shade` take the part colour, and `skin` and `skin-shade` take the skin tone. Other materials keep their colour.
  - No textures. The budget is 64 KiB and 4000 triangles per file.
- **Loading:** the files are bundled as inline data and parsed in memory with `GLTFLoader.parse`. There is no `fetch` and no network request, so the production CSP is unchanged.
  - A missing or broken model falls back to the primitive shape.
  - Shared geometry is freed when the Workshop unmounts. Per-character materials are freed on every rebuild.
- **Status:** `IN REVIEW`: CHW-5a is PR #65, CHW-5b is PR #66.

### CHW-6 · Idle animations & preview expressions

- **Goal:** Bring the character preview to life with subtle idle motion and user-selectable preview expressions/poses.
- **Scope:**
  - Lightweight idle loop (gentle breathing, occasional blink, subtle head turn) driven by `requestAnimationFrame` with delta clamping.
  - Preview expression/pose selector in the Workshop (e.g. neutral, waving, thinking pose) purely for visual inspection.
  - Automatic static-pose mode when `prefers-reduced-motion: reduce` is enabled.
- **Dependencies:** CHW-5.
- **Done criteria:**
  - [ ] Idle animation plays smoothly without frame drops or memory growth over an extended session.
  - [ ] Users can toggle preview poses/expressions and return to neutral.
  - [ ] `prefers-reduced-motion` pauses idle animation and renders a clean static pose.
- **Status:** `IN PROGRESS`
- **So far:**
  - **Arm rig.** The arm groups of the [asset specification](#chw-5--authored-3d-assets-gltf--local-asset-pipeline) make it possible to turn an arm at the shoulder. The generator (`apps/desktop/scripts/models.ts`) and the primitive shapes (`apps/desktop/src/lib/characterModel.ts`) both use them, so the poses work with and without the authored models.
  - **Poses.** `apps/desktop/src/lib/poses.ts` is a pure module: `POSES` (neutral, wave, thinking), `poseFrame(pose, time, motion)` and `clampDelta(dt)`. It has no DOM and no three.js, so a frame can be replayed and tested. The idle animation breathes (0.25 Hz, a 1.2 % scale), blinks every 4.2 s and turns the head slowly (±0.12 rad). With the motion `reduced` the pose stands still: no breathing, no blinking, no head turn and no wave, only the pose itself — the raised arm of the wave and of the thinking pose stays.
  - **Rig.** `apps/desktop/src/lib/rig.ts` puts a frame on a built character: the arm groups turn, the head turns (its position and scale stay as they were built), the body breathes and bobs, and the eyes blink. The values of the built model are remembered in `userData`, so a frame never adds up.
  - **Stage.** `CharacterStage` takes a `pose` and runs the animation loop only while the page is visible, the canvas is on screen and the motion is not reduced; the frame delta is clamped. With `prefers-reduced-motion: reduce` it draws a single static frame per change instead of a loop. The camera keeps its own render-on-demand loop.
  - **Frame rate.** The idle loop draws at most ~30 frames a second; the motion is slow, so this looks smooth and halves the GPU work.
  - **Arms in one piece.** Long sleeves, bare forearms and dress arms reach down onto the hand, so a raised arm shows no gap. A test checks every arm from the shoulder to the hand.
  - **Workshop.** A “Preview pose” selector (Neutral / Wave / Thinking) next to the stage. It only moves the character in the 3D view: it is not part of the look, so it is never saved and never enters the undo history.

### CHW-7 · Reconnect API-dependent agent creation flow & link look to agents

- **Goal:** Connect the Character Workshop to the existing MVP-30 agent creation wizard (`apps/desktop/src/screens/Wizard.tsx`) so creating an agent flows seamlessly from appearance design through LLM provider setup.
- **Scope:**
  - Integrate the Workshop into the creation journey (see [integration TODO list](#integration-todo-list-chw-7) below).
  - Pass the selected look into `WizardDraft` / `toAgentDraft` and `commands.createAgent`.
  - Store the finalised look with the agent in local SQLite via `aworld-runtime` and typed Tauri commands (MVP-32); if it is stored inside `soul.v*`, add a schema migration per [PROJECT_RULES §5](../PROJECT_RULES.md#5-persistent-identity) and obtain ADR approval for the soul schema change.
  - Allow editing an existing agent's look later from its profile without re-configuring its LLM provider.
  - Keep the Workshop usable in a standalone preview mode if no provider is configured yet.
- **Dependencies:** CHW-3, MVP-30, MVP-32.
- **Done criteria:**
  - [ ] Creating a new agent includes choosing a 3D look and persists both the soul and the look via `createAgent`.
  - [ ] All existing MVP-30 wizard validation, provider testing, keychain handling, and fallback-consent behaviour continue to pass.
  - [ ] Saved agents reload their assigned look when reopened in the desktop app.
  - [ ] Existing agents can update their look without touching provider settings.
  - [ ] Rust tests cover look serialisation and persistence in the agent record.
- **Status:** `NOT STARTED`

### CHW-8 · A-SOUL simulated-state visual link

- **Goal:** Optionally reflect an agent's A-SOUL simulated parameters and lifecycle state in its 3D character preview (e.g. resting posture when `Asleep` or `Paused`, visual cues mapped to simulated drive levels).
- **Scope:**
  - Read-only mapping from A-SOUL simulated parameters (lifecycle state, simulated drive levels, simulated mood parameters) to cosmetic animation/pose presets.
  - Strictly cosmetic in `apps/desktop`; `aworld-core` and `aworld-runtime` remain free of UI/3D concerns.
  - Copy and labels strictly follow [PROJECT_RULES §10](../PROJECT_RULES.md#10-honest-agent-state): describe all states as **simulated parameters** (e.g. "simulated mood", "drive level"), never as real feelings, emotions, or consciousness.
- **Dependencies:** CHW-6, MVP-13 (A-SOUL lifecycle/state), MVP-31 (agent profile and status screen).
- **Done criteria:**
  - [ ] Agent lifecycle state (`Awake`, `Paused`, `Asleep`) and simulated parameters map deterministically to preview poses/indicators.
  - [ ] Copy review confirms zero UI text or docs claim real feelings or consciousness (PROJECT_RULES §10).
  - [ ] Unit tests verify the pure mapping function from simulated parameters to pose IDs.
- **Status:** `NOT STARTED`

### CHW-9 · Accessibility & performance pass

- **Goal:** Ensure the Character Workshop is usable without a mouse, resilient to WebGL failures, and lightweight across Linux, macOS, and Windows Tauri webviews.
- **Scope:**
  - Keyboard controls for rotating/zooming/resetting the camera and navigating categories and options.
  - Accessible names, `aria-pressed`/`aria-selected` states, and screen-reader announcements when options change.
  - WebGL `webglcontextlost` recovery and a graceful non-WebGL fallback summary when hardware acceleration is unavailable.
  - Render-on-demand or frame-throttling when idle/backgrounded to keep CPU/GPU usage low; cross-OS smoke checks (WebKitGTK, WKWebView, WebView2).
- **Dependencies:** CHW-6, CHW-7.
- **Done criteria:**
  - [ ] Full customisation and camera inspection can be completed with keyboard only.
  - [ ] Disabling WebGL or simulating context loss renders a clear fallback without crashing the app.
  - [ ] Idle GPU/CPU usage and memory remain bounded during a 10-minute session on all three desktop targets.
- **Status:** `IN PROGRESS (CHW-9a)`
- **CHW-9a (done):** the part of this phase that does not depend on CHW-7, so the Workshop is ready when the creation flow arrives.
  - **Keyboard camera.** The 3D preview is a focusable region (`role="img"` with a label that names the keys). The arrow keys turn and tilt the camera, `+` and `-` zoom it and `Home` puts it back where it started. The keys only act while the preview has the focus, and the on-screen buttons stay with their names. The focus ring is drawn inside the preview, so the rounded stage does not clip it.
  - **WebGL context loss.** A lost graphics context (`webglcontextlost`) is caught and cancelled, the animation stops and a notice is shown: “The 3D preview paused because the graphics device was reset.” A restored context (`webglcontextrestored`) builds the character and its materials again and the preview resumes.
  - **Fallback without WebGL.** A device without WebGL shows the current look as text (`describeLook`: one “Category: option” line per category) next to the message, instead of the message alone.
  - **Announcements.** A hidden `aria-live="polite"` region reads out every change of the panel: “Hair: Coral puff”, “Hair colour: Berry”, “Preview pose: Wave”, “Undone” and “Reset to the default look”. Nothing is announced on the first render.
  - **Less work when hidden.** The stage draws nothing while the page is hidden: neither the idle loop, nor the orbit damping, nor the resize.
  - **Tests.** The look summary, the key mapping (`stageKeyAction`), the graphics event state (`stageState`), the announcements, the fallback and the focusable preview are covered by unit and component tests.
- **Still to do (waits for CHW-7):**
  - The creation-flow part of the phase: the keyboard-only pass through the agent creation journey (CHW-7), where the Workshop is joined to the wizard and to the look of an agent that is edited from its profile. The Workshop screen on its own is keyboard usable now.
  - The cross-OS smoke checks and the 10-minute profiling on Linux, macOS and Windows (WebKitGTK, WKWebView, WebView2). The last done criterion stays open until that is measured on real devices.

### CHW-10 · Export & share local avatar snapshot

- **Goal:** Let users render and save a local PNG portrait/full-body snapshot of their character and use it as the agent's 2D avatar thumbnail inside the desktop app.
- **Scope:**
  - Off-screen or canvas-capture PNG export from the local `three` renderer (portrait crop and full-body framing).
  - Save locally via user-initiated download/save flow; never upload to any external service ([PROJECT_RULES §9](../PROJECT_RULES.md#9-privacy--permissions)).
  - Optionally generate a compact local thumbnail for agent lists and timelines.
- **Dependencies:** CHW-5, CHW-9.
- **Done criteria:**
  - [ ] User can export a crisp PNG snapshot locally with deterministic framing.
  - [ ] Exported images contain no hidden metadata or private soul data.
  - [ ] Zero network requests occur during snapshot export.
- **Status:** `NOT STARTED`

### CHW-11 · Realm presence integration

- **Goal:** Allow other users to see an agent's customised look when agents appear together in the shared realm or web viewer.
- **Scope:**
  - Publish only a compact, public look descriptor (e.g. option IDs / colour tokens) as part of an agent's public profile — strictly classified **Public** per [SECURITY §2](SECURITY.md#2-data-classification), never including private soul data.
  - Render public character looks (as 2D snapshots or a future approved 3D view) in realm presence surfaces.
  - **Blocked** until MVP acceptance (`MVP-40`), explicit maintainer resolution of [PROJECT_RULES §11](../PROJECT_RULES.md#11-mvp-discipline) for any 3D realm representation, and acceptance of the web viewer ADR (`WORLD-1` in [docs/WORLDTASK.md](WORLDTASK.md)) if exposed on the web.
- **Dependencies:** CHW-5, CHW-7, MVP-40 (MVP Release Audit GO), WORLD-1 (if web-facing).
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
- Joining the Character Workshop and the API-dependent creation wizard is explicitly deferred to **CHW-7**.

### Integration TODO list (CHW-7)

When CHW-3 and MVP-30 are complete and CHW-7 starts:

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
