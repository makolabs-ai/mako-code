import { createSignal } from "solid-js";
import { createStore } from "solid-js/store";
import type { AgentMessage, AgentContext } from "../../types/agent";
import { projectRoot } from "../fileStore";
import { saveAgentHistory, appendAgentArchive } from "../../lib/tauri";

export interface AgentTokenStats {
  prompt: number;
  completion: number;
  context: number;
  cached?: number;
  cost?: number;
}

export interface AgentTab {
  id: string;
  label: string;
  messages: AgentMessage[];
  tokens: AgentTokenStats;
  archivedCount?: number;
}

const [agentMessages, setAgentMessages] = createStore<AgentMessage[]>([]);
const [agentStreaming, setAgentStreaming] = createSignal(false);
const [agentSessionId, setAgentSessionId] = createSignal<string | null>(null);
const [agentError, setAgentError] = createSignal<string | null>(null);
const [agentTokens, setAgentTokens] = createSignal<AgentTokenStats>({
  prompt: 0,
  completion: 0,
  context: 0,
  cached: 0,
  cost: 0,
});
const [agentStatus, setAgentStatus] = createSignal("");
const [agentThinking, setAgentThinking] = createSignal("");
const [agentTurnStartedAt, setAgentTurnStartedAt] = createSignal<number>(0);
const [agentTabs, setAgentTabs] = createStore<AgentTab[]>([]);
const [activeAgentTab, setActiveAgentTab] = createSignal("default");
const [queuedMessages, setQueuedMessages] = createSignal<string[]>([]);
const [archivedCount, setArchivedCount] = createSignal<number>(0);
const [archiveLoadedOffset, setArchiveLoadedOffset] = createSignal<number>(0);
const [pendingAgentDispatch, setPendingAgentDispatch] = createSignal<{
  text: string;
  context?: AgentContext;
  autoSend?: boolean;
  ts: number;
} | null>(null);

function dispatchToAgent(text: string, context?: AgentContext, autoSend = true) {
  setPendingAgentDispatch({ text, context, autoSend, ts: Date.now() });
}

let saveDebounceTimer: ReturnType<typeof setTimeout> | null = null;
function clearSaveDebounce() {
  if (saveDebounceTimer) {
    clearTimeout(saveDebounceTimer);
    saveDebounceTimer = null;
  }
}
let messageIdCounter = 0;

// Keep JS heap lean on very long sessions by spilling older messages beyond
// HOT_RAM_THRESHOLD to a per-tab JSONL archive on disk, while NEVER archiving
// past the latest compaction card (so backend replay stays byte-exact).
const HOT_RAM_THRESHOLD = 220;
const HOT_RAM_KEEP = 150;
let archivingInFlight = false;

async function archiveOlderMessagesIfNeeded() {
  if (archivingInFlight || agentStreaming()) return;
  const root = projectRoot();
  if (!root || agentMessages.length <= HOT_RAM_THRESHOLD) return;

  let splitIdx = agentMessages.length - HOT_RAM_KEEP;
  for (let i = agentMessages.length - 1; i >= 0; i--) {
    const m = agentMessages[i];
    if (m.role === "system" && m.systemKind === "compaction") {
      if (i < splitIdx) splitIdx = i;
      break;
    }
  }
  while (splitIdx > 0 && agentMessages[splitIdx]?.role === "tool_result") {
    splitIdx--;
  }
  if (splitIdx < 20) return;

  archivingInFlight = true;
  try {
    const toArchive = agentMessages.slice(0, splitIdx).map((m) => ({ ...m }));
    const totalArchived = await appendAgentArchive(root, activeAgentTab(), toArchive);
    if (agentMessages.length >= splitIdx) {
      setAgentMessages(agentMessages.slice(splitIdx));
      setArchivedCount(totalArchived);
    }
  } catch {
    // Non-fatal: keep messages in memory if archive write fails
  } finally {
    archivingInFlight = false;
  }
}

// Auto-save debounced — avoids duplicating active tab messages in `tabs` + `messages`.
function scheduleSave() {
  if (saveDebounceTimer) clearTimeout(saveDebounceTimer);
  saveDebounceTimer = setTimeout(() => {
    const root = projectRoot();
    if (!root) return;
    const activeId = activeAgentTab();
    const data = {
      tabs: agentTabs.map((t) =>
        t.id === activeId
          ? { ...t, messages: [], tokens: agentTokens(), archivedCount: archivedCount() }
          : { ...t }
      ),
      activeTab: activeId,
      messages: [...agentMessages],
      tokens: agentTokens(),
      archivedCount: archivedCount(),
      savedAt: Date.now(),
    };
    saveAgentHistory(root, data).catch(() => {});
    void archiveOlderMessagesIfNeeded();
  }, 1000);
}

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
  archivedCount, setArchivedCount,
  archiveLoadedOffset, setArchiveLoadedOffset,
  pendingAgentDispatch, setPendingAgentDispatch,
  dispatchToAgent, scheduleSave, clearSaveDebounce, genId,
};
let tabCounter = 0;
export function nextTabCounter(): number { return ++tabCounter; }
export function setTabCounter(n: number): void { tabCounter = n; }
export function resetTabCounter(): void { tabCounter = 0; }
