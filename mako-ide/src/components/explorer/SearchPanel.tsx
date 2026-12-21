import { Component, For, Show, createSignal, createMemo } from "solid-js";
import { projectRoot, openFileAtLine } from "../../stores/fileStore";
import { searchFiles } from "../../lib/tauri";

interface SearchMatch {
  file: string;
  line: number;
  content: string;
  match_start: number;
  match_end: number;
}

const SearchPanel: Component = () => {
  const [query, setQuery] = createSignal("");
  const [filePattern, setFilePattern] = createSignal("");
  const [results, setResults] = createSignal<SearchMatch[]>([]);
  const [searching, setSearching] = createSignal(false);
  const [hasSearched, setHasSearched] = createSignal(false);
  const [collapsedFiles, setCollapsedFiles] = createSignal<Set<string>>(new Set());

  let debounceTimer: ReturnType<typeof setTimeout> | undefined;

  async function runSearch(q: string, pat: string) {
    const root = projectRoot();
    const trimmed = q.trim();
    if (!root || trimmed.length < 2) {
      setResults([]);
      setHasSearched(false);
      return;
    }
    setSearching(true);
    try {
      const hits = await searchFiles(root, trimmed, pat.trim() || undefined);
      setResults(hits);
      setHasSearched(true);
    } catch (e) {
      console.error("Workspace search failed:", e);
      setResults([]);
    } finally {
      setSearching(false);
    }
  }

  function scheduleSearch(q: string, pat: string) {
    if (debounceTimer) clearTimeout(debounceTimer);
    debounceTimer = setTimeout(() => void runSearch(q, pat), 220);
  }

  const grouped = createMemo(() => {
    const root = projectRoot() || "";
    const map = new Map<string, { relPath: string; fullPath: string; matches: SearchMatch[] }>();
    for (const hit of results()) {
      const rel = root && hit.file.startsWith(root) ? hit.file.slice(root.length + 1) : hit.file;
      let group = map.get(hit.file);
      if (!group) {
        group = { relPath: rel, fullPath: hit.file, matches: [] };
        map.set(hit.file, group);
      }
      group.matches.push(hit);
    }
    return Array.from(map.values());
  });

  function toggleFileCollapse(path: string) {
    setCollapsedFiles((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  }

  function renderHighlightedLine(hit: SearchMatch) {
    const text = hit.content;
    const start = Math.max(0, Math.min(hit.match_start, text.length));
    const end = Math.max(start, Math.min(hit.match_end, text.length));
    const trimLead = text.length - text.trimStart().length;
    const adjStart = Math.max(0, start - trimLead);
    const adjEnd = Math.max(adjStart, end - trimLead);
    const visible = text.trimStart();
    return (
      <>
        <span>{visible.slice(0, adjStart)}</span>
        <mark
          style={{
            background: "color-mix(in srgb, var(--accent-yellow) 30%, transparent)",
            color: "var(--accent-yellow)",
            "border-radius": "2px",
            padding: "0 1px",
          }}
        >
          {visible.slice(adjStart, adjEnd)}
        </mark>
        <span>{visible.slice(adjEnd)}</span>
      </>
    );
  }

  return (
    <div class="flex flex-col h-full overflow-hidden">
      <Show
        when={projectRoot()}
        fallback={
          <div class="flex flex-col items-center justify-center h-full p-4 text-center gap-2">
            <p class="text-xs" style={{ color: "var(--text-muted)" }}>
              Open a folder to search across files
            </p>
          </div>
        }
      >
        {/* Search inputs */}
        <div class="shrink-0 p-2 flex flex-col gap-1.5" style={{ "border-bottom": "1px solid var(--border-muted)" }}>
          <div
            class="flex items-center gap-1.5 rounded-md px-2 py-1"
            style={{ background: "var(--bg-base)", border: "1px solid var(--border-default)" }}
          >
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="var(--text-muted)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
              <circle cx="11" cy="11" r="8" /><line x1="21" y1="21" x2="16.65" y2="16.65" />
            </svg>
            <input
              type="text"
              class="flex-1 min-w-0 bg-transparent outline-none text-xs"
              style={{ color: "var(--text-primary)", border: "none" }}
              placeholder="Search in files..."
              value={query()}
              onInput={(e) => {
                const v = e.currentTarget.value;
                setQuery(v);
                scheduleSearch(v, filePattern());
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") void runSearch(query(), filePattern());
              }}
            />
            <Show when={searching()}>
              <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="var(--accent-primary)" stroke-width="2.5" class="animate-spin shrink-0">
                <path d="M21 12a9 9 0 1 1-6.219-8.56" />
              </svg>
            </Show>
            <Show when={query() && !searching()}>
              <button
                class="shrink-0 flex items-center justify-center"
                style={{ color: "var(--text-muted)", background: "transparent", border: "none", cursor: "pointer" }}
                onClick={() => {
                  setQuery("");
                  setResults([]);
                  setHasSearched(false);
                }}
                title="Clear search"
              >
                ×
              </button>
            </Show>
          </div>

          <input
            type="text"
            class="w-full rounded-md px-2 py-1 outline-none text-[11px]"
            style={{
              background: "var(--bg-base)",
              color: "var(--text-secondary)",
              border: "1px solid var(--border-muted)",
              "font-family": "var(--font-mono)",
            }}
            placeholder="Files filter (e.g. *.tsx, *.rs)"
            value={filePattern()}
            onInput={(e) => {
              const p = e.currentTarget.value;
              setFilePattern(p);
              scheduleSearch(query(), p);
            }}
          />

          <Show when={hasSearched()}>
            <div class="flex items-center justify-between px-0.5 text-[10.5px]" style={{ color: "var(--text-muted)" }}>
              <span>
                {results().length} match{results().length === 1 ? "" : "es"} in {grouped().length} file{grouped().length === 1 ? "" : "s"}
              </span>
              <Show when={results().length >= 500}>
                <span style={{ color: "var(--accent-yellow)" }}>capped at 500</span>
              </Show>
            </div>
          </Show>
        </div>

        {/* Results list */}
        <div class="flex-1 min-h-0 overflow-y-auto py-1">
          <Show
            when={grouped().length > 0}
            fallback={
              <div class="flex flex-col items-center justify-center py-10 px-4 text-center">
                <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                  {hasSearched()
                    ? "No matches found"
                    : "Type at least 2 characters to search"}
                </p>
              </div>
            }
          >
            <For each={grouped()}>
              {(group) => {
                const collapsed = () => collapsedFiles().has(group.fullPath);
                const fileName = group.relPath.split(/[/\\]/).pop() || group.relPath;
                const dirPart = group.relPath.includes("/")
                  ? group.relPath.slice(0, group.relPath.lastIndexOf("/"))
                  : "";
                return (
                  <div class="mb-1">
                    <button
                      class="w-full flex items-center gap-1.5 px-2.5 py-1 text-left transition-colors"
                      style={{
                        background: "transparent",
                        border: "none",
                        cursor: "pointer",
                        color: "var(--text-primary)",
                      }}
                      onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                      onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "transparent"; }}
                      onClick={() => toggleFileCollapse(group.fullPath)}
                    >
                      <span style={{ color: "var(--text-muted)", "font-size": "10px", transform: collapsed() ? "rotate(0deg)" : "rotate(90deg)", transition: "transform 0.12s" }}>
                        ▸
                      </span>
                      <span class="text-xs font-medium truncate">{fileName}</span>
                      <Show when={dirPart}>
                        <span class="text-[10px] truncate flex-1" style={{ color: "var(--text-muted)" }}>
                          {dirPart}
                        </span>
                      </Show>
                      <span
                        class="ml-auto shrink-0 px-1.5 rounded-full text-[10px]"
                        style={{ background: "var(--bg-hover)", color: "var(--text-muted)" }}
                      >
                        {group.matches.length}
                      </span>
                    </button>

                    <Show when={!collapsed()}>
                      <For each={group.matches}>
                        {(hit) => (
                          <button
                            class="w-full flex items-baseline gap-2 pl-6 pr-2.5 py-1 text-left transition-colors"
                            style={{
                              background: "transparent",
                              border: "none",
                              cursor: "pointer",
                              "font-family": "var(--font-mono)",
                              "font-size": "11px",
                            }}
                            onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                            onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "transparent"; }}
                            onClick={() => void openFileAtLine(hit.file, hit.line, hit.match_start + 1)}
                          >
                            <span class="shrink-0 text-[10px]" style={{ color: "var(--text-muted)", "min-width": "26px" }}>
                              {hit.line}
                            </span>
                            <span class="truncate" style={{ color: "var(--text-secondary)" }}>
                              {renderHighlightedLine(hit)}
                            </span>
                          </button>
                        )}
                      </For>
                    </Show>
                  </div>
                );
              }}
            </For>
          </Show>
        </div>
      </Show>
    </div>
  );
};

export default SearchPanel;
