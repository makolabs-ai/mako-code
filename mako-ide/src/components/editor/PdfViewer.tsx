import { Component, Show, createMemo, onCleanup } from "solid-js";
import { activeFile } from "../../stores/fileStore";
import { openInDefaultApp, revealPath } from "../../lib/tauri";

function base64ToPdfBlobUrl(b64: string): string {
  const binary = atob(b64);
  const len = binary.length;
  const bytes = new Uint8Array(len);
  for (let i = 0; i < len; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  const blob = new Blob([bytes], { type: "application/pdf" });
  return URL.createObjectURL(blob);
}

const PdfViewer: Component = () => {
  const file = () => activeFile();
  let lastUrl: string | null = null;

  const blobUrl = createMemo(() => {
    const content = file()?.content;
    if (lastUrl) {
      URL.revokeObjectURL(lastUrl);
      lastUrl = null;
    }
    if (!content) return null;
    try {
      lastUrl = base64ToPdfBlobUrl(content);
      return lastUrl;
    } catch {
      return null;
    }
  });

  onCleanup(() => {
    if (lastUrl) {
      URL.revokeObjectURL(lastUrl);
      lastUrl = null;
    }
  });

  const fmtBytes = (n: number) => {
    if (n >= 1_048_576) return `${(n / 1_048_576).toFixed(2)} MB`;
    if (n >= 1024) return `${(n / 1024).toFixed(1)} KB`;
    return `${n} B`;
  };

  return (
    <div
      class="flex flex-col h-full w-full overflow-hidden"
      style={{ background: "var(--bg-base)", color: "var(--text-primary)" }}
    >
      <div
        class="flex items-center justify-between px-3 py-1.5 shrink-0 text-xs"
        style={{
          background: "var(--bg-surface)",
          "border-bottom": "1px solid var(--border-muted)",
        }}
      >
        <div class="flex items-center gap-2 min-w-0">
          <span
            class="px-1.5 py-0.5 rounded font-semibold uppercase"
            style={{
              background: "color-mix(in srgb, var(--accent-red) 15%, transparent)",
              color: "var(--accent-red)",
              "font-size": "10px",
            }}
          >
            PDF
          </span>
          <span class="font-medium truncate">{file()?.name}</span>
          <Show when={file()?.pdfMeta?.bytes}>
            {(b) => (
              <span style={{ color: "var(--text-muted)", "font-family": "var(--font-mono, monospace)" }}>
                · {fmtBytes(b())}
              </span>
            )}
          </Show>
        </div>

        <div class="flex items-center gap-1.5 shrink-0">
          <Show when={file()?.path}>
            {(p) => (
              <>
                <button
                  class="px-2 py-0.5 rounded transition-colors"
                  style={{
                    background: "var(--accent-primary)",
                    color: "#fff",
                    border: "none",
                    cursor: "pointer",
                  }}
                  onClick={() => void openInDefaultApp(p())}
                  title="Open in macOS Preview"
                >
                  Open in Preview
                </button>
                <button
                  class="px-2 py-0.5 rounded transition-colors"
                  style={{
                    background: "var(--bg-hover)",
                    color: "var(--text-secondary)",
                    border: "none",
                    cursor: "pointer",
                  }}
                  onClick={() => void revealPath(p())}
                  title="Reveal in Finder"
                >
                  Finder
                </button>
              </>
            )}
          </Show>
        </div>
      </div>

      <div class="flex-1 min-h-0 w-full">
        <Show
          when={blobUrl()}
          fallback={
            <div class="flex items-center justify-center h-full text-xs" style={{ color: "var(--text-muted)" }}>
              Unable to render PDF preview. Use &ldquo;Open in Preview&rdquo; above.
            </div>
          }
        >
          {(url) => (
            <iframe
              src={url()}
              title={file()?.name || "PDF Preview"}
              style={{ width: "100%", height: "100%", border: "none", background: "#fff" }}
            />
          )}
        </Show>
      </div>
    </div>
  );
};

export default PdfViewer;
