import { Component, Show, createSignal, For } from "solid-js";
import { marked } from "marked";
import { fontSize } from "../../stores/uiStore";
import { openFile, projectRoot } from "../../stores/fileStore";

const CopyButton: Component<{ text: string }> = (props) => {
  const [copied, setCopied] = createSignal(false);

  const handleCopy = async (e: MouseEvent) => {
    e.stopPropagation();
    try {
      await navigator.clipboard.writeText(props.text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {}
  };

  return (
    <button
      class="flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity"
      style={{
        position: "absolute",
        top: "6px",
        right: "6px",
        width: "26px",
        height: "26px",
        "border-radius": "6px",
        border: "none",
        background: "color-mix(in srgb, var(--bg-base) 80%, transparent)",
        "backdrop-filter": "blur(8px)",
        color: copied() ? "var(--accent-green)" : "var(--text-muted)",
        cursor: "pointer",
      }}
      onMouseEnter={(e) => { if (!copied()) (e.currentTarget as HTMLElement).style.color = "var(--text-primary)"; }}
      onMouseLeave={(e) => { if (!copied()) (e.currentTarget as HTMLElement).style.color = "var(--text-muted)"; }}
      onClick={handleCopy}
      title={copied() ? "Copied!" : "Copy message"}
    >
      <Show when={copied()} fallback={
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <rect x="9" y="9" width="13" height="13" rx="2" ry="2" />
          <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
        </svg>
      }>
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <polyline points="20 6 9 17 4 12" />
        </svg>
      </Show>
    </button>
  );
};

marked.setOptions({ async: false, breaks: true, gfm: true });

// ── Feature #15: Diff Viewer ──────────────────────────────────────────────────
// Parses unified diff format and renders +/- lines with colour highlighting.
const DiffViewer: Component<{ diff: string }> = (props) => {
  const lines = () => props.diff.split("\n");
  return (
    <div
      style={{
        "font-family": "var(--font-mono, monospace)",
        "font-size": "0.8em",
        "border-radius": "6px",
        overflow: "hidden",
        border: "1px solid var(--border-muted)",
        "margin-top": "6px",
      }}
    >
      <For each={lines()}>
        {(line) => {
          const isAdd = line.startsWith("+") && !line.startsWith("+++");
          const isDel = line.startsWith("-") && !line.startsWith("---");
          const isHunk = line.startsWith("@@");
          return (
            <div
              style={{
                padding: "1px 8px",
                background: isAdd
                  ? "color-mix(in srgb, var(--accent-green) 15%, transparent)"
                  : isDel
                  ? "color-mix(in srgb, var(--accent-red) 15%, transparent)"
                  : isHunk
                  ? "color-mix(in srgb, var(--accent-blue) 10%, transparent)"
                  : "transparent",
                color: isAdd
                  ? "var(--accent-green)"
                  : isDel
                  ? "var(--accent-red)"
                  : isHunk
                  ? "var(--accent-blue)"
                  : "var(--text-muted)",
                "white-space": "pre",
                "word-break": "break-all",
              }}
            >
              {line || " "}
            </div>
          );
        }}
      </For>
    </div>
  );
};

// ── Clean Arguments Display ────────────────────────────────────────────────
// Renders tool arguments as clean key-value pairs instead of raw JSON.
const ArgumentsDisplay: Component<{ args: Record<string, unknown>; toolName: string }> = (props) => {
  // Format a value based on its type
  const formatValue = (val: unknown): string => {
    if (typeof val === "string") return val;
    if (typeof val === "number" || typeof val === "boolean") return String(val);
    return JSON.stringify(val);
  };

  // Get icon for common argument types
  const getArgIcon = (key: string): string => {
    if (key === "command") return "▶";
    if (key === "path") return "📄";
    if (key === "query") return "🔍";
    if (key === "old_string" || key === "new_string") return "✏️";
    if (key === "content") return "📝";
    if (key === "todos") return "☑";
    if (key === "merge") return "🔀";
    return "•";
  };

  return (
    <div style={{ display: "flex", "flex-direction": "column", gap: "4px", "padding-right": "24px" }}>
      <For each={Object.entries(props.args)}>
        {([key, value]) => {
          const displayValue = formatValue(value);
          const isCommand = key === "command";
          const isLong = displayValue.length > 120;
          const truncatedValue = isLong ? displayValue.slice(0, 117) + "…" : displayValue;
          const isMultiline = typeof value === "string" && value.includes("\n");

          // Render `command` in full inside a compact terminal block so long scripts are never cut off at 97 chars
          if (isCommand) {
            return (
              <div style={{ display: "flex", "flex-direction": "column", gap: "3px" }}>
                <div style={{ display: "flex", "align-items": "center", gap: "5px" }}>
                  <span style={{ color: "var(--accent-yellow)", "font-size": "0.85em" }}>$</span>
                  <span style={{ color: "var(--text-muted)", "font-weight": "600", "font-size": "0.9em", "text-transform": "uppercase", "letter-spacing": "0.04em" }}>
                    command
                  </span>
                </div>
                <pre
                  style={{
                    margin: "0",
                    padding: "6px 8px",
                    background: "var(--bg-surface)",
                    "border-radius": "5px",
                    border: "1px solid var(--border-muted)",
                    color: "var(--accent-yellow)",
                    "white-space": "pre-wrap",
                    "word-break": "break-word",
                    "max-height": "180px",
                    overflow: "auto",
                    "line-height": "1.38",
                  }}
                >
                  {displayValue}
                </pre>
              </div>
            );
          }

          return (
            <div style={{ display: "flex", "flex-direction": "column", gap: "2px" }}>
              <div style={{ display: "flex", "align-items": "flex-start", gap: "6px" }}>
                <span style={{ color: "var(--text-muted)", "font-size": "0.85em" }}>
                  {getArgIcon(key)}
                </span>
                <span style={{ color: "var(--accent-blue)", "font-weight": "500" }}>
                  {key}:
                </span>
                <span
                  style={{
                    color: "var(--text-primary)",
                    "word-break": "break-word",
                    "white-space": isMultiline ? "pre-wrap" : "normal",
                  }}
                  title={isLong ? displayValue : undefined}
                >
                  {truncatedValue}
                </span>
              </div>
              <Show when={isLong && (key === "old_string" || key === "new_string" || key === "content")}>
                <div
                  style={{
                    "margin-left": "18px",
                    padding: "5px 7px",
                    background: "var(--bg-surface)",
                    "border-radius": "4px",
                    border: "1px solid var(--border-muted)",
                    "white-space": "pre-wrap",
                    "word-break": "break-word",
                    "max-height": "140px",
                    overflow: "auto",
                    "line-height": "1.38",
                  }}
                >
                  {displayValue}
                </div>
              </Show>
            </div>
          );
        }}
      </For>
    </div>
  );
};

// ── Feature #3: Clickable File Links ─────────────────────────────────────────
// Detects `path:line` or bare file path patterns in tool result text and
// renders them as clickable spans that open the file in the editor.
const FILE_LINK_RE = /([^\s"'`]+\.[a-zA-Z0-9]+)(?::(\d+))?/g;

function renderWithFileLinks(text: string, fs: typeof fontSize) {
  const parts: (string | { path: string; line?: number; raw: string })[] = [];
  let last = 0;
  let match: RegExpExecArray | null;
  FILE_LINK_RE.lastIndex = 0;

  while ((match = FILE_LINK_RE.exec(text)) !== null) {
    const [raw, path, lineStr] = match;
    // Only linkify if it looks like a real file path (has a / or starts with src/etc.)
    const looksLikePath = path.includes("/") || path.startsWith("src") || path.startsWith("lib");
    if (!looksLikePath) continue;
    if (match.index > last) parts.push(text.slice(last, match.index));
    parts.push({ path, line: lineStr ? parseInt(lineStr, 10) : undefined, raw });
    last = match.index + raw.length;
  }
  if (last < text.length) parts.push(text.slice(last));

  return parts.map((p) => {
    if (typeof p === "string") return p;
    return (
      <span
        style={{
          color: "var(--accent-primary)",
          cursor: "pointer",
          "text-decoration": "underline",
          "text-underline-offset": "2px",
        }}
        onClick={() => openFile(p.path)}
        title={`Open ${p.path}${p.line ? `:${p.line}` : ""}`}
      >
        {p.raw}
      </span>
    );
  });
}


export { CopyButton, DiffViewer, ArgumentsDisplay, renderWithFileLinks };
