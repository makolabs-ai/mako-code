import { Component } from "solid-js";
import { fontSize } from "../../stores/uiStore";

export const CompactionCard: Component<{ systemData?: Record<string, unknown> }> = (props) => {
  const data = () => props.systemData ?? {};
  const before = () => (typeof data().tokens_before === "number" ? (data().tokens_before as number) : 0);
  const after = () => (typeof data().tokens_after === "number" ? (data().tokens_after as number) : 0);
  const reason = () => (data().reason as string) ?? "auto";
  const threshold = () => (typeof data().threshold === "number" ? (data().threshold as number) : 0);
  const saved = () => Math.max(0, before() - after());
  const pct = () => (before() > 0 ? Math.round((saved() / before()) * 100) : 0);
  const fmt = (n: number) => (n >= 1000 ? `${(n / 1000).toFixed(1)}k` : `${n}`);

  return (
    <div class="flex justify-center py-3 px-4">
      <div
        class="rounded-lg"
        style={{
          background: "color-mix(in srgb, var(--accent-primary) 8%, transparent)",
          border: "1px solid color-mix(in srgb, var(--accent-primary) 28%, transparent)",
          padding: "10px 12px",
          "max-width": "440px",
          width: "100%",
          "font-size": `${fontSize() - 2}px`,
        }}
      >
        <div class="flex items-center gap-2" style={{ "margin-bottom": "6px" }}>
          <svg
            width="13"
            height="13"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2.5"
            stroke-linecap="round"
            stroke-linejoin="round"
            style={{ color: "var(--accent-primary)", "flex-shrink": "0" }}
          >
            <polyline points="4 14 10 14 10 20" />
            <polyline points="20 10 14 10 14 4" />
            <line x1="14" y1="10" x2="21" y2="3" />
            <line x1="3" y1="21" x2="10" y2="14" />
          </svg>
          <span
            style={{
              color: "var(--accent-primary)",
              "font-weight": "700",
              "text-transform": "uppercase",
              "letter-spacing": "0.06em",
              "font-size": `${fontSize() - 3}px`,
            }}
          >
            Context compacted
          </span>
          <span
            class="ml-auto shrink-0"
            style={{
              color: "var(--text-muted)",
              "font-size": `${fontSize() - 3}px`,
              "font-family": "var(--font-mono, monospace)",
            }}
          >
            {fmt(before())} → {fmt(after())}{" "}
            {saved() > 0 ? <span style={{ color: "var(--accent-green)" }}>(−{pct()}%)</span> : null}
          </span>
        </div>
        <div
          style={{
            color: "var(--text-secondary)",
            "line-height": "1.5",
            "font-size": `${fontSize() - 2.5}px`,
          }}
        >
          {reason() === "overflow" ? (
            <>
              The model rejected the last request as too large. Mako Code performed an epoch compaction and
              retried. Nothing was lost from the conversation UI, only from what the model sees going forward.
            </>
          ) : (
            <>
              This chat grew past Mako Code&apos;s model-aware auto-compact threshold
              {threshold() > 0 ? <> (~{fmt(threshold())} tokens)</> : null}. Earlier turns and tool findings
              were distilled into a structured handoff to keep attention sharp and stay inside the context
              window. Your messages above still show the full history.
            </>
          )}
        </div>
        <details style={{ "margin-top": "6px" }}>
          <summary
            style={{
              color: "var(--text-muted)",
              cursor: "pointer",
              "font-size": `${fontSize() - 3}px`,
              "user-select": "none",
            }}
          >
            How does compaction work?
          </summary>
          <div
            style={{
              "margin-top": "4px",
              color: "var(--text-muted)",
              "line-height": "1.5",
              "font-size": `${fontSize() - 3}px`,
            }}
          >
            Mako Code uses cache-friendly epoch compaction:
            <ol style={{ "padding-left": "18px", "margin-top": "2px", "list-style": "decimal" }}>
              <li>
                Stay strictly append-only until the active model&apos;s token threshold is hit so KV prefix
                caching stays hot across turns.
              </li>
              <li>
                Keep the static system prompt untouched and preserve a token-budgeted recent tail on a clean
                turn boundary.
              </li>
              <li>
                Distill earlier turns and condensed tool outputs into a structured handoff (goals, exact
                numbers/findings, files touched, decisions, and next steps) so the thread continues seamlessly.
              </li>
            </ol>
            Your visible chat above is unchanged; this only affects what the model sees on the next request.
          </div>
        </details>
      </div>
    </div>
  );
};
