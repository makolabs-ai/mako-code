import { Component, For, Show, createSignal, createMemo, createEffect, onMount, onCleanup } from "solid-js";
import { t } from "../../lib/i18n";
import {
  showCommandPalette, setShowCommandPalette, commandPaletteMode, setCommandPaletteMode,
  type PaletteMode, THEMES, theme, applyTheme,
} from "../../stores/uiStore";
import { fileTree, openFiles, openFile, openFileAtLine, projectRoot } from "../../stores/fileStore";
import { findSymbol, rankedSearch, type SymbolHit, type SearchHit } from "../../stores/indexStore";
import { searchFiles } from "../../lib/tauri";
import type { Theme } from "../../stores/uiStore";
import { flattenFiles, fuzzyScore, MODE_TABS, type PaletteItem } from "./paletteSearch";
import { buildCommandCatalog } from "./paletteCommands";

interface CommandPaletteProps {
  onOpenFolder: () => void;
  onCloneRepo: () => void;
  onShowAbout: () => void;
}


const CommandPalette: Component<CommandPaletteProps> = (props) => {
  let inputRef: HTMLInputElement | undefined;
  let listRef: HTMLDivElement | undefined;

  const [query, setQuery] = createSignal("");
  const [selectedIdx, setSelectedIdx] = createSignal(0);
  const [symbolHits, setSymbolHits] = createSignal<SymbolHit[]>([]);
  const [codeHits, setCodeHits] = createSignal<SearchHit[]>([]);
  const [loadingAsync, setLoadingAsync] = createSignal(false);

  const effectiveMode = createMemo<PaletteMode>(() => {
    const q = query().trimStart();
    if (q.startsWith(">")) return "commands";
    if (q.startsWith("@")) return "symbols";
    if (q.startsWith("#")) return "search";
    return commandPaletteMode();
  });

  const cleanQuery = createMemo(() => {
    const q = query().trimStart();
    if (q.startsWith(">") || q.startsWith("@") || q.startsWith("#")) {
      return q.slice(1).trim();
    }
    return q.trim();
  });

  function close() {
    setShowCommandPalette(false);
    setQuery("");
    setSymbolHits([]);
    setCodeHits([]);
  }

  // Focus input whenever opened
  createEffect(() => {
    if (showCommandPalette()) {
      setSelectedIdx(0);
      setQuery(commandPaletteMode() === "commands" ? ">" : "");
      setTimeout(() => {
        inputRef?.focus();
        if (inputRef && inputRef.value.startsWith(">")) {
          inputRef.setSelectionRange(1, 1);
        }
      }, 10);
    }
  });

  // Global Esc handler while open
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && showCommandPalette()) {
        e.preventDefault();
        e.stopPropagation();
        close();
      }
    };
    document.addEventListener("keydown", onKey, true);
    onCleanup(() => document.removeEventListener("keydown", onKey, true));
  });

  // Async query for symbols / code search
  let asyncTimer: ReturnType<typeof setTimeout> | undefined;
  createEffect(() => {
    const mode = effectiveMode();
    const q = cleanQuery();
    const root = projectRoot();

    if (asyncTimer) clearTimeout(asyncTimer);
    if (!showCommandPalette() || !root || !q || q.length < 2) {
      setSymbolHits([]);
      setCodeHits([]);
      setLoadingAsync(false);
      return;
    }

    if (mode !== "symbols" && mode !== "search") {
      setLoadingAsync(false);
      return;
    }

    setLoadingAsync(true);
    asyncTimer = setTimeout(async () => {
      try {
        if (mode === "symbols") {
          const hits = await findSymbol(q, 25);
          setSymbolHits(hits);
        } else if (mode === "search") {
          let hits = await rankedSearch(q, 25);
          if (hits.length === 0) {
            const raw = await searchFiles(root, q).catch(() => []);
            const byFile = new Map<string, Array<[number, string]>>();
            for (const r of raw.slice(0, 40)) {
              if (!byFile.has(r.file)) byFile.set(r.file, []);
              byFile.get(r.file)!.push([r.line, r.content]);
            }
            hits = Array.from(byFile.entries()).map(([file, line_matches]) => ({
              file,
              score: line_matches.length,
              line_matches,
              recency_boost: 0,
            }));
          }
          setCodeHits(hits);
        }
      } finally {
        setLoadingAsync(false);
      }
    }, 140);
  });

  const commandCatalog = createMemo<Omit<PaletteItem, "score">[]>(() =>
    buildCommandCatalog({ onOpenFolder: props.onOpenFolder, onCloneRepo: props.onCloneRepo, onShowAbout: props.onShowAbout, close })
  );

  const results = createMemo<PaletteItem[]>(() => {
    const mode = effectiveMode();
    const q = cleanQuery();
    const root = projectRoot() || "";

    if (mode === "symbols") {
      return symbolHits().map((hit) => {
        const rel = root && hit.symbol.file.startsWith(root)
          ? hit.symbol.file.slice(root.length + 1)
          : hit.symbol.file;
        return {
          id: `sym:${hit.symbol.file}:${hit.symbol.line}:${hit.symbol.name}`,
          title: hit.symbol.name,
          subtitle: `${rel}:${hit.symbol.line}`,
          badge: hit.symbol.kind,
          kind: "symbol",
          score: hit.score,
          action: () => {
            close();
            void openFileAtLine(hit.symbol.file, hit.symbol.line);
          },
        };
      });
    }

    if (mode === "search") {
      const items: PaletteItem[] = [];
      for (const hit of codeHits()) {
        const rel = root && hit.file.startsWith(root)
          ? hit.file.slice(root.length + 1)
          : hit.file;
        for (const [lineNum, lineText] of hit.line_matches.slice(0, 4)) {
          items.push({
            id: `search:${hit.file}:${lineNum}`,
            title: lineText.trim() || "(match)",
            subtitle: `${rel}:${lineNum}`,
            badge: `L${lineNum}`,
            kind: "search",
            score: hit.score,
            action: () => {
              close();
              void openFileAtLine(hit.file, lineNum);
            },
          });
        }
      }
      return items;
    }

    const items: PaletteItem[] = [];

    // Files (open files + tree files)
    if (mode === "all" || mode === "files") {
      const seen = new Set<string>();
      for (const ofile of openFiles) {
        if (ofile.isBrowser) continue;
        seen.add(ofile.path);
        const rel = root && ofile.path.startsWith(root) ? ofile.path.slice(root.length + 1) : ofile.path;
        const s = Math.max(fuzzyScore(ofile.name, q), fuzzyScore(rel, q));
        if (!q || s > 0) {
          items.push({
            id: `open:${ofile.path}`,
            title: ofile.name,
            subtitle: rel,
            badge: "Open",
            kind: "file",
            score: s + 15,
            action: () => {
              close();
              void openFile(ofile.path);
            },
          });
        }
      }

      for (const entry of flattenFiles(fileTree())) {
        if (seen.has(entry.path)) continue;
        const rel = root && entry.path.startsWith(root) ? entry.path.slice(root.length + 1) : entry.path;
        const s = Math.max(fuzzyScore(entry.name, q), fuzzyScore(rel, q));
        if (!q || s > 0) {
          items.push({
            id: `file:${entry.path}`,
            title: entry.name,
            subtitle: rel,
            kind: "file",
            score: s,
            action: () => {
              close();
              void openFile(entry.path);
            },
          });
        }
      }
    }

    // Commands
    if (mode === "all" || mode === "commands") {
      for (const cmd of commandCatalog()) {
        const s = Math.max(
          fuzzyScore(cmd.title, q),
          cmd.subtitle ? fuzzyScore(cmd.subtitle, q) * 0.7 : 0,
        );
        if (!q || s > 0) {
          items.push({
            ...cmd,
            score: mode === "commands" ? s + 20 : s - (cmd.kind === "theme" && !q ? 30 : 0),
          });
        }
      }
    }

    items.sort((a, b) => b.score - a.score);
    return items.slice(0, 60);
  });

  // Reset selection when results shrink
  createEffect(() => {
    const len = results().length;
    if (selectedIdx() >= len) {
      setSelectedIdx(Math.max(0, len - 1));
    }
  });

  // Scroll selected row into view
  createEffect(() => {
    const idx = selectedIdx();
    if (!listRef) return;
    const row = listRef.querySelector(`[data-palette-idx="${idx}"]`) as HTMLElement | null;
    row?.scrollIntoView({ block: "nearest" });
  });

  function switchMode(m: PaletteMode) {
    setCommandPaletteMode(m);
    const cur = cleanQuery();
    if (m === "commands") setQuery(`>${cur}`);
    else if (m === "symbols") setQuery(`@${cur}`);
    else if (m === "search") setQuery(`#${cur}`);
    else setQuery(cur);
    setSelectedIdx(0);
    inputRef?.focus();
  }

  function handleKeyDown(e: KeyboardEvent) {
    const list = results();
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (list.length > 0) setSelectedIdx((i) => (i + 1) % list.length);
      return;
    }
    if (e.key === "ArrowUp") {
      e.preventDefault();
      if (list.length > 0) setSelectedIdx((i) => (i - 1 + list.length) % list.length);
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      const item = list[selectedIdx()];
      if (item) void item.action();
      return;
    }
    if (e.key === "Tab") {
      e.preventDefault();
      const idx = MODE_TABS.findIndex((t) => t.id === effectiveMode());
      const next = MODE_TABS[(idx + (e.shiftKey ? -1 : 1) + MODE_TABS.length) % MODE_TABS.length];
      switchMode(next.id);
    }
  }

  return (
    <Show when={showCommandPalette()}>
      <div
        class="fixed inset-0 z-[950] flex items-start justify-center pt-[11vh] px-4"
        style={{
          background: "rgba(0, 0, 0, 0.48)",
          "backdrop-filter": "blur(6px)",
          "-webkit-backdrop-filter": "blur(6px)",
        }}
        onClick={(e) => {
          if (e.target === e.currentTarget) close();
        }}
      >
        <div
          class="w-full max-w-[640px] rounded-xl overflow-hidden flex flex-col animate-modal-in"
          style={{
            background: "var(--bg-overlay)",
            border: "1px solid var(--border-default)",
            "box-shadow": "0 24px 64px rgba(0, 0, 0, 0.48)",
            "max-height": "72vh",
          }}
        >
          {/* Mode pills + Input */}
          <div
            class="flex flex-col gap-2 px-3.5 pt-3 pb-2.5"
            style={{ "border-bottom": "1px solid var(--border-muted)" }}
          >
            <div class="flex items-center gap-1.5">
              <For each={MODE_TABS}>
                {(tab) => {
                  const active = () => effectiveMode() === tab.id;
                  return (
                    <button
                      class="px-2 py-0.5 rounded-md text-[11px] font-medium transition-colors"
                      style={{
                        background: active()
                          ? "color-mix(in srgb, var(--accent-primary) 18%, transparent)"
                          : "transparent",
                        color: active() ? "var(--accent-primary)" : "var(--text-muted)",
                        border: active()
                          ? "1px solid color-mix(in srgb, var(--accent-primary) 35%, transparent)"
                          : "1px solid transparent",
                        cursor: "pointer",
                      }}
                      onClick={() => switchMode(tab.id)}
                    >
                      {tab.prefix ? `${tab.prefix} ` : ""}{tab.label}
                    </button>
                  );
                }}
              </For>
              <span class="ml-auto text-[10px]" style={{ color: "var(--text-muted)", opacity: 0.7 }}>
                Tab to switch
              </span>
            </div>

            <div class="flex items-center gap-2.5">
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="var(--accent-primary)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
                <circle cx="11" cy="11" r="8" />
                <line x1="21" y1="21" x2="16.65" y2="16.65" />
              </svg>
              <input
                ref={inputRef}
                type="text"
                class="flex-1 bg-transparent outline-none text-sm"
                style={{ color: "var(--text-primary)", border: "none", "font-family": "var(--font-sans)" }}
                placeholder={
                  effectiveMode() === "commands"
                    ? "Type a command or theme..."
                    : effectiveMode() === "symbols"
                    ? "Search functions, structs, classes in workspace..."
                    : effectiveMode() === "search"
                    ? "Search code lines across workspace..."
                    : "Search files, or type > commands, @ symbols, # code..."
                }
                value={query()}
                onInput={(e) => {
                  setQuery(e.currentTarget.value);
                  setSelectedIdx(0);
                }}
                onKeyDown={handleKeyDown}
              />
              <Show when={loadingAsync()}>
                <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="var(--accent-primary)" stroke-width="2.5" class="animate-spin shrink-0">
                  <path d="M21 12a9 9 0 1 1-6.219-8.56" />
                </svg>
              </Show>
            </div>
          </div>

          {/* Results */}
          <div ref={listRef} class="flex-1 overflow-y-auto p-1.5" style={{ "min-height": "120px" }}>
            <Show
              when={results().length > 0}
              fallback={
                <div class="flex flex-col items-center justify-center py-10 gap-1.5 text-center">
                  <span class="text-xs font-medium" style={{ color: "var(--text-secondary)" }}>
                    {loadingAsync()
                      ? "Searching workspace..."
                      : (effectiveMode() === "symbols" || effectiveMode() === "search") && cleanQuery().length < 2
                      ? "Type at least 2 characters to search"
                      : "No matching results"}
                  </span>
                  <span class="text-[11px]" style={{ color: "var(--text-muted)" }}>
                    Try {">"} for commands, @ for symbols, or # for code search
                  </span>
                </div>
              }
            >
              <For each={results()}>
                {(item, idx) => {
                  const isSel = () => selectedIdx() === idx();
                  return (
                    <button
                      data-palette-idx={idx()}
                      class="w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-left transition-colors"
                      style={{
                        background: isSel()
                          ? "color-mix(in srgb, var(--accent-primary) 16%, transparent)"
                          : "transparent",
                        border: "none",
                        cursor: "pointer",
                      }}
                      onMouseEnter={() => setSelectedIdx(idx())}
                      onClick={() => void item.action()}
                    >
                      {/* Kind indicator / theme swatch */}
                      <Show
                        when={item.swatch}
                        fallback={
                          <span
                            class="shrink-0 flex items-center justify-center rounded"
                            style={{
                              width: "20px",
                              height: "20px",
                              background: "var(--bg-hover)",
                              color: item.kind === "command"
                                ? "var(--accent-primary)"
                                : item.kind === "symbol"
                                ? "var(--accent-purple)"
                                : item.kind === "search"
                                ? "var(--accent-yellow)"
                                : "var(--text-secondary)",
                              "font-size": "10px",
                              "font-family": "var(--font-mono)",
                              "font-weight": "700",
                            }}
                          >
                            {item.kind === "command" ? ">" : item.kind === "symbol" ? "@" : item.kind === "search" ? "#" : "F"}
                          </span>
                        }
                      >
                        <span
                          class="shrink-0 rounded-full"
                          style={{
                            width: "14px",
                            height: "14px",
                            background: item.swatch,
                            border: "1px solid rgba(255,255,255,0.2)",
                            margin: "0 3px",
                          }}
                        />
                      </Show>

                      <div class="flex-1 min-w-0 flex flex-col">
                        <span
                          class="truncate text-xs font-medium"
                          style={{ color: isSel() ? "var(--text-primary)" : "var(--text-primary)" }}
                        >
                          {item.title}
                        </span>
                        <Show when={item.subtitle}>
                          <span
                            class="truncate text-[11px]"
                            style={{ color: "var(--text-muted)", "font-family": item.kind === "file" || item.kind === "symbol" || item.kind === "search" ? "var(--font-mono)" : "inherit" }}
                          >
                            {item.subtitle}
                          </span>
                        </Show>
                      </div>

                      <Show when={item.badge}>
                        <span
                          class="shrink-0 px-1.5 py-0.5 rounded text-[10px] font-medium"
                          style={{
                            background: item.badge === "Active"
                              ? "color-mix(in srgb, var(--accent-green) 16%, transparent)"
                              : "var(--bg-hover)",
                            color: item.badge === "Active" ? "var(--accent-green)" : "var(--text-muted)",
                          }}
                        >
                          {item.badge}
                        </span>
                      </Show>

                      <Show when={item.shortcut}>
                        <span class="kbd-pill shrink-0">{item.shortcut}</span>
                      </Show>
                    </button>
                  );
                }}
              </For>
            </Show>
          </div>

          {/* Footer legend */}
          <div
            class="flex items-center justify-between px-3.5 py-1.5 text-[10px]"
            style={{
              background: "var(--bg-surface)",
              "border-top": "1px solid var(--border-muted)",
              color: "var(--text-muted)",
            }}
          >
            <div class="flex items-center gap-3">
              <span><span class="kbd-pill">↑↓</span> navigate</span>
              <span><span class="kbd-pill">↵</span> open</span>
              <span><span class="kbd-pill">Tab</span> mode</span>
            </div>
            <span><span class="kbd-pill">Esc</span> close</span>
          </div>
        </div>
      </div>
    </Show>
  );
};

export default CommandPalette;
