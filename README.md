<div align="center">

<br />

<img src="assets/mako-logo.svg" alt="Mako Code" width="400" />

<br /><br />

<p><strong>~20MB native Rust code editor and terminal coding agent by <a href="https://github.com/makolabs-ai">Mako Labs</a>.</strong><br />Built for Mako 1 Flash, OpenRouter, OpenAI, Anthropic, New-API, and local Ollama. No Electron. No telemetry.</p>

<p>
  <a href="https://github.com/makolabs-ai/mako-code/releases/latest"><img src="https://img.shields.io/github/v/release/makolabs-ai/mako-code?style=flat-square&color=1D4ED8&label=release" alt="Release"></a>
  <a href="https://github.com/makolabs-ai/mako-code/stargazers"><img src="https://img.shields.io/github/stars/makolabs-ai/mako-code?style=flat-square&color=111110" alt="Stars"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-FSL--1.1--ALv2-575652?style=flat-square" alt="License"></a>
</p>

</div>

> **Formerly ClifCode:** Old `clifcode` links and git remotes redirect here automatically. Current `clifcode` CLI packages stay active until the `makocode` rename ships.

---

### Install

```bash
npm i -g clifcode        # or: cargo install clifcode
clifcode                 # launch terminal agent in any repo
```

Desktop IDE (`.dmg`, `.exe`, `.deb`, `.AppImage`): **[Download Latest Release](https://github.com/makolabs-ai/mako-code/releases/latest)**

---

### Footprint

| Editor | Binary | Idle RAM | Stack |
| :--- | :---: | :---: | :--- |
| **Mako Code** | **~20 MB** | **~80 MB** | **Rust + Tauri 2 + SolidJS** |
| Zed | ~100 MB | ~200 MB | Rust + GPUI |
| VS Code | ~350 MB | ~400 MB+ | Electron |
| Cursor | ~400 MB | ~500 MB+ | Electron |

---

### What's Inside

- **`mako-core/` (Shared Rust Core):** Unified guardrails, macOS Seatbelt sandbox, cache-friendly epoch compaction, audit log, and shared HTTP/2 keep-alive connection pool powering both IDE and CLI.
- **`mako-ide/` (Desktop IDE):** Monaco editor (70+ languages + built-in LSP), native PTY terminal, built-in Rust git + diff graph, image/HEIC/PDF previews, voice input, and an autonomous agent sidebar (`Semi-Auto` guarded sandbox or `Ask Each`).
- **`mako-cli/` (Terminal Agent):** Pure Rust binary sharing `mako-core` guardrails, repo symbol index, parallel read-only tool calls, session resume, and epoch context compaction.

<details>
<summary><strong>CLI Usage, Build &amp; FAQ</strong></summary>

```bash
# Terminal agent flags
clifcode -p "refactor auth to JWT"      # one-shot prompt
clifcode --backend ollama               # local models
clifcode --autonomy suggest             # confirm writes
clifcode --resume                       # resume last session

# Build from source
cd mako-ide && npm install && npm run tauri dev
cd mako-cli && cargo run --release
```

- **macOS Gatekeeper:** Run `xattr -cr /Applications/ClifPad.app` if macOS blocks the unsigned binary.
- **License:** FSL-1.1-ALv2 (free to use, modify, and self-host; converts to Apache 2.0 after 2 years).

</details>

<br />

<div align="center">
  <sub><a href="https://github.com/makolabs-ai">Mako Labs</a></sub>
</div>
