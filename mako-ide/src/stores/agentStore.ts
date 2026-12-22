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

function _doSendAgentMessage(
  userMessage: string,
  modelOverride?: string,
  context?: AgentContext
) {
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
  setAgentStreaming(true);
  scheduleSave();

  const messages = buildBackendMessages([...agentMessages]);

  const s = settings();
  const workspaceDir = projectRoot() || "";

  invoke("agent_chat", {
    messages,
    model: modelOverride || s.aiModel,
    apiKey: null,
    provider: s.aiProvider,
    workspaceDir,
    context: context ? JSON.stringify(context) : null,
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
}


async function initAgentListeners() {
  return _initAgentListeners(_doSendAgentMessage);
}

async function sendAgentMessage(content: string, context?: AgentContext, modelOverride?: string, images?: string[]) {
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
  setAgentStreaming(true);
  setAgentError(null);

  const messages = buildBackendMessages([...agentMessages]);

  const s = settings();
  const workspaceDir = projectRoot() || "";

  try {
    await invoke("agent_chat", {
      messages,
      model: modelOverride || s.aiModel,
      apiKey: null,
      provider: s.aiProvider,
      workspaceDir,
      context: context ? JSON.stringify(context) : null,
      conversationId: activeAgentTab(),
    });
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
  setAgentStreaming(false);
}

async function forcePushAgent(content: string, context?: AgentContext, modelOverride?: string, images?: string[]) {
  // Stop current agent and clear queue
  const sid = agentSessionId();
  if (sid) {
    try {
      await invoke("agent_stop", { sessionId: sid });
    } catch {
      // ignore
    }
  }
  setAgentStreaming(false);
  setQueuedMessages([]);

  // Send new message immediately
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
  setAgentStreaming(true);
  setAgentError(null);

  const messages = buildBackendMessages([...agentMessages]);

  const s = settings();
  const workspaceDir = projectRoot() || "";

  try {
    await invoke("agent_chat", {
      messages,
      model: modelOverride || s.aiModel,
      apiKey: null,
      provider: s.aiProvider,
      workspaceDir,
      context: context ? JSON.stringify(context) : null,
      conversationId: activeAgentTab(),
    });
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
