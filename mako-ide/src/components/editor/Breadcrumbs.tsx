import { Component, For, Show, createMemo } from "solid-js";
import { activeFile, projectRoot, openDiff, openPreview } from "../../stores/fileStore";
import { changedFiles, isGitRepo } from "../../stores/gitStore";
import { setShowInlineAi, showPanel } from "../../stores/uiStore";
import { dispatchToAgent } from "../../stores/agentStore";

const Breadcrumbs: Component = () => {
  const file = () => activeFile();

  const segments = createMemo(() => {
    const f = file();
    if (!f) return [];
    if (f.isBrowser) return ["Built-in Browser"];
    const root = projectRoot();
    const rawPath = f.path.replace(/::(diff|preview)$/, "");
    const rel = root && rawPath.startsWith(root)
      ? rawPath.slice(root.length + 1)
      : rawPath;
    return rel.split(/[/\\]/).filter(Boolean);
  });

  const cleanPath = () => file()?.path.replace(/::(diff|preview)$/, "") || "";
  const isMarkdown = () => cleanPath().toLowerCase().endsWith(".md");
  const hasGitChange = createMemo(() => {
    const cp = cleanPath();
    const root = projectRoot();
    if (!cp || !root || !isGitRepo()) return false;
    const rel = cp.startsWith(root) ? cp.slice(root.length + 1) : cp;
    return changedFiles.some((c) => c.path === rel || c.path === cp);
  });

  return (
    <Show when={file()}>
      <div
        class="flex items-center justify-between gap-2 px-3 shrink-0 select-none"
        style={{
          height: "26px",
          background: "var(--bg-base)",
          "border-bottom": "1px solid var(--border-muted)",
          "font-size": "11px",
        }}
      >
        {/* Path segments */}
        <div class="flex items-center gap-1 min-w-0 overflow-hidden">
          <For each={segments()}>
            {(seg, idx) => {
              const isLast = () => idx() === segments().length - 1;
              return (
                <>
                  <Show when={idx() > 0}>
                    <span style={{ color: "var(--text-muted)", opacity: 0.45 }}>›</span>
                  </Show>
                  <span
                    class="truncate"
                    style={{
                      color: isLast() ? "var(--text-primary)" : "var(--text-muted)",
                      "font-weight": isLast() ? "500" : "400",
                      "font-family": isLast() ? "var(--font-mono)" : "inherit",
                    }}
                  >
                    {seg}
                  </span>
                </>
              );
            }}
          </For>
          <Show when={file()?.isDiff}>
            <span
              class="ml-1.5 px-1.5 py-0.2 rounded text-[10px] font-medium"
              style={{
                background: "color-mix(in srgb, var(--accent-yellow) 16%, transparent)",
                color: "var(--accent-yellow)",
              }}
            >
              Diff
            </span>
          </Show>
          <Show when={file()?.isPreview}>
            <span
              class="ml-1.5 px-1.5 py-0.2 rounded text-[10px] font-medium"
              style={{
                background: "color-mix(in srgb, var(--accent-blue) 16%, transparent)",
                color: "var(--accent-blue)",
              }}
            >
              Preview
            </span>
          </Show>
        </div>

        {/* Quick actions */}
        <Show when={!file()?.isBrowser}>
          <div class="flex items-center gap-1 shrink-0">
            <Show when={!file()?.isDiff && !file()?.isPreview}>
              <button
                class="flex items-center gap-1 px-1.5 py-0.5 rounded text-[10.5px] font-medium transition-colors"
                style={{
                  background: "color-mix(in srgb, var(--accent-primary) 12%, transparent)",
                  color: "var(--accent-primary)",
                  border: "1px solid color-mix(in srgb, var(--accent-primary) 28%, transparent)",
                  cursor: "pointer",
                }}
                onClick={() => setShowInlineAi(true)}
                title="Inline AI Edit (⌘K)"
              >
                <span>Inline AI</span>
                <span style={{ opacity: 0.75, "font-family": "var(--font-mono)" }}>⌘K</span>
              </button>
            </Show>

            <Show when={isMarkdown() && !file()?.isDiff}>
              <button
                class="px-1.5 py-0.5 rounded text-[10.5px] transition-colors"
                style={{
                  background: "transparent",
                  color: "var(--text-muted)",
                  border: "1px solid transparent",
                  cursor: "pointer",
                }}
                onMouseEnter={(e) => {
                  (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)";
                  (e.currentTarget as HTMLElement).style.color = "var(--text-primary)";
                }}
                onMouseLeave={(e) => {
                  (e.currentTarget as HTMLElement).style.background = "transparent";
                  (e.currentTarget as HTMLElement).style.color = "var(--text-muted)";
                }}
                onClick={() => openPreview(cleanPath())}
                title="Open Markdown Preview (⌘⇧V)"
              >
                Preview
              </button>
            </Show>

            <Show when={hasGitChange() && !file()?.isDiff && projectRoot()}>
              <button
                class="px-1.5 py-0.5 rounded text-[10.5px] transition-colors"
                style={{
                  background: "transparent",
                  color: "var(--accent-yellow)",
                  border: "1px solid transparent",
                  cursor: "pointer",
                }}
                onMouseEnter={(e) => {
                  (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)";
                }}
                onMouseLeave={(e) => {
                  (e.currentTarget as HTMLElement).style.background = "transparent";
                }}
                onClick={() => void openDiff(cleanPath(), projectRoot()!)}
                title="View git diff for this file"
              >
                Diff
              </button>
            </Show>

            <button
              class="px-1.5 py-0.5 rounded text-[10.5px] transition-colors"
              style={{
                background: "transparent",
                color: "var(--text-muted)",
                border: "1px solid transparent",
                cursor: "pointer",
              }}
              onMouseEnter={(e) => {
                (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)";
                (e.currentTarget as HTMLElement).style.color = "var(--text-primary)";
              }}
              onMouseLeave={(e) => {
                (e.currentTarget as HTMLElement).style.background = "transparent";
                (e.currentTarget as HTMLElement).style.color = "var(--text-muted)";
              }}
              onClick={() => {
                showPanel("agent");
                dispatchToAgent(
                  `Inspect \`${cleanPath()}\` and summarize its purpose, key symbols, and any improvements.`,
                  { activeFile: cleanPath(), files: [cleanPath()] },
                  false
                );
              }}
              title="Send file to Agent"
            >
              Ask Agent
            </button>
          </div>
        </Show>
      </div>
    </Show>
  );
};

export default Breadcrumbs;
