import { createSignal } from "solid-js";
import { createStore, produce } from "solid-js/store";
import { setSidebarTab, showPanel } from "./uiStore";

export type DebugEventKind = "command" | "tool" | "error" | "llm" | "ui";
export type DebugEventStatus = "running" | "ok" | "error";

export interface DebugEvent {
  id: string;
  toolCallId?: string;
  timestamp: number;
  kind: DebugEventKind;
  name: string;
  summary: string;
  status: DebugEventStatus;
  args?: Record<string, unknown>;
  output: string;
  startedAt: number;
  durationMs?: number;
}

const MAX_DEBUG_EVENTS = 400;
const MAX_OUTPUT_CHARS = 32_000;

const [debugEvents, setDebugEvents] = createStore<DebugEvent[]>([]);
const [focusedDebugId, setFocusedDebugId] = createSignal<string | null>(null);

let counter = 0;

function nextId(): string {
  return `dbg_${Date.now()}_${++counter}`;
}

export function logDebugToolStart(
  toolCallId: string,
  name: string,
  args: Record<string, unknown>
): void {
  const now = Date.now();
  const kind: DebugEventKind = name === "run_command" ? "command" : "tool";
  const summary =
    name === "run_command"
      ? String(args.command ?? "")
      : String(args.path ?? args.query ?? args.name ?? args.question ?? "");

  setDebugEvents(
    produce((list) => {
      list.unshift({
        id: nextId(),
        toolCallId,
        timestamp: now,
        kind,
        name,
        summary,
        status: "running",
        args,
        output: "",
        startedAt: now,
      });
      if (list.length > MAX_DEBUG_EVENTS) {
        list.length = MAX_DEBUG_EVENTS;
      }
    })
  );
}

export function appendDebugToolOutput(toolCallId: string, chunk: string): void {
  if (!chunk) return;
  setDebugEvents(
    produce((list) => {
      const item = list.find((e) => e.toolCallId === toolCallId);
      if (!item) return;
      const next = item.output ? `${item.output}\n${chunk}` : chunk;
      item.output =
        next.length > MAX_OUTPUT_CHARS
          ? next.slice(next.length - MAX_OUTPUT_CHARS)
          : next;
      item.durationMs = Date.now() - item.startedAt;
    })
  );
}

export function finishDebugTool(toolCallId: string, rawResult: string): void {
  let ok = true;
  try {
    const parsed = JSON.parse(rawResult);
    if (parsed && typeof parsed === "object" && parsed.ok === false) {
      ok = false;
    }
  } catch {
    if (rawResult.trim().startsWith("Error:")) ok = false;
  }

  setDebugEvents(
    produce((list) => {
      const item = list.find((e) => e.toolCallId === toolCallId);
      if (!item) return;
      item.status = ok ? "ok" : "error";
      item.durationMs = Date.now() - item.startedAt;
      item.output =
        rawResult.length > MAX_OUTPUT_CHARS
          ? rawResult.slice(0, MAX_OUTPUT_CHARS) + "\n… (truncated)"
          : rawResult;
    })
  );
}

export function logDebugEntry(
  kind: DebugEventKind,
  name: string,
  summary: string,
  output = "",
  status: DebugEventStatus = kind === "error" ? "error" : "ok"
): void {
  const now = Date.now();
  setDebugEvents(
    produce((list) => {
      list.unshift({
        id: nextId(),
        timestamp: now,
        kind,
        name,
        summary,
        status,
        output,
        startedAt: now,
        durationMs: 0,
      });
      if (list.length > MAX_DEBUG_EVENTS) {
        list.length = MAX_DEBUG_EVENTS;
      }
    })
  );
}

export function clearDebugEvents(): void {
  setDebugEvents([]);
  setFocusedDebugId(null);
}

export function openDebugForTool(toolCallId?: string): void {
  showPanel("files");
  setSidebarTab("debug");
  if (toolCallId) {
    const found = debugEvents.find((e) => e.toolCallId === toolCallId);
    if (found) setFocusedDebugId(found.id);
  }
}

export { debugEvents, focusedDebugId, setFocusedDebugId };
