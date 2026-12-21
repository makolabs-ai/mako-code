<p align="center">
  <img src="assets/mako-logo.svg" alt="Mako Code (formerly ClifCode)" width="460" />
</p>

<p align="center">
  <strong>~20MB native Rust code editor and terminal coding agent by Mako Labs. Ships fast.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-FSL--1.1--ALv2-blue?style=flat-square" alt="License"></a>
  <a href="https://github.com/makolabs-ai/mako-code/releases"><img src="https://img.shields.io/github/v/release/makolabs-ai/mako-code?label=release&color=blue&style=flat-square" alt="Release"></a>
  <a href="https://crates.io/crates/clifcode"><img src="https://img.shields.io/crates/v/clifcode?color=e6522c&style=flat-square" alt="crates.io"></a>
  <a href="https://www.npmjs.com/package/clifcode"><img src="https://img.shields.io/npm/v/clifcode?color=red&label=npm&style=flat-square" alt="npm"></a>
  <a href="https://github.com/makolabs-ai/mako-code/stargazers"><img src="https://img.shields.io/github/stars/makolabs-ai/mako-code?style=flat-square&color=yellow" alt="Stars"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey?style=flat-square" alt="Platform">
</p>

<p align="center">
  <a href="https://makolabs.ai">Mako Labs</a> ·
  <a href="#install">Install</a> ·
  <a href="#desktop-ide">Desktop IDE</a> ·
  <a href="#terminal-agent">Terminal Agent</a> ·
  <a href="#build">Build</a>
</p>

> [!NOTE]
> **Formerly ClifCode:** ClifCode is now **Mako Code**, the native Rust editor and terminal coding agent from **[Mako Labs](https://makolabs.ai)**. Existing `clifcode` links, stars, forks, and git remotes redirect here automatically. Current CLI packages (`clifcode`) remain active while the `makocode` package rename ships in the next release.

---

Two products, one monorepo:

1. **Mako Pad (Desktop IDE, formerly ClifPad):** A ~20MB native desktop IDE with Monaco editor, real terminal, git, and built-in AI agent sidebar.
2. **Mako Code TUI (Terminal Agent, formerly ClifCode):** A fast pure-Rust terminal coding agent that reads, writes, searches, and runs commands.

Built for **[Mako 1 Flash](https://makolabs.ai)** and compatible with any OpenAI-compatible API, OpenRouter, OpenAI, Anthropic, or Ollama (fully local). No Electron. No telemetry. No subscription.

<p align="center">
  <img src="clif-pad-ide/www/117shots_so.png" alt="Mako Code Desktop IDE Screenshot 1" width="800" />
</p>

<p align="center">
  <img src="clif-pad-ide/www/30shots_so.png" alt="Mako Code Desktop IDE Screenshot 2" width="800" />
</p>

<p align="center">
  <img src="clif-pad-ide/www/900shots_so.png" alt="Mako Code Desktop IDE Screenshot 3" width="800" />
</p>

---

## Install

<table>
<tr>
<td width="50%" valign="top">

### Desktop IDE

Download from [Releases](https://github.com/makolabs-ai/mako-code/releases/latest) for macOS (`.dmg`), Windows (`.exe`), and Linux (`.deb`, `.AppImage`).

Built-in auto-updater checks for new versions on startup.

> **macOS "App can't be opened"?** Run `xattr -cr /Applications/ClifPad.app` then open normally.

</td>
<td width="50%" valign="top">

### Terminal Agent

```bash
cargo install clifcode
```

```bash
npm i -g clifcode
```

Run `clifcode` in any project. Built-in `/update` command handles self-updates.

</td>
</tr>
</table>

---

## Desktop IDE

A ~20MB native Rust IDE built with a Tauri 2 backend, SolidJS frontend, and Monaco editor.

- **Editor:** 70+ languages, IntelliSense, multi-cursor, minimap, and code folding powered by the same editor engine as VS Code.
- **Terminal:** Native PTY with multiple tabs, kill, clear, and one-click agent launch.
- **Git:** Branch, stage, commit, push/pull, per-file diff stats, and visual commit graph implemented in Rust.
- **AI Agent Sidebar:** Built-in coding agent with 9 tools (`read`, `write`, `edit`, `search`, `find`, `list`, `run_command`), streaming responses, inline tool call arguments, and automatic context compaction. Runs independently alongside your terminal tabs.
- **20 Themes:** Midnight, Graphite, Dawn, Arctic, Dusk, Cyberpunk, Ember, Forest, Solarized Dark, Monokai, Nord, Dracula, One Dark, Tokyo Night, Catppuccin, Rose Pine, Ayu Dark, Vesper, Poimandres, and Pale Fire.
- **Pre-Commit Security Scanner:** Detects hardcoded secrets, API keys, private keys, SQL injection, and unsafe `eval`/`exec` before every commit, with a full-repo scan from the status bar.
- **Shortcuts:** `` Ctrl+` `` toggle terminal, `` Ctrl+Shift+` `` new terminal, `Cmd+K` clear terminal, `Ctrl+B` sidebar, `Ctrl+S` save, `Ctrl+Shift+P` command palette.

### Footprint Comparison

| Editor | Binary Size | Idle RAM |
| :--- | :---: | :---: |
| **Mako Code (Desktop IDE)** | **~20MB** | **~80MB** |
| Zed | ~100MB | ~200MB |
| VS Code | ~350MB | ~400MB+ |
| Cursor | ~400MB | ~500MB+ |

---

## Terminal Agent

A fast, pure-Rust terminal coding agent that works with Mako 1 Flash or any LLM backend.

```text
  ◆ Model  mako/mako-1-flash    ◆ Mode  auto-edit
  ◆ Path   ~/projects/my-app

  ❯ refactor the auth module to use JWT tokens

    ▶ read  src/auth/mod.rs
    ▶ read  src/auth/session.rs
    ✎ edit  src/auth/mod.rs  +42 -18
    ▸ run   cargo test (23 tests passed)

  ✦ Mako Code  Refactored auth to JWT with token expiry and refresh.
  ∙ 2.1k tokens  ∙ ~$0.001
```

### Built-in Tools

| Tool | Description |
| :--- | :--- |
| `read_file` | Read files with line/byte offset support for large codebases |
| `write_file` | Create or overwrite files with inline diff preview |
| `edit_file` | Targeted string replacement with fuzzy fallback |
| `find_file` | Recursive filename search |
| `search` | Fast grep across 15+ file types |
| `list_files` | Directory tree inspection |
| `run_command` | Shell execution with safety timeout |
| `change_directory` | Switch active workspace directory |
| `submit` | Mark current task complete |

### Key Capabilities

1. **Automatic context compaction:** 3-tier context management keeps long multi-turn sessions running smoothly without hitting token walls.
2. **Self-updating binary:** Background version check on startup and `/update` to pull the latest release directly from GitHub.
3. **Session persistence:** Every conversation auto-saves and can be resumed by ID.
4. **3 autonomy modes:** `suggest` (confirm every write), `auto-edit` (apply + show diff), and `full-auto` (hands-off).
5. **Any LLM backend:** Mako Labs (`Mako 1 Flash`), OpenRouter, OpenAI, Anthropic, Ollama (fully local), or any OpenAI-compatible endpoint.
6. **Live cost tracking:** Per-turn token usage and cost estimates inline.
7. **Git safety:** Optional commit on completion and instant `/undo`.

### Slash Commands & CLI

```text
/new  /sessions  /resume  /cost  /clear  /quit
/cd   /add       /drop    /context
/mode /backend   /config  /update  /version
/status  /undo   /help
```

```bash
clifcode                                    # interactive mode
clifcode -p "explain this codebase"         # single prompt
clifcode --backend ollama                   # local models
clifcode --autonomy suggest                 # confirm every write
clifcode --resume                           # resume last session
clifcode -w /path/to/project                # set workspace
clifcode --version                          # show version
```

---

## Build

```bash
# Desktop IDE
cd clif-pad-ide
npm install && npm run tauri dev

# Terminal Agent
cd clif-code-tui
cargo run --release
```

### Architecture & Structure

```text
Desktop IDE:    Tauri 2 (Rust) -> IPC -> SolidJS + Monaco + xterm.js
Terminal Agent: Pure Rust binary -> streaming HTTP -> terminal UI
```

```text
mako-code/
├── clif-pad-ide/          Desktop IDE (Tauri 2 + SolidJS)
│   ├── src/               Frontend (components, stores, lib)
│   ├── src-tauri/src/     Rust backend (fs, git, pty, ai, agent)
│   └── www/               Static web assets & screenshots
├── clif-code-tui/         Terminal agent (pure Rust)
│   ├── src/               main, backend, tools, ui, session, config
│   └── npm/               npm distribution (6 platform binaries)
├── assets/                Brand marks and media
├── docs/                  Architecture and layout notes
└── .github/workflows/     CI/CD (semantic release, multi-platform builds)
```

---

## FAQ

**macOS "App can't be opened"?**
Run `xattr -cr /Applications/ClifPad.app` in Terminal to clear macOS download quarantine.

**Does it work offline?**
Yes. The Desktop IDE works completely offline without API keys (editor, terminal, and git), and the Terminal Agent runs fully local via Ollama.

**What models are supported?**
Any OpenAI-compatible API, including **Mako 1 Flash** (Mako Labs), OpenRouter, OpenAI, Anthropic, and local Ollama models.

---

## License

**FSL-1.1-ALv2:** Free to use, modify, and self-host. Cannot be used to build a competing commercial product. Converts automatically to Apache 2.0 after 2 years.

<p align="center">
  <sub>Built by <a href="https://makolabs.ai">Mako Labs</a> · <a href="https://github.com/DLhugly">James Lawrence</a></sub>
</p>
