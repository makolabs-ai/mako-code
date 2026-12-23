# Mako Code Monorepo (`makolabs-ai/mako-code`)

Three Cargo workspace crates in one repo:

1. **`mako-core/`**: Shared Rust core library unified across both the Desktop IDE and Terminal CLI (`guardrails.rs`, `sandbox.rs` macOS Seatbelt + `PYTHONUNBUFFERED=1`, `compaction.rs`, `audit.rs`, `http.rs` shared HTTP/2 keep-alive `reqwest::Client` pool).
2. **`mako-ide/`**: Desktop AI-native code editor (Tauri 2 + Rust + SolidJS + Monaco Editor + Tailwind CSS 4 + Vite 6).
3. **`mako-cli/`**: Terminal coding agent (pure Rust TUI using `mako-core`).

## Quick Start

```bash
# Desktop IDE dev build
cd mako-ide && npm install && npm run tauri dev

# Terminal CLI release build
cd mako-cli && cargo run --release

# Full verification suite
cd mako-ide && npx tsc --noEmit && npx vitest run
cd .. && cargo test --offline -p mako-core --all-features && cargo test --offline -p mako-code --lib
```

## Key Architecture & Agent Capabilities
- **Agent Modes:** `Agent`, `Ask`, `Plan`. Inside `Agent` mode, users toggle between `Ask Each` (prompt per mutating command) and `Semi-Auto` (guarded auto-approve enforced by `mako-core/src/guardrails.rs` + macOS Seatbelt `sandbox.rs`, no full-unlock bypass).
- **Cache-Friendly Compaction:** Append-only history with rolling cache breakpoints + `X-Session-Id` + epoch compaction (`max_tokens: 8000`, `reasoning.effort: low`, 120k head+tail transcript) to keep KV prefix cache hit rates high without losing memory.
- **Harness Speed:** Shared HTTP/2 keep-alive client pool (`mako-core/src/http.rs`), parallel read-only + `delegate_explore` batch execution, auto-building local symbol index (`find_symbol` with inline signatures), and OpenRouter `429 Retry-After` header backoff in `llm.rs`.
- **Editor & LSP Bridge:** Monaco Editor (`src/lib/monaco-setup.ts`), custom file icons (`src/components/ui/FileIcon.tsx`), and built-in stdio LSP bridge (`src-tauri/src/commands/lsp.rs`) for installed language servers on `PATH`.
- **Media & Voice:** Native image/HEIC & PDF viewer support in editor tabs, plus microphone voice input (`src/lib/voice.ts`).

## Engineering Conventions
- **Hard 800-Line Limit:** Keep every `.ts`, `.tsx`, and `.rs` source file strictly **under 800 lines**. Refactor before crossing 800 lines.
- **SolidJS:** Use `class=` (not `className=`), stores live in `mako-ide/src/stores/`.
- **IPC:** Tauri commands live in `mako-ide/src-tauri/src/commands/`, typed frontend wrappers in `mako-ide/src/lib/tauri.ts`.
- **Branding:** Mako Code / Mako Labs (`mako-code`); keep legacy `.clif/` storage compatibility only where needed so existing chat sessions are never lost.

## CI/CD
- `.github/workflows/release.yml`: Semantic release + multi-platform desktop builds (`origin/main` may receive automated version bump commits from semantic-release-bot; run `git pull --rebase` before pushing).
- `.github/workflows/clifcode-release.yml`: Terminal CLI builds + npm publish.
