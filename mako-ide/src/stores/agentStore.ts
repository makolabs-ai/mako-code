import { produce } from "solid-js/store";
import { invoke } from "@tauri-apps/api/core";
import type { AgentMessage, AgentContext } from "../types/agent";
import { settings } from "./settingsStore";
import { projectRoot } from "./fileStore";
import { buildBackendMessages } from "../lib/agentMessages";
import {
  agentMessages, setAgentMessages,
  agentStreaming, setAgentStreaming,
  agentSessionId, setAgentSessionId,
  agentError, setAgentError,
  agentTokens, setAgentTokens,
  agentStatus, setAgentStatus,
  agentThinking, setAgentThinking,
  agentTurnStartedAt, setAgentTurnStartedAt,
  agentTabs, setAgentTabs,
  activeAgentTab, setActiveAgentTab,
  queuedMessages, setQueuedMessages,
  archivedCount, archiveLoadedOffset,
  pendingAgentDispatch, setPendingAgentDispatch,
  dispatchToAgent, scheduleSave, genId,
} from "./agent/agentState";
import { initAgentListeners as _initAgentListeners } from "./agent/agentListeners";
import {
  restoreAgentHistory, loadOlderArchivedMessages, clearAgentMessages, saveCurrentTab,
  switchAgentTab, removeAgentTab, startNewSession,
  ensurePrChat, clearAgentState,
} from "./agent/agentTabs";

let lastAgentContext: AgentContext | undefined;

function settleInterruptedMessages() {
  setAgentMessages(
    produce((msgs) => {
      for (let i = msgs.length - 1; i >= 0; i--) {
        const m = msgs[i];
        if (m.status === "streaming" || m.status === "pending") {
          m.status = m.role === "tool_call" ? "error" : "done";
        }
        if (m.role === "tool_call" && m.toolCalls?.[0]) {
          const tc = m.toolCalls[0];
          if (tc.status === "running" || tc.status === "pending") {
            tc.status = "error";
            if (!tc.result) tc.result = "[Interrupted by user]";
            if (tc.startedAt) tc.durationMs = Date.now() - tc.startedAt;
          }
        }
      }
    })
  );
}

function _doSendAgentMessage(
  userMessage: string,
  modelOverride?: string,
  context?: AgentContext
) {
  const effectiveCtx = context ?? lastAgentContext;
  const userMsg: AgentMessage = {
    id: genId(),
    role: "user",
    content: userMessage,
    timestamp: Date.now(),
    status: "done",
  };

  setAgentMessages((prev) => [...prev, userMsg]);
  setAgentError(null);
  setAgentThinking("");
  setAgentTurnStartedAt(Date.now());
  setAgentStatus("Thinking...");
  setAgentStreaming(true);
  scheduleSave();

  const messages = buildBackendMessages([...agentMessages]);

  const s = settings();
  const workspaceDir = projectRoot() || "";

  invoke<string>("agent_chat", {
    messages,
    model: modelOverride || s.aiModel,
    apiKey: null,
    provider: s.aiProvider,
    workspaceDir,
    context: effectiveCtx ? JSON.stringify(effectiveCtx) : null,
    conversationId: activeAgentTab(),
  })
    .then((sid) => {
      if (sid) setAgentSessionId(sid);
    })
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
}


async function initAgentListeners() {
  return _initAgentListeners(_doSendAgentMessage);
}

async function sendAgentMessage(content: string, context?: AgentContext, modelOverride?: string, images?: string[]) {
  if (context) lastAgentContext = context;
  // If agent is running, queue the message
  if (agentStreaming()) {
    setQueuedMessages(prev => [...prev, content]);
    return;
  }

  const userMsg: AgentMessage = {
    id: genId(),
    role: "user",
    content,
    images: images && images.length > 0 ? images : undefined,
    timestamp: Date.now(),
    status: "done",
  };
  setAgentMessages(produce((msgs) => msgs.push(userMsg)));
  scheduleSave();
  setAgentThinking("");
  setAgentTurnStartedAt(Date.now());
  setAgentStatus("Thinking...");
  setAgentStreaming(true);
  setAgentError(null);

  const messages = buildBackendMessages([...agentMessages]);

  const s = settings();
  const workspaceDir = projectRoot() || "";

  try {
    const newSid = await invoke<string>("agent_chat", {
      messages,
      model: modelOverride || s.aiModel,
      apiKey: null,
      provider: s.aiProvider,
      workspaceDir,
      context: context ? JSON.stringify(context) : null,
      conversationId: activeAgentTab(),
    });
    if (newSid) setAgentSessionId(newSid);
  } catch (e) {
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
  }
}

async function stopAgent() {
  const sid = agentSessionId();
  if (sid) {
    try {
      await invoke("agent_stop", { sessionId: sid });
    } catch {
      // ignore
    }
  }
  settleInterruptedMessages();
  setAgentThinking("");
  setAgentTurnStartedAt(0);
  setAgentStatus("");
  setAgentStreaming(false);
}

async function forcePushAgent(
  content: string,
  context?: AgentContext,
  modelOverride?: string,
  images?: string[],
  clearQueue = false
) {
  if (context) lastAgentContext = context;
  const effectiveCtx = context ?? lastAgentContext;

  // Interrupt current session cleanly and settle any in-flight tool cards
  const sid = agentSessionId();
  if (sid) {
    try {
      await invoke("agent_stop", { sessionId: sid });
    } catch {
      // ignore
    }
  }
  settleInterruptedMessages();
  if (clearQueue) {
    setQueuedMessages([]);
  }

  // Send new message immediately on a fresh session (backend supersedes old session_id)
  const userMsg: AgentMessage = {
    id: genId(),
    role: "user",
    content,
    images: images && images.length > 0 ? images : undefined,
    timestamp: Date.now(),
    status: "done",
  };
  setAgentMessages(produce((msgs) => msgs.push(userMsg)));
  scheduleSave();
  setAgentThinking("");
  setAgentTurnStartedAt(Date.now());
  setAgentStatus("Thinking...");
  setAgentStreaming(true);
  setAgentError(null);

  const messages = buildBackendMessages([...agentMessages]);

  const s = settings();
  const workspaceDir = projectRoot() || "";

  try {
    const newSid = await invoke<string>("agent_chat", {
      messages,
      model: modelOverride || s.aiModel,
      apiKey: null,
      provider: s.aiProvider,
      workspaceDir,
      context: effectiveCtx ? JSON.stringify(effectiveCtx) : null,
      conversationId: activeAgentTab(),
    });
    if (newSid) setAgentSessionId(newSid);
  } catch (e) {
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
  }
}


export {
  agentMessages,
  setAgentMessages,
  agentStreaming,
  agentSessionId,
  agentError,
  agentTokens,
  agentStatus,
  agentThinking,
  agentTurnStartedAt,
  agentTabs,
  activeAgentTab,
  initAgentListeners,
  sendAgentMessage,
  stopAgent,
  forcePushAgent,
  clearAgentMessages,
  startNewSession,
  ensurePrChat,
  switchAgentTab,
  removeAgentTab,
  restoreAgentHistory,
  loadOlderArchivedMessages,
  archivedCount,
  archiveLoadedOffset,
  clearAgentState,
  queuedMessages,
  setQueuedMessages,
  pendingAgentDispatch,
  setPendingAgentDispatch,
  dispatchToAgent,
};
