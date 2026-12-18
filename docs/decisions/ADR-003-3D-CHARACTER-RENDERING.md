# ADR-003: 3D Character Rendering (Character Workshop)

- **Status:** Proposed
- **Date:** 2026-12-07
- **Deciders:** agether core team (requires ≥ 2 maintainer approvals; AI agents cannot approve)

## Context

The desktop app (`apps/desktop`) plans to include a **Character Workshop** ([CHARACTER_WORKSHOP_ROADMAP.md](../CHARACTER_WORKSHOP_ROADMAP.md)) where a user designs a stylised, slightly blocky, cute 3D look for their AI character:

1. The user needs to **inspect the character from all angles** (orbit rotate and zoom) and see customisation choices (Hair, Beard, Clothing, Dresses, Shoes, Accessories) applied live.
2. In **CHW-1**, the character is assembled from primitive geometry prototypes with zero backend calls, zero API keys, and zero persistence. Later phases (CHW-5+) will load locally bundled `.glb`/`.gltf` assets and simple idle animations.
3. The desktop app runs **React 19 + TypeScript + Vite** inside a **Tauri 2** webview with a strict Content Security Policy (no remote scripts, no remote assets).
4. Adding a 3D rendering library is a **new dependency category** not listed in [ADR-001](ADR-001-TECHNOLOGY-STACK.md) or [docs/TECH_STACK.md](../TECH_STACK.md), so it requires an ADR under [PROJECT_RULES §1 and §3](../../PROJECT_RULES.md#approval-process).

> **Note on ADR numbering:** `ADR-002` is reserved for the web world viewer ([WORLD-1](../WORLDTASK.md)), so this proposal uses `ADR-003`.

## Decision

| Concern              | Choice                                                                                                                                                    |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 3D rendering library | **Plain `three`** (`three.js`), with `@types/three` for TypeScript                                                                                        |
| Camera controls      | **`OrbitControls`** from `three/examples/jsm/controls/OrbitControls.js`                                                                                   |
| React integration    | Direct imperative canvas lifecycle (`useEffect` / dedicated scene module); **no** React Three Fiber (`@react-three/fiber`) and **no** `@react-three/drei` |
| Scope                | **`apps/desktop` Character Workshop only**                                                                                                                |

## Scope

This decision applies **strictly** to the single-character 3D preview inside the desktop app's Character Workshop (`apps/desktop`):

- It does **not** authorise a 3D world, 3D realm map, or game engine (out of scope until MVP acceptance under [PROJECT_RULES §11](../../PROJECT_RULES.md#11-mvp-discipline)).
- It does **not** add 3D rendering to `apps/web` or any Rust crate (`aworld-core`, `aworld-realm`, `aworld-mind`, `aworld-runtime`, `aworld-server`).
- All geometry, materials, and future glTF assets are generated in code or bundled locally with the desktop app; no remote 3D assets or CDNs are fetched.

## Rationale

**Plain `three`.** `three` is the standard, mature WebGL scene graph for the browser. It provides everything the Character Workshop needs out of the box — primitive geometries, standard/lambert materials, lighting, `OrbitControls`, and `GLTFLoader` when CHW-5 arrives — behind a small, well-documented API with an MIT license.

**No React Three Fiber (`@react-three/fiber`) or `@react-three/drei`.** The Workshop renders one character mesh group driven by a flat, pure `Look` object (`apps/desktop/src/lib/workshop.ts`). Rebuilding or toggling a handful of meshes imperatively in a small module is straightforward and easy to test. Avoiding R3F/drei eliminates:

- Coupling to a custom React reconciler that frequently lags major React releases (the desktop app is on React 19).
- A large transitive dependency tree (`drei` pulls in many helper packages we do not need).
- Harder-to-audit WebGL resource disposal and bundle growth.

**`OrbitControls` from `three/examples/jsm`.** Ships inside the `three` package itself, requires no extra dependency, supports mouse/touch rotate and zoom with damping and polar/distance clamps, and works directly with a single canvas element.

## Alternatives considered

| Alternative                                                        | Why not (now)                                                                                                                                                                                                     |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Raw WebGL**                                                      | Minimal bundle size, but requires writing and maintaining our own math, scene graph, camera/orbit controls, lighting, and glTF loader; slows iteration and increases shader/driver bug risk across Tauri webviews |
| **React Three Fiber (`@react-three/fiber` + `@react-three/drei`)** | Idiomatic for large interactive React 3D apps, but adds a React reconciler dependency (version-sensitive with React 19) and a heavy transitive dependency tree for a single-character preview                     |
| **Babylon.js**                                                     | Full-featured game engine with physics, audio, and GUI systems we do not need; significantly larger footprint and heavier abstraction than `three` for a simple avatar viewer                                     |
| **2D-only SVG / Canvas avatar**                                    | Zero 3D dependency, but cannot provide the 360° rotatable 3D character inspection required by the Character Workshop vision                                                                                       |

## Consequences

**Positive**

- **MIT license** (`three` and `@types/three`), compatible with A-WORLD's dual `MIT OR Apache-2.0` license ([ROADMAP D9](../../ROADMAP.md#decisions-made-in-phase-1)).
- **Zero CSP impact:** `apps/desktop/src-tauri/tauri.conf.json` keeps its strict CSP (`default-src 'self'`, `script-src 'self'`, `connect-src ipc: http://ipc.localhost`). All meshes and future glTF files are local; no remote origins or `unsafe-eval` are needed.
- **No React reconciler lock-in:** React upgrades in `apps/desktop` are not blocked by a 3D reconciler.
- **Clean upgrade path:** Supports primitive geometry in CHW-1 and local `GLTFLoader` + skeletal/idle animation in CHW-5/CHW-6 without changing libraries.

**Negative / risks**

- **Bundle size (~ +600 KB unminified, ~150–180 KB gzipped).** _Mitigation:_ import only the needed `three` modules and `OrbitControls`, and lazy-load the Workshop screen so the Agents, Wizard, and Settings screens pay zero startup cost.
- **WebGL behaviour across Tauri webviews** (WebKitGTK on Linux, WKWebView on macOS, WebView2 on Windows). _Mitigation:_ stick to standard WebGL materials without custom post-processing, handle `webglcontextlost`, provide a clear fallback if WebGL initialisation fails, and smoke-test on all three desktop OSes.
- **Manual resource disposal.** Plain `three` does not automatically free GPU buffers on React unmount. _Mitigation:_ isolate the `three` scene in a dedicated module with an explicit `dispose()` cleanup invoked on unmount and option swaps.
- **Scope creep toward a 3D world ([PROJECT_RULES §11](../../PROJECT_RULES.md#11-mvp-discipline)).** _Mitigation:_ enforce in code review that `three` is imported only inside the desktop Character Workshop; any 3D realm or multi-agent scene requires a separate post-MVP ADR.

## Revisit when

- Maintainers decide after MVP-40 to introduce a 3D realm view or multi-agent 3D scene (requires a new ADR).
- WebGL compatibility issues in a target Tauri webview (e.g. WebKitGTK software rendering) make `three` impractical without a WebGPU or 2D fallback.
- The Character Workshop grows complex enough (e.g. interactive scene gizmos, complex multi-scene UI overlays) that a declarative React wrapper would materially reduce maintenance cost.
