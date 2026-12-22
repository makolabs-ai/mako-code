import { Component, Show, For, createMemo } from "solid-js";
import { settings } from "../../stores/settingsStore";
import { activeFile } from "../../stores/fileStore";
import { SparkleIcon } from "./icons";

interface EmptyStateProps {
  hasApiKey: () => boolean | null;
  makoInitializing: () => boolean;
  projectRoot: () => string | null;
  onSelectPrompt?: (text: string, autoSend?: boolean) => void;
  onOpenApiKey?: () => void;
}

const EmptyState: Component<EmptyStateProps> = (props) => {
  const intents = createMemo(() => {
    const af = activeFile();
    const fileName = af && !af.isBrowser ? af.name : null;
    const list: { title: string; subtitle: string; prompt: string; autoSend?: boolean }[] = [];
    if (fileName) {
      list.push(
        {
          title: `Explain ${fileName}`,
          subtitle: "Walk through architecture & data flow",
          prompt: `Explain \`${af!.path}\` clearly — its responsibilities, key symbols, and edge cases.`,
          autoSend: true,
        },
        {
          title: `Audit ${fileName}`,
          subtitle: "Find bugs, race conditions & edge cases",
          prompt: `Audit \`${af!.path}\` for bugs, UI/UX issues, error-handling gaps, and suggest fixes.`,
          autoSend: true,
        },
      );
    }
    if (props.projectRoot()) {
      list.push(
        {
          title: "Architecture overview",
          subtitle: "Map entry points, stores & modules",
          prompt: "Explore this repository and give me a concise architectural overview of the main modules and entry points.",
          autoSend: true,
        },
        {
          title: "Write tests",
          subtitle: fileName ? `Add tests for ${fileName}` : "Identify & test critical paths",
          prompt: fileName
            ? `Write comprehensive unit tests for \`${af!.path}\` following the project's existing test setup.`
            : "Identify the highest-impact untested logic in this workspace and propose or add unit tests.",
          autoSend: false,
        },
      );
    }
    return list;
  });

  return (
    <div class="flex flex-col items-center justify-center h-full gap-4 px-5 py-6 overflow-y-auto">
      <div
        class="rounded-2xl p-3 flex items-center justify-center"
        style={{
          background: "color-mix(in srgb, var(--accent-primary) 14%, var(--bg-base))",
          border: "1px solid color-mix(in srgb, var(--accent-primary) 28%, transparent)",
          color: "var(--accent-primary)",
        }}
      >
        <SparkleIcon />
      </div>

      <Show
        when={props.hasApiKey() || settings().aiProvider === "ollama"}
        fallback={
          <div class="flex flex-col items-center gap-2.5 max-w-[280px]">
            <p
              class="text-center"
              style={{ color: "var(--text-primary)", "font-size": "14px", "font-weight": "600" }}
            >
              Connect an AI provider
            </p>
            <p
              class="text-center"
              style={{ color: "var(--text-muted)", "font-size": "12px", "line-height": "1.5" }}
            >
              Add an OpenRouter API key or switch to local Ollama in the model picker above.
            </p>
            <Show when={props.onOpenApiKey}>
              <button
                class="mt-1 px-3.5 py-1.5 rounded-lg text-xs font-semibold transition-colors"
                style={{
                  background: "var(--accent-primary)",
                  color: "var(--accent-text, #fff)",
                  border: "none",
                  cursor: "pointer",
                }}
                onClick={() => props.onOpenApiKey?.()}
              >
                Enter API Key
              </button>
            </Show>
            <Show when={settings().aiProvider === "openrouter"}>
              <p class="text-center" style={{ color: "var(--text-muted)", "font-size": "11px" }}>
                Get a key at openrouter.ai
              </p>
            </Show>
          </div>
        }
      >
        <div class="flex flex-col items-center gap-1 max-w-[300px]">
          <p class="text-center font-semibold" style={{ color: "var(--text-primary)", "font-size": "13px" }}>
            <Show when={props.makoInitializing()} fallback="What should we build next?">
              Scanning your codebase...
            </Show>
          </p>
          <p class="text-center" style={{ color: "var(--text-muted)", "font-size": "11.5px", "line-height": "1.45" }}>
            Use <span class="kbd-pill">@</span> to attach files, <span class="kbd-pill">/</span> for workflows, or <span class="kbd-pill">⌘K</span> inline in the editor.
          </p>
        </div>

        <Show when={!props.projectRoot()}>
          <p class="text-center" style={{ color: "var(--accent-yellow)", "font-size": "11.5px" }}>
            Open a project folder to enable file & terminal tools.
          </p>
        </Show>

        {/* Actionable workflow cards */}
        <Show when={intents().length > 0 && props.onSelectPrompt}>
          <div class="flex flex-col gap-1.5 w-full max-w-[320px] mt-1">
            <For each={intents()}>
              {(item) => (
                <button
                  class="flex flex-col gap-0.5 px-3 py-2 rounded-xl text-left transition-all"
                  style={{
                    background: "var(--bg-base)",
                    border: "1px solid var(--border-default)",
                    cursor: "pointer",
                  }}
                  onMouseEnter={(e) => {
                    (e.currentTarget as HTMLElement).style.borderColor = "var(--accent-primary)";
                    (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)";
                  }}
                  onMouseLeave={(e) => {
                    (e.currentTarget as HTMLElement).style.borderColor = "var(--border-default)";
                    (e.currentTarget as HTMLElement).style.background = "var(--bg-base)";
                  }}
                  onClick={() => props.onSelectPrompt?.(item.prompt, item.autoSend)}
                >
                  <span class="text-xs font-medium truncate" style={{ color: "var(--text-primary)" }}>
                    {item.title}
                  </span>
                  <span class="text-[11px] truncate" style={{ color: "var(--text-muted)" }}>
                    {item.subtitle}
                  </span>
                </button>
              )}
            </For>
          </div>
        </Show>
      </Show>
    </div>
  );
};

export default EmptyState;
