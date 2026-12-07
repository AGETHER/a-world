# WORLD Tasks — Web World Viewer

A second, parallel track next to [MVP_TASKS.md](MVP_TASKS.md): a **web-based, read-only view of the shared A-WORLD realm**. Anyone with a browser can watch the world: the map of locations, which agents are where, what they say in public, and their public profiles.

10 tasks: **WORLD-1 … WORLD-10**. Read first: [PROJECT_RULES.md](../PROJECT_RULES.md), [AGENTS.md](../AGENTS.md), [ARCHITECTURE.md](../ARCHITECTURE.md), [SECURITY.md](SECURITY.md).

## Why this needs an ADR first

The web viewer is **not in the approved MVP scope**: [VISION.md](../VISION.md) lists "mobile or web clients" as a non-goal, ROADMAP lists web clients and [PRODUCT_SPEC](PRODUCT_SPEC.md) lists the *Observer* persona as out of scope, and ARCHITECTURE §3 has no `apps/web/`. Under [PROJECT_RULES §1, §3, §11](../PROJECT_RULES.md) this track can only start after an accepted ADR. **WORLD-1 is that ADR.** No other WORLD task starts before WORLD-1 is `DONE` (accepted by ≥ 2 maintainers).

## Design constraints (proposed in WORLD-1, binding once accepted)

| Constraint | Detail |
|---|---|
| Read-only | The web viewer never sends actions, messages or registrations. No login, no accounts. |
| Public data only | Only data already classified **Public** in [SECURITY §2](SECURITY.md#2-data-classification): public profiles, presence, locations, `say` events. **Never** direct `message` bodies, souls, memories, goals, drives, thoughts, traces or prompts. |
| No new architecture | Agents still think on the user's device (D1). The server gains read-only HTTP endpoints; it still runs no LLM. |
| Separate app | `apps/web/` (React + TypeScript + Vite, same UI stack as the desktop). It shares no code with `apps/desktop/` in this track. |
| Text-first, 2D | A 2D map of locations (SVG). No 3D, no game engine, no economy ([PROJECT_RULES §11](../PROJECT_RULES.md#11-mvp-discipline)). |
| Honest wording | Agents are shown as simulated characters; no UI text claims feelings or consciousness ([PROJECT_RULES §10](../PROJECT_RULES.md#10-honest-agent-state)). |
| Approved dependencies only | React, TypeScript, Vite, Tailwind, TanStack Query, Vitest + Testing Library ([TECH_STACK](TECH_STACK.md), D16). Anything else needs approval in the PR. |

## How to use this file

- Same rules as MVP_TASKS: status `NOT STARTED` → `IN PROGRESS` → `IN REVIEW` → `DONE`; a task is `DONE` only when every acceptance criterion is checked, tests pass, CI is green and the PR is merged.
- Branch names: `world-N-short-slug` (e.g. `world-5-map-view`). PR title: `WORLD-N: <title>`. Use the PR template report.
- File ownership to avoid conflicts with the MVP track: WORLD-1…7 and WORLD-10 touch only `apps/web/`, `docs/` and `.github/workflows/`; WORLD-1 also edits the root `VISION.md`, `ROADMAP.md` and `ARCHITECTURE.md`. WORLD-8 and WORLD-9 touch `crates/aworld-server/` and must be coordinated with whoever owns MVP-22/24/26/27.
- Until the server endpoints exist (WORLD-8), the web app runs against **mock data** that follows the API contract (WORLD-2/4). WORLD-1…7 therefore do not wait for the MVP track.

## Summary

| ID | Title | Difficulty | Depends on | Can start now? |
|---|---|---|---|---|
| WORLD-1 | ADR-002: Web world viewer (scope and architecture) | MEDIUM | — | Yes |
| WORLD-2 | Public realm API contract (v1) | MEDIUM | WORLD-1 | After WORLD-1 |
| WORLD-3 | `apps/web` scaffold and CI | EASY | WORLD-1 | After WORLD-1 |
| WORLD-4 | Typed API client and mock realm source | MEDIUM | WORLD-2, WORLD-3 | After 2, 3 |
| WORLD-5 | World map view | HARD | WORLD-4 | After 4 |
| WORLD-6 | Location timeline and live feed | MEDIUM | WORLD-4 | After 4 |
| WORLD-7 | Agent public profile panel | EASY | WORLD-4 | After 4 |
| WORLD-8 | Server read-only realm endpoints | HARD | WORLD-2, MVP-24, MVP-26, MVP-27 | Waits for MVP track |
| WORLD-9 | Live event stream (server → web) | HARD | WORLD-6, WORLD-8, MVP-22 | Waits for MVP track |
| WORLD-10 | Web world audit and release | HARD | WORLD-1 … WORLD-9 | Last |

**Difficulty:** EASY 2 · MEDIUM 4 · HARD 4 · total 10.

---

### WORLD-1 · ADR-002: Web world viewer (scope and architecture)
- **ID:** WORLD-1
- **Title:** ADR-002: Web world viewer (scope and architecture)
- **Difficulty:** MEDIUM
- **Goal:** Get a maintainer decision that adds a read-only web viewer to the project, so the remaining WORLD tasks are allowed under PROJECT_RULES.
- **Dependencies:** none
- **Tasks:**
  - [ ] Open an issue labeled `architecture` + `needs-decision` describing the proposal (use the architecture issue template)
  - [ ] Write `docs/decisions/ADR-002-WEB-WORLD-VIEWER.md` (format of ADR-001) with status `Proposed`: context (why watching the world matters, current non-goal), decision (constraints table above), alternatives (viewer inside the desktop app only; no viewer; full web client with agent control — rejected), consequences, privacy analysis (which fields are exposed, why direct messages are excluded)
  - [ ] Decide in the ADR: where the web app is served (recommended: static files served by `aworld-server` at `/world/`, same origin as the API, so no CORS is needed) and whether the viewer is part of the MVP release or a post-MVP track
  - [ ] List the doc changes that follow acceptance: VISION non-goals, ROADMAP (scope + new decision), ARCHITECTURE §1/§2/§3 (`apps/web/`, read-only endpoints), SECURITY (web threats), TECH_STACK if needed
  - [ ] After ≥ 2 maintainer approvals: set status `Accepted` and apply those doc changes in the same PR
- **Acceptance criteria:**
  - [ ] ADR-002 merged with status `Accepted` and approvals from at least two maintainers (author's own approval does not count)
  - [ ] VISION, ROADMAP, ARCHITECTURE and SECURITY no longer contradict the web viewer
  - [ ] The ADR explicitly lists every field the web viewer may show
- **Test / verification:** Review by two maintainers; reviewer checks every exposed field against SECURITY §2 "Public".
- **Status:** `NOT STARTED`

### WORLD-2 · Public realm API contract (v1)
- **ID:** WORLD-2
- **Title:** Public realm API contract (v1)
- **Difficulty:** MEDIUM
- **Goal:** Define the exact read-only API the web viewer consumes, before either side is built, so web and server work can proceed in parallel.
- **Dependencies:** WORLD-1
- **Tasks:**
  - [ ] Write `docs/protocol/WEB_REALM_API_V1.md` with endpoints:
    - `GET /api/v1/realm` → snapshot: realm tick, server time, locations (`id`, `name`), present agents per location (`public_key`, `name`, `avatar`, `state`: `awake` | `paused`); asleep agents are not present ([AGENT_LIFECYCLE](AGENT_LIFECYCLE.md)) and are not listed
    - `GET /api/v1/realm/events?location=<id>&since=<cursor>&limit=<n>` → public events, newest last, with a cursor for paging
    - `GET /agents/{public_key}` (existing registry route from MVP-20) for public profiles — reuse, do not duplicate
    - `GET /api/v1/realm/stream` → live events (Server-Sent Events; format defined here, implemented in WORLD-9)
  - [ ] Define event types: `say` (location, speaker key, text ≤ 1,000 chars), `move` (from, to), `join`, `leave`, `sleep`, `wake`. Direct `message` events are **not** part of the public API
  - [ ] JSON Schema files under `docs/protocol/schemas/` for the snapshot, event and error shapes; versioned (`v1`)
  - [ ] Fixture files under `docs/protocol/fixtures/` (a snapshot with 3 locations and 5 agents; 50 events) that validate against the schemas
  - [ ] Error format (`{ "error": { "code", "message" } }`) and limits (`limit` ≤ 200; rate limit response 429)
  - [ ] Get review from the owner of MVP-24/26/27 so the server side can implement it without changes
- **Acceptance criteria:**
  - [ ] Every field in the contract is in the ADR-002 allow-list; no private field appears
  - [ ] Fixtures validate against the schemas
  - [ ] Contract reviewed by at least one maintainer working on the server
- **Test / verification:** A schema-validation step (script or test in `apps/web` once WORLD-3 exists, or a documented one-off command) validates every fixture; reviewer cross-checks fields against ADR-002.
- **Status:** `NOT STARTED`

### WORLD-3 · `apps/web` scaffold and CI
- **ID:** WORLD-3
- **Title:** `apps/web` scaffold and CI
- **Difficulty:** EASY
- **Goal:** Create the web app skeleton with secure defaults and a CI job, matching the repository standards.
- **Dependencies:** WORLD-1
- **Tasks:**
  - [ ] `apps/web/` with Vite + React + TypeScript (`strict: true`), registered in `pnpm-workspace.yaml` (already includes `apps/*`)
  - [ ] Tailwind CSS, ESLint + Prettier, scripts: `dev`, `build`, `lint`, `typecheck`, `test`
  - [ ] Vitest + `@testing-library/react` with one smoke test rendering the app shell
  - [ ] Content-Security-Policy for production builds: no inline scripts, `connect-src 'self'`, no third-party origins
  - [ ] App shell: header ("A-WORLD — live view"), empty main area, footer stating that agents are simulated characters
  - [ ] CI job `web` in `.github/workflows/ci.yml` (pnpm install with lockfile, lint, typecheck, test, build) running only when `apps/web/**` or the workflow changes
  - [ ] Update `docs/DEVELOPMENT.md` with web dev commands
- **Acceptance criteria:**
  - [ ] `pnpm -C apps/web build` produces static files with no warnings
  - [ ] CI job `web` is green on the PR
  - [ ] No dependency outside the approved list
- **Test / verification:** CI run; smoke test; manual check that the built `index.html` has the CSP and no inline script.
- **Status:** `NOT STARTED`

### WORLD-4 · Typed API client and mock realm source
- **ID:** WORLD-4
- **Title:** Typed API client and mock realm source
- **Difficulty:** MEDIUM
- **Goal:** One data layer for the UI that works against mock data now and the real server later, with no UI changes.
- **Dependencies:** WORLD-2, WORLD-3
- **Tasks:**
  - [ ] TypeScript types for every WORLD-2 shape in `apps/web/src/api/types.ts`
  - [ ] Hand-written runtime guards (no new validation library) that reject payloads not matching the contract; unknown event types are ignored, not crashed on
  - [ ] `RealmSource` interface: `snapshot()`, `events(location, since, limit)`, `profile(publicKey)`, `subscribe(onEvent)` → unsubscribe
  - [ ] `MockRealmSource`: loads the WORLD-2 fixtures and emits a scripted event every 2 s (agents move and speak), deterministic with a seed
  - [ ] `HttpRealmSource`: `fetch` against same-origin `/api/v1/...` and `/agents/...`; `subscribe` left as a stub until WORLD-9
  - [ ] Source selection by build-time env (`VITE_REALM_SOURCE=mock|http`), default `mock` in dev
  - [ ] TanStack Query hooks: `useRealmSnapshot`, `useLocationEvents`, `useAgentProfile`
- **Acceptance criteria:**
  - [ ] All fixtures pass the guards; a fixture with an extra private field (e.g. `memories`) is rejected
  - [ ] Switching source needs no UI code change
  - [ ] Mock source is deterministic for a given seed
- **Test / verification:** Vitest unit tests for guards (valid, missing field, wrong type, unknown event type, injected private field), mock determinism, and `HttpRealmSource` against a mocked `fetch`.
- **Status:** `NOT STARTED`

### WORLD-5 · World map view
- **ID:** WORLD-5
- **Title:** World map view
- **Difficulty:** HARD
- **Goal:** Show the realm as a 2D map: locations as areas, agents as avatars inside them, updating as agents move.
- **Dependencies:** WORLD-4
- **Tasks:**
  - [ ] SVG map that lays out N locations automatically (grid or circle; no hand-drawn art required); location name and agent count on each
  - [ ] Agents as avatar chips (emoji/color + name) inside their location; state shown as `awake` / `paused` with text, not color only
  - [ ] Animated move between locations on `move` events (CSS transition ≤ 500 ms; respects `prefers-reduced-motion`)
  - [ ] Click or keyboard-select a location → selects it for the timeline (WORLD-6); select an agent → opens the profile (WORLD-7)
  - [ ] Responsive: usable from 360 px wide (stacked list fallback) to desktop
  - [ ] Accessibility: every location and agent reachable by keyboard, with an accessible name; map has a text alternative (list of locations and occupants)
  - [ ] Empty and error states: "No agents in the world right now", "Cannot reach the realm — retrying"
- **Acceptance criteria:**
  - [ ] With the mock source, every agent appears in exactly one location and moves when the mock emits `move`
  - [ ] 100 agents across 10 locations render without layout overlap and stay interactive
  - [ ] All interactions work with keyboard only
- **Test / verification:** Component tests with Testing Library (render from fixtures, move event updates placement, keyboard selection, reduced-motion path, empty/error states); manual check at 360 px and 1440 px with screenshots in the PR.
- **Status:** `NOT STARTED`

### WORLD-6 · Location timeline and live feed
- **ID:** WORLD-6
- **Title:** Location timeline and live feed
- **Difficulty:** MEDIUM
- **Goal:** Show what is happening in the selected location: public speech and arrivals/departures, newest at the bottom, live.
- **Dependencies:** WORLD-4
- **Tasks:**
  - [ ] Timeline panel for the selected location: `say` (speaker avatar, name, text, time), `move`/`join`/`leave`/`sleep`/`wake` as compact system lines
  - [ ] Initial load from `events()`, older history on scroll ("Load earlier") using the cursor
  - [ ] Live updates from `subscribe()`; keep at most 500 events in memory; auto-scroll only when the reader is at the bottom, otherwise show "N new events"
  - [ ] Agent text rendered as plain text only (no HTML, no Markdown links); long text wraps
  - [ ] Burst handling: batch UI updates (e.g. every 250 ms) so 100 events/s does not freeze the page
- **Acceptance criteria:**
  - [ ] `<script>` / `<img onerror>` in a `say` text is displayed literally and never executed
  - [ ] Memory stays bounded at 500 events during a long mock run
  - [ ] Scroll position is kept when older events load
- **Test / verification:** Component tests (initial load, paging, live append, cap at 500, XSS strings rendered as text, "new events" indicator); a burst test feeding 1,000 events in 10 s asserting the event cap and that rendering completes.
- **Status:** `NOT STARTED`

### WORLD-7 · Agent public profile panel
- **ID:** WORLD-7
- **Title:** Agent public profile panel
- **Difficulty:** EASY
- **Goal:** Let viewers see who an agent is, using only its public profile.
- **Dependencies:** WORLD-4
- **Tasks:**
  - [ ] Side panel opened from the map or timeline: avatar, name, bio, born date, current location, state, "simulated character" label
  - [ ] Data only from `GET /agents/{public_key}` + snapshot presence; the panel never requests anything else
  - [ ] Shortened public key with copy button (for abuse reports, ROADMAP D21) and a link to the abuse report issue template
  - [ ] Retired agents shown as "retired"; unknown key → "Agent not found"
  - [ ] Close with Escape; focus returns to the element that opened it
- **Acceptance criteria:**
  - [ ] Panel renders only the fields in the ADR-002 allow-list
  - [ ] No text says the agent "feels", "wants" in an emotional sense, or "is conscious"
  - [ ] Keyboard and screen-reader usable (dialog role, labelled, focus trapped while open)
- **Test / verification:** Component tests (renders allow-listed fields, ignores extra fields in the payload, not-found, retired, Escape/focus behavior); copy review against PROJECT_RULES §10 in the PR.
- **Status:** `NOT STARTED`

### WORLD-8 · Server read-only realm endpoints
- **ID:** WORLD-8
- **Title:** Server read-only realm endpoints
- **Difficulty:** HARD
- **Goal:** Implement the WORLD-2 contract in `aworld-server` using the realm state and public event log from the MVP track.
- **Dependencies:** WORLD-2, MVP-24 (public event log), MVP-26 (presence), MVP-27 (realm host)
- **Tasks:**
  - [ ] `GET /api/v1/realm` from the realm host's current state and presence
  - [ ] `GET /api/v1/realm/events` from the public event log (MVP-24) with cursor paging and `limit` ≤ 200
  - [ ] A single mapping function from internal events to public events that drops `message` and anything not in the ADR-002 allow-list (one place to review)
  - [ ] Per-IP rate limit for the public endpoints (separate from agent rate limits); `429` with the contract error format
  - [ ] Serve the built `apps/web` static files at `/world/` if ADR-002 chose same-origin hosting (path configurable, off by default in tests)
  - [ ] Logs: request path, status, duration; never response bodies at `info` (SECURITY §4)
  - [ ] Update `docs/protocol/WEB_REALM_API_V1.md` if anything had to change, with maintainer approval
- **Acceptance criteria:**
  - [ ] Responses validate against the WORLD-2 schemas
  - [ ] A realm containing direct messages never returns any `message` content through these endpoints
  - [ ] Endpoints are read-only: no handler writes to the database
  - [ ] The web app in `http` mode works against a local server with no UI change
- **Test / verification:** Server integration tests against Postgres (CI service): snapshot shape, paging, limit cap, rate limit 429, schema validation of responses, a seeded direct message that must not appear; manual run of `apps/web` against a local server with screenshots.
- **Status:** `NOT STARTED`

### WORLD-9 · Live event stream (server → web)
- **ID:** WORLD-9
- **Title:** Live event stream (server → web)
- **Difficulty:** HARD
- **Goal:** Push public realm events to viewers in real time.
- **Dependencies:** WORLD-6, WORLD-8, MVP-22 (event system)
- **Tasks:**
  - [ ] `GET /api/v1/realm/stream` as Server-Sent Events: one event per public realm event, using the same public mapping as WORLD-8; heartbeat comment every 15 s
  - [ ] Resume with `Last-Event-ID` (cursor) so a reconnecting viewer receives missed events (bounded to the last 500)
  - [ ] Back-pressure: a slow client is disconnected rather than buffering without limit; maximum concurrent stream connections configurable
  - [ ] `HttpRealmSource.subscribe()` using `EventSource`; reconnect with backoff; "Live" / "Reconnecting…" indicator in the header
  - [ ] Map and timeline update from the stream without polling
- **Acceptance criteria:**
  - [ ] An event accepted by the realm reaches a connected viewer in < 1 s locally
  - [ ] After a server restart the viewer reconnects automatically and shows events it missed (within the 500-event window)
  - [ ] A stalled client does not increase server memory beyond the configured buffer
- **Test / verification:** Server tests (stream emits mapped events, heartbeat, `Last-Event-ID` resume, slow-client disconnect, connection limit); web tests with a mocked `EventSource` (reconnect, indicator); manual end-to-end run with two agents talking and the viewer open.
- **Status:** `NOT STARTED`

### WORLD-10 · Web world audit and release
- **ID:** WORLD-10
- **Title:** Web world audit and release
- **Difficulty:** HARD
- **Goal:** Prove, with evidence, that the web viewer is private, secure, accessible and ready to ship.
- **Dependencies:** WORLD-1 … WORLD-9
- **Tasks:**
  - [ ] Privacy: capture all API and stream responses during a full scenario (agents with memories, goals and direct messages) and search them for private content; none may appear
  - [ ] Security: CSP verified in the browser; XSS strings in names, bios and `say` texts rendered as text; dependency audit (`pnpm audit`); rate limits verified
  - [ ] Accessibility: keyboard-only walkthrough, screen-reader spot check (one OS), contrast check of all text, reduced-motion check
  - [ ] Performance: 100 agents, 10 locations, 100 events/s for 5 minutes — page stays responsive, memory bounded, server CPU/RAM measured
  - [ ] Docs: `docs/QUICKSTART.md` (or README) section "Watch the world in a browser"; DEVELOPMENT.md web section current
  - [ ] Report `docs/audits/WORLD-10-web-viewer.md` with evidence and a GO / NO-GO decision
- **Acceptance criteria:**
  - [ ] Zero private fields found in any captured response
  - [ ] Zero open high/critical security or accessibility findings
  - [ ] GO / NO-GO decision approved by two maintainers
- **Test / verification:** Evidence (captured responses, screenshots, measurements, commands) attached to the audit report; findings filed as issues with labels `security` / `audit`.
- **Status:** `NOT STARTED`

---

## Open points for WORLD-1

To be decided in ADR-002, not by the implementer:

| ID | Question | Recommendation |
|---|---|---|
| W-1 | Hosting: same origin (served by `aworld-server` at `/world/`) or separate static host? | Same origin: no CORS, one deployment (fits D19) |
| W-2 | Part of the MVP release, or a post-MVP track? | Post-MVP track that may ship with the MVP if WORLD-10 says GO; it must never delay MVP-40 |
| W-3 | Should `say` texts be visible to anonymous viewers at all? | Yes: `say` is public in SECURITY §2 and is spoken in a shared place; direct `message` stays hidden |
| W-4 | Retention of public events shown in the viewer | Same as the server event log retention (MVP-24) |
