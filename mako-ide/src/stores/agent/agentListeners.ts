import { produce } from "solid-js/store";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { invoke } from "@tauri-apps/api/core";
import type { AgentContext, AgentMessage, ToolCall } from "../../types/agent";
import { settings } from "../settingsStore";
import { projectRoot } from "../fileStore";
import { buildBackendMessages } from "../../lib/agentMessages";
import {
  logDebugToolStart,
  appendDebugToolOutput,
  finishDebugTool,
  logDebugEntry,
} from "../debugStore";
import {
  agentMessages, setAgentMessages,
  setAgentStreaming, setAgentSessionId, setAgentError,
  setAgentTokens, setAgentStatus, agentThinking, setAgentThinking,
  agentTurnStartedAt, setAgentTurnStartedAt, activeAgentTab,
  queuedMessages, setQueuedMessages,
  scheduleSave, genId,
} from "./agentState";

export type SendQueuedFn = (userMessage: string, modelOverride?: string, context?: AgentContext) => void;

type UnlistenFn = () => void;
let unlisteners: UnlistenFn[] = [];

export async function initAgentListeners(_doSendAgentMessage: SendQueuedFn) {
  // Clean up any existing listeners
  for (const fn of unlisteners) fn();
  unlisteners = [];

  // Use getCurrentWebviewWindow().listen() to scope events to this window only
  const appWindow = getCurrentWebviewWindow();

  // State for requestAnimationFrame batching
  let streamBuffer = "";
  let rafId: number | null = null;

  function flushBuffer() {
    if (streamBuffer) {
      setAgentMessages(
        produce((msgs) => {
          const last = msgs[msgs.length - 1];
          if (last && last.role === "assistant" && last.status === "streaming") {
            last.content += streamBuffer;
          } else {
            msgs.push({
              id: genId(),
              role: "assistant", // Using "assistant" consistently as it represents AI generated text
              content: streamBuffer,
              timestamp: Date.now(),
              status: "streaming",
            });
          }
        })
      );
      streamBuffer = "";
    }
    rafId = null;
  }

  unlisteners.push(
    await appWindow.listen<string>("agent_thinking", (event) => {
      const chunk = event.payload;
      if (!chunk) return;
      if (!agentTurnStartedAt()) setAgentTurnStartedAt(Date.now());
      setAgentThinking((prev) => {
        const next = prev + chunk;
        return next.length > 8000 ? next.slice(next.length - 8000) : next;
      });
    })
  );

  unlisteners.push(
    await appWindow.listen<string>("agent_stream", (event) => {
      const chunk = event.payload;
      if (chunk === "[DONE]") {
        setAgentThinking("");
        setAgentTurnStartedAt(0);
        // Ensure any pending buffer is flushed before processing DONE state
        if (rafId) {
          cancelAnimationFrame(rafId);
          flushBuffer();
        }

        // Mark last assistant message as done, or remove it if it has no
        // content (tool-call-only turn — the LLM never emitted any text).
        setAgentMessages(
          produce((msgs) => {
            const last = msgs[msgs.length - 1];
            if (last && last.role === "assistant") {
              if (last.content?.trim()) {
                last.status = "done";
              } else {
                // Empty bubble from a tool-call-only turn — remove it so the
                // UI doesn't show a blank box.
                msgs.splice(msgs.length - 1, 1);
              }
            }
          })
        );
        setAgentStreaming(false);
        // Process queued messages
        const queue = queuedMessages();
        if (queue.length > 0) {
          const nextMsg = queue[0];
          setQueuedMessages(prev => prev.slice(1));
          setTimeout(() => _doSendAgentMessage(nextMsg), 100);
        }
        return;
      }
      
      // Throttle streaming updates using requestAnimationFrame
      if (agentThinking()) setAgentThinking("");
      streamBuffer += chunk;
      if (!rafId) {
        rafId = requestAnimationFrame(flushBuffer);
      }
    })
  );

  // INSTANT FEEDBACK: Show tool badge immediately when name arrives (before arguments stream)
  unlisteners.push(
    await appWindow.listen<{ name: string; index: number }>("agent_tool_start", (event) => {
      // Flush any buffered assistant text BEFORE inserting a tool call so sentences never split!
      if (rafId) {
        cancelAnimationFrame(rafId);
        flushBuffer();
      }
      const { name } = event.payload;
      
      setAgentMessages(
        produce((msgs) => {
          // Mark last assistant message done if streaming
          const last = msgs[msgs.length - 1];
          if (last && last.role === "assistant" && last.status === "streaming") {
            last.status = "done";
          }
          
          // Only add a pending entry if there isn't already one for this tool at the end
          // This prevents duplicates from multiple agent_tool_start events
          const lastMsg = msgs[msgs.length - 1];
          const isAlreadyPending = lastMsg?.role === "tool_call" && 
                                    lastMsg?.toolName === name && 
                                    lastMsg?.status === "pending";
          
          if (!isAlreadyPending) {
            msgs.push({
              id: `tool-start-${Date.now()}`,
              role: "tool_call",
              content: "",
              timestamp: Date.now(),
              toolName: name,
              toolCallId: "", // Will be filled in by agent_tool_call
              toolCalls: [{ id: "", name, arguments: {}, status: "pending" }],
              status: "pending",
            });
          }
        })
      );
    })
  );

  unlisteners.push(
    await appWindow.listen<{ id: string; name: string; arguments: string }>("agent_tool_call", (event) => {
      // Flush any buffered assistant text BEFORE inserting a tool call so sentences never split!
      if (rafId) {
        cancelAnimationFrame(rafId);
        flushBuffer();
      }
      const { id, name, arguments: argsStr } = event.payload;
      let args: Record<string, unknown> = {};
      try {
        args = JSON.parse(argsStr);
      } catch {
        args = { raw: argsStr };
      }
      const now = Date.now();
      const toolCall: ToolCall = {
        id,
        name,
        arguments: args,
        argsRaw: argsStr,
        status: "running",
        liveOutput: "",
        startedAt: now,
      };
      logDebugToolStart(id, name, args);

      setAgentMessages(
        produce((msgs) => {
          // Mark last assistant message done if streaming
          const last = msgs[msgs.length - 1];
          if (last && last.role === "assistant" && last.status === "streaming") {
            last.status = "done";
          }

          // Find and update the LAST pending tool_call entry from agent_tool_start
          // Iterate backwards to find the most recent one (in case of any edge cases)
          let pendingIdx = -1;
          for (let i = msgs.length - 1; i >= 0; i--) {
            const m = msgs[i];
            if (m.role === "tool_call" && m.toolName === name && m.status === "pending") {
              pendingIdx = i;
              break;
            }
          }

          if (pendingIdx !== -1) {
            // Update the existing pending entry with real data
            msgs[pendingIdx].toolCallId = id;
            msgs[pendingIdx].toolCalls = [toolCall];
            msgs[pendingIdx].status = "streaming";
          } else {
            // No pending entry found, create a new one (fallback)
            msgs.push({
              id: genId(),
              role: "tool_call",
              content: "",
              timestamp: Date.now(),
              toolName: name,
              toolCallId: id,
              toolCalls: [toolCall],
              status: "streaming",
            });
          }
        })
      );
    })
  );

  unlisteners.push(
    await appWindow.listen<{ tool_call_id: string; chunk: string; elapsed_ms?: number }>(
      "agent_tool_output",
      (event) => {
        const { tool_call_id, chunk, elapsed_ms } = event.payload;
        appendDebugToolOutput(tool_call_id, chunk);
        setAgentMessages(
          produce((msgs) => {
            for (let i = msgs.length - 1; i >= 0; i--) {
              if (msgs[i].toolCallId === tool_call_id && msgs[i].toolCalls?.[0]) {
                const tc = msgs[i].toolCalls![0];
                const next = tc.liveOutput ? `${tc.liveOutput}\n${chunk}` : chunk;
                tc.liveOutput = next.length > 24000 ? next.slice(next.length - 24000) : next;
                if (typeof elapsed_ms === "number") tc.durationMs = elapsed_ms;
                break;
              }
            }
          })
        );
      }
    )
  );

  unlisteners.push(
    await appWindow.listen<{ tool_call_id: string; result: string }>("agent_tool_result", (event) => {
      const { tool_call_id, result } = event.payload;
      finishDebugTool(tool_call_id, result);
      let isErr = false;
      try {
        const parsed = JSON.parse(result);
        if (parsed && typeof parsed === "object" && parsed.ok === false) isErr = true;
      } catch {
        if (result.trim().startsWith("Error:")) isErr = true;
      }
      // Keep UI RAM bounded (full outputs are spilled to `.mako/tool-output/` and Debug tab)
      const MAX_RAM_TOOL_CHARS = 8_192;
      const ramResult =
        result.length > MAX_RAM_TOOL_CHARS
          ? `${result.slice(0, 5_000)}\n\n[... ${result.length - 8_000} chars trimmed in UI RAM; open Debug tab or .mako/tool-output/ for full output ...]\n\n${result.slice(result.length - 3_000)}`
          : result;
      setAgentMessages(
        produce((msgs) => {
          // Find the tool_call message and update it
          for (let i = msgs.length - 1; i >= 0; i--) {
            if (msgs[i].toolCallId === tool_call_id) {
              msgs[i].status = isErr ? "error" : "done";
              if (msgs[i].toolCalls?.[0]) {
                const tc = msgs[i].toolCalls![0];
                tc.status = isErr ? "error" : "done";
                tc.result = ramResult;
                if (tc.startedAt) tc.durationMs = Date.now() - tc.startedAt;
              }
              break;
            }
          }
          // Add tool result message
          msgs.push({
            id: genId(),
            role: "tool_result",
            content: ramResult,
            timestamp: Date.now(),
            toolCallId: tool_call_id,
            status: isErr ? "error" : "done",
          });
        })
      );
    })
  );

  unlisteners.push(
    await appWindow.listen<string>("agent_error", (event) => {
      logDebugEntry("error", "agent_error", event.payload.slice(0, 120), event.payload, "error");
      setAgentError(event.payload);
      setAgentStreaming(false);
      setAgentMessages(
        produce((msgs) => {
          const last = msgs[msgs.length - 1];
          if (last && last.status === "streaming") {
            last.status = "error";
          }
          msgs.push({
            id: genId(),
            role: "system",
            content: `Error: ${event.payload}`,
            timestamp: Date.now(),
            status: "error",
          });
        })
      );
    })
  );

  unlisteners.push(
    await appWindow.listen<string>("agent_session_id", (event) => {
      setAgentSessionId(event.payload);
    })
  );

  unlisteners.push(
    await appWindow.listen<void>("agent_done", () => {
      setAgentStreaming(false);
      setAgentMessages(
        produce((msgs) => {
          const last = msgs[msgs.length - 1];
          if (last && last.status === "streaming") {
            last.status = "done";
          }
        })
      );
      scheduleSave(); // persist after each completed turn
      // Process queued messages
      const queue = queuedMessages();
      if (queue.length > 0) {
        const nextMsg = queue[0];
        setQueuedMessages(prev => prev.slice(1));
        setTimeout(() => {
          const userMsg: AgentMessage = {
            id: genId(),
            role: "user",
            content: nextMsg,
            timestamp: Date.now(),
            status: "done",
          };
          setAgentMessages(produce((msgs) => msgs.push(userMsg)));
          scheduleSave();
          setAgentStreaming(true);
          setAgentError(null);

          const messages = buildBackendMessages([...agentMessages]);

          const s = settings();
          const workspaceDir = projectRoot() || "";

          invoke("agent_chat", {
            messages,
            model: s.aiModel,
            apiKey: null,
            provider: s.aiProvider,
            workspaceDir,
            context: null,
            conversationId: activeAgentTab(),
          })
            .then((sid) => setAgentSessionId(sid as string))
            .catch((e) => {
              setAgentStreaming(false);
              setAgentError(String(e));
              setAgentMessages(
                produce((msgs) => {
                  msgs.push({
                    id: genId(),
                    role: "system",
                    content: `Failed to send message: ${e}`,
                    timestamp: Date.now(),
                    status: "error",
                  });
                })
              );
            });
        }, 100);
      }
    })
  );

  unlisteners.push(
    await appWindow.listen<{
      prompt_tokens: number;
      completion_tokens: number;
      cached_tokens?: number;
      cost_usd?: number | null;
      estimated_context: number;
    }>("agent_usage", (event) => {
      const { prompt_tokens, completion_tokens, cached_tokens, cost_usd, estimated_context } = event.payload;
      setAgentTokens((prev) => ({
        prompt: prev.prompt + prompt_tokens,
        completion: prev.completion + completion_tokens,
        context: estimated_context,
        cached: (prev.cached ?? 0) + (cached_tokens ?? 0),
        cost: (prev.cost ?? 0) + (typeof cost_usd === "number" && Number.isFinite(cost_usd) ? cost_usd : 0),
      }));
    })
  );

  unlisteners.push(
    await appWindow.listen<string>("agent_status", (event) => {
      setAgentStatus(event.payload);
    })
  );

  // Context-compaction events emit a structured system message AND persist the
  // exact post-compaction wire snapshot (`compacted_messages`) so subsequent
  // user turns replay from the compacted epoch and preserve KV prefix caching.
  unlisteners.push(
    await appWindow.listen<{
      reason: "auto" | "overflow";
      tokens_before: number;
      tokens_after: number;
      threshold: number;
      compacted_messages?: Array<Record<string, unknown>>;
    }>("agent_context_compacted", (event) => {
      const payload = event.payload;
      setAgentMessages(
        produce((msgs) => {
          msgs.push({
            id: `sys-compact-${Date.now()}`,
            role: "system",
            content: "",
            systemKind: "compaction",
            systemData: {
              reason: payload.reason,
              tokens_before: payload.tokens_before,
              tokens_after: payload.tokens_after,
              threshold: payload.threshold,
              compacted_messages: payload.compacted_messages,
            },
            timestamp: Date.now(),
            status: "done",
          });
        })
      );
      scheduleSave();
    })
  );
}
