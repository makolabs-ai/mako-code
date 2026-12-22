import { Component, Show, createSignal, lazy, Suspense } from "solid-js";
import { projectRoot, refreshFileTree } from "../../stores/fileStore";
import { changedFiles, isGitRepo, refreshGitStatus } from "../../stores/gitStore";
import { SidebarToolbarButton } from "../ui";
import { sidebarTab, setSidebarTab } from "../../stores/uiStore";
import SearchPanel from "../explorer/SearchPanel";
import DebugPanel from "./DebugPanel";
import { debugEvents } from "../../stores/debugStore";
import { GitBranchIcon, RefreshIcon } from "./SidebarIcons";
import { SidebarGitPanel } from "./SidebarGitPanel";
import { SidebarReviewPanel } from "./SidebarReviewPanel";

const FileTree = lazy(() => import("../explorer/FileTree"));

const RightSidebar: Component<{ onOpenFolder?: () => void; onCloneRepo?: () => void; onOpenRecent?: (path: string) => void }> = (props) => {
  const activeTab = sidebarTab;
  const setActiveTab = setSidebarTab;
  const [creatingType, setCreatingType] = createSignal<"file" | "folder" | null>(null);
  const [searchQuery, setSearchQuery] = createSignal("");

  return (
    <div
      class="flex flex-col h-full overflow-hidden"
      style={{
        background: "var(--bg-surface)",
        "border-left": "1px solid var(--border-default)",
        "font-size": "var(--ui-font-size)",
      }}
    >
      {/* Tab buttons */}
      <div
        class="flex shrink-0"
        style={{
          "border-bottom": "1px solid var(--border-default)",
          height: "36px",
        }}
      >
        <button
          class="flex-1 flex items-center justify-center gap-1 px-1 font-medium transition-colors text-[11px] min-w-0"
          style={{
            color: activeTab() === "files" ? "var(--text-primary)" : "var(--text-muted)",
            background: activeTab() === "files" ? "var(--bg-base)" : "transparent",
            "border-top": "none",
            "border-left": "none",
            "border-right": "none",
            "border-bottom": activeTab() === "files" ? "2px solid var(--accent-primary)" : "2px solid transparent",
            cursor: "pointer",
          }}
          onClick={() => setActiveTab("files")}
          title="Files Explorer"
        >
          <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
            <path d="M13 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9Z" />
            <polyline points="13 2 13 9 20 9" />
          </svg>
          <Show when={activeTab() === "files"}><span class="truncate">Files</span></Show>
        </button>
        <button
          class="flex-1 flex items-center justify-center gap-1 px-1 font-medium transition-colors text-[11px] min-w-0"
          style={{
            color: activeTab() === "search" ? "var(--text-primary)" : "var(--text-muted)",
            background: activeTab() === "search" ? "var(--bg-base)" : "transparent",
            "border-top": "none",
            "border-left": "none",
            "border-right": "none",
            "border-bottom": activeTab() === "search" ? "2px solid var(--accent-primary)" : "2px solid transparent",
            cursor: "pointer",
          }}
          onClick={() => setActiveTab("search")}
          title="Search in Workspace (⌘⇧F)"
        >
          <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
            <circle cx="11" cy="11" r="8" /><line x1="21" y1="21" x2="16.65" y2="16.65" />
          </svg>
          <Show when={activeTab() === "search"}><span class="truncate">Search</span></Show>
        </button>
        <button
          class="flex-1 flex items-center justify-center gap-1 px-1 font-medium transition-colors text-[11px] min-w-0"
          style={{
            color: activeTab() === "git" ? "var(--text-primary)" : "var(--text-muted)",
            background: activeTab() === "git" ? "var(--bg-base)" : "transparent",
            "border-top": "none",
            "border-left": "none",
            "border-right": "none",
            "border-bottom": activeTab() === "git" ? "2px solid var(--accent-primary)" : "2px solid transparent",
            cursor: "pointer",
          }}
          onClick={() => {
            setActiveTab("git");
            refreshGitStatus();
          }}
          title="Source Control"
        >
          <GitBranchIcon />
          <Show when={activeTab() === "git"}><span class="truncate">Git</span></Show>
          <Show when={changedFiles.length > 0}>
            <span
              class="flex items-center justify-center rounded-full shrink-0"
              style={{
                "min-width": "14px",
                height: "14px",
                "font-size": "9px",
                background: "var(--accent-primary)",
                color: "var(--accent-text, #fff)",
                "padding-left": "3px",
                "padding-right": "3px",
              }}
            >
              {changedFiles.length}
            </span>
          </Show>
        </button>
        <button
          class="flex-1 flex items-center justify-center gap-1 px-1 font-medium transition-colors text-[11px] min-w-0"
          style={{
            color: activeTab() === "analyze" ? "var(--text-primary)" : "var(--text-muted)",
            background: activeTab() === "analyze" ? "var(--bg-base)" : "transparent",
            "border-top": "none",
            "border-left": "none",
            "border-right": "none",
            "border-bottom": activeTab() === "analyze" ? "2px solid var(--accent-primary)" : "2px solid transparent",
            cursor: "pointer",
          }}
          onClick={() => setActiveTab("analyze")}
          title="Security & AI Review"
        >
          <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
            <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
            <path d="M9 12l2 2 4-4" />
          </svg>
          <Show when={activeTab() === "analyze"}><span class="truncate">Review</span></Show>
        </button>
        <button
          class="flex-1 flex items-center justify-center gap-1 px-1 font-medium transition-colors text-[11px] min-w-0"
          style={{
            color: activeTab() === "debug" ? "var(--text-primary)" : "var(--text-muted)",
            background: activeTab() === "debug" ? "var(--bg-base)" : "transparent",
            "border-top": "none",
            "border-left": "none",
            "border-right": "none",
            "border-bottom": activeTab() === "debug" ? "2px solid var(--accent-primary)" : "2px solid transparent",
            cursor: "pointer",
          }}
          onClick={() => setActiveTab("debug")}
          title="Agent Debug Logs & Live Commands"
        >
          <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
            <polyline points="4 17 10 11 4 5" />
            <line x1="12" y1="19" x2="20" y2="19" />
          </svg>
          <Show when={activeTab() === "debug"}><span class="truncate">Debug</span></Show>
          <Show when={debugEvents.some((e) => e.status === "running")}>
            <span class="rounded-full animate-pulse shrink-0" style={{ width: "6px", height: "6px", background: "var(--accent-yellow)" }} />
          </Show>
        </button>
      </div>

      {/* Panel content */}
      <div class={`min-h-0 flex-1 ${activeTab() === "files" || activeTab() === "git" || activeTab() === "search" || activeTab() === "debug" ? "overflow-hidden flex flex-col" : "overflow-y-auto"}`}>
        <Show when={activeTab() === "debug"}>
          <DebugPanel />
        </Show>
        <Show when={activeTab() === "search"}>
          <SearchPanel />
        </Show>
        <Show when={activeTab() === "files"}>
          <Show when={projectRoot()}>
            <div
              class="flex items-center justify-end shrink-0 px-2 py-1 gap-0.5"
              style={{ "border-bottom": "1px solid var(--border-muted)" }}
            >
              {/* New File */}
              <button
                class="flex items-center justify-center rounded p-1 transition-colors"
                style={{ color: "var(--text-muted)", cursor: "pointer" }}
                onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.color = "var(--text-primary)"; (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.color = "var(--text-muted)"; (e.currentTarget as HTMLElement).style.background = "transparent"; }}
                onClick={() => setCreatingType("file")}
                title="New File"
              >
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z" />
                  <polyline points="14 2 14 8 20 8" />
                  <line x1="12" y1="18" x2="12" y2="12" />
                  <line x1="9" y1="15" x2="15" y2="15" />
                </svg>
              </button>
              {/* New Folder */}
              <button
                class="flex items-center justify-center rounded p-1 transition-colors"
                style={{ color: "var(--text-muted)", cursor: "pointer" }}
                onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.color = "var(--text-primary)"; (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.color = "var(--text-muted)"; (e.currentTarget as HTMLElement).style.background = "transparent"; }}
                onClick={() => setCreatingType("folder")}
                title="New Folder"
              >
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M12 10v6M9 13h6" />
                  <path d="M10 4H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-8l-2-2z" />
                </svg>
              </button>
              {/* Refresh */}
              <button
                class="flex items-center justify-center rounded p-1 transition-colors"
                style={{ color: "var(--text-muted)", cursor: "pointer" }}
                onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.color = "var(--text-primary)"; (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.color = "var(--text-muted)"; (e.currentTarget as HTMLElement).style.background = "transparent"; }}
                onClick={() => { refreshFileTree(); refreshGitStatus(); }}
                title="Refresh file tree"
              >
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <polyline points="23 4 23 10 17 10" />
                  <polyline points="1 20 1 14 7 14" />
                  <path d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10" />
                  <path d="M20.49 15a9 9 0 0 1-14.85 3.36L1 14" />
                </svg>
              </button>
            </div>
          </Show>
          <Show when={projectRoot()}>
            <div class="shrink-0 px-2 py-1" style={{ "border-bottom": "1px solid var(--border-muted)" }}>
              <div class="flex items-center gap-1.5 rounded px-2 py-1" style={{ background: "var(--bg-base)", border: "1px solid var(--border-default)" }}>
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="var(--text-muted)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
                  <circle cx="11" cy="11" r="8" /><line x1="21" y1="21" x2="16.65" y2="16.65" />
                </svg>
                <input
                  type="text"
                  class="flex-1 min-w-0 outline-none bg-transparent"
                  style={{ color: "var(--text-primary)", border: "none", "font-size": "inherit" }}
                  placeholder="Search files..."
                  value={searchQuery()}
                  onInput={(e) => setSearchQuery(e.currentTarget.value)}
                  onKeyDown={(e) => { if (e.key === "Escape") { setSearchQuery(""); (e.currentTarget as HTMLInputElement).blur(); } }}
                />
                <Show when={searchQuery()}>
                  <button
                    class="shrink-0 flex items-center justify-center"
                    style={{ color: "var(--text-muted)", cursor: "pointer" }}
                    onClick={() => setSearchQuery("")}
                  >
                    <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                      <line x1="18" y1="6" x2="6" y2="18" /><line x1="6" y1="6" x2="18" y2="18" />
                    </svg>
                  </button>
                </Show>
              </div>
            </div>
          </Show>
          <Suspense>
            <FileTree
              onOpenFolder={props.onOpenFolder}
              onCloneRepo={props.onCloneRepo}
              onOpenRecent={props.onOpenRecent}
              creatingType={creatingType()}
              onCreateDone={() => setCreatingType(null)}
              searchQuery={searchQuery()}
            />
          </Suspense>
        </Show>


        <Show when={activeTab() === "git"}>
          <SidebarGitPanel />
        </Show>

        {/* Analyze Tab - Security + AI combined */}
        <Show when={activeTab() === "analyze"}>
          <SidebarReviewPanel />
        </Show>
      </div>
    </div>
  );
};

export default RightSidebar;
