import { createSignal } from "solid-js";
import { createStore } from "solid-js/store";
import type { AgentMessage, AgentContext } from "../../types/agent";
import { projectRoot } from "../fileStore";
import { saveAgentHistory } from "../../lib/tauri";

export interface AgentTab {
  id: string;
  label: string;
  messages: AgentMessage[];
  tokens: { prompt: number; completion: number; context: number };
}

const [agentMessages, setAgentMessages] = createStore<AgentMessage[]>([]);
const [agentStreaming, setAgentStreaming] = createSignal(false);
const [agentSessionId, setAgentSessionId] = createSignal<string | null>(null);
const [agentError, setAgentError] = createSignal<string | null>(null);
const [agentTokens, setAgentTokens] = createSignal({ prompt: 0, completion: 0, context: 0 });
const [agentStatus, setAgentStatus] = createSignal("");
const [agentThinking, setAgentThinking] = createSignal("");
const [agentTurnStartedAt, setAgentTurnStartedAt] = createSignal<number>(0);
const [agentTabs, setAgentTabs] = createStore<AgentTab[]>([]);
const [activeAgentTab, setActiveAgentTab] = createSignal("default");
const [queuedMessages, setQueuedMessages] = createSignal<string[]>([]);
const [pendingAgentDispatch, setPendingAgentDispatch] = createSignal<{
  text: string;
  context?: AgentContext;
  autoSend?: boolean;
  ts: number;
} | null>(null);

function dispatchToAgent(text: string, context?: AgentContext, autoSend = true) {
  setPendingAgentDispatch({ text, context, autoSend, ts: Date.now() });
}

function clearSaveDebounce() {
  if (saveDebounceTimer) {
    clearTimeout(saveDebounceTimer);
    saveDebounceTimer = null;
  }
}
let messageIdCounter = 0;
let saveDebounceTimer: ReturnType<typeof setTimeout> | null = null;

// Auto-save debounced — called after messages change
function scheduleSave() {
  if (saveDebounceTimer) clearTimeout(saveDebounceTimer);
  saveDebounceTimer = setTimeout(() => {
    const root = projectRoot();
    if (!root) return;
    const data = {
      tabs: agentTabs.map(t => ({ ...t })),
      activeTab: activeAgentTab(),
      messages: [...agentMessages],
      tokens: agentTokens(),
      savedAt: Date.now(),
    };
    saveAgentHistory(root, data).catch(() => {});
  }, 1000);
}

// Restore persisted history for a workspace

function genId(): string {
  return `msg_${Date.now()}_${++messageIdCounter}`;
}


export {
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
  pendingAgentDispatch, setPendingAgentDispatch,
  dispatchToAgent, scheduleSave, clearSaveDebounce, genId,
};
let tabCounter = 0;
export function nextTabCounter(): number { return ++tabCounter; }
export function setTabCounter(n: number): void { tabCounter = n; }
export function resetTabCounter(): void { tabCounter = 0; }
