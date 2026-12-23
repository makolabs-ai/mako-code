import { Component, For, Show, type Accessor, type Setter } from "solid-js";
import {
  agentMessages, agentStreaming, agentStatus, agentThinking, agentTurnStartedAt, sendAgentMessage,
} from "../../stores/agentStore";
import { projectRoot } from "../../stores/fileStore";
import { fontSize } from "../../stores/uiStore";
import { agentApproveCommand } from "../../lib/tauri";
import type { AgentContext } from "../../types/agent";
import ChatMessage, { type PendingCommand } from "./ChatMessage";
import EmptyState from "./EmptyState";
import { BATCH_SIZE, type RenderItem } from "./agentChatHelpers";

export interface AgentMessageListProps {
  setScrollContainerRef: (el: HTMLDivElement) => void;
  setMessagesEndRef: (el: HTMLDivElement) => void;
  handleScroll: () => void;
  hasApiKey: Accessor<boolean | null>;
  makoInitializing: Accessor<boolean>;
  setShowSettings: Setter<boolean>;
  buildContext: () => AgentContext | undefined;
  setInputValue: Setter<string>;
  focusInputWithResize: () => void;
  hiddenCount: Accessor<number>;
  loadMoreMessages: () => void;
  groupedVisibleMessages: Accessor<RenderItem[]>;
  expandedGroups: Accessor<Record<string, boolean>>;
  setExpandedGroups: Setter<Record<string, boolean>>;
  pendingCommand: Accessor<PendingCommand | null>;
  setPendingCommand: Setter<PendingCommand | null>;
  thinkingExpanded: Accessor<boolean>;
  setThinkingExpanded: Setter<boolean>;
  thinkingNow: Accessor<number>;
  isUserScrolledUp: Accessor<boolean>;
  setIsUserScrolledUp: Setter<boolean>;
  scrollToBottom: (smooth?: boolean) => void;
}

export const AgentMessageList: Component<AgentMessageListProps> = (props) => {
  const {
    handleScroll, hasApiKey, makoInitializing, setShowSettings,
    buildContext, setInputValue, hiddenCount, loadMoreMessages,
    groupedVisibleMessages, expandedGroups, setExpandedGroups,
    pendingCommand, setPendingCommand, thinkingExpanded, setThinkingExpanded,
    thinkingNow, isUserScrolledUp, setIsUserScrolledUp, scrollToBottom,
  } = props;
  return (
      <div
        ref={props.setScrollContainerRef}
        class="flex-1 min-h-0 overflow-y-auto py-2 relative"
        style={{ "padding-bottom": agentStreaming() ? "56px" : "12px" }}
        onScroll={handleScroll}
      >
        <Show
          when={agentMessages.length > 0}
          fallback={
            <EmptyState
              hasApiKey={hasApiKey}
              makoInitializing={makoInitializing}
              projectRoot={projectRoot}
              onOpenApiKey={() => setShowSettings(true)}
              onSelectPrompt={(text, autoSend) => {
                if (autoSend && !agentStreaming() && !makoInitializing()) {
                  void sendAgentMessage(text, buildContext());
                } else {
                  setInputValue(text);
                  setTimeout(() => {
                    props.focusInputWithResize();
                  }, 20);
                }
              }}
            />
          }
        >
          <Show when={hiddenCount() > 0}>
            <button
              onClick={loadMoreMessages}
              class="w-full text-center py-2 text-xs hover:bg-opacity-50 transition-colors cursor-pointer"
              style={{ color: "var(--text-muted)", background: "var(--bg-elevated)" }}
            >
              Load {Math.min(BATCH_SIZE, hiddenCount())} older messages ({hiddenCount()} hidden)
            </button>
          </Show>
          <For each={groupedVisibleMessages()}>
            {(item) => (
              <Show
                when={item.kind === "tool_group"}
                fallback={
                  <ChatMessage
                    message={(item as { kind: "single"; msg: any }).msg}
                    pendingCommand={pendingCommand}
                    onApprove={async (sid, approved, alwaysAllow) => {
                      setPendingCommand(null);
                      await agentApproveCommand(sid, approved, alwaysAllow);
                    }}
                  />
                }
              >
                {(() => {
                  const grp = item as { kind: "tool_group"; id: string; msgs: any[] };
                  const hasRunning = () =>
                    grp.msgs.some(
                      (m) =>
                        m.toolCalls?.[0]?.status === "running" ||
                        m.status === "pending" ||
                        (pendingCommand()?.toolCallId && m.toolCallId === pendingCommand()?.toolCallId)
                    );
                  const isOpen = () => hasRunning() || !!expandedGroups()[grp.id];
                  const totalMs = () =>
                    grp.msgs.reduce((acc, m) => acc + (m.toolCalls?.[0]?.durationMs || 0), 0);
                  const errCnt = () =>
                    grp.msgs.filter((m) => m.toolCalls?.[0]?.status === "error" || m.status === "error").length;
                  const summaryNames = () => {
                    const names = Array.from(new Set(grp.msgs.map((m) => m.toolName).filter(Boolean)));
                    return names.slice(0, 3).join(", ") + (names.length > 3 ? ` +${names.length - 3}` : "");
                  };
                  return (
                    <div
                      class="rounded-lg overflow-hidden my-1"
                      style={{
                        border: "1px solid var(--border-muted)",
                        background: "var(--bg-surface)",
                      }}
                    >
                      <button
                        class="w-full flex items-center gap-1.5 px-2.5 py-1 text-left font-mono text-[10.5px]"
                        style={{
                          background: "transparent",
                          border: "none",
                          cursor: "pointer",
                          color: "var(--text-secondary)",
                        }}
                        onClick={() =>
                          setExpandedGroups((prev) => ({ ...prev, [grp.id]: !prev[grp.id] }))
                        }
                      >
                        <span
                          class={`shrink-0 rounded-full ${hasRunning() ? "animate-pulse" : ""}`}
                          style={{
                            width: "6px",
                            height: "6px",
                            background: hasRunning()
                              ? "var(--accent-yellow)"
                              : errCnt() > 0
                                ? "var(--accent-red)"
                                : "var(--accent-green)",
                          }}
                        />
                        <span class="font-semibold" style={{ color: "var(--text-primary)" }}>
                          {hasRunning() ? `Working · ${grp.msgs.length} steps` : `${grp.msgs.length} steps`}
                        </span>
                        <span class="truncate flex-1" style={{ color: "var(--text-muted)" }}>
                          {summaryNames()}
                        </span>
                        <Show when={totalMs() > 0}>
                          <span class="shrink-0 text-[10px]" style={{ color: "var(--text-muted)" }}>
                            {totalMs() < 1000 ? `${totalMs()}ms` : `${(totalMs() / 1000).toFixed(1)}s`}
                          </span>
                        </Show>
                        <span class="shrink-0 text-[10px]" style={{ color: "var(--text-muted)" }}>
                          {isOpen() ? "▴" : "▾"}
                        </span>
                      </button>
                      <Show when={isOpen()}>
                        <div class="px-2 pb-1.5 flex flex-col gap-0.5" style={{ "border-top": "1px solid var(--border-muted)" }}>
                          <For each={grp.msgs}>
                            {(m) => (
                              <ChatMessage
                                message={m}
                                pendingCommand={pendingCommand}
                                onApprove={async (sid, approved, alwaysAllow) => {
                                  setPendingCommand(null);
                                  await agentApproveCommand(sid, approved, alwaysAllow);
                                }}
                              />
                            )}
                          </For>
                        </div>
                      </Show>
                    </div>
                  );
                })()}
              </Show>
            )}
          </For>
          <Show when={agentStreaming() && (agentStatus() || agentThinking())}>
            {(() => {
              const elapsedSec = () => {
                const start = agentTurnStartedAt();
                if (!start) return "";
                const s = Math.max(0, (thinkingNow() - start) / 1000);
                return `${s.toFixed(1)}s`;
              };
              const thoughtTail = () => {
                const raw = agentThinking().trim();
                if (!raw) return "";
                const lines = raw.split("\n").map((l) => l.trim()).filter(Boolean);
                const last = lines[lines.length - 1] || "";
                return last.length > 95 ? last.slice(0, 92) + "…" : last;
              };
              const thoughtTokEst = () => {
                const len = agentThinking().length;
                return len > 0 ? `~${Math.max(1, Math.round(len / 4))} tok` : "";
              };
              return (
                <div
                  class="mx-3 my-1.5 rounded-lg overflow-hidden"
                  style={{
                    border: "1px solid var(--border-muted)",
                    background: "var(--bg-surface)",
                  }}
                >
                  <button
                    class="w-full flex flex-col gap-1 px-3 py-2 text-left"
                    style={{
                      background: "transparent",
                      border: "none",
                      cursor: agentThinking() ? "pointer" : "default",
                      color: "var(--text-secondary)",
                      "font-size": `${fontSize() - 2}px`,
                    }}
                    onClick={() => {
                      if (agentThinking()) setThinkingExpanded(!thinkingExpanded());
                    }}
                  >
                    <div class="flex items-center gap-2 w-full">
                      <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="var(--accent-primary)" stroke-width="2.5" class="animate-spin shrink-0">
                        <path d="M21 12a9 9 0 1 1-6.219-8.56" />
                      </svg>
                      <span class="font-medium" style={{ color: "var(--text-primary)" }}>
                        {agentThinking() ? "Reasoning" : (agentStatus() || "Working...")}
                      </span>
                      <Show when={thoughtTokEst()}>
                        <span class="font-mono text-[10px]" style={{ color: "var(--accent-primary)" }}>
                          {thoughtTokEst()}
                        </span>
                      </Show>
                      <div class="flex-1" />
                      <Show when={elapsedSec()}>
                        <span class="font-mono text-[10px]" style={{ color: "var(--text-muted)" }}>
                          {elapsedSec()}
                        </span>
                      </Show>
                      <Show when={agentThinking()}>
                        <span class="font-mono text-[10px]" style={{ color: "var(--text-muted)" }}>
                          {thinkingExpanded() ? "Hide ▴" : "Inspect ▾"}
                        </span>
                      </Show>
                    </div>
                    <Show when={!thinkingExpanded() && thoughtTail()}>
                      <div
                        class="truncate font-mono"
                        style={{
                          "padding-left": "20px",
                          "font-size": `${fontSize() - 3}px`,
                          color: "var(--text-muted)",
                          opacity: "0.82",
                        }}
                      >
                        {thoughtTail()}
                      </div>
                    </Show>
                  </button>
                  <Show when={thinkingExpanded() && agentThinking()}>
                    <pre
                      class="m-0 px-3 pb-2.5 pt-1.5 whitespace-pre-wrap break-words font-mono overflow-y-auto"
                      style={{
                        "border-top": "1px solid var(--border-muted)",
                        "font-size": `${fontSize() - 3}px`,
                        "max-height": "200px",
                        color: "var(--text-muted)",
                        background: "var(--bg-base)",
                      }}
                    >
                      {agentThinking()}
                    </pre>
                  </Show>
                </div>
              );
            })()}
          </Show>
          <div ref={props.setMessagesEndRef} />
        </Show>
        {/* Scroll-to-bottom button */}
        <Show when={isUserScrolledUp()}>
          <button
            onClick={() => { setIsUserScrolledUp(false); scrollToBottom(); }}
            class="sticky bottom-3 left-1/2 -translate-x-1/2 flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-medium shadow-lg transition-all z-10"
            style={{
              background: "var(--bg-elevated)",
              color: "var(--text-muted)",
              border: "1px solid var(--border-default)",
            }}
          >
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5">
              <path d="M12 5v14M5 12l7 7 7-7" />
            </svg>
            Jump to bottom
          </button>
        </Show>
      </div>
  );
};
