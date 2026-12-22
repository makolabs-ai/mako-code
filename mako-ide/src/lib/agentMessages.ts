import type { AgentMessage } from "../types/agent";

/**
 * Wire-format message sent to the Tauri `agent_chat` command. Mirrors the
 * Rust `super::ai::ChatMessage` struct, which itself mirrors the OpenAI
 * Chat Completions message schema. The backend forwards these straight
 * to OpenAI / OpenRouter / Ollama so the field names must match exactly.
 */
export type BackendMessage = {
  role: "user" | "assistant" | "tool";
  content: string;
  images?: string[];
  tool_calls?: Array<{
    id: string;
    type: "function";
    function: { name: string; arguments: string };
  }>;
  tool_call_id?: string;
  name?: string;
};

/**
 * Rebuild the OpenAI-format message list from the IDE's flat AgentMessage
 * stream. The frontend stores tool calls and tool results as separate rows
 * for rendering, but the API requires them grouped under the assistant turn
 * that emitted them:
 *
 *   user
 *   assistant { content?, tool_calls: [tc1, tc2] }
 *   tool      { tool_call_id: tc1.id, content: result1 }
 *   tool      { tool_call_id: tc2.id, content: result2 }
 *   assistant { content: "follow-up text" }
 *
 * Algorithm: walk the array, accumulate the current assistant turn's text
 * and tool calls + their results, flush as a contiguous block whenever we
 * hit a turn boundary (user message, or another assistant text once tool
 * calls already buffered).
 *
 * System rows (compaction cards, error pills, raw `role: "system"` notices)
 * are intentionally dropped — they are UI bookkeeping, not part of the
 * conversation seen by the model.
 */
export function buildBackendMessages(messages: AgentMessage[]): BackendMessage[] {
  const out: BackendMessage[] = [];
  let startIndex = 0;

  // If a compaction card persisted the exact post-compaction wire snapshot
  // (`compacted_messages`: `<context_summary>` + optional ack + verbatim tail),
  // seed `out` from the latest snapshot and replay only messages AFTER that card.
  // This keeps the wire prefix byte-identical across user turns (preserving KV
  // prefix caching) and prevents re-compacting from message #1 on every turn.
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i];
    if (m.role === "system" && m.systemKind === "compaction") {
      const snap = m.systemData?.compacted_messages;
      if (Array.isArray(snap) && snap.length > 0) {
        for (const raw of snap as Array<Record<string, unknown>>) {
          const role = raw.role;
          if (role !== "user" && role !== "assistant" && role !== "tool") continue;
          const content =
            typeof raw.content === "string"
              ? raw.content
              : raw.content === null || raw.content === undefined
              ? ""
              : JSON.stringify(raw.content);
          const entry: BackendMessage = { role, content };
          if (role === "tool" && typeof raw.tool_call_id === "string") {
            entry.tool_call_id = raw.tool_call_id;
          }
          if (typeof raw.name === "string" && raw.name) {
            entry.name = raw.name;
          }
          if (role === "assistant" && Array.isArray(raw.tool_calls) && raw.tool_calls.length > 0) {
            entry.tool_calls = raw.tool_calls as BackendMessage["tool_calls"];
          }
          out.push(entry);
        }
        startIndex = i + 1;
        break;
      }
    }
  }

  let pendingText = "";
  let pendingCalls: Array<{ id: string; name: string; argsJson: string }> = [];
  let pendingResults: Array<{ id: string; content: string }> = [];

  function flushAssistantTurn() {
    if (pendingCalls.length === 0 && pendingText.length === 0) return;
    if (pendingCalls.length > 0) {
      out.push({
        role: "assistant",
        content: pendingText,
        tool_calls: pendingCalls.map((c) => ({
          id: c.id,
          type: "function",
          function: { name: c.name, arguments: c.argsJson },
        })),
      });
      const resolvedIds = new Set<string>();
      for (const r of pendingResults) {
        resolvedIds.add(r.id);
        out.push({ role: "tool", tool_call_id: r.id, content: r.content });
      }
      // Synthesize a closed tool result for any tool_call interrupted mid-flight
      // (e.g. via Stop or Queue "Send Now") so strict providers never reject
      // the next turn with HTTP 400 due to an unanswered tool_call_id.
      for (const c of pendingCalls) {
        if (!resolvedIds.has(c.id)) {
          out.push({
            role: "tool",
            tool_call_id: c.id,
            content: "[Interrupted by user]",
          });
        }
      }
    } else {
      out.push({ role: "assistant", content: pendingText });
    }
    pendingText = "";
    pendingCalls = [];
    pendingResults = [];
  }

  for (let idx = startIndex; idx < messages.length; idx++) {
    const m = messages[idx];
    if (m.role === "user") {
      flushAssistantTurn();
      out.push({
        role: "user",
        content: m.content,
        images: m.images,
      });
      continue;
    }

    if (m.role === "assistant") {
      // A new assistant text after we've already buffered tool calls is the
      // start of a fresh turn — flush the previous one first.
      if (pendingCalls.length > 0) flushAssistantTurn();
      pendingText += m.content || "";
      continue;
    }

    if (m.role === "tool_call") {
      const tc = m.toolCalls?.[0];
      // Skip placeholder rows (no real id yet — the backend only emitted
      // `agent_tool_start` and the call hasn't streamed its id/args).
      if (!tc || !tc.id || !tc.name) continue;
      // Prefer the raw argument string captured straight from the model
      // so we round-trip byte-exact; fall back to a fresh stringify only
      // for legacy entries that pre-date `argsRaw` being on ToolCall.
      const argsJson =
        typeof tc.argsRaw === "string"
          ? tc.argsRaw
          : JSON.stringify(tc.arguments ?? {});
      pendingCalls.push({
        id: tc.id,
        name: tc.name,
        argsJson,
      });
      continue;
    }

    if (m.role === "tool_result") {
      if (!m.toolCallId) continue;
      pendingResults.push({ id: m.toolCallId, content: m.content || "" });
      continue;
    }

    // Anything else (system / compaction cards / errors) is UI-only, skip.
  }

  flushAssistantTurn();
  return out;
}
