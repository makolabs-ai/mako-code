import { Component, For, Show, type Accessor, type Setter } from "solid-js";
import {
  agentStreaming, agentStatus, agentTokens, queuedMessages, setQueuedMessages,
  stopAgent, forcePushAgent,
} from "../../stores/agentStore";
import { fontSize } from "../../stores/uiStore";
import { settings } from "../../stores/settingsStore";
import type { AgentContext } from "../../types/agent";
import { SendIcon, StopIcon } from "./icons";
import MentionDropdown from "./MentionDropdown";
import type { SlashCommand } from "./agentChatHelpers";

export interface AgentComposerProps {
  setInputRef: (el: HTMLTextAreaElement) => void;
  inputValue: Accessor<string>;
  setInputValue: Setter<string>;
  slashActive: Accessor<boolean>;
  setSlashActive: Setter<boolean>;
  slashIndex: Accessor<number>;
  setSlashIndex: Setter<number>;
  slashSuggestions: Accessor<SlashCommand[]>;
  selectSlashCommand: (item: SlashCommand) => void;
  mentionActive: Accessor<boolean>;
  setMentionActive: Setter<boolean>;
  mentionQuery: Accessor<string>;
  setMentionQuery: Setter<string>;
  mentionIndex: Accessor<number>;
  setMentionIndex: Setter<number>;
  setMentionStart: Setter<number>;
  mentionSuggestions: Accessor<string[]>;
  selectMention: (relPath: string) => void;
  pastedImages: Accessor<string[]>;
  removePastedImage: (idx: number) => void;
  contextFiles: Accessor<string[]>;
  setIsUserScrolledUp: Setter<boolean>;
  scrollToBottom: (smooth?: boolean) => void;
  buildContext: () => AgentContext | undefined;
  addActiveFileAsContext: () => void;
  autoResize: (el: HTMLTextAreaElement) => void;
  handleKeyDown: (e: KeyboardEvent) => void;
  handlePaste: (e: ClipboardEvent) => void;
  voiceState: Accessor<"idle" | "listening" | "transcribing">;
  toggleVoiceInput: () => Promise<void>;
  handleSend: (force?: boolean) => Promise<void>;
  makoInitializing: Accessor<boolean>;
  agentMode: Accessor<"agent" | "ask" | "plan">;
  setAgentMode: Setter<"agent" | "ask" | "plan">;
  approvalMode: Accessor<"ask" | "semi-auto">;
  setApprovalMode: (mode: "ask" | "semi-auto") => void;
  webSearchEnabled: Accessor<boolean>;
  setWebSearchEnabled: Setter<boolean>;
}

export const AgentComposer: Component<AgentComposerProps> = (props) => {
  const {
    inputValue, setInputValue, slashActive, setSlashActive, slashIndex, setSlashIndex,
    slashSuggestions, selectSlashCommand, mentionActive, setMentionActive,
    mentionQuery, setMentionQuery, mentionIndex, setMentionIndex, setMentionStart,
    mentionSuggestions, selectMention, pastedImages, removePastedImage,
    contextFiles, setIsUserScrolledUp, scrollToBottom, buildContext, addActiveFileAsContext, autoResize, handleKeyDown, handlePaste,
    voiceState, toggleVoiceInput, handleSend, makoInitializing,
    agentMode, setAgentMode, approvalMode, setApprovalMode, webSearchEnabled, setWebSearchEnabled,
  } = props;
  return (
    <>
      {/* / slash command dropdown */}
      <Show when={slashActive() && slashSuggestions().length > 0}>
        <div
          class="mx-3 mb-1 rounded-lg overflow-hidden shadow-lg"
          style={{
            background: "var(--bg-overlay)",
            border: "1px solid var(--border-default)",
            "z-index": "30",
          }}
        >
          <For each={slashSuggestions()}>
            {(item, i) => (
              <button
                class="w-full flex items-center justify-between px-3 py-1.5 text-left text-xs transition-colors"
                style={{
                  background: slashIndex() === i() ? "var(--bg-active)" : "transparent",
                  border: "none",
                  cursor: "pointer",
                }}
                onMouseEnter={() => setSlashIndex(i())}
                onClick={() => selectSlashCommand(item)}
              >
                <span class="font-mono font-semibold" style={{ color: "var(--accent-primary)" }}>{item.cmd}</span>
                <span class="text-[11px] truncate ml-3" style={{ color: "var(--text-muted)" }}>{item.desc}</span>
              </button>
            )}
          </For>
        </div>
      </Show>

      {/* @ mention dropdown */}
      <Show when={mentionActive() && mentionSuggestions().length > 0}>
        <MentionDropdown
          suggestions={mentionSuggestions()}
          selectedIndex={mentionIndex()}
          onSelect={selectMention}
          onHover={setMentionIndex}
          fontSize={fontSize()}
        />
      </Show>

      {/* Input area */}
      <div
        class="shrink-0 px-3 py-2"
        style={{ "border-top": "1px solid var(--border-default)" }}
      >
        {/* Pasted image previews */}
        <Show when={pastedImages().length > 0}>
          <div class="flex flex-wrap gap-2 mb-2">
            <For each={pastedImages()}>
              {(img, idx) => (
                <div class="relative shrink-0" style={{ width: "64px", height: "64px" }}>
                  <img
                    src={img}
                    alt="pasted"
                    style={{
                      width: "64px",
                      height: "64px",
                      "object-fit": "cover",
                      "border-radius": "6px",
                      border: "1px solid var(--border-default)",
                    }}
                  />
                  <button
                    class="absolute flex items-center justify-center"
                    style={{
                      top: "-5px",
                      right: "-5px",
                      width: "16px",
                      height: "16px",
                      "border-radius": "50%",
                      background: "var(--bg-overlay)",
                      border: "1px solid var(--border-default)",
                      color: "var(--text-muted)",
                      cursor: "pointer",
                      "font-size": "10px",
                      "line-height": "1",
                    }}
                    onClick={() => removePastedImage(idx())}
                    title="Remove image"
                  >
                    ✕
                  </button>
                </div>
              )}
            </For>
          </div>
        </Show>

        {/* Queued Messages Bar — visible whenever messages are queued while agent is running */}
        <Show when={queuedMessages().length > 0}>
          <div
            class="mb-2 rounded-lg overflow-hidden flex flex-col gap-1 p-1.5"
            style={{
              background: "color-mix(in srgb, var(--accent-primary) 8%, var(--bg-surface))",
              border: "1px solid color-mix(in srgb, var(--accent-primary) 26%, var(--border-muted))",
            }}
          >
            <div class="flex items-center justify-between px-1">
              <span class="text-[10px] font-mono font-semibold uppercase tracking-wider" style={{ color: "var(--accent-primary)" }}>
                Queued ({queuedMessages().length})
              </span>
              <span class="text-[10px]" style={{ color: "var(--text-muted)" }}>
                Runs after current step · or click Send Now to steer
              </span>
            </div>
            <For each={queuedMessages()}>
              {(qMsg, idx) => (
                <div
                  class="flex items-center gap-1.5 px-2 py-1 rounded-md text-xs"
                  style={{ background: "var(--bg-base)", border: "1px solid var(--border-muted)" }}
                >
                  <span class="truncate flex-1" style={{ color: "var(--text-primary)" }} title={qMsg}>
                    {qMsg}
                  </span>
                  <button
                    class="shrink-0 px-2 py-0.5 rounded text-[10px] font-semibold transition-colors"
                    style={{
                      background: "var(--accent-primary)",
                      color: "var(--accent-text, #fff)",
                      border: "none",
                      cursor: "pointer",
                    }}
                    onClick={async () => {
                      const remaining = queuedMessages().filter((_, i) => i !== idx());
                      setQueuedMessages(remaining);
                      setIsUserScrolledUp(false);
                      scrollToBottom(false);
                      await forcePushAgent(qMsg, buildContext());
                    }}
                    title="Interrupt current run and send this message now"
                  >
                    Send Now
                  </button>
                  <button
                    class="shrink-0 px-1 py-0.5 rounded text-[10px]"
                    style={{
                      background: "transparent",
                      color: "var(--text-muted)",
                      border: "none",
                      cursor: "pointer",
                    }}
                    onClick={() => {
                      setQueuedMessages((prev) => prev.filter((_, i) => i !== idx()));
                    }}
                    title="Remove from queue"
                  >
                    ✕
                  </button>
                </div>
              )}
            </For>
          </div>
        </Show>

        {/* Input row: attach | textarea | send - all on one line */}
        <div
          class="flex flex-row items-end gap-2 rounded-xl px-3 py-2"
          style={{
            background: "var(--bg-base)",
            border: `1px solid ${
              agentMode() === "ask"
                ? "color-mix(in srgb, var(--accent-yellow) 25%, var(--border-default))"
                : agentMode() === "plan"
                ? "color-mix(in srgb, var(--accent-blue) 25%, var(--border-default))"
                : "var(--border-default)"
            }`,
            transition: "border-color 0.15s",
          }}
        >
          {/* Attach file button - LEFT */}
          <button
            class="flex items-center justify-center shrink-0 rounded p-1 relative"
            style={{
              color: contextFiles().length > 0 ? "var(--accent-primary)" : "var(--text-muted)",
              background: "transparent",
              border: "none",
              cursor: "pointer",
            }}
            onMouseEnter={(e) => {
              (e.currentTarget as HTMLElement).style.color = "var(--accent-primary)";
            }}
            onMouseLeave={(e) => {
              (e.currentTarget as HTMLElement).style.color = contextFiles().length > 0 ? "var(--accent-primary)" : "var(--text-muted)";
            }}
            onClick={addActiveFileAsContext}
            title={contextFiles().length > 0 ? `${contextFiles().length} file${contextFiles().length === 1 ? "" : "s"} attached — click to add active file` : "Attach current file as context"}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" />
            </svg>
            <Show when={contextFiles().length > 0}>
              <span
                class="absolute flex items-center justify-center"
                style={{
                  top: "-2px",
                  right: "-2px",
                  "min-width": "13px",
                  height: "13px",
                  padding: "0 3px",
                  "border-radius": "7px",
                  background: "var(--accent-primary)",
                  color: "#fff",
                  "font-size": "9px",
                  "font-weight": "600",
                  "line-height": "1",
                }}
              >
                {contextFiles().length}
              </span>
            </Show>
          </button>

          {/* Textarea - CENTER */}
          <textarea
            ref={props.setInputRef}
            class="flex-1 resize-none outline-none"
            style={{
              background: "transparent",
              color: "var(--text-primary)",
              border: "none",
              "font-size": `${fontSize()}px`,
              "line-height": "1.4",
              "min-height": "20px",
              "max-height": "150px",
              "font-family": "inherit",
              opacity: queuedMessages().length > 0 ? "0.6" : "1",
            }}
            placeholder={
              (agentStreaming() || makoInitializing())
                ? "Type to queue another message..."
                : "Ask Mako... (@ files, / workflows)"
            }
            rows={1}
            value={inputValue()}
            onInput={(e) => {
              const val = e.currentTarget.value;
              setInputValue(val);
              autoResize(e.currentTarget);

              // Slash command detection at start of input
              if (val.startsWith("/") && !val.includes(" ") && !val.includes("\n")) {
                setSlashActive(true);
                setSlashIndex(0);
                setMentionActive(false);
                return;
              }
              setSlashActive(false);

              const cursor = e.currentTarget.selectionStart ?? val.length;
              const textBefore = val.slice(0, cursor);
              const atIdx = textBefore.lastIndexOf("@");
              if (atIdx !== -1 && (atIdx === 0 || textBefore[atIdx - 1] === " " || textBefore[atIdx - 1] === "\n")) {
                const query = textBefore.slice(atIdx + 1);
                if (!query.includes(" ") && !query.includes("\n")) {
                  setMentionActive(true);
                  setMentionQuery(query);
                  setMentionStart(atIdx);
                  setMentionIndex(0);
                  return;
                }
              }
              setMentionActive(false);
            }}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
          />

          {/* Voice input (Mic) button */}
          <button
            class={`flex items-center justify-center shrink-0 rounded-lg p-1.5 transition-colors ${voiceState() === "listening" ? "animate-pulse" : ""}`}
            style={{
              background:
                voiceState() === "listening"
                  ? "color-mix(in srgb, var(--accent-red) 18%, transparent)"
                  : voiceState() === "transcribing"
                  ? "color-mix(in srgb, var(--accent-yellow) 16%, transparent)"
                  : "transparent",
              color:
                voiceState() === "listening"
                  ? "var(--accent-red)"
                  : voiceState() === "transcribing"
                  ? "var(--accent-yellow)"
                  : "var(--text-muted)",
              border: "none",
              cursor: voiceState() === "transcribing" ? "wait" : "pointer",
            }}
            onClick={toggleVoiceInput}
            title={
              voiceState() === "listening"
                ? "Stop voice dictation"
                : voiceState() === "transcribing"
                ? "Transcribing audio..."
                : "Voice input (click to dictate)"
            }
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z" />
              <path d="M19 10v2a7 7 0 0 1-14 0v-2" />
              <line x1="12" y1="19" x2="12" y2="22" />
            </svg>
          </button>

          {/* Send / Stop / Queue button - RIGHT */}
          <Show
            when={agentStreaming()}
            fallback={
              <Show
                when={queuedMessages().length > 0}
                fallback={
                  <button
                    class="flex items-center justify-center shrink-0 rounded-lg p-1.5 transition-colors"
                    style={{
                      background: (inputValue().trim() || pastedImages().length > 0)
                        ? (agentMode() === "ask" ? "var(--accent-yellow)" : agentMode() === "plan" ? "var(--accent-blue)" : "var(--accent-primary)")
                        : "var(--bg-hover)",
                      color: (inputValue().trim() || pastedImages().length > 0)
                        ? (agentMode() === "ask" ? "#000" : "#fff")
                        : "var(--text-muted)",
                      border: "none",
                      cursor: (inputValue().trim() || pastedImages().length > 0) ? "pointer" : "default",
                    }}
                    onClick={() => handleSend(false)}
                    disabled={!inputValue().trim() && pastedImages().length === 0}
                    title={
                      agentMode() === "ask" ? "Send (Ask mode — read-only)" :
                      agentMode() === "plan" ? "Send (Plan mode — read-only)" :
                      "Send message"
                    }
                  >
                    <SendIcon />
                  </button>
                }
              >
                <button
                  class="flex items-center justify-center shrink-0 rounded-lg px-2 py-1 transition-colors"
                  style={{
                    background: "var(--accent-primary)",
                    color: "#fff",
                    border: "none",
                    cursor: "pointer",
                    "font-size": "11px",
                    "font-weight": "500",
                  }}
                  onClick={() => handleSend(true)}
                  title="Force send now"
                >
                  {queuedMessages().length}
                  <span style={{ opacity: 0.8, "margin-left": "4px" }}>Force</span>
                </button>
              </Show>
            }
          >
            <button
              class="flex items-center justify-center shrink-0 rounded-lg p-1.5 transition-colors"
              style={{
                background: "var(--accent-red)",
                color: "#fff",
                border: "none",
                cursor: "pointer",
              }}
              onClick={stopAgent}
              title="Stop agent"
            >
              <StopIcon />
            </button>
          </Show>
        </div>

        {/* Status: streaming indicator on its own row (only when active) */}
        <Show when={agentStreaming()}>
          <div
            class="flex items-center gap-2 mt-2 px-1"
            style={{ height: "20px", "font-size": "11px", color: "var(--text-muted)" }}
          >
            <span
              class="inline-block animate-pulse"
              style={{ width: "7px", height: "7px", "border-radius": "50%", background: "var(--accent-yellow)", "flex-shrink": "0" }}
            />
            <span style={{ "font-weight": "500" }}>Running</span>
            <Show when={agentStatus()}>
              <span style={{ opacity: 0.8 }}>· {agentStatus()}</span>
            </Show>
            <button
              class="ml-auto flex items-center gap-1 px-1.5 py-0.5 rounded transition-colors"
              style={{
                background: "color-mix(in srgb, var(--accent-red) 15%, transparent)",
                color: "var(--accent-red)",
                border: "1px solid color-mix(in srgb, var(--accent-red) 30%, transparent)",
                cursor: "pointer",
                "font-size": "10.5px",
                "font-weight": "600",
              }}
              onClick={stopAgent}
              title="Force stop all agent operations"
            >
              <svg width="10" height="10" viewBox="0 0 24 24" fill="currentColor">
                <rect x="6" y="6" width="12" height="12" rx="2"/>
              </svg>
              Stop
            </button>
          </div>
        </Show>

        {/* Control bar: mode (left) + web + tokens (right) */}
        <div
          class="flex flex-row items-center justify-between mt-2 px-1"
          style={{ "font-size": "11px", color: "var(--text-muted)" }}
        >
          {/* Left: mode switcher — pill segmented control matching Code/Review
              and Provider toggles. Each mode has its own accent color so the
              panel border and send button reflect the current mode. */}
          <div class="flex items-center gap-2" style={{ "min-width": "0" }}>
            {(() => {
              const MODES: {
                id: "agent" | "ask" | "plan";
                label: string;
                color: string;
                title: string;
              }[] = [
                { id: "agent", label: "Agent", color: "var(--accent-primary)", title: "Agent mode — can read, edit, and run approved commands" },
                { id: "ask", label: "Ask", color: "var(--accent-yellow)", title: "Ask mode — read-only analysis, no edits or commands" },
                { id: "plan", label: "Plan", color: "var(--accent-blue)", title: "Plan mode — read-only planning before implementation" },
              ];
              return (
                <div
                  class="flex items-center"
                  style={{
                    border: "1px solid var(--border-default)",
                    background: "color-mix(in srgb, var(--bg-base) 70%, transparent)",
                    height: "22px",
                    "border-radius": "999px",
                    padding: "2px",
                    gap: "2px",
                  }}
                  role="tablist"
                  aria-label="Agent mode"
                >
                  <For each={MODES}>
                    {(m) => {
                      const active = () => agentMode() === m.id;
                      return (
                        <button
                          class="flex items-center transition-colors"
                          style={{
                            height: "100%",
                            padding: "0 10px",
                            background: active()
                              ? `color-mix(in srgb, ${m.color} 22%, transparent)`
                              : "transparent",
                            color: active() ? m.color : "var(--text-muted)",
                            border: "none",
                            cursor: "pointer",
                            "font-size": "10.5px",
                            "font-weight": active() ? "700" : "500",
                            "border-radius": "999px",
                            "letter-spacing": "0.01em",
                          }}
                          onClick={() => setAgentMode(m.id)}
                          title={m.title}
                          aria-selected={active()}
                          role="tab"
                        >
                          {m.label}
                        </button>
                      );
                    }}
                  </For>
                </div>
              );
            })()}
            <Show when={agentMode() === "agent"}>
              <button
                class="flex items-center gap-1 px-2 rounded-full transition-colors"
                style={{
                  height: "22px",
                  background:
                    approvalMode() === "semi-auto"
                      ? "color-mix(in srgb, var(--accent-green) 16%, transparent)"
                      : "color-mix(in srgb, var(--bg-base) 70%, transparent)",
                  color:
                    approvalMode() === "semi-auto"
                      ? "var(--accent-green)"
                      : "var(--text-muted)",
                  border: `1px solid ${
                    approvalMode() === "semi-auto"
                      ? "color-mix(in srgb, var(--accent-green) 38%, transparent)"
                      : "var(--border-default)"
                  }`,
                  cursor: "pointer",
                  "font-size": "10.5px",
                  "font-weight": approvalMode() === "semi-auto" ? "600" : "500",
                }}
                onClick={() =>
                  setApprovalMode(approvalMode() === "semi-auto" ? "ask" : "semi-auto")
                }
                title={
                  approvalMode() === "semi-auto"
                    ? "Semi-Auto (Guarded): auto-runs allowlisted workspace commands inside macOS Seatbelt sandbox; always prompts on destructive/network/outside-workspace commands. Click for Ask Each."
                    : "Ask Each: asks confirmation before every non-readonly command. Click to enable Semi-Auto (Guarded)."
                }
              >
                <svg
                  width="11"
                  height="11"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2.2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
                  <Show when={approvalMode() === "semi-auto"}>
                    <polyline points="9 12 11 14 15 10" />
                  </Show>
                </svg>
                <span>{approvalMode() === "semi-auto" ? "Semi-Auto" : "Ask Each"}</span>
              </button>
            </Show>
            <Show when={agentMode() !== "agent"}>
              <span
                style={{
                  color:
                    agentMode() === "ask"
                      ? "var(--accent-yellow)"
                      : "var(--accent-blue)",
                  "font-size": "10px",
                  "font-weight": "600",
                  "text-transform": "uppercase",
                  "letter-spacing": "0.06em",
                  opacity: 0.85,
                }}
              >
                Read-only
              </span>
            </Show>
          </div>

          {/* Right: web search + tokens */}
          <div class="flex items-center gap-2" style={{ "flex-shrink": "0" }}>
            <Show when={settings().aiProvider === "openrouter"}>
              <button
                class="flex items-center gap-1 px-1.5 py-0.5 rounded-md transition-colors"
                style={{
                  color: webSearchEnabled() ? "var(--accent-blue)" : "var(--text-muted)",
                  background: webSearchEnabled() ? "color-mix(in srgb, var(--accent-blue) 12%, transparent)" : "transparent",
                  border: `1px solid ${webSearchEnabled() ? "color-mix(in srgb, var(--accent-blue) 30%, transparent)" : "transparent"}`,
                  cursor: "pointer",
                  "font-size": "11px",
                  "font-weight": "500",
                }}
                onClick={() => setWebSearchEnabled(!webSearchEnabled())}
                title={webSearchEnabled() ? "Web search enabled" : "Enable web search"}
              >
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                  <circle cx="12" cy="12" r="10"/>
                  <line x1="2" y1="12" x2="22" y2="12"/>
                  <path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/>
                </svg>
                <span>Web</span>
              </button>
            </Show>

            <span
              title={(() => {
                const t = agentTokens();
                const cachedStr = (t.cached ?? 0) > 0 ? ` · Cached: ${(t.cached ?? 0).toLocaleString()}` : "";
                const sourceStr = (t.cost ?? 0) > 0 ? " (provider billed)" : " (estimated)";
                return `Prompt: ${t.prompt.toLocaleString()}${cachedStr} · Completion: ${t.completion.toLocaleString()} · Context: ${t.context.toLocaleString()}${sourceStr}`;
              })()}
              style={{ "font-family": "var(--font-mono, monospace)", opacity: 0.75, "font-size": "11px" }}
            >
              {(() => {
                const t = agentTokens();
                const total = t.prompt + t.completion;
                const totalStr = total >= 1000 ? `${(total / 1000).toFixed(1)}k` : `${total}`;
                const s = settings();
                if (s.aiProvider === "ollama") {
                  return `${totalStr} · $0.00`;
                }
                let cost = t.cost ?? 0;
                if (cost <= 0 && total > 0) {
                  // Fallback model-family estimate when provider didn't report usage.cost
                  const m = (s.aiModel || "").toLowerCase();
                  let inRate = 1.0;
                  let outRate = 3.0;
                  if (m.includes(":free")) { inRate = 0; outRate = 0; }
                  else if (m.includes("mako")) { inRate = 0.25; outRate = 1.0; }
                  else if (m.includes("deepseek") || m.includes("glm") || m.includes("qwen") || m.includes("minimax")) { inRate = 0.25; outRate = 0.75; }
                  else if (m.includes("haiku") || m.includes("mini") || m.includes("flash")) { inRate = 0.30; outRate = 1.25; }
                  else if (m.includes("opus")) { inRate = 15.0; outRate = 75.0; }
                  else if (m.includes("claude")) { inRate = 3.0; outRate = 15.0; }
                  else if (m.includes("gemini")) { inRate = 0.50; outRate = 3.0; }
                  else if (m.includes("gpt-")) { inRate = 2.0; outRate = 8.0; }
                  const uncachedPrompt = Math.max(0, t.prompt - (t.cached ?? 0));
                  const cachedPrompt = t.cached ?? 0;
                  cost = (uncachedPrompt * inRate + cachedPrompt * inRate * 0.2 + t.completion * outRate) / 1_000_000;
                }
                const costStr = cost > 0 && cost < 0.01 ? `$${cost.toFixed(4)}` : `$${cost.toFixed(2)}`;
                return `${totalStr} · ${costStr}`;
              })()}
            </span>
          </div>
        </div>
      </div>
    </>
  );
};
