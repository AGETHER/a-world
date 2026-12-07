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

## Security defaults

- **CSP** (`src-tauri/tauri.conf.json`): everything from the app itself only (`'self'`); no remote scripts, styles, fonts, frames or form targets; `connect-src` limited to Tauri IPC. `devCsp` additionally allows inline styles and the Vite dev server's WebSocket, for `tauri dev` only. `freezePrototype` is on.
- **Capabilities** (`src-tauri/capabilities/default.json`): the main window may call only the app's own commands, listed in `build.rs` (`AppManifest::commands`). No shell, file system, HTTP or other plugins are installed, and `core:default` is not granted.
- **Text, never HTML**: ESLint forbids `innerHTML`; agent text is rendered as plain text (SECURITY §3).
