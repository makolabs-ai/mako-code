import { produce } from "solid-js/store";
import { invoke } from "@tauri-apps/api/core";
import type { AgentMessage } from "../../types/agent";
import { loadAgentHistory } from "../../lib/tauri";
import {
  agentMessages, setAgentMessages,
  agentSessionId, setAgentSessionId,
  agentStreaming, setAgentStreaming, setAgentError,
  agentTokens, setAgentTokens,
  setAgentStatus, setAgentThinking, setAgentTurnStartedAt,
  agentTabs, setAgentTabs,
  activeAgentTab, setActiveAgentTab,
  setQueuedMessages, scheduleSave, clearSaveDebounce,
  nextTabCounter, setTabCounter, resetTabCounter,
} from "./agentState";

async function restoreAgentHistory(workspaceDir: string) {
  try {
    const data = await loadAgentHistory(workspaceDir) as any;
    if (!data) return;
    if (data.tabs && Array.isArray(data.tabs) && data.tabs.length > 0) {
      setAgentTabs(data.tabs);
      setTabCounter(data.tabs.length);
    }
    if (data.messages && Array.isArray(data.messages) && data.messages.length > 0) {
      setAgentMessages(data.messages);
    }
    if (data.tokens) {
      setAgentTokens(data.tokens);
    }
    if (data.activeTab) {
      setActiveAgentTab(data.activeTab);
    }
  } catch {
    // ignore restore errors
  }
}


function clearAgentMessages() {
  setAgentMessages([]);
  setAgentError(null);
}

function saveCurrentTab() {
  const currentId = activeAgentTab();
  const msgs = [...agentMessages];
  const tokens = agentTokens();
  const idx = agentTabs.findIndex((t) => t.id === currentId);
  if (idx !== -1) {
    // Update existing tab
    setAgentTabs(idx, "messages", msgs);
    setAgentTabs(idx, "tokens", { ...tokens });
  } else if (msgs.length > 0) {
    // Only create a new tab entry if there are messages worth saving
    const firstUserMsg = msgs.find((m) => m.role === "user");
    const label = firstUserMsg
      ? firstUserMsg.content.slice(0, 24) + (firstUserMsg.content.length > 24 ? "..." : "")
      : `Chat ${agentTabs.length + 1}`;
    setAgentTabs(produce((tabs) => tabs.push({ id: currentId, label, messages: msgs, tokens: { ...tokens } })));
  }
}

function switchAgentTab(tabId: string) {
  if (agentStreaming()) return;
  if (tabId === activeAgentTab()) return; // already on this tab
  saveCurrentTab();
  const tab = agentTabs.find((t) => t.id === tabId);
  if (tab) {
    setActiveAgentTab(tabId);
    setAgentMessages(tab.messages);
    setAgentTokens(tab.tokens);
    setAgentError(null);
  }
  scheduleSave();
}

function removeAgentTab(tabId: string) {
  if (agentStreaming()) return;

  // Release backend-side conversation state (read-file set + todos) for
  // the closing tab so a future tab with the same id starts clean and
  // the maps don't grow unbounded across long IDE sessions.
  invoke("agent_clear_conversation", { conversationId: tabId }).catch(() => {});

  const isActive = activeAgentTab() === tabId;

  // Determine which tab to switch to BEFORE removing, so we read from the current state
  let nextTabId: string | null = null;
  if (isActive) {
    const idx = agentTabs.findIndex((t) => t.id === tabId);
    // Prefer the tab to the right, then to the left
    if (idx < agentTabs.length - 1) {
      nextTabId = agentTabs[idx + 1].id;
    } else if (idx > 0) {
      nextTabId = agentTabs[idx - 1].id;
    }
    // If nextTabId is still null, there's no other tab — we'll start fresh
  }

  // Remove the tab from the store
  setAgentTabs(produce((tabs) => {
    const idx = tabs.findIndex((t) => t.id === tabId);
    if (idx !== -1) tabs.splice(idx, 1);
  }));

  // If we removed the active tab, switch to the next one (or start fresh)
  if (isActive) {
    if (nextTabId) {
      // Load the next tab directly without re-saving the just-removed tab
      const tab = agentTabs.find((t) => t.id === nextTabId);
      if (tab) {
        setActiveAgentTab(nextTabId);
        setAgentMessages(tab.messages);
        setAgentTokens(tab.tokens);
        setAgentError(null);
      } else {
        // Fallback: start fresh
        _resetToNewSession();
      }
    } else {
      _resetToNewSession();
    }
  }
  scheduleSave();
}

/** Internal helper: reset state to a blank session without saving current tab */
function _resetToNewSession() {
  const newId = `chat-${nextTabCounter()}`;
  setActiveAgentTab(newId);
  setAgentMessages([]);
  setAgentError(null);
  setAgentSessionId(null);
  setAgentTokens({ prompt: 0, completion: 0, context: 0 });
}

function startNewSession() {
  if (agentStreaming()) return;
  // Only save current tab if it has messages
  if (agentMessages.length > 0) {
    saveCurrentTab();
  }
  _resetToNewSession();
  scheduleSave();
}

/**
 * Switch to (or create) a PR-scoped chat tab. Each PR gets its own persistent
 * conversation identified by tab id `pr-<number>`. Safe to call even while
 * another conversation is active.
 */
function ensurePrChat(prNumber: number, label: string) {
  if (agentStreaming()) return;
  const tabId = `pr-${prNumber}`;
  if (activeAgentTab() === tabId) return;
  if (agentMessages.length > 0) saveCurrentTab();
  const existing = agentTabs.find((t) => t.id === tabId);
  if (existing) {
    setActiveAgentTab(tabId);
    setAgentMessages(existing.messages);
    setAgentTokens(existing.tokens);
    setAgentError(null);
    setAgentSessionId(null);
  } else {
    setActiveAgentTab(tabId);
    setAgentMessages([]);
    setAgentTokens({ prompt: 0, completion: 0, context: 0 });
    setAgentError(null);
    setAgentSessionId(null);
    setAgentTabs(
      produce((tabs) => {
        tabs.push({
          id: tabId,
          label,
          messages: [],
          tokens: { prompt: 0, completion: 0, context: 0 },
        });
      }),
    );
  }
  scheduleSave();
}

/**
 * Called when switching to a new project. Cancels any pending save timer
 * so stale state from the previous project cannot overwrite the new one,
 * then resets all agent state to a clean baseline.
 */
function clearAgentState() {
  clearSaveDebounce();
  // Drop backend-side conversation state for every tab we are abandoning,
  // including the active one, so a fresh project start cannot inherit
  // stale read-tracking or todos from the previous workspace.
  for (const t of agentTabs) {
    invoke("agent_clear_conversation", { conversationId: t.id }).catch(() => {});
  }
  invoke("agent_clear_conversation", { conversationId: activeAgentTab() }).catch(() => {});
  setAgentMessages([]);
  setAgentTabs([]);
  setAgentError(null);
  setAgentSessionId(null);
  setAgentStreaming(false);
  setAgentTokens({ prompt: 0, completion: 0, context: 0 });
  setAgentStatus("");
  setAgentThinking("");
  setAgentTurnStartedAt(0);
  setActiveAgentTab("default");
  resetTabCounter();
  setQueuedMessages([]);
}

export {
  restoreAgentHistory, clearAgentMessages, saveCurrentTab,
  switchAgentTab, removeAgentTab, startNewSession,
  ensurePrChat, clearAgentState,
};
