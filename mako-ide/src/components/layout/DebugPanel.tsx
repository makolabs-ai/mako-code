import { Component, For, Show, createSignal, createMemo, onCleanup, onMount } from "solid-js";
import {
  debugEvents,
  clearDebugEvents,
  focusedDebugId,
  setFocusedDebugId,
  type DebugEvent,
  type DebugEventKind,
} from "../../stores/debugStore";

type FilterKind = "all" | DebugEventKind;

function formatTime(ts: number): string {
  const d = new Date(ts);
  return d.toLocaleTimeString([], { hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

function formatDuration(ms?: number): string {
  if (ms === undefined || ms < 0) return "";
  if (ms < 1000) return `${ms}ms`;
  return `${(ms / 1000).toFixed(1)}s`;
}

const DebugPanel: Component = () => {
  const [filter, setFilter] = createSignal<FilterKind>("all");
  const [query, setQuery] = createSignal("");
  const [expandedIds, setExpandedIds] = createSignal<Record<string, boolean>>({});
  const [copiedAll, setCopiedAll] = createSignal(false);
  const [nowTick, setNowTick] = createSignal(Date.now());

  onMount(() => {
    const timer = setInterval(() => setNowTick(Date.now()), 250);
    onCleanup(() => clearInterval(timer));
  });

  const filtered = createMemo(() => {
    const f = filter();
    const q = query().trim().toLowerCase();
    return debugEvents.filter((e) => {
      if (f !== "all" && e.kind !== f) return false;
      if (!q) return true;
      return (
        e.name.toLowerCase().includes(q) ||
        e.summary.toLowerCase().includes(q) ||
        e.output.toLowerCase().includes(q)
      );
    });
  });

  const runningCount = createMemo(() => debugEvents.filter((e) => e.status === "running").length);
  const errorCount = createMemo(() => debugEvents.filter((e) => e.status === "error").length);

  function isExpanded(ev: DebugEvent): boolean {
    if (focusedDebugId() === ev.id) return true;
    return !!expandedIds()[ev.id];
  }

  function toggleExpand(id: string) {
    if (focusedDebugId() === id) setFocusedDebugId(null);
    setExpandedIds((prev) => ({ ...prev, [id]: !prev[id] }));
  }

  async function handleCopyAll() {
    try {
      await navigator.clipboard.writeText(JSON.stringify(filtered(), null, 2));
      setCopiedAll(true);
      setTimeout(() => setCopiedAll(false), 1500);
    } catch {}
  }

  const statusColor = (status: DebugEvent["status"]) => {
    if (status === "running") return "var(--accent-yellow)";
    if (status === "error") return "var(--accent-red)";
    return "var(--accent-green)";
  };

  return (
    <div class="flex flex-col flex-1 min-h-0" style={{ background: "var(--bg-base)" }}>
      {/* Filter + Action bar */}
      <div
        class="shrink-0 px-2 py-1.5 flex flex-col gap-1.5"
        style={{ "border-bottom": "1px solid var(--border-muted)" }}
      >
        <div class="flex items-center gap-1 flex-wrap">
          {(["all", "command", "tool", "error"] as FilterKind[]).map((k) => (
            <button
              class="px-1.5 py-0.5 rounded text-[10px] font-medium transition-colors"
              style={{
                background: filter() === k ? "var(--accent-primary)" : "var(--bg-surface)",
                color: filter() === k ? "var(--accent-text, #fff)" : "var(--text-secondary)",
                border: "1px solid var(--border-muted)",
                cursor: "pointer",
              }}
              onClick={() => setFilter(k)}
            >
              {k === "all"
                ? `All (${debugEvents.length})`
                : k === "command"
                  ? "Commands"
                  : k === "tool"
                    ? "Tools"
                    : `Errors (${errorCount()})`}
            </button>
          ))}
          <div class="flex-1" />
          <button
            class="px-1.5 py-0.5 rounded text-[10px] transition-colors"
            style={{
              background: "var(--bg-surface)",
              color: copiedAll() ? "var(--accent-green)" : "var(--text-muted)",
              border: "1px solid var(--border-muted)",
              cursor: "pointer",
            }}
            onClick={handleCopyAll}
            title="Copy filtered logs as JSON"
          >
            {copiedAll() ? "Copied" : "Copy"}
          </button>
          <button
            class="px-1.5 py-0.5 rounded text-[10px] transition-colors"
            style={{
              background: "var(--bg-surface)",
              color: "var(--text-muted)",
              border: "1px solid var(--border-muted)",
              cursor: "pointer",
            }}
            onClick={clearDebugEvents}
            title="Clear debug log"
          >
            Clear
          </button>
        </div>

        <input
          type="text"
          class="w-full px-2 py-1 rounded text-[11px] outline-none"
          style={{
            background: "var(--bg-surface)",
            color: "var(--text-primary)",
            border: "1px solid var(--border-muted)",
            "font-family": "var(--font-mono, monospace)",
          }}
          placeholder="Filter tool, command, or output..."
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
        />
      </div>

      {/* Live running banner */}
      <Show when={runningCount() > 0}>
        <div
          class="shrink-0 px-2.5 py-1 flex items-center gap-2 text-[10px] font-mono"
          style={{
            background: "color-mix(in srgb, var(--accent-yellow) 12%, transparent)",
            color: "var(--accent-yellow)",
            "border-bottom": "1px solid var(--border-muted)",
          }}
        >
          <span class="rounded-full animate-pulse" style={{ width: "6px", height: "6px", background: "var(--accent-yellow)" }} />
          <span>{runningCount()} running right now — click any row to inspect live output</span>
        </div>
      </Show>

      {/* Event list */}
      <div class="flex-1 min-h-0 overflow-y-auto p-1.5 flex flex-col gap-1">
        <Show
          when={filtered().length > 0}
          fallback={
            <div class="flex flex-col items-center justify-center h-full px-4 text-center gap-1.5">
              <span class="text-xs font-medium" style={{ color: "var(--text-secondary)" }}>
                No agent logs yet
              </span>
              <span class="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Tool calls, commands, timings, and errors will stream here live.
              </span>
            </div>
          }
        >
          <For each={filtered()}>
            {(ev) => {
              const elapsed = () =>
                ev.status === "running"
                  ? Math.max(0, nowTick() - ev.startedAt)
                  : ev.durationMs;
              return (
                <div
                  class="rounded-md overflow-hidden"
                  style={{
                    border:
                      focusedDebugId() === ev.id
                        ? "1px solid var(--accent-primary)"
                        : "1px solid var(--border-muted)",
                    background: "var(--bg-surface)",
                  }}
                >
                  <button
                    class="w-full px-2 py-1.5 flex items-center gap-1.5 text-left font-mono text-[10.5px]"
                    style={{
                      background: "transparent",
                      border: "none",
                      cursor: "pointer",
                      color: "var(--text-primary)",
                    }}
                    onClick={() => toggleExpand(ev.id)}
                  >
                    <span
                      class={`shrink-0 rounded-full ${ev.status === "running" ? "animate-pulse" : ""}`}
                      style={{ width: "6px", height: "6px", background: statusColor(ev.status) }}
                    />
                    <span class="shrink-0" style={{ color: "var(--text-muted)", "font-size": "9.5px" }}>
                      {formatTime(ev.timestamp)}
                    </span>
                    <span class="shrink-0 font-semibold" style={{ color: "var(--accent-primary)" }}>
                      {ev.name}
                    </span>
                    <span class="truncate flex-1" style={{ color: "var(--text-secondary)" }} title={ev.summary}>
                      {ev.summary}
                    </span>
                    <span class="shrink-0" style={{ color: "var(--text-muted)", "font-size": "9.5px" }}>
                      {formatDuration(elapsed())}
                    </span>
                  </button>

                  <Show when={isExpanded(ev)}>
                    <div
                      class="px-2 pb-2 pt-1.5 flex flex-col gap-1.5 font-mono text-[10px]"
                      style={{ "border-top": "1px solid var(--border-muted)", background: "var(--bg-base)" }}
                    >
                      <Show when={ev.args && Object.keys(ev.args).length > 0}>
                        <div>
                          <div class="uppercase tracking-wider mb-0.5" style={{ color: "var(--text-muted)", "font-size": "9px" }}>
                            Args
                          </div>
                          <pre
                            class="m-0 p-1.5 rounded overflow-x-auto whitespace-pre-wrap break-all"
                            style={{ background: "var(--bg-surface)", color: "var(--text-secondary)" }}
                          >
                            {JSON.stringify(ev.args, null, 2)}
                          </pre>
                        </div>
                      </Show>
                      <div>
                        <div class="uppercase tracking-wider mb-0.5" style={{ color: "var(--text-muted)", "font-size": "9px" }}>
                          {ev.status === "running" ? "Live Output" : "Raw Output"}
                        </div>
                        <pre
                          class="m-0 p-1.5 rounded overflow-y-auto whitespace-pre-wrap break-all selectable-text"
                          style={{
                            background: "var(--bg-surface)",
                            color: ev.status === "error" ? "var(--accent-red)" : "var(--text-secondary)",
                            "max-height": "220px",
                          }}
                        >
                          {ev.output || (ev.status === "running" ? "Waiting for output..." : "(empty)")}
                        </pre>
                      </div>
                    </div>
                  </Show>
                </div>
              );
            }}
          </For>
        </Show>
      </div>
    </div>
  );
};

export default DebugPanel;
