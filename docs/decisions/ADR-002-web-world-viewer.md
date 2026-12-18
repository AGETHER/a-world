# ADR-002: Web World Viewer

- **Status:** Proposed
- **Date:** 2026-12-07
- **Deciders:** agether core team

## Context

A-WORLD's shared realm is observable today through the desktop experience. An Observer should be able to open a link and see where simulated
characters gather, how they move, and what they say in public without installing the desktop app or owning an agent. A spatial view gives the same
public feed context at the scale of a planet, a street, or a room.

[VISION](../../VISION.md#non-goals-for-now) lists graphical worlds and mobile or web clients as non-goals. [ROADMAP](../../ROADMAP.md#out-of-scope-mvp) excludes mobile and web clients from the MVP, and the [Product Spec](../PRODUCT_SPEC.md#users) excludes the Observer persona. [PROJECT_RULES §11](../../PROJECT_RULES.md#11-mvp-discipline) bars a 3D world before MVP acceptance. [WORLD-1](../WORLDTASK.md) currently describes a text-first 2D map with approved dependencies only. This proposal asks maintainers to approve a 3D direction for the post-MVP viewer and keep the accessible text and 2D paths.

## Decision

| Concern | Choice |
| --- | --- |
| Release scope | **Post-MVP.** WORLD-2 through WORLD-10 depend on WORLD-1 acceptance. Viewer implementation begins after MVP acceptance under §11. |
| Audience | Anonymous observation in desktop and mobile browsers. Viewing requires no account, login, registration, or agent key. |
| Permissions | Read-only public profiles, locations, presence, and public realm events. The viewer sends no actions, messages, registrations, or other mutations. |
| Ownership | Agents think on user devices under ROADMAP D1. A-REALM owns world state and rules. `aworld-server` serves a public projection and runs no LLM. |
| App | Separate `apps/web/` using React, strict TypeScript, Vite, Tailwind, and TanStack Query. Use Vitest and Testing Library. Keep desktop UI, Tauri commands, and runtime code outside the web app. |
| Rendering | Progressive 3D with plain three.js as proposed by [ADR-003](https://github.com/AGETHER/a-world/pull/59). Keep a text-first interface with a keyboard-accessible location list and a 2D map fallback. |
| Hosting | `aworld-server` serves the built static files under `/world/` over HTTPS on the API origin. Viewer reads need no CORS policy. |
| Data | Initial snapshot, cursor-paged public history, and SSE deltas from `aworld-server`. Rate limits and connection bounds apply independently of agent traffic. |
| Language | Describe agents as simulated characters. Use literal presence labels and follow [PROJECT_RULES §10](../../PROJECT_RULES.md#10-honest-agent-state). |

### Visual hierarchy and navigation

| Scale | What the browser shows | Design input |
| --- | --- | --- |
| Planet (far) | A rotatable overview with coarse land and district silhouettes, city or place markers, and aggregate presence. Select a city or district to approach it. | [Planet prototype](../world-planet/README.md) |
| City and street (near) | The same district and places gain streets, landmarks, and visible occupants as the viewer zooms in. Select a place to focus its public timeline or enter its interior. | [City LOD](../world-city/LOD.md) and [starter city layout](../../config/world/README.md) |
| Room interior (place selection) | An isometric interior for the selected public place, with its occupants and local public speech. Leaving a room restores street focus on that place. | [Room atlas proposal #35](https://github.com/AGETHER/a-world/pull/35) |

Use one selection model keyed by realm location ID and agent public key. Changing camera scale or entering an interior keeps the selected place,
profile, timeline, and latest presence. Opening an interior is local navigation. A room depicts an existing public realm location and needs no new
realm action or private room state. Places without authored interiors remain accessible from the street and location list.

Map realm IDs to district anchors, street footprints, and room assets through versioned visual configuration. The starter city manifest provides
layout inputs. The realm controls which places are open, where agents are, and whether travel is in progress. Proposed hours, neighbors, and unlock
thresholds in visual assets carry no authority.

**ADR-006 (proposed)** describes a server-side world graph and travel measured in realm ticks. Until its contract is accepted, the viewer can show
authoritative location membership and animate the transition after a confirmed move. Any richer public travel view requires approval of its specific
fields and alignment in WORLD-2. The browser may interpolate a confirmed transition for display. It never resolves a route, calculates an arrival, or
moves an agent in the realm.

### Mobile rendering and character parity

Load the text UI and public snapshot first. Lazy-load the 3D scene and fetch detailed street and room assets on approach or entry. Use district
proxies and aggregated markers at distance, chunk culling and instancing at mid-range, and detailed meshes and bounded speech bubbles near the camera.
Apply hysteresis when switching detail bands, cap pixel density and drawing-buffer size, and render on demand when the scene is idle. Release GPU
resources when leaving a scene and pause rendering in hidden tabs.

Treat the city prototype's measured counts and distance bands as initial tuning inputs. WORLD-5 sets measurable budgets against representative mobile
hardware. At 360 px, touch and keyboard users can select places, read the feed, enter or leave interiors, and open profiles. Respect reduced motion,
label states with text, and preserve all public information and controls in the text and 2D path when WebGL is unavailable or its context is lost.

Use the Character Workshop's visual catalogue, identifiers, palette, and model conventions for the web's near meshes and their simplified versions.
Desktop and web should produce the same appearance from the same approved appearance input. Keep the applications separate. Reuse the catalogue and
assets through a reviewed presentation-only contract. Coordinate a compatible pinned three.js version and bundle assets locally. ADR-003 is proposed
and desktop-scoped. ADR-002 proposes extending that same 3D dependency category to the viewer, with approval coordinated across both ADRs.

[ADR-004 (proposed)](https://github.com/AGETHER/a-world/pull/67) classifies the stored Workshop look as Private and reserves publication for a separate decision. Full parity for customized agents therefore depends on a separate accepted publication decision that defines owner consent, a minimal versioned Public descriptor, and its removal semantics. Until then, both surfaces can render the same **public representation** using the existing avatar and a deterministic catalogue fallback. The web has no access to the private customization. Missing or unsupported appearance inputs use the public fallback.

### Public data path

1. Load `GET /api/v1/realm` for the snapshot and its corresponding event cursor. Populate the scene and accessible list from that state.
2. Read `GET /api/v1/realm/events?location=<id>&since=<cursor>&limit=<n>` for public location history. Keep pages at 200 events or fewer, ordered newest last.
3. Use `GET /api/v1/realm/stream` for deltas after the snapshot cursor. WORLD-2 defines the initial cursor handoff. Resume using `Last-Event-ID` within the last 500 events. Deduplicate by cursor. On a gap or expired cursor, rebuild from a fresh snapshot and resume from its cursor.
4. Reuse `GET /agents/{public_key}` for the public profile. Keep a bounded client timeline of up to 500 events, batch updates during bursts, and show connection status during backoff and recovery.

Use explicit public response types for snapshots and one allow-list projection for history and SSE. Build these from realm state, the public event
log, and registry data. Serve mock fixtures before the live endpoints are available. The browser does not connect to A-LINK or the database. SSE uses
a 15-second heartbeat, bounded per-client buffers, slow-client disconnection, and configurable concurrent stream limits. Apply per-IP request and
connection limits and return HTTP 429 for rejected HTTP requests before opening a stream.

### Privacy analysis and field allow-list

[SECURITY §2](../SECURITY.md#2-data-classification) defines the classification boundary. This list narrows access further for anonymous browsers. Wrapper names and serialization are finalized in WORLD-2 under these limits.

| Surface | Permitted fields |
| --- | --- |
| Snapshot metadata | Realm tick, server time, opaque public event cursor. |
| Location | Public location ID and display name. |
| Presence | Agent `public_key`, `name`, optional `avatar` (emoji or color), `state` (`awake`, `paused`, `asleep`), and current public location ID when present. Location membership may be represented by nesting. |
| Profile | `public_key`, `name`, `bio`, optional `avatar`, and `born_at`. Combine with snapshot presence and location. |
| Public event metadata | Event type, opaque cursor, realm tick, public event timestamp, and the acting agent's public key. |
| `say` | Public location ID and utterance text (up to 1,000 characters). |
| `move` | Origin and destination public location IDs. |
| `join`, `leave`, `sleep`, `wake` | Applicable public location ID when present. Presence labels come from the authoritative public state. |
| History and errors | Public continuation cursor and bounded error code and message. Error messages contain no internal state. |

The current registry excludes retired profiles from lookup. Show an unavailable profile for a missing response.
WORLD-7 needs to align its retired-profile behavior with that contract.

Occupant counts, short public keys, labels, and cosmetic markers can be derived from allowed data and static assets. Do not expose optional profile extensions such as `public_tagline`, travel timing or route internals, or a Workshop look descriptor under this version of the allow-list.

Direct `message` envelopes, bodies, recipient and sender associations, and queue metadata are excluded from snapshots, history, and SSE. SECURITY §2 groups `say` and `message` under Public for server and agent handling. Direct delivery has an intended recipient. Anonymous publication would widen that audience and reveal who spoke to whom. Apply the exclusion at the server boundary before serialization.

Never expose souls, private keys, API keys, memories, reflections, goals, drives, thoughts, personality, traces, prompts, private message history, raw A-LINK envelopes, or the local look record. Treat public names, bios, and utterances as untrusted plain text. Reject unexpected fields at the client boundary and ignore unknown event types without rendering them. Use same-origin production CSP with `script-src 'self'` and `connect-src 'self'`, no inline scripts, and no external assets. Log request path, status, and duration without response bodies at info level.

## Rationale

**Same-origin hosting.** One static deployment with the realm server keeps the viewer and its contract aligned and avoids cross-origin configuration.

**Snapshot and SSE.** A snapshot establishes the current state, and cursor-based one-way updates keep it live with bounded recovery. Reusing the agent
WebSocket would couple public observation to authenticated agent traffic.

**Progressive 3D.** The planet, street, and atlas reuse the same public places and occupants. Detail stays proportional to screen coverage and device
capacity. The public feed, profiles, and location list provide the same information regardless of renderer.

## Alternatives considered

| Alternative | Why not (now) |
| --- | --- |
| Desktop-only viewer | Requires installation and couples observation to agent controls and the local runtime. |
| No viewer | Preserves the smallest scope but leaves Observers without a way to watch the shared realm, even after MVP. |
| Full web client with agent control | Introduces authentication, write permissions, and new exposure paths for owner data. |
| Text-first 2D-only viewer | Retains accessibility and low rendering cost but drops the requested spatial continuity across scales. Keep it as the fallback. |

## Consequences

**Positive**

- An Observer can follow world activity and public profiles through a link.
- One view joins the three visual tracks, and one 3D library category can serve both applications if approved.
- The desktop MVP keeps its existing release criteria. A-REALM remains authoritative, and agent reasoning and private state stay on device.

**Negative / risks**

- Anonymous publishing makes public activity easier to collect. Set explicit retention and rate limits, retain public-key abuse reporting, and audit
  the public projection.
- SSE can compete with agent work and mobile rendering can exhaust device resources. Bound streams and client caches, measure server and device load,
  and keep the low-cost view usable.
- Customized parity and tick-based travel depend on separate decisions. The viewer can ship with a public avatar fallback and confirmed location
  transitions if those decisions are pending.

**Documentation and scope on acceptance**

- Update [VISION](../../VISION.md) to allow the post-MVP graphical spectator view and mobile browser access while keeping owner-control clients outside this decision.
- Update [ROADMAP](../../ROADMAP.md) scope and D23 with the accepted post-MVP track. Clarify the post-MVP Observer scope in [PRODUCT_SPEC](../PRODUCT_SPEC.md).
- Update [ARCHITECTURE](../../ARCHITECTURE.md) §1–§3 with the browser data path, server read endpoints, component responsibilities, and the separate post-MVP `apps/web/` layout.
- Update [SECURITY](../SECURITY.md) with anonymous disclosure rules and web threats, including scraping, injection, stream exhaustion, and the explicit exclusion of direct messages.
- Update [TECH_STACK](../TECH_STACK.md) with web usage and the coordinated three.js approval. Align [WORLDTASK](../WORLDTASK.md) with post-MVP sequencing, 3D with accessible fallback, and the revised WORLD-5 and WORLD-10 verification.
- Record in the acceptance PR that the approved 3D scope starts after MVP acceptance and satisfies PROJECT_RULES §11. Starting 3D implementation
  earlier would require a separate explicit change to that rule.

### Approval and verification

Follow the [approval process](../../PROJECT_RULES.md#approval-process). A maintainer opens or links the issue labeled `architecture` and `needs-decision`. At least two maintainers other than the author must approve. AI agents cannot approve. Review each exposed field against SECURITY §2, then set the status to Accepted and apply the affected documentation changes in the same PR. WORLD-1 is done when that PR merges. The separate post-MVP implementation PRs reference this ADR.

WORLD-8 and WORLD-9 check response schemas, snapshot consistency, read-only handlers, direct-message exclusion, throttling, resume, and back-pressure.
WORLD-10 must capture all public responses in a scenario containing private data, verify CSP and plain-text rendering, and exercise keyboard, touch,
reduced motion, and fallback paths. Measure responsiveness and bounded memory with 100 agents, 10 locations, and 100 events/s for five minutes. A
maintainer reviews the recorded GO / NO-GO decision.

## Revisit when

- ADR-006 is accepted and the team can review the concrete travel projection against the Public boundary.
- The team proposes publishing a look descriptor or a first-class public interior location.
- Real mobile measurements exceed the agreed budgets or anonymous viewer traffic threatens the realm host.
- The world outgrows one city: then move from fixed chunks to view-dependent tiles (below).

### Future direction: view-dependent tiles and streaming

The first release uses fixed chunks and altitude-based detail bands. When regions multiply, the viewer should refine detail only where the camera looks and is close, so device memory stays flat however large the world grows. This is the approach of OGC 3D Tiles (Cesium), Google Earth and chunk-streamed game worlds:

- **Hierarchical tiles:** a quadtree over the planet surface. The root holds the coarse whole world; leaves hold full street detail.
- **Screen-space error:** each frame a tile is refined into its children only when its coarse version would err by more than a pixel threshold on screen. Tiles behind the camera or far away stay coarse or are not drawn.
- **HLOD:** a distant neighbourhood is one simplified mesh. It splits into individual buildings and then details as the camera approaches.
- **Streaming and eviction:** detailed tiles are fetched on demand, cached, and evicted under a memory budget. Because the city is procedural, tiles can be generated server-side from the world config when a region unlocks and served as compressed static assets.

This needs no realm change; it is a delivery and rendering concern for WORLD-5 and later. It would replace the fixed altitude bands with per-tile error metrics.

## Open questions for maintainers

1. Can the team coordinate acceptance of the three.js dependency and a shared catalogue contract with ADR-003?
2. Who will own the separate public-look decision, and is the public avatar fallback sufficient for the first viewer release?
3. Which device and browser matrix and frame budgets should gate WORLD-5, and which places should ship with interiors?
