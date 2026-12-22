import { Component, Show, For, createSignal, createMemo } from "solid-js";
import { projectRoot, openDiff } from "../../stores/fileStore";
import { scanFilesSecurity, gitDiff, gitDiffCached, generateCommitMessage, getApiKey } from "../../lib/tauri";
import { securityEnabled, setSecurityResults, setSecurityShowModal, securityShowModal } from "../../stores/securityStore";
import SecurityModal from "../security/SecurityModal";
import {
  isGitRepo, currentBranch, changedFiles, diffStat,
  stagedFiles, unstagedFiles, commitLog, fileNumstats,
  aheadBehind, isSyncing, branches, remoteUrl,
  refreshGitStatus, refreshBranches, stageFile, unstageFile, stageAll, unstageAll, commitChanges, initializeRepo,
  switchBranch, createBranch, fetchRemote, pullRemote, pushRemote,
} from "../../stores/gitStore";
import { open } from "@tauri-apps/plugin-shell";
import { FileRow, GitGraphRow, PlusIcon } from "../git";
import { ResizeHandle, GitSyncButton } from "../ui";
import { settings } from "../../stores/settingsStore";
import { GitBranchIcon, CheckIcon, ChevronDownIcon, SpinnerIcon, MagicWandIcon, RefreshIcon } from "./SidebarIcons";

export const SidebarGitPanel: Component = () => {
  const [commitMsg, setCommitMsg] = createSignal("");
  const [pendingCommit, setPendingCommit] = createSignal(false);
  const [isCommitting, setIsCommitting] = createSignal(false);
  const [isGeneratingMsg, setIsGeneratingMsg] = createSignal(false);
  const [branchDropdownOpen, setBranchDropdownOpen] = createSignal(false);
  const [creatingBranch, setCreatingBranch] = createSignal(false);
  const [newBranchName, setNewBranchName] = createSignal("");
  const [changesHeightPct, setChangesHeightPct] = createSignal(40);
  const [isDraggingGitSplitter, setIsDraggingGitSplitter] = createSignal(false);
  let gitSplitContainerRef!: HTMLDivElement;

  async function handleGenerateCommitMessage() {
    if (isGeneratingMsg() || stagedFiles().length === 0) return;
    setIsGeneratingMsg(true);
    try {
      const s = settings();
      const model = s.aiModel || "anthropic/claude-sonnet-4";
      const provider = s.aiProvider || "openrouter";

      // Get API key for the provider
      const apiKey = await getApiKey(provider);

      // Get diff of staged files
      const diff = await gitDiffCached(projectRoot() || "");
      const stagedPaths = stagedFiles().map(f => f.path);
      
      const message = await generateCommitMessage(diff, stagedPaths, model, apiKey, provider);
      setCommitMsg(message);
    } catch (e) {
      console.error("Failed to generate commit message:", e);
    } finally {
      setIsGeneratingMsg(false);
    }
  }


  function handleGitSplitterMouseDown(e: MouseEvent) {
    e.preventDefault();
    setIsDraggingGitSplitter(true);

    const onMouseMove = (ev: MouseEvent) => {
      if (!gitSplitContainerRef) return;
      const rect = gitSplitContainerRef.getBoundingClientRect();
      const pct = ((ev.clientY - rect.top) / rect.height) * 100;
      setChangesHeightPct(Math.max(10, Math.min(90, pct)));
    };

    const onMouseUp = () => {
      setIsDraggingGitSplitter(false);
      document.removeEventListener("mousemove", onMouseMove);
      document.removeEventListener("mouseup", onMouseUp);
    };

    document.addEventListener("mousemove", onMouseMove);
    document.addEventListener("mouseup", onMouseUp);
  }

  async function doCommit() {
    const msg = commitMsg().trim();
    if (!msg) return;
    setIsCommitting(true);
    try {
      await commitChanges(msg);
      setCommitMsg("");
      setPendingCommit(false);
    } catch (e) {
      console.error("Commit failed:", e);
    } finally {
      setIsCommitting(false);
    }
  }

  async function handleCommit() {
    const msg = commitMsg().trim();
    if (!msg) return;

    // Pre-commit security scan if enabled
    if (securityEnabled() && projectRoot()) {
      const root = projectRoot()!;
      const paths = stagedFiles().map((f) =>
        f.path.startsWith("/") ? f.path : `${root}/${f.path}`
      );
      if (paths.length > 0) {
        try {
          const issues = await scanFilesSecurity(paths);
          if (issues.length > 0) {
            setSecurityResults(issues);
            setPendingCommit(true);
            setSecurityShowModal(true);
            return; // Wait for user decision in modal
          }
        } catch (e) {
          console.error("Pre-commit scan failed:", e);
          // If scan fails, proceed with commit
        }
      }
    }

    await doCommit();
  }

  return (
    <>
          <div class="flex flex-col flex-1 min-h-0">
            <Show when={isGitRepo()} fallback={
              <div class="flex flex-col items-center justify-center h-full gap-3 p-4">
                <GitBranchIcon />
                <p class="text-center" style={{ color: "var(--text-muted)" }}>
                  {projectRoot() ? "Not a git repository" : "Open a folder first"}
                </p>
                <Show when={projectRoot()}>
                  <button
                    class="px-3 py-1.5 rounded font-medium transition-colors"
                    style={{
                      background: "var(--accent-blue)",
                      color: "#fff",
                      cursor: "pointer",
                    }}
                    onClick={async () => {
                      try {
                        await initializeRepo();
                      } catch (e) {
                        console.error("Failed to initialize git:", e);
                      }
                    }}
                  >
                    Initialize Git Repository
                  </button>
                </Show>
              </div>
            }>
              {/* Branch picker */}
              <div
                class="shrink-0 px-3 py-2 relative"
                style={{ "border-bottom": "1px solid var(--border-muted)" }}
              >
                <button
                  class="flex items-center gap-2 w-full rounded px-1.5 py-1 transition-colors"
                  style={{
                    color: "var(--text-primary)",
                    background: branchDropdownOpen() ? "var(--bg-hover)" : "transparent",
                    cursor: "pointer",
                    border: "none",
                    "font-size": "inherit",
                    "font-family": "inherit",
                  }}
                  onMouseEnter={(e) => { if (!branchDropdownOpen()) (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                  onMouseLeave={(e) => { if (!branchDropdownOpen()) (e.currentTarget as HTMLElement).style.background = "transparent"; }}
                  onClick={() => {
                    setBranchDropdownOpen(!branchDropdownOpen());
                    setCreatingBranch(false);
                    setNewBranchName("");
                  }}
                >
                  <GitBranchIcon />
                  <span class="font-mono truncate font-medium flex-1 text-left">
                    {currentBranch() || "main"}
                  </span>
                  <ChevronDownIcon />
                </button>

                {/* Branch dropdown */}
                <Show when={branchDropdownOpen()}>
                  <div
                    class="absolute left-2 right-2 rounded shadow-lg overflow-hidden z-50"
                    style={{
                      top: "100%",
                      background: "var(--bg-base)",
                      border: "1px solid var(--border-default)",
                      "max-height": "200px",
                      "overflow-y": "auto",
                    }}
                  >
                    <For each={branches}>
                      {(branch) => (
                        <button
                          class="flex items-center gap-2 w-full px-2 py-1.5 transition-colors text-left"
                          style={{
                            color: branch.is_current ? "var(--accent-blue)" : "var(--text-primary)",
                            background: "transparent",
                            border: "none",
                            cursor: "pointer",
                            "font-size": "inherit",
                            "font-family": "var(--font-mono, monospace)",
                          }}
                          onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                          onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "transparent"; }}
                          onClick={async () => {
                            if (!branch.is_current) {
                              try {
                                await switchBranch(branch.name);
                              } catch (e) {
                                console.error("Branch switch failed:", e);
                              }
                            }
                            setBranchDropdownOpen(false);
                          }}
                        >
                          <span class="shrink-0" style={{ width: "14px" }}>
                            <Show when={branch.is_current}><CheckIcon /></Show>
                          </span>
                          <span class="truncate">{branch.name}</span>
                        </button>
                      )}
                    </For>
                    {/* Separator */}
                    <div style={{ height: "1px", background: "var(--border-muted)" }} />
                    {/* Create new branch */}
                    <Show when={!creatingBranch()}>
                      <button
                        class="flex items-center gap-2 w-full px-2 py-1.5 transition-colors text-left"
                        style={{
                          color: "var(--text-muted)",
                          background: "transparent",
                          border: "none",
                          cursor: "pointer",
                          "font-size": "inherit",
                          "font-family": "inherit",
                        }}
                        onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                        onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "transparent"; }}
                        onClick={() => setCreatingBranch(true)}
                      >
                        <PlusIcon />
                        <span>Create new branch...</span>
                      </button>
                    </Show>
                    <Show when={creatingBranch()}>
                      <div class="px-2 py-1.5">
                        <input
                          type="text"
                          class="w-full rounded px-2 py-1 outline-none"
                          style={{
                            background: "var(--bg-surface)",
                            color: "var(--text-primary)",
                            border: "1px solid var(--accent-blue)",
                            "font-size": "inherit",
                            "font-family": "var(--font-mono, monospace)",
                          }}
                          placeholder="branch-name"
                          value={newBranchName()}
                          onInput={(e) => setNewBranchName(e.currentTarget.value)}
                          onKeyDown={async (e) => {
                            if (e.key === "Enter" && newBranchName().trim()) {
                              try {
                                await createBranch(newBranchName().trim());
                              } catch (err) {
                                console.error("Create branch failed:", err);
                              }
                              setCreatingBranch(false);
                              setNewBranchName("");
                              setBranchDropdownOpen(false);
                            }
                            if (e.key === "Escape") {
                              setCreatingBranch(false);
                              setNewBranchName("");
                            }
                          }}
                          ref={(el) => setTimeout(() => el.focus(), 0)}
                        />
                      </div>
                    </Show>
                  </div>
                  {/* Click-outside overlay */}
                  <div
                    class="fixed inset-0 z-40"
                    onClick={() => {
                      setBranchDropdownOpen(false);
                      setCreatingBranch(false);
                      setNewBranchName("");
                    }}
                  />
                </Show>

                <Show when={diffStat().files_changed > 0 || changedFiles.length > 0}>
                  <div class="flex items-center gap-3 mt-1" style={{ color: "var(--text-muted)", "padding-left": "2px" }}>
                    <span>{changedFiles.length} file{changedFiles.length !== 1 ? "s" : ""}</span>
                    <Show when={diffStat().insertions > 0}>
                      <span style={{ color: "var(--accent-green)" }}>+{diffStat().insertions}</span>
                    </Show>
                    <Show when={diffStat().deletions > 0}>
                      <span style={{ color: "var(--accent-red)" }}>-{diffStat().deletions}</span>
                    </Show>
                  </div>
                </Show>
              </div>

              {/* Fetch / Pull / Push action buttons */}
              <div
                class="shrink-0 flex items-center gap-1.5 px-3 py-1.5"
                style={{ "border-bottom": "1px solid var(--border-muted)" }}
              >
                <button
                  class="flex-1 flex items-center justify-center gap-1 py-1 rounded transition-colors"
                  style={{
                    color: isSyncing() ? "var(--text-muted)" : "var(--text-secondary)",
                    background: "var(--bg-base)",
                    border: "1px solid var(--border-muted)",
                    cursor: isSyncing() ? "not-allowed" : "pointer",
                    "font-size": "0.85em",
                    "font-family": "inherit",
                    opacity: isSyncing() ? "0.6" : "1",
                  }}
                  onMouseEnter={(e) => { if (!isSyncing()) (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                  onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-base)"; }}
                  disabled={isSyncing()}
                  onClick={async () => {
                    try { await fetchRemote(); } catch (e) { console.error("Fetch failed:", e); }
                  }}
                  title="Fetch from remote"
                >
                  {isSyncing() ? <SpinnerIcon /> : <span>Fetch</span>}
                  {!isSyncing() && <span style={{ "font-size": "12px" }}>&#x27F3;</span>}
                </button>
                <button
                  class="flex-1 flex items-center justify-center gap-1 py-1 rounded transition-colors"
                  style={{
                    color: isSyncing() ? "var(--text-muted)" : "var(--text-secondary)",
                    background: "var(--bg-base)",
                    border: "1px solid var(--border-muted)",
                    cursor: isSyncing() ? "not-allowed" : "pointer",
                    "font-size": "0.85em",
                    "font-family": "inherit",
                    opacity: isSyncing() ? "0.6" : "1",
                  }}
                  onMouseEnter={(e) => { if (!isSyncing()) (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                  onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-base)"; }}
                  disabled={isSyncing()}
                  onClick={async () => {
                    try { await pullRemote(); } catch (e) { console.error("Pull failed:", e); }
                  }}
                  title="Pull from remote"
                >
                  <span>Pull</span>
                  <Show when={aheadBehind().behind > 0}>
                    <span style={{ color: "var(--accent-blue)" }}>{"\u2193"}{aheadBehind().behind}</span>
                  </Show>
                </button>
                <button
                  class="flex-1 flex items-center justify-center gap-1 py-1 rounded transition-colors"
                  style={{
                    color: isSyncing() ? "var(--text-muted)" : "var(--text-secondary)",
                    background: "var(--bg-base)",
                    border: "1px solid var(--border-muted)",
                    cursor: isSyncing() ? "not-allowed" : "pointer",
                    "font-size": "0.85em",
                    "font-family": "inherit",
                    opacity: isSyncing() ? "0.6" : "1",
                  }}
                  onMouseEnter={(e) => { if (!isSyncing()) (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
                  onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-base)"; }}
                  disabled={isSyncing()}
                  onClick={async () => {
                    try { await pushRemote(); } catch (e) { console.error("Push failed:", e); }
                  }}
                  title="Push to remote"
                >
                  <span>Push</span>
                  <Show when={aheadBehind().ahead > 0}>
                    <span style={{ color: "var(--accent-green)" }}>{"\u2191"}{aheadBehind().ahead}</span>
                  </Show>
                </button>
              </div>

              {/* Commit input */}
              <div class="shrink-0 p-2" style={{ "border-bottom": "1px solid var(--border-muted)" }}>
                <div style={{ position: "relative" }}>
                  <input
                    type="text"
                    class="w-full rounded px-2 py-1.5 outline-none"
                    style={{
                      background: "var(--bg-base)",
                      color: "var(--text-primary)",
                      border: commitMsg().trim() ? "1px solid var(--accent-primary)" : "1px solid var(--border-default)",
                      "padding-right": stagedFiles().length > 0 ? "70px" : "40px",
                      "font-size": "inherit",
                      transition: "border-color 0.15s",
                    }}
                    placeholder="Commit message..."
                    value={commitMsg()}
                    onInput={(e) => setCommitMsg(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && commitMsg().trim()) handleCommit();
                    }}
                  />
                  <div style={{ position: "absolute", right: "8px", top: "50%", transform: "translateY(-50%)", display: "flex", "align-items": "center", gap: "6px" }}>
                    <Show when={stagedFiles().length > 0}>
                      <button
                        type="button"
                        onClick={handleGenerateCommitMessage}
                        disabled={isGeneratingMsg()}
                        title="Generate commit message with AI"
                        style={{
                          background: "transparent",
                          border: "none",
                          cursor: isGeneratingMsg() ? "wait" : "pointer",
                          color: "var(--text-muted)",
                          padding: "2px",
                          display: "flex",
                          "align-items": "center",
                          opacity: isGeneratingMsg() ? 0.5 : 1,
                        }}
                        onMouseEnter={(e) => { if (!isGeneratingMsg()) (e.currentTarget as HTMLElement).style.color = "var(--accent-primary)"; }}
                        onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.color = "var(--text-muted)"; }}
                      >
                        {isGeneratingMsg() ? <SpinnerIcon /> : <MagicWandIcon />}
                      </button>
                    </Show>
                    <Show when={commitMsg().trim()}>
                      <span style={{
                        "font-size": "0.78em", color: commitMsg().length > 72 ? "var(--accent-red)" : "var(--text-muted)",
                      }}>
                        {commitMsg().length}
                      </span>
                    </Show>
                  </div>
                </div>
                <div class="flex gap-1.5 mt-1.5">
                  <button
                    class="flex-1 py-1.5 rounded font-medium transition-colors"
                    style={{
                      background: stagedFiles().length > 0 && commitMsg().trim()
                        ? "var(--accent-primary)"
                        : "var(--bg-hover)",
                      color: stagedFiles().length > 0 && commitMsg().trim()
                        ? "var(--accent-text, #fff)"
                        : "var(--text-muted)",
                      cursor: stagedFiles().length > 0 && commitMsg().trim() && !isCommitting()
                        ? "pointer" : "not-allowed",
                      "font-size": "inherit",
                      border: "none",
                      transition: "all 0.15s",
                    }}
                    disabled={!commitMsg().trim() || stagedFiles().length === 0 || isCommitting()}
                    onClick={handleCommit}
                  >
                    {isCommitting() ? "Committing..." : stagedFiles().length > 0
                      ? `Commit ${stagedFiles().length} file${stagedFiles().length !== 1 ? "s" : ""}`
                      : "Nothing staged"}
                  </button>
                  <Show when={unstagedFiles().length > 0 && stagedFiles().length === 0}>
                    <button
                      class="px-2.5 py-1.5 rounded font-medium transition-colors"
                      style={{
                        background: "var(--bg-base)", color: "var(--accent-green)",
                        border: "1px solid color-mix(in srgb, var(--accent-green) 30%, transparent)",
                        cursor: "pointer", "font-size": "inherit",
                      }}
                      onClick={() => stageAll()}
                      title="Stage all changes"
                    >
                      Stage All
                    </button>
                  </Show>
                </div>
              </div>

              {/* Resizable changes + commits split */}
              <div
                ref={gitSplitContainerRef}
                class="flex flex-col flex-1 min-h-0"
              >
                {/* Changes section (staged + unstaged) */}
                <div
                  class="flex flex-col overflow-y-auto shrink-0"
                  style={{ height: `${changesHeightPct()}%` }}
                >
                  {/* Staged changes */}
                  <Show when={stagedFiles().length > 0}>
                    <div>
                      <div
                        class="flex items-center justify-between px-2 py-1"
                        style={{ "border-bottom": "1px solid var(--border-muted)", background: "color-mix(in srgb, var(--accent-green) 5%, transparent)" }}
                      >
                        <div class="flex items-center gap-1.5">
                          <div style={{ width: "7px", height: "7px", "border-radius": "50%", background: "var(--accent-green)" }} />
                          <span class="font-semibold" style={{ color: "var(--accent-green)", "font-size": "0.85em" }}>
                            Staged · {stagedFiles().length}
                          </span>
                        </div>
                        <button
                          class="px-1.5 py-0.5 rounded transition-colors"
                          style={{ color: "var(--text-muted)", background: "transparent", "font-size": "0.78em", border: "none", cursor: "pointer" }}
                          onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.color = "var(--text-primary)"; }}
                          onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.color = "var(--text-muted)"; }}
                          onClick={() => unstageAll()}
                          title="Unstage all"
                        >
                          Unstage all
                        </button>
                      </div>
                      <For each={stagedFiles()}>
                        {(file) => (
                          <FileRow
                            file={file}
                            onAction={() => unstageFile(file.path)}
                            actionIcon="unstage"
                          />
                        )}
                      </For>
                    </div>
                  </Show>

                  {/* Unstaged changes */}
                  <Show when={unstagedFiles().length > 0}>
                    <div>
                      <div
                        class="flex items-center justify-between px-2 py-1"
                        style={{ "border-bottom": "1px solid var(--border-muted)", background: "color-mix(in srgb, var(--accent-yellow) 5%, transparent)" }}
                      >
                        <div class="flex items-center gap-1.5">
                          <div style={{ width: "7px", height: "7px", "border-radius": "50%", background: "var(--accent-yellow)" }} />
                          <span class="font-semibold" style={{ color: "var(--accent-yellow)", "font-size": "0.85em" }}>
                            Changes · {unstagedFiles().length}
                          </span>
                        </div>
                        <button
                          class="px-1.5 py-0.5 rounded transition-colors"
                          style={{ color: "var(--accent-green)", background: "color-mix(in srgb, var(--accent-green) 10%, transparent)", "font-size": "0.78em", border: "1px solid color-mix(in srgb, var(--accent-green) 25%, transparent)", cursor: "pointer" }}
                          onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "color-mix(in srgb, var(--accent-green) 18%, transparent)"; }}
                          onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "color-mix(in srgb, var(--accent-green) 10%, transparent)"; }}
                          onClick={() => stageAll()}
                          title="Stage all"
                        >
                          Stage all
                        </button>
                      </div>
                      <For each={unstagedFiles()}>
                        {(file) => (
                          <FileRow
                            file={file}
                            onAction={() => stageFile(file.path)}
                            actionIcon="stage"
                          />
                        )}
                      </For>
                    </div>
                  </Show>

                  {/* No changes state */}
                  <Show when={changedFiles.length === 0}>
                    <div class="flex items-center justify-center py-4">
                      <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                        No changes
                      </p>
                    </div>
                  </Show>
                </div>

                {/* Resize handle */}
                <ResizeHandle
                  direction="row"
                  isDragging={isDraggingGitSplitter()}
                  onMouseDown={handleGitSplitterMouseDown}
                />

                {/* Commits section */}
                <div class="flex flex-col min-h-0 flex-1">
                  <Show when={commitLog().length > 0}>
                    <div
                      class="flex items-center justify-between px-2 py-1 shrink-0"
                      style={{ "border-bottom": "1px solid var(--border-muted)" }}
                    >
                      <div class="flex items-center gap-2">
                        <span class="font-semibold" style={{ color: "var(--text-secondary)", "font-size": "0.85em" }}>
                          History · {commitLog().length}
                        </span>
                        <button
                          class="p-1 rounded transition-colors"
                          style={{ color: "var(--text-muted)" }}
                          title="Refresh git status"
                          onMouseEnter={(e) => {
                            (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)";
                            (e.currentTarget as HTMLElement).style.color = "var(--text-primary)";
                          }}
                          onMouseLeave={(e) => {
                            (e.currentTarget as HTMLElement).style.background = "transparent";
                            (e.currentTarget as HTMLElement).style.color = "var(--text-muted)";
                          }}
                          onClick={() => { refreshGitStatus(); refreshBranches(); }}
                        >
                          <RefreshIcon />
                        </button>
                      </div>
                      <span style={{ "font-size": "0.78em", color: "var(--text-muted)" }}>
                        {currentBranch()}
                      </span>
                    </div>
                    <div class="overflow-y-auto min-h-0 flex-1" style={{ position: "relative" }}>
                      {/* Single continuous vertical line behind all dots */}
                      <div
                        style={{
                          position: "absolute",
                          left: "17px", // 8px (px-2 padding) + 10px (half of 20px dot column) - 1px (half of 2px line)
                          top: "0",
                          bottom: "0",
                          width: "2px",
                          background: "var(--accent-primary)",
                          opacity: "0.35",
                          "z-index": "0",
                        }}
                      />
                      <For each={commitLog()}>
                        {(entry, idx) => (
                          <GitGraphRow
                            entry={entry}
                            isLast={idx() === commitLog().length - 1}
                            isMerge={entry.parents.length > 1}
                          />
                        )}
                      </For>
                    </div>
                  </Show>
                </div>
              </div>

            </Show>
          </div>

      {/* Security modal rendered via Portal so it escapes sidebar bounds */}
      <Show when={securityShowModal()}>
        <SecurityModal
          mode={pendingCommit() ? "pre-commit" : "scan"}
          onCommitAnyway={() => {
            setSecurityShowModal(false);
            doCommit();
          }}
          onClose={() => {
            setSecurityShowModal(false);
            setPendingCommit(false);
          }}
        />
      </Show>
    </>
  );
};
