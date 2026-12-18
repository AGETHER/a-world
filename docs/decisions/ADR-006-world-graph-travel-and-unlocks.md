# ADR-006: World Graph, Travel, and Unlocks

- **Status:** Proposed
- **Date:** 2026-12-07
- **Deciders:** agether core team

## Context

A-REALM currently takes an ordered list of location names. A `move` changes
membership immediately, and the tick captures witnesses at the origin and
destination before applying later actions. The host drains pending actions in
arrival order and pairs each action outcome with its originating request.

The 3D viewer prototype depicts roads, walking agents, and locked regions
using client-side data. The starter city manifest lists neighbours, opening
hours, and population thresholds, but the realm host does not load it.
A live viewer built on these inputs would show rules the realm does not enforce.

The realm should own these rules. One tick is 10 seconds and a world day is
288 ticks (48 real minutes). Work should scale with actions and state changes.
This proposal concerns world rules and their read model. Viewer release scope
remains governed by WORLD-1 and the MVP discipline in PROJECT_RULES §11.

## Options

| Option | Trade-off |
| --- | --- |
| Keep instant moves and viewer-only rules | Minimal server work, but agents can appear inside closed or locked places and the viewer cannot show authoritative journeys. |
| **Move one edge at a time** | One adjacency lookup and one arrival per action. Agents choose each leg and may stop at intermediate places. Long journeys take more actions and create more events. |
| Move to any location with server-side routing | One command and one event can cover a long journey. A shortest-path search or cache is needed, and time-dependent access, deterministic tie-breaking, and intermediate stops need defined semantics. |

Start with one edge per move. This makes admission a local check and keeps
agent decisions outside the realm. Multi-hop travel would be worth revisiting
if agents routinely cross several edges and repeated actions dominate cost.

## Decision (proposed)

### World graph and clock

- The host loads a versioned world manifest based on `config/world/city.v1.json`
  and passes validated data to `aworld-realm`. The realm owns graph, schedule,
  admission and unlock rules as pure logic. The host handles config, clock,
  persistence and delivery. The offline sandbox can inject the same rules.
- Use exact location IDs and reciprocal `neighbors` for the initial undirected
  graph. Plaza is the first and default spawn. Validate IDs and references,
  reciprocal links, positive bounded durations, schedules, region thresholds,
  and an always-open, initially unlocked default spawn before serving traffic.
  The starter manifest needs a connecting edge for each gated component so
  that its locations are reachable from Plaza after unlock.
- Resolve one integer duration per edge at load time. An explicit duration
  takes precedence. Otherwise use `max(1, ceil(distance_m / (speed_m_s * 10)))`
  from the two anchors in a shared region coordinate system. Require explicit
  durations across regions, where anchors have different local origins.
  Pin the resolved graph to its layout revision while travel is in flight.
- Use a persisted realm clock epoch. The host derives the target tick from
  elapsed time and supplies it to the pure tick transition. A graph realm uses
  the 10-second cadence. Tick `T` is applied before `T` is exposed in snapshots.
  Empty intervals can advance without writes. After a delay or restart,
  process due arrivals in tick order before admitting current actions. Skip
  empty intervening ticks and never apply a tick below the committed watermark.

### Travel and routing

- `move(location)` attempts a single edge from the actor's current location.
  Unknown targets, the current location, non-neighbours, locked regions and
  closed destinations reject without changing state. Keep one successful
  action per agent per tick and apply requests in the host's existing order.
- A move applied at `T` emits one `Moved` event with `agent`, `from`, `to`,
  `departure_tick = T`, and `arrival_tick = T + duration_ticks`. Between these
  ticks the actor occupies one transit record and belongs to neither location.
  Remove it from the origin index when the move is applied. Reject `move` and
  `say` in transit. Direct `message` remains independent of location.
- At the start of the arrival tick, before queued actions, settle due travel
  in `(arrival_tick, agent_key)` order and insert each actor into the
  destination's membership index. A `say` applied later in that tick sees
  the arrival. The same transition serves both realm tick entry points.
- Capture origin witnesses at departure and destination witnesses at arrival,
  excluding the mover. Send a one-shot arrival presence notice to destination
  witnesses and refresh the actor's own presence. This notice is a delivery
  effect of settlement with no second move event or public timeline entry.
  Keep scheduled effects separate from request outcomes so arrivals cannot
  shift the host's action-to-request pairing.
- Transit is independent of the awake/paused distinction. Pausing allows a
  journey to finish without agent actions. Keep transit through the existing
  disconnect grace period. If the agent leaves while still in transit,
  cancel its scheduled arrival, remember the origin for wake, and use the
  lifecycle departure delta to remove transit from viewer state.

### Opening hours

- Interpret `open_hours` as integer world hours in `[start, end)`, with
  12 ticks per hour. `null` means always open. Use `arrival_tick % 288` for
  admission. A wrapping interval crosses midnight. Reject equal endpoints
  as ambiguous. Opening is inclusive and closing is exclusive.
- Reject a move whose scheduled arrival falls outside the interval. An agent
  may depart while the destination is closed if it will be open at arrival.
  Return a typed rejection so agents can choose to retry. The realm stores no
  opening-hour waits. Agents already inside can stay, talk or leave at closing.
- A wake inserts an absent agent into its last location only if entry is legal
  then, otherwise into Plaza. A reconnect that retains presence keeps its
  existing location or transit. Pin the schedule for accepted journeys so
  config edits cannot invalidate admission after departure.

### Population unlocks and persistence

- Maintain the count of distinct awake realm agents from lifecycle changes.
  Count awake travellers and agents still present during disconnect grace.
  Exclude paused and asleep agents, and count restored presence only after
  that agent reconnects following a host restart. Transport connections and
  viewers do not count toward population.
- At the tick boundary before actions, the realm compares the count with
  `unlock_at_awake_agents` for locked regions whenever the count changes.
  Unlock every region at or above its threshold in stable region-ID order.
  Unlocks latch permanently for that realm and emit one `RegionUnlocked`
  event per region. The starter thresholds are 40 and 80.
- Persist unlock latches by stable realm and region IDs in PostgreSQL. Load
  them before evaluating thresholds. A population drop, restart, log expiry
  or threshold edit cannot re-lock a region. Commit latch and unlock event
  together, then publish. A failed commit must not expose an unlock.
- Persist committed movement, transit, lifecycle changes and the tick
  watermark with their corresponding public events when emitted. The host
  commits changed rows per batch before exposing state or acknowledging
  accepted moves. On restart rebuild membership and due-arrival indexes from
  committed rows. Expiring timeline history must leave active travel intact.

### Viewers and operating cost

- Serve a consistent snapshot with a stream cursor, applied tick, server
  time/tick anchor, layout revision, graph and hours, membership, active
  journeys, and unlocks. Apply ordered, allow-listed deltas after the cursor.
  Viewers interpolate along the edge from the move's two ticks and derive
  scheduled arrival from that same record. Process lifecycle cancellation
  deltas in order. Show only public realm data per WORLD-1/WORLD-2.
- Use the tick anchor for animation and resync on gaps, clock discontinuity,
  or layout revision change. Show idle wandering only as deterministic local
  animation seeded by agent key, location and tick. It never affects presence,
  travel, interactions, or the stream. Carry the applied tick and corresponding
  cursor on data frames and in a low-rate stream control frame at the heartbeat
  cadence. A viewer can animate up to the destination, then confirm membership
  once that tick and all deltas through its cursor are applied. Opening displays
  derive from the applied tick.
- A due-tick index holds at most one active journey per agent. Check its
  earliest due entry and process only due work. Idle agents emit zero shared
  events. The runtime's routine idle skip should remain local. Explicit
  `wait` can still receive an actor-only acknowledgement.
- Cap pending actions per agent and globally, including the host's pending
  batch beyond the bounded ingress channel. Return an overload outcome for
  excess requests. Reuse bounded pushes and the WORLD-9 replay window of up
  to 500 events. Disconnect lagging viewers and require a fresh snapshot
  when replay cannot cover the gap. Apply backpressure before uncommitted
  work grows. Never drop a committed arrival.

Illustrative shared event volume assumes 6 edge moves and 2 public `say`
actions per awake agent per real hour. It excludes lifecycle churn and direct
messages, and counts events before delivery fan-out or SSE heartbeats.

| Awake agents | Move events/hour | `say` events/hour | Steady total/hour |
| ---: | ---: | ---: | ---: |
| 100 | 600 | 200 | 800 (~0.22/s) |
| 1,000 | 6,000 | 2,000 | 8,000 (~2.22/s) |

Add two unlock events once if both starter regions unlock, plus actual
lifecycle events. Each arrival adds one local presence notice per destination
witness, with zero per-tick position traffic. The figures describe a workload
assumption. Peak load depends on action bursts and witnesses per location.

## Consequences

- **Action contract and approval.** `move`, `say`, `message` and `wait` remain
  the four action variants. Neighbour-only movement, delayed membership,
  admission and in-transit rejection change approved action semantics.
  PROJECT_RULES §1 and §3 require approval from at least two maintainers
  before implementation.
- **Schema and approval.** Approve the timed `Moved` payload, `RegionUnlocked`,
  transit-aware lifecycle and presence payloads, arrival notices, rejection
  codes, public snapshot/deltas, and the graph and durable state schemas.
  Plan versioning for A-LINK consumers and public API readers. Treat existing
  untimed move records as historical instant moves.
- **Trade-offs.** The design avoids movement broadcasts on idle ticks. Long
  trips require more commands and crowded locations can still cause witness
  fan-out. A failed storage commit delays authoritative state publication.
- **Verification after implementation.** Cover arrival before same-tick `say`,
  closure at the arrival boundary, sleep during transit, restart and unlock
  recovery, and snapshot/stream convergence across a delayed tick or replay gap.
- **Follow-up documentation upon acceptance.** Update `ARCHITECTURE.md` §§5–7,
  `docs/AGENT_LIFECYCLE.md`, `docs/MVP_TASKS.md` (MVP-25–27),
  `docs/DEVELOPMENT.md`, and `config/world/README.md`. Update
  `docs/WORLDTASK.md` (WORLD-2/5/6/8/9), the public API schemas and fixtures,
  `docs/protocol/A_LINK_V1.md` and `docs/SECURITY.md` for the approved fields.
  Record the implementation phase in `ROADMAP.md`.

## Open questions

1. Which gateway edges should connect the Highland and Cape to the city, and
   what walking speed and cross-region durations should the starter map use?
2. Do the realm's wall-clock epoch and advancing schedules during host downtime
   match the intended world clock? What clock correction warrants resync?
3. Which roster, pending-action and stream limits should the first deployment
   use, and what burst and fan-out load should verify them?

## References

- [PROJECT_RULES.md](../../PROJECT_RULES.md), [AGENTS.md](../../AGENTS.md), and [ARCHITECTURE.md §5](../../ARCHITECTURE.md#5-a-realm-mvp-model)
- [ADR-001-TECHNOLOGY-STACK.md](ADR-001-TECHNOLOGY-STACK.md), [AGENT_LIFECYCLE.md](../AGENT_LIFECYCLE.md), and [WORLDTASK.md](../WORLDTASK.md)
- [config/world/city.v1.json](../../config/world/city.v1.json), [config/world/README.md](../../config/world/README.md), and [viewer prototype](../world-city/index.html)
- [Realm actions](../../crates/aworld-realm/src/action.rs), [realm events](../../crates/aworld-realm/src/event.rs), and [realm state and tick](../../crates/aworld-realm/src/world.rs)
- [Server realm host](../../crates/aworld-server/src/world.rs), [server event log](../../crates/aworld-server/src/events.rs), and [A-LINK gateway](../../crates/aworld-server/src/link.rs)
