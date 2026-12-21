<div align="center">

<br />

<img src="assets/mako-logo.svg" alt="Mako Code" width="420" />

<br /><br />

<h3>A ~20MB native Rust code editor and terminal coding agent.</h3>

<p>Built by <a href="https://makolabs.ai"><strong>Mako Labs</strong></a> for <strong>Mako 1 Flash</strong>, OpenRouter, OpenAI, Anthropic, and local Ollama.<br />No Electron. No telemetry. No subscription.</p>

<p>
  <a href="https://github.com/makolabs-ai/mako-code/releases/latest"><img src="https://img.shields.io/github/v/release/makolabs-ai/mako-code?style=flat-square&color=1D4ED8&label=release" alt="Release"></a>
  <a href="https://github.com/makolabs-ai/mako-code/stargazers"><img src="https://img.shields.io/github/stars/makolabs-ai/mako-code?style=flat-square&color=111110" alt="Stars"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-FSL--1.1--ALv2-575652?style=flat-square" alt="License"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-575652?style=flat-square" alt="Platform">
</p>

<p>
  <a href="https://github.com/makolabs-ai/mako-code/releases/latest"><strong>Download Desktop IDE</strong></a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#why-mako-code">Why Mako Code</a> ·
  <a href="https://makolabs.ai">Mako Labs</a>
</p>

<br />

<img src="clif-pad-ide/www/117shots_so.png" alt="Mako Code Desktop IDE" width="880" />

</div>

> [!NOTE]
> **Formerly ClifCode:** ClifCode is now **Mako Code** by [Mako Labs](https://makolabs.ai). Old `clifcode` links and git remotes redirect here automatically. Current `clifcode` CLI packages remain active while the `makocode` rename ships in the next release.

---

## Quick Start

**Terminal Agent (macOS / Linux / Windows):**
```bash
npm i -g clifcode        # or: cargo install clifcode
clifcode                 # launch interactive agent in any repo
```

**Desktop IDE (~20MB native binary):**
Download the latest installer for macOS (`.dmg`), Windows (`.exe`), or Linux (`.deb`, `.AppImage`) from **[GitHub Releases](https://github.com/makolabs-ai/mako-code/releases/latest)**.

---

## Why Mako Code

Modern AI editors ship 400MB Electron bundles that burn half a gigabyte of RAM before you open a file. Mako Code is built in **Rust** from the ground up so your editor and coding agent launch instantly and stay out of your way.

| Editor | Binary Size | Idle RAM | Engine |
| :--- | :---: | :---: | :--- |
| **Mako Code** | **~20 MB** | **~80 MB** | **Rust + Tauri 2 + SolidJS** |
| Zed | ~100 MB | ~200 MB | Rust + GPUI |
| VS Code | ~350 MB | ~400 MB+ | Electron |
| Cursor | ~400 MB | ~500 MB+ | Electron |

---

## Two Interfaces, One Workflow

<table>
<tr>
<td width="50%" valign="top">

### Desktop IDE (`clif-pad-ide`)
- **Monaco Editor:** 70+ languages, IntelliSense, multi-cursor, and code folding.
- **Native PTY Terminal:** Multi-tab terminal running side by side with the agent.
- **Built-in Rust Git:** Stage, diff, commit, push/pull, and visual commit graph.
- **Agent Sidebar:** 9 live file/shell tools, inline diffs, and automatic context compaction.
- **Pre-Commit Security Scanner:** Catches leaked keys, tokens, and SQLi before you push.

</td>
<td width="50%" valign="top">

### Terminal Agent (`clif-code-tui`)
- **Pure Rust Binary:** Fast startup, streaming responses, zero runtime dependencies.
- **3 Autonomy Modes:** `suggest` (confirm writes), `auto-edit` (inline diff), and `full-auto`.
- **Works With Any Model:** Built for **Mako 1 Flash**, plus OpenRouter, OpenAI, Anthropic, and local Ollama.
- **Session Persistence:** Auto-saves every session with `/resume`, `/undo`, and live cost tracking.
- **3-Tier Context Compaction:** Handles long multi-file refactors without hitting context walls.

</td>
</tr>
</table>

<details open>
<summary><strong>More Screenshots</strong></summary>
<br />
<table>
<tr>
  <td width="50%"><img src="clif-pad-ide/www/30shots_so.png" alt="Mako Code Agent Sidebar" width="100%" /></td>
  <td width="50%"><img src="clif-pad-ide/www/900shots_so.png" alt="Mako Code Themes and Terminal" width="100%" /></td>
</tr>
</table>
</details>

---

## Terminal Preview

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

---

<details>
<summary><strong>CLI Flags, Slash Commands &amp; Built-in Tools</strong></summary>

#### CLI Usage
```bash
clifcode                                # interactive mode
clifcode -p "explain this codebase"     # one-shot prompt
clifcode --backend ollama               # local models
clifcode --autonomy suggest             # confirm every write
clifcode --resume                       # resume last session
clifcode -w /path/to/project            # set workspace
```

#### Slash Commands
```text
/new  /sessions  /resume  /cost  /clear  /quit
/cd   /add       /drop    /context
/mode /backend   /config  /update  /version
/status  /undo   /help
```

#### Agent Tools
`read_file` · `write_file` · `edit_file` · `find_file` · `search` · `list_files` · `run_command` · `change_directory` · `submit`

</details>

<details>
<summary><strong>Build From Source &amp; Architecture</strong></summary>

```bash
# Desktop IDE (Tauri 2 + SolidJS)
cd clif-pad-ide && npm install && npm run tauri dev

# Terminal Agent (Pure Rust)
cd clif-code-tui && cargo run --release
```

```text
mako-code/
├── clif-pad-ide/          Desktop IDE (Tauri 2 + SolidJS + Monaco)
├── clif-code-tui/         Terminal agent (pure Rust)
├── assets/                Brand marks and media
├── docs/                  Architecture and layout notes
└── .github/workflows/     CI/CD and multi-platform releases
```

</details>

<details>
<summary><strong>FAQ &amp; macOS Gatekeeper Note</strong></summary>

- **macOS says "App can't be opened"?** Run `xattr -cr /Applications/ClifPad.app` in Terminal to clear Apple's download quarantine flag.
- **Does it work offline?** Yes. The Desktop IDE works offline without API keys, and the Terminal Agent runs fully local via Ollama.
- **License:** **FSL-1.1-ALv2** (free to use, modify, and self-host; automatically converts to Apache 2.0 after 2 years).

</details>

<br />

<div align="center">
  <sub>Built by <a href="https://makolabs.ai">Mako Labs</a> · <a href="https://github.com/DLhugly">James Lawrence</a></sub>
</div>
