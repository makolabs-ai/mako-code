import { Component, For, Show, createSignal, createEffect, onCleanup } from "solid-js";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { aiChat, getApiKey } from "../../lib/tauri";
import { settings } from "../../stores/settingsStore";
import { showInlineAi, setShowInlineAi, editorCursor } from "../../stores/uiStore";
import { activeFile } from "../../stores/fileStore";

export interface InlineAiApplyPayload {
  code: string;
  startLine: number;
  endLine: number;
  isReplace: boolean;
}

interface InlineAiWidgetProps {
  getSelectionContext: () => {
    selectedText: string;
    startLine: number;
    endLine: number;
    beforeContext: string;
    afterContext: string;
    language: string;
    filePath: string;
  } | null;
  onApply: (payload: InlineAiApplyPayload) => void;
}

const QUICK_CHIPS = [
  { label: "Refactor", prompt: "Refactor this code to be cleaner, more idiomatic, and easier to read." },
  { label: "Fix bugs", prompt: "Find and fix any bugs, edge cases, or potential null/error issues." },
  { label: "Add types", prompt: "Add strict, accurate type annotations and interfaces." },
  { label: "Optimize", prompt: "Optimize performance and reduce unnecessary allocations or re-renders." },
  { label: "Document", prompt: "Add concise, helpful docstrings and comments explaining why." },
];

function stripCodeFences(raw: string): string {
  const trimmed = raw.trim();
  const match = trimmed.match(/^```[a-zA-Z0-9_-]*\n([\s\S]*?)\n```$/);
  if (match) return match[1];
  if (trimmed.startsWith("```")) {
    const firstNl = trimmed.indexOf("\n");
    const lastFence = trimmed.lastIndexOf("```");
    if (firstNl !== -1 && lastFence > firstNl) {
      return trimmed.slice(firstNl + 1, lastFence);
    }
  }
  return trimmed;
}

const InlineAiWidget: Component<InlineAiWidgetProps> = (props) => {
  let inputRef: HTMLInputElement | undefined;

  const [prompt, setPrompt] = createSignal("");
  const [generating, setGenerating] = createSignal(false);
  const [generatedCode, setGeneratedCode] = createSignal("");
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [targetRange, setTargetRange] = createSignal<{
    startLine: number;
    endLine: number;
    original: string;
    isReplace: boolean;
  } | null>(null);

  let unlistenStream: UnlistenFn | null = null;
  let unlistenErr: UnlistenFn | null = null;

  function cleanupListeners() {
    unlistenStream?.();
    unlistenErr?.();
    unlistenStream = null;
    unlistenErr = null;
  }

  function close() {
    cleanupListeners();
    setGenerating(false);
    setGeneratedCode("");
    setErrorMsg(null);
    setPrompt("");
    setTargetRange(null);
    setShowInlineAi(false);
  }

  onCleanup(cleanupListeners);

  createEffect(() => {
    if (showInlineAi()) {
      setErrorMsg(null);
      setGeneratedCode("");
      const ctx = props.getSelectionContext();
      if (ctx) {
        setTargetRange({
          startLine: ctx.startLine,
          endLine: ctx.endLine,
          original: ctx.selectedText,
          isReplace: ctx.selectedText.length > 0,
        });
      }
      setTimeout(() => inputRef?.focus(), 15);
    }
  });

  async function runGeneration(instructionText?: string) {
    const instr = (instructionText ?? prompt()).trim();
    if (!instr || generating()) return;

    const ctx = props.getSelectionContext();
    if (!ctx) return;

    const provider = settings().aiProvider;
    const model = settings().aiModel;
    const apiKey = provider === "ollama" ? null : await getApiKey(provider).catch(() => null);
    if (provider !== "ollama" && !apiKey) {
      setErrorMsg(`No API key set for ${provider}. Open the Agent panel to add your key.`);
      return;
    }

    setTargetRange({
      startLine: ctx.startLine,
      endLine: ctx.endLine,
      original: ctx.selectedText,
      isReplace: ctx.selectedText.length > 0,
    });
    setGenerating(true);
    setGeneratedCode("");
    setErrorMsg(null);
    cleanupListeners();

    let rawBuffer = "";

    unlistenStream = await listen<string>("ai_stream", (ev) => {
      const chunk = ev.payload;
      if (chunk === "[DONE]") {
        cleanupListeners();
        setGenerating(false);
        setGeneratedCode(stripCodeFences(rawBuffer));
        return;
      }
      rawBuffer += chunk;
      setGeneratedCode(stripCodeFences(rawBuffer));
    });

    unlistenErr = await listen<string>("ai_stream_error", (ev) => {
      cleanupListeners();
      setGenerating(false);
      setErrorMsg(ev.payload);
    });

    const systemPrompt = [
      "You are an expert inline code editor.",
      "Output ONLY the replacement code (or code to insert at the cursor). Do NOT include explanations, prose, or markdown fences.",
      "Preserve existing indentation, style, and conventions.",
    ].join(" ");

    const userPrompt = ctx.selectedText
      ? `File: ${ctx.filePath} (${ctx.language})\nInstruction: ${instr}\n\nCode before selection:\n${ctx.beforeContext}\n\nSelected code to replace (lines ${ctx.startLine}-${ctx.endLine}):\n${ctx.selectedText}\n\nCode after selection:\n${ctx.afterContext}`
      : `File: ${ctx.filePath} (${ctx.language})\nInstruction: ${instr}\n\nCode before cursor (line ${ctx.startLine}):\n${ctx.beforeContext}\n\nCode after cursor:\n${ctx.afterContext}`;

    try {
      await aiChat(
        [
          { role: "system", content: systemPrompt },
          { role: "user", content: userPrompt },
        ],
        model,
        apiKey,
        provider
      );
    } catch (e) {
      cleanupListeners();
      setGenerating(false);
      setErrorMsg(String(e));
    }
  }

  function accept() {
    const code = generatedCode();
    const range = targetRange();
    if (!code || !range) return;
    props.onApply({
      code,
      startLine: range.startLine,
      endLine: range.endLine,
      isReplace: range.isReplace,
    });
    close();
  }

  const rangeLabel = () => {
    const r = targetRange();
    const cur = editorCursor();
    const name = activeFile()?.name || "file";
    if (r && r.isReplace) {
      return `${name} · Lines ${r.startLine}–${r.endLine}`;
    }
    return `${name} · Line ${cur.line}`;
  };

  return (
    <Show when={showInlineAi()}>
      <div
        class="absolute top-3 left-1/2 -translate-x-1/2 z-40 w-[min(600px,calc(100%-32px))] rounded-xl overflow-hidden animate-modal-in"
        style={{
          background: "var(--bg-overlay)",
          border: "1px solid color-mix(in srgb, var(--accent-primary) 45%, var(--border-default))",
          "box-shadow": "0 18px 48px rgba(0,0,0,0.45)",
          "backdrop-filter": "blur(18px)",
          "-webkit-backdrop-filter": "blur(18px)",
        }}
      >
        {/* Header bar */}
        <div
          class="flex items-center justify-between px-3 py-1.5 text-[11px]"
          style={{
            background: "color-mix(in srgb, var(--accent-primary) 10%, transparent)",
            "border-bottom": "1px solid var(--border-muted)",
          }}
        >
          <div class="flex items-center gap-2">
            <span
              class="inline-block rounded-full"
              style={{ width: "6px", height: "6px", background: "var(--accent-primary)" }}
            />
            <span class="font-semibold" style={{ color: "var(--accent-primary)" }}>
              Inline AI Edit
            </span>
            <span style={{ color: "var(--text-muted)", "font-family": "var(--font-mono)" }}>
              {rangeLabel()}
            </span>
          </div>
          <button
            class="text-xs px-1.5 py-0.5 rounded transition-colors"
            style={{ color: "var(--text-muted)", background: "transparent", border: "none", cursor: "pointer" }}
            onClick={close}
            title="Close (Esc)"
          >
            Esc
          </button>
        </div>

        {/* Input row */}
        <div class="flex items-center gap-2 px-3 py-2">
          <input
            ref={inputRef}
            type="text"
            class="flex-1 bg-transparent outline-none text-xs"
            style={{ color: "var(--text-primary)", border: "none", "font-family": "var(--font-sans)" }}
            placeholder="Describe what to change or generate... (Enter to run)"
            value={prompt()}
            onInput={(e) => setPrompt(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                close();
              } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && generatedCode() && !generating()) {
                e.preventDefault();
                accept();
              } else if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                void runGeneration();
              }
            }}
          />
          <Show
            when={!generating()}
            fallback={
              <span class="text-[11px] font-medium px-2" style={{ color: "var(--accent-yellow)" }}>
                Generating…
              </span>
            }
          >
            <button
              class="px-2.5 py-1 rounded-md text-[11px] font-semibold transition-colors"
              style={{
                background: prompt().trim() ? "var(--accent-primary)" : "var(--bg-hover)",
                color: prompt().trim() ? "var(--accent-text, #fff)" : "var(--text-muted)",
                border: "none",
                cursor: prompt().trim() ? "pointer" : "default",
              }}
              disabled={!prompt().trim()}
              onClick={() => void runGeneration()}
            >
              Generate
            </button>
          </Show>
        </div>

        {/* Quick action chips */}
        <Show when={!generatedCode() && !generating()}>
          <div class="flex items-center gap-1.5 px-3 pb-2 flex-wrap">
            <For each={QUICK_CHIPS}>
              {(chip) => (
                <button
                  class="px-2 py-0.5 rounded-full text-[10.5px] transition-colors"
                  style={{
                    background: "var(--bg-hover)",
                    color: "var(--text-secondary)",
                    border: "1px solid var(--border-default)",
                    cursor: "pointer",
                  }}
                  onMouseEnter={(e) => {
                    (e.currentTarget as HTMLElement).style.borderColor = "var(--accent-primary)";
                    (e.currentTarget as HTMLElement).style.color = "var(--text-primary)";
                  }}
                  onMouseLeave={(e) => {
                    (e.currentTarget as HTMLElement).style.borderColor = "var(--border-default)";
                    (e.currentTarget as HTMLElement).style.color = "var(--text-secondary)";
                  }}
                  onClick={() => {
                    setPrompt(chip.prompt);
                    void runGeneration(chip.prompt);
                  }}
                >
                  {chip.label}
                </button>
              )}
            </For>
          </div>
        </Show>

        {/* Error */}
        <Show when={errorMsg()}>
          <div
            class="px-3 py-2 text-xs"
            style={{
              background: "color-mix(in srgb, var(--accent-red) 12%, transparent)",
              color: "var(--accent-red)",
              "border-top": "1px solid color-mix(in srgb, var(--accent-red) 30%, transparent)",
            }}
          >
            {errorMsg()}
          </div>
        </Show>

        {/* Live preview + Accept / Discard */}
        <Show when={generatedCode()}>
          <div style={{ "border-top": "1px solid var(--border-muted)" }}>
            <pre
              class="p-3 m-0 overflow-auto text-[11px]"
              style={{
                background: "var(--bg-base)",
                color: "var(--text-primary)",
                "font-family": "var(--font-mono)",
                "max-height": "220px",
                "line-height": "1.5",
              }}
            >
              {generatedCode()}
            </pre>
            <div
              class="flex items-center justify-between px-3 py-2"
              style={{
                background: "var(--bg-surface)",
                "border-top": "1px solid var(--border-muted)",
              }}
            >
              <span class="text-[10.5px]" style={{ color: "var(--text-muted)" }}>
                ⌘↵ to apply (undoable with ⌘Z)
              </span>
              <div class="flex items-center gap-2">
                <button
                  class="px-2.5 py-1 rounded-md text-[11px] font-medium"
                  style={{
                    background: "var(--bg-hover)",
                    color: "var(--text-secondary)",
                    border: "1px solid var(--border-default)",
                    cursor: "pointer",
                  }}
                  onClick={close}
                >
                  Discard
                </button>
                <button
                  class="px-3 py-1 rounded-md text-[11px] font-semibold"
                  style={{
                    background: "var(--accent-green)",
                    color: "#fff",
                    border: "none",
                    cursor: generating() ? "wait" : "pointer",
                    opacity: generating() ? 0.6 : 1,
                  }}
                  disabled={generating()}
                  onClick={accept}
                >
                  Accept Edit
                </button>
              </div>
            </div>
          </div>
        </Show>
      </div>
    </Show>
  );
};

export default InlineAiWidget;
