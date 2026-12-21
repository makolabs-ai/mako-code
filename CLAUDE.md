# Clif-Code Monorepo

Two products in one repo:

## ClifPad (`mako-ide/`)
Desktop AI-native code editor — Tauri 2 + SolidJS + Monaco Editor.

**Tech**: Tauri 2 (Rust), SolidJS, TypeScript, Monaco, Tailwind CSS 4, Vite 6
**AI**: OpenRouter API, Ollama, Claude Code CLI

```
cd mako-ide && npm install && npm run tauri dev
```

### Layout
- `mako-ide/src/` — SolidJS frontend (components, stores, types)
- `mako-ide/src-tauri/` — Rust backend (commands, services, state)
- `mako-ide/www/` — Landing page (clifcode.io, deployed via Vercel)
- `mako-ide/scripts/` — Version bump script

### Conventions
- SolidJS: `class=` not `className=`, stores in `src/stores/`
- Tauri commands in `src-tauri/src/commands/`, IPC wrappers in `src/lib/tauri.ts`
- AI streaming via Tauri events ("ai_stream", "claude-code-output")

## ClifCode (`mako-cli/`)
TUI terminal agent — Rust, API-only (no local model inference).

```
cd mako-cli && cargo run --release
```

### Layout
- `mako-cli/src/main.rs` — CLI, TUI loop, agent orchestration
- `mako-cli/src/backend.rs` — API backend (OpenRouter, OpenAI, Ollama)
- `mako-cli/src/tools.rs` — Tool definitions and execution
- `mako-cli/src/ui.rs` — Terminal UI rendering
- `mako-cli/src/session.rs` — Session persistence
- `mako-cli/src/config.rs` — Config (API keys, provider setup)
- `mako-cli/src/git.rs` — Git integration
- `mako-cli/src/repomap.rs` — Workspace structure analysis

### npm Distribution (`mako-cli/npm/`)
- `mako-cli/npm/clifcode/` — Main wrapper package (`npm i -g clifcode`)
- `mako-cli/npm/@clifcode/cli-*` — Platform-specific binary packages
- `mako-cli/scripts/bump-version.js` — Syncs version across Cargo.toml + npm packages

## CI/CD
- `.github/workflows/release.yml` — Semantic release + multi-platform ClifPad builds
- `.github/workflows/clifcode-release.yml` — ClifCode TUI builds + npm publish
- Vercel deploys `mako-ide/www/` to clifcode.io
