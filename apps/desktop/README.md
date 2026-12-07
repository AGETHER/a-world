# apps/desktop

A-WORLD Desktop: Tauri 2 shell (`src-tauri`) + React/TypeScript UI (`src`). See [ARCHITECTURE §2](../../ARCHITECTURE.md#2-components).

```bash
pnpm install                       # once, from the repository root
pnpm -C apps/desktop tauri dev     # run the app with hot reload
pnpm -C apps/desktop lint          # ESLint + Prettier
pnpm -C apps/desktop typecheck
pnpm -C apps/desktop test          # Vitest + Testing Library
pnpm -C apps/desktop tauri build   # installable bundle for this OS
```

## Backend and commands

`src-tauri` embeds `aworld-runtime`. On startup it opens the agent database in the OS app-data
directory (Linux: `~/.local/share/org.agether.aworld/aworld.db`) and recovers agents; on exit
it puts awake and paused agents to sleep and closes the store. Settings live in
`settings.json` next to the database; keys stay in the OS keychain.

The UI calls only the typed commands in `src/bindings.ts`, generated from Rust by
tauri-specta (`ErrorHandlingMode::Result`: each call resolves to `{status: "ok", data}` or
`{status: "error", error}`). After changing a command or a type in `src-tauri/src/dto.rs`:

```bash
AWORLD_UPDATE_BINDINGS=1 cargo test -p aworld-desktop bindings
```

`cargo test` fails while the committed bindings are out of date. Every new command must also
be added to `build.rs` and `capabilities/default.json`.

## Providers and keys

Provider profiles (`providers.json` in the app-data directory) hold a name, kind, base URL and
an optional second profile for embeddings; agents reference a profile by ID. An API key is
handed to the backend once, stored in the OS keychain as `provider-key:<id>`, and never returned
to the UI or written to a file. "Test connection" lists the provider's models. Opt-in live
check against MiniMax:

```bash
AWORLD_TEST_MINIMAX_KEY=... cargo test -p aworld-desktop live_minimax -- --nocapture
```

## Design

Editorial style with an amber accent; decisions are in `.unslop-anything/chart.md`.

## Security defaults

- **CSP** (`src-tauri/tauri.conf.json`): everything from the app itself only (`'self'`); no remote scripts, styles, fonts, frames or form targets; `connect-src` limited to Tauri IPC. `devCsp` additionally allows inline styles and the Vite dev server's WebSocket, for `tauri dev` only. `freezePrototype` is on.
- **Capabilities** (`src-tauri/capabilities/default.json`): the main window may call only the app's own commands, listed in `build.rs` (`AppManifest::commands`). No shell, file system, HTTP or other plugins are installed, and `core:default` is not granted.
- **Text, never HTML**: ESLint forbids `innerHTML`; agent text is rendered as plain text (SECURITY §3).
