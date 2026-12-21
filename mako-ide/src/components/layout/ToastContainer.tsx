import { Component, For } from "solid-js";
import { toasts, dismissToast } from "../../stores/toastStore";

const ToastContainer: Component = () => {
  const accentFor = (type: string) => {
    if (type === "error") return "var(--accent-red)";
    if (type === "warn") return "var(--accent-yellow)";
    return "var(--accent-green)";
  };
  return (
    <div class="fixed bottom-10 right-4 z-[900] flex flex-col gap-2 pointer-events-none">
      <For each={toasts()}>
        {(toast) => (
          <div
            class="pointer-events-auto flex items-center gap-2.5 px-3.5 py-2.5 rounded-xl text-xs max-w-sm animate-slide-in"
            style={{
              background: "var(--bg-overlay)",
              color: "var(--text-primary)",
              border: `1px solid color-mix(in srgb, ${accentFor(toast.type)} 40%, var(--border-default))`,
              "box-shadow": "var(--shadow-lg)",
              "backdrop-filter": "blur(16px)",
              "-webkit-backdrop-filter": "blur(16px)",
            }}
          >
            <span
              class="shrink-0 rounded-full"
              style={{ width: "7px", height: "7px", background: accentFor(toast.type) }}
            />
            <span class="flex-1" style={{ "line-height": "1.4" }}>{toast.message}</span>
            <button
              class="shrink-0 opacity-50 hover:opacity-100 transition-opacity"
              style={{ color: "var(--text-muted)", background: "none", border: "none", cursor: "pointer", padding: "2px" }}
              onClick={() => dismissToast(toast.id)}
            >
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
                <line x1="18" y1="6" x2="6" y2="18" /><line x1="6" y1="6" x2="18" y2="18" />
              </svg>
            </button>
          </div>
        )}
      </For>
    </div>
  );
};

export default ToastContainer;
