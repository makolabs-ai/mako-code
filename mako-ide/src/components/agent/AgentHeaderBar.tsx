import { Component, Show, type Accessor, type Setter } from "solid-js";
import { projectRoot } from "../../stores/fileStore";
import { settings } from "../../stores/settingsStore";
import type { OpenRouterModel } from "./constants";
import AgentTabs from "./AgentTabs";
import ProviderModelSelector from "./ProviderModelSelector";
import InitProjectBanner from "./InitProjectBanner";
import ModelBrowser from "./ModelBrowser";

export interface AgentHeaderBarProps {
  modelDropdownOpen: Accessor<boolean>;
  setModelDropdownOpen: Setter<boolean>;
  openRouterModels: Accessor<OpenRouterModel[]>;
  fetchOpenRouterModels: () => Promise<void>;
  hasApiKey: Accessor<boolean | null>;
  showSettings: Accessor<boolean>;
  setShowSettings: Setter<boolean>;
  handleProviderChange: (provider: string) => void;
  apiKeyInput: Accessor<string>;
  setApiKeyInput: Setter<string>;
  savingKey: Accessor<boolean>;
  handleSaveApiKey: () => Promise<void>;
  clifInitializing: Accessor<boolean>;
  clifExists: Accessor<boolean | null>;
  clifInitProgress: Accessor<{ step: number; total: number; message: string; elapsed_secs: number }>;
  handleInitProject: () => Promise<void>;
  modelSearch: Accessor<string>;
  setModelSearch: Setter<string>;
  modelProviderFilter: Accessor<string>;
  setModelProviderFilter: Setter<string>;
  modelSort: Accessor<"name" | "price-asc" | "price-desc" | "ctx">;
  setModelSort: Setter<"name" | "price-asc" | "price-desc" | "ctx">;
  fetchingModels: Accessor<boolean>;
  filteredModels: () => OpenRouterModel[];
  ollamaModels: Accessor<{ value: string; label: string }[]>;
  loadingOllamaModels: Accessor<boolean>;
  loadOllamaModels: () => Promise<void>;
  handleModelChange: (model: string) => void;
}

export const AgentHeaderBar: Component<AgentHeaderBarProps> = (props) => {
  const {
    modelDropdownOpen, setModelDropdownOpen, openRouterModels, fetchOpenRouterModels,
    hasApiKey, showSettings, setShowSettings, handleProviderChange,
    apiKeyInput, setApiKeyInput, savingKey, handleSaveApiKey,
    clifInitializing, clifExists, clifInitProgress, handleInitProject,
    modelSearch, setModelSearch, modelProviderFilter, setModelProviderFilter,
    modelSort, setModelSort, fetchingModels, filteredModels,
    ollamaModels, loadingOllamaModels, loadOllamaModels, handleModelChange,
  } = props;

  return (
    <>
      {/* Unified header: tabs (with inline + button) · model chip · init.
          Two chunky rows + a duplicate "+" collapsed into one 32px strip. */}
      <div
        class="flex items-center shrink-0"
        style={{
          "border-bottom": "1px solid var(--border-muted)",
          height: "32px",
          background: "var(--bg-surface)",
          padding: "0 6px",
          gap: "6px",
        }}
      >
        {/* Left: tabs (already includes its own + button) */}
        <div class="flex-1 min-w-0" style={{ display: "flex", "align-items": "center" }}>
          <AgentTabs />
        </div>

        {/* Right: model chip + init project. Provider toggle lives inside
            the model chip's browser now, so we don't duplicate controls. */}
        <ProviderModelSelector
          modelDropdownOpen={modelDropdownOpen}
          setModelDropdownOpen={setModelDropdownOpen}
          openRouterModels={openRouterModels}
          fetchOpenRouterModels={fetchOpenRouterModels}
          hasApiKey={hasApiKey}
          showSettings={showSettings}
          setShowSettings={setShowSettings}
          handleProviderChange={handleProviderChange}
        />

        <Show when={projectRoot() && settings().aiProvider !== "ollama"}>
          <button
            class="flex items-center justify-center shrink-0 rounded-full transition-colors"
            style={{
              width: "22px",
              height: "22px",
              border: "1px solid var(--border-default)",
              background: "var(--bg-hover)",
              color: clifInitializing()
                ? "var(--accent-primary)"
                : clifExists()
                ? "var(--accent-green)"
                : "var(--text-muted)",
              cursor: clifInitializing() ? "default" : "pointer",
            }}
            onMouseEnter={(e) => {
              if (!clifInitializing())
                (e.currentTarget as HTMLElement).style.background = "var(--bg-active)";
            }}
            onMouseLeave={(e) => {
              (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)";
            }}
            onClick={handleInitProject}
            title={
              clifInitializing()
                ? "Analyzing project..."
                : clifExists()
                ? "Re-initialize project context (CLIF.md exists)"
                : "Initialize project context — analyze codebase and write .clif/CLIF.md"
            }
          >
            <Show
              when={clifInitializing()}
              fallback={
                <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z" />
                  <Show when={clifExists()}>
                    <polyline points="9 11 12 14 22 4" />
                  </Show>
                </svg>
              }
            >
              <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="animate-spin">
                <path d="M21 12a9 9 0 1 1-6.219-8.56" />
              </svg>
            </Show>
          </button>
        </Show>
      </div>

      {/* API key input (toggled by key icon) */}
      <Show when={showSettings() && settings().aiProvider !== "ollama"}>
        <div
          class="flex items-center gap-1.5 shrink-0 px-2 py-1.5"
          style={{ "border-bottom": "1px solid var(--border-default)" }}
        >
          <input
            type="password"
            class="flex-1 min-w-0 rounded-md px-2 py-1 outline-none"
            style={{
              background: "var(--bg-base)",
              color: "var(--text-primary)",
              border: "1px solid var(--border-muted)",
              "font-size": "11px",
            }}
            placeholder={settings().aiProvider === "openrouter" ? "sk-or-..." : "API key"}
            value={apiKeyInput()}
            onInput={(e) => setApiKeyInput(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleSaveApiKey();
              if (e.key === "Escape") setShowSettings(false);
            }}
            ref={(el) => setTimeout(() => el.focus(), 50)}
          />
          <button
            class="shrink-0 rounded-md px-2.5 py-1 transition-colors"
            style={{
              background: apiKeyInput().trim() ? "var(--accent-primary)" : "var(--bg-hover)",
              color: apiKeyInput().trim() ? "#fff" : "var(--text-muted)",
              border: "none",
              cursor: apiKeyInput().trim() ? "pointer" : "default",
              "font-size": "11px",
              "font-weight": "500",
            }}
            disabled={!apiKeyInput().trim()}
            onClick={handleSaveApiKey}
          >
            {savingKey() ? "..." : "Save"}
          </button>
        </div>
      </Show>

      {/* Non-blocking init banner — appears at top of messages when scanning */}
      <Show when={clifInitializing()}>
        <InitProjectBanner progress={clifInitProgress()} />
      </Show>

      {/* placeholder for future ready indicator */}

      {/* Model browser — full overlay over chat when open */}
      <Show when={modelDropdownOpen()}>
        <ModelBrowser
          modelSearch={modelSearch}
          setModelSearch={setModelSearch}
          modelSort={modelSort}
          setModelSort={setModelSort}
          modelProviderFilter={modelProviderFilter}
          setModelProviderFilter={setModelProviderFilter}
          openRouterModels={openRouterModels}
          ollamaModels={ollamaModels}
          fetchingModels={fetchingModels}
          loadingOllamaModels={loadingOllamaModels}
          loadOllamaModels={loadOllamaModels}
          filteredModels={filteredModels}
          handleModelChange={handleModelChange}
          setModelDropdownOpen={setModelDropdownOpen}
          handleProviderChange={handleProviderChange}
        />
      </Show>


    </>
  );
};
