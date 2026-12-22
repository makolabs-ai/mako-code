import { Component, Show, For, lazy, Suspense } from "solid-js";
import { activeFile, openFiles, projectRoot, getRecentFolders } from "../../stores/fileStore";
import { openCommandPalette, showPanel, setSidebarTab } from "../../stores/uiStore";
import Breadcrumbs from "../editor/Breadcrumbs";
import { t } from "../../lib/i18n";

const TabBar = lazy(() => import("../editor/TabBar"));
const MonacoEditor = lazy(() => import("../editor/MonacoEditor"));
const MarkdownPreview = lazy(() => import("../editor/MarkdownPreview"));
const BrowserPanel = lazy(() => import("../editor/BrowserPanel"));
const DiffView = lazy(() => import("../editor/DiffView"));
const ImageViewer = lazy(() => import("../editor/ImageViewer"));
const PdfViewer = lazy(() => import("../editor/PdfViewer"));

interface EditorAreaProps {
  onOpenFolder?: () => void;
  onCloneRepo?: () => void;
  onOpenRecent?: (path: string) => void;
}

const EmptyState: Component<EditorAreaProps> = (props) => {
  const recent = () => getRecentFolders().slice(0, 4);

  return (
    <div
      class="flex flex-col items-center justify-center h-full select-none overflow-y-auto p-8"
      style={{ background: "var(--bg-base)" }}
    >
      <div class="flex flex-col items-center max-w-[480px] w-full gap-6">
        {/* Brand header */}
        <div class="flex flex-col items-center gap-2.5 text-center">
          <svg
            width="48"
            height="48"
            viewBox="0 0 32 32"
            fill="none"
            xmlns="http://www.w3.org/2000/svg"
            style={{ "border-radius": "12px" }}
          >
            <defs>
              <linearGradient id="makoEmptyBg" x1="0" y1="0" x2="32" y2="32" gradientUnits="userSpaceOnUse">
                <stop offset="0" stop-color="#0A2463" />
                <stop offset="0.55" stop-color="#14399E" />
                <stop offset="1" stop-color="#1D4ED8" />
              </linearGradient>
            </defs>
            <rect width="32" height="32" rx="7" fill="url(#makoEmptyBg)" />
            <path d="M7 23.5L13.2 8.5H16.6L14.2 15.8L20.8 8.5H25L22.5 23.5H19.1L20.7 13.8L14.3 20.9H11.9L13.2 14.3L10.3 23.5H7Z" fill="#FAF9F5" />
            <path d="M21.4 8.5H25L24.4 12.1L21.4 8.5Z" fill="#111110" />
          </svg>
          <div>
            <h1 class="text-base font-semibold" style={{ color: "var(--text-primary)" }}>
              {projectRoot() ? t("welcome.ready") : "Mako Code"}
            </h1>
            <p class="text-xs mt-1" style={{ color: "var(--text-muted)" }}>
              {projectRoot()
                ? t("welcome.subtitleReady")
                : t("welcome.subtitleEmpty")}
            </p>
          </div>
        </div>

        {/* Primary Action Cards */}
        <div class="grid grid-cols-2 gap-2.5 w-full">
          <Show
            when={!projectRoot()}
            fallback={
              <button
                class="flex items-center gap-2.5 p-3 rounded-xl text-left transition-all"
                style={{
                  background: "var(--bg-surface)",
                  border: "1px solid var(--border-default)",
                  cursor: "pointer",
                }}
                onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--accent-primary)"; }}
                onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--border-default)"; }}
                onClick={() => openCommandPalette("files")}
              >
                <span
                  class="flex items-center justify-center rounded-lg shrink-0"
                  style={{ width: "30px", height: "30px", background: "color-mix(in srgb, var(--accent-primary) 16%, transparent)", color: "var(--accent-primary)" }}
                >
                  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <circle cx="11" cy="11" r="8" /><line x1="21" y1="21" x2="16.65" y2="16.65" />
                  </svg>
                </span>
                <div class="min-w-0">
                  <div class="text-xs font-semibold" style={{ color: "var(--text-primary)" }}>{t("welcome.quickOpen")}</div>
                  <div class="text-[11px]" style={{ color: "var(--text-muted)" }}>{t("welcome.quickOpenHint")}</div>
                </div>
              </button>
            }
          >
            <button
              class="flex items-center gap-2.5 p-3 rounded-xl text-left transition-all"
              style={{
                background: "color-mix(in srgb, var(--accent-primary) 12%, var(--bg-surface))",
                border: "1px solid color-mix(in srgb, var(--accent-primary) 35%, transparent)",
                cursor: "pointer",
              }}
              onClick={() => props.onOpenFolder?.()}
            >
              <span
                class="flex items-center justify-center rounded-lg shrink-0"
                style={{ width: "30px", height: "30px", background: "var(--accent-primary)", color: "var(--accent-text, #fff)" }}
              >
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
                </svg>
              </span>
              <div class="min-w-0">
                <div class="text-xs font-semibold" style={{ color: "var(--text-primary)" }}>{t("common.openFolder")}</div>
                <div class="text-[11px]" style={{ color: "var(--text-muted)" }}>{t("welcome.loadLocalProject")}</div>
              </div>
            </button>
          </Show>

          <Show
            when={!projectRoot()}
            fallback={
              <button
                class="flex items-center gap-2.5 p-3 rounded-xl text-left transition-all"
                style={{
                  background: "var(--bg-surface)",
                  border: "1px solid var(--border-default)",
                  cursor: "pointer",
                }}
                onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--accent-primary)"; }}
                onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--border-default)"; }}
                onClick={() => {
                  showPanel("files");
                  setSidebarTab("search");
                }}
              >
                <span
                  class="flex items-center justify-center rounded-lg shrink-0"
                  style={{ width: "30px", height: "30px", background: "color-mix(in srgb, var(--accent-yellow) 16%, transparent)", color: "var(--accent-yellow)" }}
                >
                  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="4 7 4 4 20 4 20 7" /><line x1="9" y1="20" x2="15" y2="20" /><line x1="12" y1="4" x2="12" y2="20" />
                  </svg>
                </span>
                <div class="min-w-0">
                  <div class="text-xs font-semibold" style={{ color: "var(--text-primary)" }}>{t("welcome.searchCode")}</div>
                  <div class="text-[11px]" style={{ color: "var(--text-muted)" }}>{t("welcome.searchCodeHint")}</div>
                </div>
              </button>
            }
          >
            <button
              class="flex items-center gap-2.5 p-3 rounded-xl text-left transition-all"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-default)",
                cursor: "pointer",
              }}
              onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--accent-primary)"; }}
              onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--border-default)"; }}
              onClick={() => props.onCloneRepo?.()}
            >
              <span
                class="flex items-center justify-center rounded-lg shrink-0"
                style={{ width: "30px", height: "30px", background: "var(--bg-hover)", color: "var(--text-primary)" }}
              >
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><polyline points="7 10 12 15 17 10" /><line x1="12" y1="15" x2="12" y2="3" />
                </svg>
              </span>
              <div class="min-w-0">
                <div class="text-xs font-semibold" style={{ color: "var(--text-primary)" }}>Clone Repo</div>
                <div class="text-[11px]" style={{ color: "var(--text-muted)" }}>From GitHub / URL</div>
              </div>
            </button>
          </Show>

          <button
            class="flex items-center gap-2.5 p-3 rounded-xl text-left transition-all"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-default)",
              cursor: "pointer",
            }}
            onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--accent-primary)"; }}
            onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--border-default)"; }}
            onClick={() => openCommandPalette("commands")}
          >
            <span
              class="flex items-center justify-center rounded-lg shrink-0"
              style={{ width: "30px", height: "30px", background: "color-mix(in srgb, var(--accent-purple) 16%, transparent)", color: "var(--accent-purple)" }}
            >
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M18 3a3 3 0 0 0-3 3v12a3 3 0 0 0 3 3 3 3 0 0 0 3-3 3 3 0 0 0-3-3H6a3 3 0 0 0-3 3 3 3 0 0 0 3 3 3 3 0 0 0 3-3V6a3 3 0 0 0-3-3 3 3 0 0 0-3 3 3 3 0 0 0 3 3h12a3 3 0 0 0 3-3 3 3 0 0 0-3-3z" />
              </svg>
            </span>
            <div class="min-w-0">
              <div class="text-xs font-semibold" style={{ color: "var(--text-primary)" }}>Command Palette</div>
              <div class="text-[11px]" style={{ color: "var(--text-muted)" }}>⌘⇧P · All actions</div>
            </div>
          </button>

          <button
            class="flex items-center gap-2.5 p-3 rounded-xl text-left transition-all"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-default)",
              cursor: "pointer",
            }}
            onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--accent-primary)"; }}
            onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.borderColor = "var(--border-default)"; }}
            onClick={() => showPanel("agent")}
          >
            <span
              class="flex items-center justify-center rounded-lg shrink-0"
              style={{ width: "30px", height: "30px", background: "color-mix(in srgb, var(--accent-green) 16%, transparent)", color: "var(--accent-green)" }}
            >
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3Z" />
              </svg>
            </span>
            <div class="min-w-0">
              <div class="text-xs font-semibold" style={{ color: "var(--text-primary)" }}>AI Agent</div>
              <div class="text-[11px]" style={{ color: "var(--text-muted)" }}>Edit, search & test</div>
            </div>
          </button>
        </div>

        {/* Recent Workspaces */}
        <Show when={!projectRoot() && recent().length > 0}>
          <div class="w-full flex flex-col gap-1.5">
            <span class="text-[10px] font-semibold uppercase tracking-wider px-1" style={{ color: "var(--text-muted)" }}>
              Recent Projects
            </span>
            <div class="flex flex-col rounded-xl overflow-hidden" style={{ border: "1px solid var(--border-default)", background: "var(--bg-surface)" }}>
              <For each={recent()}>
                {(folder, i) => {
                  const name = folder.split("/").pop() || folder;
                  return (
                    <button
                      class="flex items-center justify-between px-3 py-2 text-left transition-colors"
                      style={{
                        background: "transparent",
                        border: "none",
                        "border-top": i() > 0 ? "1px solid var(--border-muted)" : "none",
                        cursor: "pointer",
                      }}
                      onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                      onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "transparent"; }}
                      onClick={() => props.onOpenRecent?.(folder)}
                    >
                      <span class="text-xs font-medium truncate" style={{ color: "var(--text-primary)" }}>{name}</span>
                      <span class="text-[11px] truncate ml-3" style={{ color: "var(--text-muted)", "font-family": "var(--font-mono)" }}>{folder}</span>
                    </button>
                  );
                }}
              </For>
            </div>
          </div>
        </Show>

        {/* Shortcut bar */}
        <div class="flex flex-wrap items-center justify-center gap-x-4 gap-y-1.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
          <span><span class="kbd-pill">⌘K</span> Inline AI</span>
          <span><span class="kbd-pill">⌘P</span> Quick Open</span>
          <span><span class="kbd-pill">⌘⇧P</span> Commands</span>
          <span><span class="kbd-pill">⌘`</span> Terminal</span>
          <span><span class="kbd-pill">⌘B</span> Sidebar</span>
        </div>
      </div>
    </div>
  );
};

const EditorArea: Component<EditorAreaProps> = (props) => {
  const hasOpenFiles = () => openFiles.length > 0;

  return (
    <div
      class="flex flex-col flex-1 min-w-0 h-full overflow-hidden"
      style={{ background: "var(--bg-base)" }}
    >
      {/* Tab bar - only show when files are open */}
      <Show when={hasOpenFiles()}>
        <Suspense>
          <TabBar />
        </Suspense>
      </Show>

      {/* Breadcrumbs + quick file actions */}
      <Show when={activeFile()}>
        <Breadcrumbs />
      </Show>

      {/* Editor or Empty state */}
      <div class="flex-1 min-h-0 overflow-hidden">
        <Show
          when={activeFile()}
          fallback={
            <EmptyState
              onOpenFolder={props.onOpenFolder}
              onCloneRepo={props.onCloneRepo}
              onOpenRecent={props.onOpenRecent}
            />
          }
        >
          <Suspense
            fallback={
              <div
                class="flex items-center justify-center h-full"
                style={{ color: "var(--text-muted)" }}
              >
                <span class="text-sm">Loading editor...</span>
              </div>
            }
          >
            <Show when={activeFile()?.isBrowser} fallback={
              <Show when={activeFile()?.isPdf} fallback={
                <Show when={activeFile()?.isImage} fallback={
                  <Show when={activeFile()?.isDiff} fallback={
                    <Show when={activeFile()?.isPreview} fallback={<MonacoEditor />}>
                      <MarkdownPreview />
                    </Show>
                  }>
                    <DiffView
                      original={activeFile()?.originalContent ?? ""}
                      modified={activeFile()?.content ?? ""}
                      language={activeFile()?.language ?? ""}
                    />
                  </Show>
                }>
                  <ImageViewer />
                </Show>
              }>
                <PdfViewer />
              </Show>
            }>
              <BrowserPanel />
            </Show>
          </Suspense>
        </Show>
      </div>
    </div>
  );
};

export default EditorArea;
