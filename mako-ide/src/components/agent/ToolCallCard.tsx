import { Component, Show, createSignal, createMemo, onMount, onCleanup, type Accessor } from "solid-js";
import { fontSize } from "../../stores/uiStore";
import { openFile, openDiff, projectRoot } from "../../stores/fileStore";
import { stopAgent } from "../../stores/agentStore";
import { openDebugForTool } from "../../stores/debugStore";
import { FileIcon } from "../ui/FileIcon";
import type { AgentMessage } from "../../types/agent";
import { CopyButton, DiffViewer, ArgumentsDisplay, renderWithFileLinks } from "./DiffViewer";

export interface PendingCommand {
  sessionId: string;
  command: string;
  toolCallId: string;
  prefix?: string;
  reason?: string;
  hardDenied?: boolean;
}

const ToolCallCard: Component<{
  message: AgentMessage;
  pendingCommand?: Accessor<PendingCommand | null>;
  onApprove?: (sessionId: string, approved: boolean, alwaysAllow?: boolean) => void;
}> = (props) => {
  const [expanded, setExpanded] = createSignal(false);
  const toolCall = () => props.message.toolCalls?.[0];

  const isPendingApproval = () => {
    const pending = props.pendingCommand?.();
    return pending && pending.toolCallId === props.message.toolCallId;
  };
  const statusColor = () => {
    switch (toolCall()?.status) {
      case "running": return "var(--accent-yellow)";
      case "done": return "var(--accent-green)";
      case "error": return "var(--accent-red)";
      default: return "var(--text-muted)";
    }
  };

  const toolSummary = () => {
    const tc = toolCall();
    if (!tc) return "";
    const args = tc.arguments;
    switch (props.message.toolName) {
      case "run_command": {
        const raw = ((args.command as string) || "").trim();
        // Visually strip redundant leading `cd "..." && ` so the actual action is visible first
        const stripped = raw.replace(/^cd\s+(?:"[^"]*"|'[^']*'|[^\s;&|]+)\s*&&\s*/, "");
        return stripped || raw;
      }
      case "read_file": {
        const p = (args.path as string) || "";
        // Show just the filename, not full path
        return p.split("/").pop() || p;
      }
      case "write_file": return (args.path as string || "").split("/").pop() || "";
      case "edit_file": return (args.path as string || "").split("/").pop() || "";
      case "search": return `"${args.query || ""}"${args.path ? ` in ${(args.path as string).split("/").pop()}` : ""}`;
      case "find_file": return (args.name as string) || "";
      case "find_symbol": {
        const name = (args.name as string) || "";
        const limit = typeof args.limit === "number" ? args.limit : null;
        return limit ? `${name} (top ${limit})` : name;
      }
      case "list_files": {
        const p = (args.path as string) || ".";
        return p.split("/").pop() || p;
      }
      case "todo_write": {
        const todos = Array.isArray(args.todos) ? args.todos.length : 0;
        return `${todos} task${todos === 1 ? "" : "s"}${args.merge ? " (merge)" : ""}`;
      }
      case "todo_read":
        return "current tasks";
      case "delegate_explore":
        return (args.question as string) || "exploring codebase";
      default: return "";
    }
  };

  // Unwrap structured tool JSON envelopes so chat never shows raw {"ok":true,"result":...}
  const parsedResult = createMemo(() => {
    const raw = toolCall()?.result;
    if (!raw) return { text: "", isError: false, errorCode: "" };
    try {
      const obj = JSON.parse(raw);
      if (obj && typeof obj === "object") {
        if (obj.ok === false) {
          return {
            text: String(obj.message ?? obj.error ?? raw),
            isError: true,
            errorCode: String(obj.error_code ?? "ERROR"),
          };
        }
        if ("result" in obj) {
          const val = obj.result;
          return {
            text: typeof val === "string" ? val : JSON.stringify(val, null, 2),
            isError: false,
            errorCode: "",
          };
        }
      }
    } catch {}
    return {
      text: raw,
      isError: raw.trim().startsWith("Error:"),
      errorCode: "",
    };
  });

  // Live ticking clock while command/tool is running
  const [nowTick, setNowTick] = createSignal(Date.now());
  onMount(() => {
    const timer = setInterval(() => {
      if (toolCall()?.status === "running") {
        setNowTick(Date.now());
      }
    }, 200);
    onCleanup(() => clearInterval(timer));
  });

  const elapsedLabel = () => {
    const tc = toolCall();
    if (!tc) return "";
    const ms =
      tc.status === "running" && tc.startedAt
        ? Math.max(0, nowTick() - tc.startedAt)
        : tc.durationMs;
    if (ms === undefined || ms < 0) return "";
    return ms < 1000 ? `${ms}ms` : `${(ms / 1000).toFixed(1)}s`;
  };

  // Result preview for the collapsed state — up to 2 clean tail lines while running
  const resultPreview = () => {
    const tc = toolCall();
    if (!tc) return "";
    if (tc.status === "running") {
      const live = (tc.liveOutput || "").trim();
      if (!live) return "Running… click to inspect command & live output";
      const lines = live.split("\n").map((l) => l.trimEnd()).filter((l) => l.trim().length > 0);
      const tailLines = lines.slice(-2).map((l) => (l.length > 130 ? l.slice(0, 127) + "…" : l));
      return tailLines.join("\n");
    }
    if (tc.status !== "done" && tc.status !== "error") return "";
    const parsed = parsedResult();
    const text = parsed.text.trim();
    if (!text || text === "Task complete") return "";
    if (parsed.isError) {
      const prefix = parsed.errorCode ? `${parsed.errorCode}: ` : "";
      const first = text.split("\n")[0] || text;
      return `${prefix}${first}`.slice(0, 130);
    }
    const firstLine = text.split("\n").find((l) => l.trim().length > 0) || "";
    if (firstLine.length > 130) return firstLine.slice(0, 127) + "…";
    return firstLine;
  };

  const compactHeaderPx = () => Math.max(10.5, fontSize() - 3.5);
  const compactBodyPx = () => Math.max(10, fontSize() - 4);

  return (
    <div
      class="rounded-md overflow-hidden my-0.5"
      style={{
        border: "1px solid var(--border-default)",
        background: "var(--bg-base)",
      }}
    >
      <button
        class="flex flex-col w-full px-2.5 py-1.5 text-left gap-0.5"
        style={{
          background: "transparent",
          border: "none",
          cursor: "pointer",
          color: "var(--text-secondary)",
          "font-size": `${compactHeaderPx()}px`,
          "font-family": "inherit",
        }}
        onClick={() => setExpanded(!expanded())}
      >
        {/* Row 1: status dot + chevron + tool name + key arg + spinner */}
        <div class="flex items-center gap-1.5 w-full">
          <span
            class="shrink-0 rounded-full"
            style={{ width: "5px", height: "5px", background: statusColor() }}
          />
          <svg
            width="10" height="10" viewBox="0 0 24 24" fill="none"
            stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"
            style={{ transform: expanded() ? "rotate(90deg)" : "rotate(0deg)", transition: "transform 0.15s", "flex-shrink": "0" }}
          >
            <polyline points="9 18 15 12 9 6" />
          </svg>
          <span class="font-mono font-medium shrink-0" style={{ color: "var(--accent-primary)" }}>
            {props.message.toolName}
          </span>
          <Show
            when={
              props.message.toolName === "read_file" ||
              props.message.toolName === "write_file" ||
              props.message.toolName === "edit_file" ||
              props.message.toolName === "find_file"
            }
          >
            <FileIcon name={toolSummary()} size={12} />
          </Show>
          <Show when={toolSummary()}>
            <span
              class="truncate font-mono flex-1"
              style={{
                color: props.message.toolName === "run_command" ? "var(--accent-yellow)" : "var(--text-muted)",
                "font-size": "0.95em",
              }}
              title={
                props.message.toolName === "run_command"
                  ? ((toolCall()?.arguments?.command as string) || toolSummary())
                  : toolSummary()
              }
            >
              {toolSummary()}
            </span>
          </Show>
          <Show
            when={
              (props.message.toolName === "read_file" ||
                props.message.toolName === "write_file" ||
                props.message.toolName === "edit_file") &&
              typeof toolCall()?.arguments?.path === "string"
            }
          >
            <span
              class="shrink-0 px-1.5 py-0.5 rounded text-[10px] font-medium transition-colors"
              style={{
                background: "var(--bg-hover)",
                color: "var(--accent-primary)",
                cursor: "pointer",
              }}
              onClick={(e) => {
                e.stopPropagation();
                const rawPath = toolCall()!.arguments.path as string;
                const root = projectRoot();
                const fullPath = root && !rawPath.startsWith("/") ? `${root}/${rawPath}` : rawPath;
                if (props.message.toolName === "edit_file" && root) {
                  void openDiff(fullPath, root);
                } else {
                  void openFile(fullPath);
                }
              }}
              title={props.message.toolName === "edit_file" ? "Open diff in editor" : "Open file in editor"}
            >
              {props.message.toolName === "edit_file" ? "Diff" : "Open"}
            </span>
          </Show>
          <Show when={elapsedLabel()}>
            <span class="shrink-0 font-mono text-[10px]" style={{ color: "var(--text-muted)" }}>
              {elapsedLabel()}
            </span>
          </Show>
          <Show when={toolCall()?.status === "running"}>
            <span
              class="shrink-0 px-1.5 py-0.5 rounded text-[10px] font-medium transition-colors"
              style={{
                background: "color-mix(in srgb, var(--accent-red) 14%, transparent)",
                color: "var(--accent-red)",
                cursor: "pointer",
              }}
              onClick={(e) => {
                e.stopPropagation();
                stopAgent();
              }}
              title="Stop running command"
            >
              Stop
            </span>
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="animate-spin shrink-0">
              <path d="M21 12a9 9 0 1 1-6.219-8.56" />
            </svg>
          </Show>
        </div>

        {/* Row 2: clean unwrapped preview (up to 2 tail lines while running) */}
        <Show when={!expanded() && resultPreview()}>
          <div
            style={{
              "padding-left": "16px",
              "font-size": `${compactBodyPx()}px`,
              "line-height": "1.35",
              "font-family": "var(--font-mono, monospace)",
              color: parsedResult().isError ? "var(--accent-red)" : "var(--text-muted)",
              opacity: parsedResult().isError ? "0.95" : "0.8",
              "white-space": "pre-wrap",
              "overflow": "hidden",
              "text-overflow": "ellipsis",
            }}
          >
            {resultPreview()}
          </div>
        </Show>
      </button>

      {/* Inline approval buttons + guardrail reason for run_command */}
      <Show when={isPendingApproval()}>
        <div style={{ "border-top": "1px solid var(--border-muted)" }}>
          <Show when={props.pendingCommand?.()?.reason}>
            <div
              class="flex items-center gap-1.5 px-3 pt-2 pb-0.5 text-[11px]"
              style={{
                color: props.pendingCommand?.()?.hardDenied
                  ? "var(--accent-red)"
                  : "var(--accent-yellow)",
              }}
            >
              <svg
                width="12"
                height="12"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2.2"
                stroke-linecap="round"
                stroke-linejoin="round"
                class="shrink-0"
              >
                <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
              </svg>
              <span class="font-medium leading-tight">{props.pendingCommand?.()?.reason}</span>
            </div>
          </Show>
          <div class="flex items-center gap-2 px-3 py-2">
            <button
              class="flex-1 rounded-md py-1.5 text-xs font-semibold transition-colors"
              style={{
                background: "var(--accent-primary)",
                color: "var(--accent-text)",
                border: "none",
                cursor: "pointer",
              }}
              onClick={(e) => {
                e.stopPropagation();
                const pending = props.pendingCommand?.();
                if (pending) props.onApprove?.(pending.sessionId, true, false);
              }}
            >
              Allow Once
            </button>
            <Show when={!props.pendingCommand?.()?.hardDenied}>
              <button
                class="flex-1 rounded-md py-1.5 px-2 text-xs font-semibold transition-colors truncate"
                style={{
                  background: "color-mix(in srgb, var(--accent-green) 14%, transparent)",
                  color: "var(--accent-green)",
                  border: "1px solid color-mix(in srgb, var(--accent-green) 30%, transparent)",
                  cursor: "pointer",
                }}
                title={
                  props.pendingCommand?.()?.prefix
                    ? `Always allow "${props.pendingCommand?.()?.prefix}" commands in this chat`
                    : "Always allow this command prefix in this chat"
                }
                onClick={(e) => {
                  e.stopPropagation();
                  const pending = props.pendingCommand?.();
                  if (pending) props.onApprove?.(pending.sessionId, true, true);
                }}
              >
                {props.pendingCommand?.()?.prefix
                  ? `Always (${props.pendingCommand?.()?.prefix})`
                  : "Always Allow"}
              </button>
            </Show>
            <button
              class="flex-1 rounded-md py-1.5 text-xs font-semibold transition-colors"
              style={{
                background: "color-mix(in srgb, var(--accent-red) 12%, transparent)",
                color: "var(--accent-red)",
                border: "1px solid color-mix(in srgb, var(--accent-red) 25%, transparent)",
                cursor: "pointer",
              }}
              onClick={(e) => {
                e.stopPropagation();
                const pending = props.pendingCommand?.();
                if (pending) props.onApprove?.(pending.sessionId, false, false);
              }}
            >
              Block
            </button>
          </div>
        </div>
      </Show>

      <Show when={expanded()}>
        <div
          class="px-2.5 pb-2"
          style={{
            "border-top": "1px solid var(--border-muted)",
            "font-size": `${compactBodyPx()}px`,
            "line-height": "1.38",
            "font-family": "var(--font-mono, monospace)",
          }}
        >
          <Show when={toolCall()?.arguments}>
            <div class="py-1.5 group" style={{ color: "var(--text-secondary)", position: "relative" }}>
              {/* Render arguments as clean key-value pairs */}
              <ArgumentsDisplay args={toolCall()!.arguments ?? {}} toolName={props.message.toolName ?? ""} />
              <CopyButton text={props.message.toolName === "run_command" && typeof toolCall()!.arguments?.command === "string" ? (toolCall()!.arguments.command as string) : JSON.stringify(toolCall()!.arguments ?? {}, null, 2)} />
            </div>
          </Show>
          {/* Live in-progress output while command/tool is running */}
          <Show when={toolCall()?.status === "running"}>
            <div
              class="py-1.5 mt-1"
              style={{
                "border-top": "1px solid var(--border-muted)",
                "max-height": "280px",
                "overflow-y": "auto",
              }}
            >
              <div class="flex items-center justify-between mb-1">
                <span class="text-[9.5px] uppercase tracking-wider font-semibold" style={{ color: "var(--accent-yellow)" }}>
                  Live Output {elapsedLabel() ? `· ${elapsedLabel()}` : ""}
                </span>
                <button
                  class="text-[9.5px] underline"
                  style={{ background: "none", border: "none", color: "var(--accent-primary)", cursor: "pointer" }}
                  onClick={() => openDebugForTool(toolCall()?.id)}
                >
                  Open in Debug →
                </button>
              </div>
              <pre
                class="whitespace-pre-wrap break-words m-0 px-2 py-1.5 rounded"
                style={{
                  color: "var(--text-primary)",
                  background: "var(--bg-surface)",
                  border: "1px solid var(--border-muted)",
                  "line-height": "1.38",
                }}
              >
                {toolCall()?.liveOutput || "Running… waiting for stdout/stderr"}
              </pre>
            </div>
          </Show>

          <Show when={toolCall()?.result}>
            <div
              class="py-1.5 mt-1 group"
              style={{
                color: parsedResult().isError ? "var(--accent-red)" : "var(--text-secondary)",
                "border-top": "1px solid var(--border-muted)",
                "max-height": "320px",
                "overflow-y": "auto",
                position: "relative",
              }}
            >
              <div class="flex items-center justify-end mb-1">
                <button
                  class="text-[10px] underline"
                  style={{ background: "none", border: "none", color: "var(--accent-primary)", cursor: "pointer" }}
                  onClick={() => openDebugForTool(toolCall()?.id)}
                >
                  View raw in Debug →
                </button>
              </div>
              {/* Feature #15: Show coloured diff for edit_file results */}
              <Show
                when={props.message.toolName === "edit_file" && (() => {
                  try { return JSON.parse(toolCall()!.result ?? "{}").diff_preview; } catch { return null; }
                })()}
                fallback={
                  <pre class="whitespace-pre-wrap break-all" style={{ margin: "0", "padding-right": "28px" }}>
                    {/* Feature #3: render file paths as clickable links */}
                    {renderWithFileLinks(parsedResult().text, fontSize)}
                  </pre>
                }
              >
                {(_) => {
                  let diffStr = "";
                  try { diffStr = JSON.parse(toolCall()!.result ?? "{}").diff_preview ?? ""; } catch {}
                  return <DiffViewer diff={diffStr} />;
                }}
              </Show>
              <CopyButton text={parsedResult().text} />
            </div>
          </Show>
        </div>
      </Show>
    </div>
  );
};


export { ToolCallCard };
