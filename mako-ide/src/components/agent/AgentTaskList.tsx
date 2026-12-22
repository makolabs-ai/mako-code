import { Component, For, Show, type Accessor, type Setter } from "solid-js";
import type { SessionTodo } from "./agentChatHelpers";

export interface AgentTaskListProps {
  sessionTodos: Accessor<SessionTodo[]>;
  taskListDismissed: Accessor<boolean>;
  taskListExpanded: Accessor<boolean>;
  setTaskListExpanded: Setter<boolean>;
  todoCounts: Accessor<{
    pending: number;
    in_progress: number;
    completed: number;
    cancelled: number;
    total: number;
  }>;
  onClear: () => Promise<void>;
}

export const AgentTaskList: Component<AgentTaskListProps> = (props) => {
  const {
    sessionTodos,
    taskListDismissed,
    taskListExpanded,
    setTaskListExpanded,
    todoCounts,
    onClear,
  } = props;

  const allDone = () => {
    const c = todoCounts();
    return c.total > 0 && c.pending === 0 && c.in_progress === 0;
  };

  return (
    <Show when={sessionTodos().length > 0 && !taskListDismissed()}>
      <div
        class="shrink-0 mx-3 mt-2 rounded-lg overflow-hidden"
        style={{
          border: "1px solid var(--border-default)",
          background: "var(--bg-base)",
        }}
      >
        <div
          class="w-full flex items-center gap-2 px-2.5 py-1.5"
          style={{ color: "var(--text-primary)", "font-size": "12px" }}
        >
          <button
            class="flex items-center gap-2 flex-1 min-w-0"
            style={{
              background: "transparent",
              border: "none",
              color: "inherit",
              cursor: "pointer",
              padding: 0,
              "text-align": "left",
            }}
            onClick={() => setTaskListExpanded(!taskListExpanded())}
            title="Toggle task list"
          >
            <svg
              width="10"
              height="10"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2.5"
              stroke-linecap="round"
              stroke-linejoin="round"
              style={{
                transform: taskListExpanded() ? "rotate(90deg)" : "rotate(0deg)",
                transition: "transform 0.15s",
                "flex-shrink": "0",
                color: "var(--text-muted)",
              }}
            >
              <polyline points="9 18 15 12 9 6" />
            </svg>
            <span class="font-medium" style={{ "flex-shrink": "0" }}>
              Tasks
            </span>
            <span
              class="flex-1 flex items-center gap-1.5 flex-wrap"
              style={{ "font-size": "10.5px" }}
            >
              <Show
                when={!allDone()}
                fallback={
                  <span
                    class="px-1.5 rounded"
                    style={{
                      background: "color-mix(in srgb, var(--accent-green) 14%, transparent)",
                      color: "var(--accent-green)",
                      "font-weight": "500",
                    }}
                  >
                    ✓ {todoCounts().completed}/{todoCounts().total} done
                  </span>
                }
              >
                <Show when={todoCounts().in_progress > 0}>
                  <span
                    class="px-1.5 rounded"
                    style={{
                      background: "color-mix(in srgb, var(--accent-blue) 15%, transparent)",
                      color: "var(--accent-blue)",
                      "font-weight": "500",
                    }}
                  >
                    {todoCounts().in_progress} active
                  </span>
                </Show>
                <Show when={todoCounts().pending > 0}>
                  <span
                    class="px-1.5 rounded"
                    style={{ background: "var(--bg-hover)", color: "var(--text-muted)" }}
                  >
                    {todoCounts().pending} pending
                  </span>
                </Show>
                <Show when={todoCounts().completed > 0}>
                  <span
                    class="px-1.5 rounded"
                    style={{
                      background: "color-mix(in srgb, var(--accent-green) 12%, transparent)",
                      color: "var(--accent-green)",
                    }}
                  >
                    {todoCounts().completed} done
                  </span>
                </Show>
              </Show>
            </span>
          </button>

          <button
            class="flex items-center justify-center shrink-0 rounded transition-colors"
            style={{
              width: "20px",
              height: "20px",
              background: "transparent",
              color: "var(--text-muted)",
              border: "none",
              cursor: "pointer",
              "font-size": "13px",
              "line-height": "1",
            }}
            onMouseEnter={(e) => {
              (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)";
              (e.currentTarget as HTMLElement).style.color = "var(--text-primary)";
            }}
            onMouseLeave={(e) => {
              (e.currentTarget as HTMLElement).style.background = "transparent";
              (e.currentTarget as HTMLElement).style.color = "var(--text-muted)";
            }}
            onClick={() => void onClear()}
            title="Clear task list"
          >
            ×
          </button>
        </div>

        <Show when={taskListExpanded()}>
          <div
            class="px-2.5 pb-2"
            style={{
              "max-height": "180px",
              overflow: "auto",
              "font-size": "12px",
              color: "var(--text-secondary)",
              "border-top": "1px solid var(--border-muted)",
            }}
          >
            <For each={sessionTodos()}>
              {(todo) => (
                <div
                  class="flex items-start gap-2 py-1"
                  style={{
                    opacity: todo.status === "cancelled" ? "0.55" : "1",
                    padding: "2px 4px",
                  }}
                >
                  <span
                    style={{
                      color:
                        todo.status === "completed"
                          ? "var(--accent-green)"
                          : todo.status === "in_progress"
                          ? "var(--accent-blue)"
                          : todo.status === "cancelled"
                          ? "var(--accent-red)"
                          : "var(--text-muted)",
                      "margin-top": "1px",
                      "font-size": "11px",
                      "flex-shrink": "0",
                      width: "12px",
                    }}
                  >
                    {todo.status === "completed"
                      ? "✓"
                      : todo.status === "in_progress"
                      ? "▶"
                      : todo.status === "cancelled"
                      ? "✕"
                      : "○"}
                  </span>
                  <span
                    class="flex-1 min-w-0"
                    style={{
                      "text-decoration":
                        todo.status === "completed" ? "line-through" : "none",
                      opacity: todo.status === "completed" ? "0.7" : "1",
                    }}
                  >
                    {todo.content}
                  </span>
                </div>
              )}
            </For>
          </div>
        </Show>
      </div>
    </Show>
  );
};
