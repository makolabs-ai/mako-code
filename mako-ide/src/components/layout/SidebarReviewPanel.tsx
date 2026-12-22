import { Component, Show, createSignal, onCleanup } from "solid-js";
import { projectRoot } from "../../stores/fileStore";
import { gitDiffCached, getApiKey, aiReviewCode, onCodeReviewStart, onCodeReviewStream, onCodeReviewDone, onCodeReviewError } from "../../lib/tauri";
import { securityEnabled, setSecurityShowModal } from "../../stores/securityStore";
import { stagedFiles } from "../../stores/gitStore";
import { settings } from "../../stores/settingsStore";
import { showPanel } from "../../stores/uiStore";
import { dispatchToAgent } from "../../stores/agentStore";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { MagicWandIcon, SpinnerIcon } from "./SidebarIcons";

export const SidebarReviewPanel: Component = () => {
  const [isAiReviewing, setIsAiReviewing] = createSignal(false);
  const [aiReviewContent, setAiReviewContent] = createSignal("");
  const [aiReviewExpanded, setAiReviewExpanded] = createSignal(true);
  const [aiReviewFiles, setAiReviewFiles] = createSignal<string[]>([]);
  let gitSplitContainerRef: HTMLDivElement | undefined;
  let aiReviewUnlisten: UnlistenFn | undefined;
  let reviewUnlisteners: UnlistenFn[] = [];
  onCleanup(() => {
    reviewUnlisteners.forEach((fn) => fn());
    reviewUnlisteners = [];
  });

  async function handleAiReview() {
    if (isAiReviewing() || stagedFiles().length === 0) return;
    setIsAiReviewing(true);
    setAiReviewContent("");
    
    const s = settings();
    const model = s.aiModel || "anthropic/claude-sonnet-4";
    const provider = s.aiProvider || "openrouter";
    const apiKey = await getApiKey(provider);

    const diff = await gitDiffCached(projectRoot() || "");
    const stagedPaths = stagedFiles().map(f => f.path);
    
    console.log("AI Review - diff length:", diff.length);
    console.log("AI Review - staged files:", stagedPaths);

    // Set up event listeners for streaming
    const unlistenStart = await onCodeReviewStart((files) => {
      console.log("AI Review - start event received:", files);
      setAiReviewFiles(files);
    });
    
    const unlistenStream = await onCodeReviewStream((chunk) => {
      console.log("AI Review - stream chunk:", chunk);
      setAiReviewContent(prev => prev + chunk);
    });
    
    const unlistenDone = await onCodeReviewDone(() => {
      console.log("AI Review - done event received");
      setIsAiReviewing(false);
    });
    
    const unlistenError = await onCodeReviewError((error) => {
      console.error("AI review error:", error);
      setAiReviewContent(prev => prev + `\n\n**Error:** ${error}`);
      setIsAiReviewing(false);
    });
    
    // Store unlisteners for cleanup
    aiReviewUnlisten = () => {
      unlistenStart();
      unlistenStream();
      unlistenDone();
      unlistenError();
    };
    
    setAiReviewExpanded(true);
    
    try {
      console.log("AI Review - calling aiReviewCode...");
      await aiReviewCode(diff, stagedPaths, model, apiKey, provider);
      console.log("AI Review - aiReviewCode returned");
    } catch (e) {
      console.error("Failed to run AI code review:", e);
      setIsAiReviewing(false);
    }
  }

  function cancelAiReview() {
    // Currently no backend cancel for this - just reset state
    if (aiReviewUnlisten) {
      aiReviewUnlisten();
    }
    setIsAiReviewing(false);
    setAiReviewContent(prev => prev + "\n\n*[Cancelled]*");
  }

  function copyAiReviewToAgent() {
    const content = aiReviewContent();
    if (!content) return;
    
    const text = `## AI Code Review\n\n**Files:** ${aiReviewFiles().join(", ")}\n\n${content}`;
    navigator.clipboard.writeText(text);
  }
  
  onCleanup(() => {
    if (aiReviewUnlisten) {
      aiReviewUnlisten();
    }
  });


  return (
          <div class="flex flex-col h-full overflow-y-auto p-3 gap-4">
            {/* Security Section */}
            <div class="flex flex-col gap-2">
              <div class="flex items-center justify-between">
                <h3 class="text-sm font-medium" style={{ color: "var(--text-primary)" }}>Security Scanner</h3>
                <div
                  class="flex items-center gap-1.5 px-2 py-0.5 rounded"
                  style={{
                    background: securityEnabled() ? "var(--accent-green)" : "var(--bg-hover)",
                    color: securityEnabled() ? "#fff" : "var(--text-muted)",
                  }}
                >
                  <div
                    style={{
                      width: "6px",
                      height: "6px",
                      "border-radius": "50%",
                      background: securityEnabled() ? "#fff" : "var(--text-muted)",
                    }}
                  />
                  <span class="text-xs">{securityEnabled() ? "On" : "Off"}</span>
                </div>
              </div>

              <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                Scans for secrets, API keys, and vulnerable patterns.
              </p>

              <div class="flex flex-wrap gap-1.5">
                <span class="px-2 py-0.5 rounded text-xs" style={{ background: "var(--bg-hover)", color: "var(--text-secondary)" }}>API Keys</span>
                <span class="px-2 py-0.5 rounded text-xs" style={{ background: "var(--bg-hover)", color: "var(--text-secondary)" }}>AWS/GCP/Azure</span>
                <span class="px-2 py-0.5 rounded text-xs" style={{ background: "var(--bg-hover)", color: "var(--text-secondary)" }}>Private Keys</span>
                <span class="px-2 py-0.5 rounded text-xs" style={{ background: "var(--bg-hover)", color: "var(--text-secondary)" }}>DB URLs</span>
              </div>

              <button
                class="w-full py-2 rounded text-sm font-medium transition-colors"
                style={{
                  background: "var(--accent-primary)",
                  color: "var(--accent-text, #fff)",
                  border: "none",
                  cursor: "pointer",
                }}
                onClick={() => setSecurityShowModal(true)}
              >
                Run Security Scan
              </button>
            </div>

            {/* Divider */}
            <div style={{ height: "1px", background: "var(--border-default)" }}></div>

            {/* AI Code Review Section — wired to streaming ai_review_code */}
            <div class="flex flex-col gap-2">
              <div class="flex items-center justify-between">
                <h3 class="text-sm font-medium" style={{ color: "var(--text-primary)" }}>AI Code Review</h3>
                <Show when={stagedFiles().length > 0}>
                  <span
                    class="px-2 py-0.5 rounded-full text-[10px] font-medium"
                    style={{ background: "color-mix(in srgb, var(--accent-blue) 15%, transparent)", color: "var(--accent-blue)" }}
                  >
                    {stagedFiles().length} staged
                  </span>
                </Show>
              </div>

              <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                Analyze staged git changes for bugs, security risks, performance issues, and improvements.
              </p>

              <div class="flex items-center gap-2">
                <Show
                  when={!isAiReviewing()}
                  fallback={
                    <button
                      type="button"
                      class="flex-1 flex items-center justify-center gap-2 py-2 rounded-lg text-xs font-semibold transition-colors"
                      style={{
                        background: "color-mix(in srgb, var(--accent-red) 15%, transparent)",
                        color: "var(--accent-red)",
                        border: "1px solid color-mix(in srgb, var(--accent-red) 35%, transparent)",
                        cursor: "pointer",
                      }}
                      onClick={cancelAiReview}
                    >
                      <SpinnerIcon />
                      Stop Review
                    </button>
                  }
                >
                  <button
                    type="button"
                    disabled={stagedFiles().length === 0}
                    class="flex-1 flex items-center justify-center gap-2 py-2 rounded-lg text-xs font-semibold transition-colors"
                    style={{
                      background: stagedFiles().length > 0 ? "var(--accent-primary)" : "var(--bg-hover)",
                      color: stagedFiles().length > 0 ? "var(--accent-text, #fff)" : "var(--text-muted)",
                      border: "none",
                      cursor: stagedFiles().length > 0 ? "pointer" : "not-allowed",
                      opacity: stagedFiles().length > 0 ? "1" : "0.65",
                    }}
                    onClick={handleAiReview}
                  >
                    <MagicWandIcon />
                    {stagedFiles().length > 0 ? "Review Staged Changes" : "Stage files to review"}
                  </button>
                </Show>
              </div>

              <Show when={aiReviewContent()}>
                <div
                  class="rounded-lg overflow-hidden mt-1"
                  style={{
                    background: "var(--bg-base)",
                    border: "1px solid var(--border-default)",
                  }}
                >
                  <div
                    class="flex items-center justify-between px-2.5 py-1.5 text-[11px]"
                    style={{ "border-bottom": "1px solid var(--border-muted)" }}
                  >
                    <button
                      class="font-medium flex items-center gap-1"
                      style={{ background: "transparent", border: "none", color: "var(--text-primary)", cursor: "pointer" }}
                      onClick={() => setAiReviewExpanded(!aiReviewExpanded())}
                    >
                      <span>{aiReviewExpanded() ? "▾" : "▸"}</span>
                      <span>Review Report</span>
                    </button>
                    <div class="flex items-center gap-1.5">
                      <button
                        class="px-1.5 py-0.5 rounded text-[10px]"
                        style={{ background: "var(--bg-hover)", color: "var(--text-secondary)", border: "none", cursor: "pointer" }}
                        onClick={copyAiReviewToAgent}
                        title="Copy review to clipboard"
                      >
                        Copy
                      </button>
                      <button
                        class="px-1.5 py-0.5 rounded text-[10px] font-medium"
                        style={{
                          background: "color-mix(in srgb, var(--accent-primary) 16%, transparent)",
                          color: "var(--accent-primary)",
                          border: "none",
                          cursor: "pointer",
                        }}
                        onClick={() => {
                          showPanel("agent");
                          dispatchToAgent(
                            `Please address the valid issues identified in this AI code review of my staged changes:\n\n${aiReviewContent()}`,
                            { files: aiReviewFiles() },
                            false
                          );
                        }}
                        title="Send review findings to Agent"
                      >
                        Fix with Agent
                      </button>
                    </div>
                  </div>
                  <Show when={aiReviewExpanded()}>
                    <pre
                      class="p-2.5 m-0 whitespace-pre-wrap text-[11px] overflow-y-auto selectable-text"
                      style={{
                        color: "var(--text-secondary)",
                        "max-height": "300px",
                        "line-height": "1.55",
                        "font-family": "var(--font-sans)",
                      }}
                    >
                      {aiReviewContent()}
                    </pre>
                  </Show>
                </div>
              </Show>
            </div>
          </div>
  );
};
