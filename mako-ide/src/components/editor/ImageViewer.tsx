import { Component, createSignal, Show } from "solid-js";
import { activeFile } from "../../stores/fileStore";
import { revealPath } from "../../lib/tauri";

const ImageViewer: Component = () => {
  const [zoom, setZoom] = createSignal<number | "fit">("fit");
  const [rotation, setRotation] = createSignal(0);
  const [dims, setDims] = createSignal<{ w: number; h: number } | null>(null);

  const file = () => activeFile();

  const fmtBytes = (n: number) => {
    if (n >= 1_048_576) return `${(n / 1_048_576).toFixed(2)} MB`;
    if (n >= 1024) return `${(n / 1024).toFixed(1)} KB`;
    return `${n} B`;
  };

  function zoomIn() {
    setZoom((z) => {
      const cur = z === "fit" ? 1 : z;
      return Math.min(8, Math.round((cur + 0.25) * 100) / 100);
    });
  }

  function zoomOut() {
    setZoom((z) => {
      const cur = z === "fit" ? 1 : z;
      return Math.max(0.1, Math.round((cur - 0.25) * 100) / 100);
    });
  }

  function handleWheel(e: WheelEvent) {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    if (e.deltaY < 0) zoomIn();
    else zoomOut();
  }

  const zoomLabel = () => {
    const z = zoom();
    return z === "fit" ? "Fit" : `${Math.round(z * 100)}%`;
  };

  return (
    <div
      class="flex flex-col h-full w-full overflow-hidden"
      style={{ background: "var(--bg-base)", color: "var(--text-primary)" }}
      onWheel={handleWheel}
    >
      {/* Toolbar */}
      <div
        class="flex items-center justify-between px-3 py-1.5 shrink-0 text-xs"
        style={{
          background: "var(--bg-surface)",
          "border-bottom": "1px solid var(--border-muted)",
        }}
      >
        <div class="flex items-center gap-2 min-w-0">
          <span class="font-medium truncate">{file()?.name}</span>
          <Show when={dims()}>
            {(d) => (
              <span style={{ color: "var(--text-muted)", "font-family": "var(--font-mono, monospace)" }}>
                {d().w} × {d().h}
              </span>
            )}
          </Show>
          <Show when={file()?.imageMeta?.bytes}>
            {(b) => (
              <span style={{ color: "var(--text-muted)", "font-family": "var(--font-mono, monospace)" }}>
                · {fmtBytes(b())}
              </span>
            )}
          </Show>
        </div>

        <div class="flex items-center gap-1 shrink-0">
          <button
            class="px-2 py-0.5 rounded transition-colors"
            style={{ background: "var(--bg-hover)", color: "var(--text-primary)", border: "none", cursor: "pointer" }}
            onClick={zoomOut}
            title="Zoom out"
          >
            −
          </button>
          <span
            class="px-1.5 text-center"
            style={{ "min-width": "44px", "font-family": "var(--font-mono, monospace)", color: "var(--text-secondary)" }}
          >
            {zoomLabel()}
          </span>
          <button
            class="px-2 py-0.5 rounded transition-colors"
            style={{ background: "var(--bg-hover)", color: "var(--text-primary)", border: "none", cursor: "pointer" }}
            onClick={zoomIn}
            title="Zoom in"
          >
            +
          </button>
          <button
            class="px-2 py-0.5 rounded transition-colors"
            style={{
              background: zoom() === "fit" ? "var(--accent-primary)" : "var(--bg-hover)",
              color: zoom() === "fit" ? "#fff" : "var(--text-primary)",
              border: "none",
              cursor: "pointer",
            }}
            onClick={() => setZoom("fit")}
            title="Fit to viewport"
          >
            Fit
          </button>
          <button
            class="px-2 py-0.5 rounded transition-colors"
            style={{
              background: zoom() === 1 ? "var(--accent-primary)" : "var(--bg-hover)",
              color: zoom() === 1 ? "#fff" : "var(--text-primary)",
              border: "none",
              cursor: "pointer",
            }}
            onClick={() => setZoom(1)}
            title="Actual size (100%)"
          >
            100%
          </button>
          <button
            class="px-2 py-0.5 rounded transition-colors"
            style={{ background: "var(--bg-hover)", color: "var(--text-primary)", border: "none", cursor: "pointer" }}
            onClick={() => setRotation((r) => (r + 90) % 360)}
            title="Rotate 90°"
          >
            ↻
          </button>
          <Show when={file()?.path}>
            {(p) => (
              <button
                class="px-2 py-0.5 rounded transition-colors"
                style={{ background: "var(--bg-hover)", color: "var(--text-secondary)", border: "none", cursor: "pointer" }}
                onClick={() => void revealPath(p())}
                title="Reveal in Finder"
              >
                Finder
              </button>
            )}
          </Show>
        </div>
      </div>

      {/* Image Canvas */}
      <div
        class="flex-1 min-h-0 overflow-auto flex items-center justify-center p-6"
        style={{
          "background-image":
            "linear-gradient(45deg, rgba(128,128,128,0.08) 25%, transparent 25%), " +
            "linear-gradient(-45deg, rgba(128,128,128,0.08) 25%, transparent 25%), " +
            "linear-gradient(45deg, transparent 75%, rgba(128,128,128,0.08) 75%), " +
            "linear-gradient(-45deg, transparent 75%, rgba(128,128,128,0.08) 75%)",
          "background-size": "16px 16px",
          "background-position": "0 0, 0 8px, 8px -8px, -8px 0px",
        }}
      >
        <Show when={file()?.content}>
          {(src) => (
            <img
              src={src()}
              alt={file()?.name || "Image preview"}
              onLoad={(e) => {
                const img = e.currentTarget;
                setDims({ w: img.naturalWidth, h: img.naturalHeight });
              }}
              style={
                zoom() === "fit"
                  ? {
                      "max-width": "100%",
                      "max-height": "100%",
                      "object-fit": "contain",
                      transform: `rotate(${rotation()}deg)`,
                      "border-radius": "4px",
                      "box-shadow": "0 4px 20px rgba(0,0,0,0.18)",
                    }
                  : {
                      width: dims() ? `${Math.round(dims()!.w * (zoom() as number))}px` : "auto",
                      height: "auto",
                      "max-width": "none",
                      transform: `rotate(${rotation()}deg)`,
                      "border-radius": "4px",
                      "box-shadow": "0 4px 20px rgba(0,0,0,0.18)",
                    }
              }
            />
          )}
        </Show>
      </div>
    </div>
  );
};

export default ImageViewer;
