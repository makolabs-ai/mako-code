import { Component, For, Show } from "solid-js";
import { openFiles, activeFilePath, setActiveFilePath, closeFile, closeOtherFiles, closeAllFiles, closeFilesToRight, openPreview } from "../../stores/fileStore";
import { setShowCommandPalette } from "../../stores/uiStore";
import Tab from "./Tab";

const TabBar: Component = () => {
  return (
    <Show when={openFiles.length > 0}>
      <div
        class="flex items-center w-full min-w-0 select-none"
        style={{
          height: "var(--tab-height, 34px)",
          "min-height": "var(--tab-height, 34px)",
          background: "var(--bg-surface)",
          "border-bottom": "1px solid var(--border-default)",
        }}
      >
        <div class="flex items-center flex-1 min-w-0 h-full overflow-x-auto overflow-y-hidden scrollbar-hide">
          <For each={openFiles}>
            {(file) => {
              // Get actual file path (strip ::diff suffix if present)
              const actualPath = file.path.replace(/::diff$/, "");
              const isMarkdown = actualPath.endsWith(".md");
              return (
                <Tab
                  file={file}
                  isActive={activeFilePath() === file.path}
                  onSelect={() => setActiveFilePath(file.path)}
                  onClose={() => closeFile(file.path)}
                  onCloseOthers={() => closeOtherFiles(file.path)}
                  onCloseAll={() => closeAllFiles()}
                  onCloseToRight={() => closeFilesToRight(file.path)}
                  onPreview={!file.isPreview && !file.isBrowser && isMarkdown ? () => openPreview(actualPath) : undefined}
                />
              );
            }}
          </For>
        </div>

        {/* Quick Open button at right edge of tab strip */}
        <button
          class="flex items-center justify-center shrink-0 h-full px-2.5 transition-colors"
          style={{
            color: "var(--text-muted)",
            background: "transparent",
            border: "none",
            "border-left": "1px solid var(--border-muted)",
            cursor: "pointer",
          }}
          onMouseEnter={(e) => {
            (e.currentTarget as HTMLElement).style.color = "var(--text-primary)";
            (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)";
          }}
          onMouseLeave={(e) => {
            (e.currentTarget as HTMLElement).style.color = "var(--text-muted)";
            (e.currentTarget as HTMLElement).style.background = "transparent";
          }}
          onClick={() => setShowCommandPalette(true)}
          title="Quick Open / Command Palette (⌘⇧P)"
        >
          <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="11" cy="11" r="8" />
            <line x1="21" y1="21" x2="16.65" y2="16.65" />
          </svg>
        </button>
      </div>
    </Show>
  );
};

export default TabBar;
