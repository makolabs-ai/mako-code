import { Component, For, Show, type Accessor, type Setter } from "solid-js";
import { openFile, openDiff, projectRoot } from "../../stores/fileStore";
import { agentSessionId, activeAgentTab } from "../../stores/agentStore";
import { agentRevertFile, agentRevertAll } from "../../lib/tauri";
import { showToast } from "../../stores/toastStore";

export interface TouchedFileEntry {
  path: string;
  name: string;
  kind: "edited" | "read";
}

export interface AgentFilesTouchedStripProps {
  touchedFiles: Accessor<TouchedFileEntry[]>;
  touchedExpanded: Accessor<boolean>;
  setTouchedExpanded: Setter<boolean>;
}

export const AgentFilesTouchedStrip: Component<AgentFilesTouchedStripProps> = (props) => {
  const { touchedFiles, touchedExpanded, setTouchedExpanded } = props;
  return (
    <>
      {/* Live Files Touched Activity Strip */}
      <Show when={touchedFiles().length > 0}>
        <div
          class="shrink-0 mx-3 mt-1.5 rounded-lg overflow-hidden"
          style={{
            border: "1px solid var(--border-muted)",
            background: "var(--bg-base)",
          }}
        >
          <div class="flex items-center justify-between px-2.5 py-1 text-[11px]">
            <button
              class="flex-1 flex items-center gap-1.5 font-medium text-left transition-colors"
              style={{
                background: "transparent",
                border: "none",
                color: "var(--text-secondary)",
                cursor: "pointer",
                padding: 0,
              }}
              onClick={() => setTouchedExpanded(!touchedExpanded())}
            >
              <span style={{ color: "var(--accent-green)" }}>●</span>
              <span>
                Session Files ({touchedFiles().filter((f) => f.kind === "edited").length} edited · {touchedFiles().length} touched)
              </span>
            </button>
            <div class="flex items-center gap-2">
              <Show when={touchedFiles().some((f) => f.kind === "edited")}>
                <button
                  class="px-1.5 py-0.5 rounded text-[10px] font-medium transition-colors"
                  style={{
                    background: "color-mix(in srgb, var(--accent-red) 12%, transparent)",
                    color: "var(--accent-red)",
                    border: "1px solid color-mix(in srgb, var(--accent-red) 28%, transparent)",
                    cursor: "pointer",
                  }}
                  title="Revert all agent edits in this session to their pre-session checkpoints"
                  onClick={async (e) => {
                    e.stopPropagation();
                    try {
                      const count = await agentRevertAll(activeAgentTab());
                      if (count > 0) {
                        showToast(`Reverted ${count} file${count === 1 ? "" : "s"} to pre-session checkpoint`, "info");
                      } else {
                        showToast("No session checkpoints to revert", "warn");
                      }
                    } catch (err) {
                      showToast(`Revert failed: ${err}`, "error");
                    }
                  }}
                >
                  Revert All
                </button>
              </Show>
              <button
                style={{
                  background: "transparent",
                  border: "none",
                  color: "var(--text-muted)",
                  "font-size": "10px",
                  cursor: "pointer",
                  padding: 0,
                }}
                onClick={() => setTouchedExpanded(!touchedExpanded())}
              >
                {touchedExpanded() ? "Hide" : "Show"}
              </button>
            </div>
          </div>
          <Show when={touchedExpanded()}>
            <div class="flex flex-wrap gap-1 px-2.5 pb-2 pt-0.5">
              <For each={touchedFiles()}>
                {(tf) => (
                  <div
                    class="flex items-center rounded-md overflow-hidden"
                    style={{
                      background: tf.kind === "edited"
                        ? "color-mix(in srgb, var(--accent-green) 14%, transparent)"
                        : "var(--bg-hover)",
                      border: `1px solid ${tf.kind === "edited" ? "color-mix(in srgb, var(--accent-green) 30%, transparent)" : "var(--border-muted)"}`,
                    }}
                  >
                    <button
                      class="flex items-center gap-1 px-2 py-0.5 text-[10.5px] transition-colors"
                      style={{
                        background: "transparent",
                        color: tf.kind === "edited" ? "var(--accent-green)" : "var(--text-secondary)",
                        border: "none",
                        cursor: "pointer",
                        "font-family": "var(--font-mono)",
                      }}
                      onClick={() => {
                        const root = projectRoot();
                        if (tf.kind === "edited" && root) {
                          void openDiff(tf.path, root);
                        } else {
                          void openFile(tf.path);
                        }
                      }}
                      title={tf.kind === "edited" ? `View diff: ${tf.path}` : `Open: ${tf.path}`}
                    >
                      <span>{tf.kind === "edited" ? "✎" : "○"}</span>
                      <span class="truncate max-w-[140px]">{tf.name}</span>
                    </button>
                    <Show when={tf.kind === "edited"}>
                      <button
                        class="px-1.5 py-0.5 text-[10px] transition-colors"
                        style={{
                          background: "transparent",
                          color: "var(--text-muted)",
                          border: "none",
                          "border-left": "1px solid color-mix(in srgb, var(--accent-green) 25%, transparent)",
                          cursor: "pointer",
                        }}
                        title={`Revert ${tf.name} to pre-session checkpoint`}
                        onClick={async (e) => {
                          e.stopPropagation();
                          try {
                            const msg = await agentRevertFile(activeAgentTab(), tf.path);
                            showToast(msg, "info");
                          } catch (err) {
                            showToast(`Revert failed: ${err}`, "error");
                          }
                        }}
                      >
                        ↺
                      </button>
                    </Show>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </div>
      </Show>
    </>
  );
};
