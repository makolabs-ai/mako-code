import { Component } from "solid-js";

interface FileIconProps {
  name: string;
  size?: number;
}

export const FileIcon: Component<FileIconProps> = (props) => {
  const s = () => props.size ?? 13;
  const ext = () => {
    const clean = (props.name || "").trim().toLowerCase().replace(/\/$/, "");
    const base = clean.split("/").pop() || clean;
    if (base === "dockerfile") return "docker";
    if (base === "makefile") return "make";
    const dot = base.lastIndexOf(".");
    return dot !== -1 ? base.slice(dot + 1) : "";
  };

  const renderIcon = () => {
    const e = ext();
    const sz = s();

    // TSX / JSX — React-style atom
    if (e === "tsx" || e === "jsx") {
      const col = e === "tsx" ? "#38bdf8" : "#facc15";
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none" stroke={col} stroke-width="1.8" class="shrink-0">
          <circle cx="12" cy="12" r="2.2" fill={col} stroke="none" />
          <ellipse cx="12" cy="12" rx="9.5" ry="4" />
          <ellipse cx="12" cy="12" rx="9.5" ry="4" transform="rotate(60 12 12)" />
          <ellipse cx="12" cy="12" rx="9.5" ry="4" transform="rotate(120 12 12)" />
        </svg>
      );
    }

    // TypeScript
    if (e === "ts" || e === "mts" || e === "cts") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" class="shrink-0">
          <rect x="2" y="2" width="20" height="20" rx="3.5" fill="#2563eb" />
          <text x="12" y="16.5" text-anchor="middle" fill="#fff" font-size="11" font-weight="800" font-family="ui-monospace, SFMono-Regular, monospace">TS</text>
        </svg>
      );
    }

    // JavaScript
    if (e === "js" || e === "mjs" || e === "cjs") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" class="shrink-0">
          <rect x="2" y="2" width="20" height="20" rx="3.5" fill="#eab308" />
          <text x="12" y="16.5" text-anchor="middle" fill="#111" font-size="11" font-weight="800" font-family="ui-monospace, SFMono-Regular, monospace">JS</text>
        </svg>
      );
    }

    // JSON / JSONC
    if (e === "json" || e === "jsonc") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" class="shrink-0">
          <text x="12" y="17" text-anchor="middle" fill="#f59e0b" font-size="15" font-weight="700" font-family="ui-monospace, SFMono-Regular, monospace">{"{}"}</text>
        </svg>
      );
    }

    // Rust
    if (e === "rs") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" class="shrink-0">
          <rect x="2" y="2" width="20" height="20" rx="3.5" fill="#ea580c" />
          <text x="12" y="16.5" text-anchor="middle" fill="#fff" font-size="10.5" font-weight="800" font-family="ui-monospace, SFMono-Regular, monospace">RS</text>
        </svg>
      );
    }

    // Python
    if (e === "py") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" class="shrink-0">
          <rect x="2" y="2" width="20" height="20" rx="3.5" fill="#3b82f6" />
          <text x="12" y="16.5" text-anchor="middle" fill="#fde047" font-size="10.5" font-weight="800" font-family="ui-monospace, SFMono-Regular, monospace">PY</text>
        </svg>
      );
    }

    // CSS / SCSS / Tailwind
    if (e === "css" || e === "scss" || e === "less") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" class="shrink-0">
          <text x="12" y="17.5" text-anchor="middle" fill="#38bdf8" font-size="17" font-weight="800" font-family="ui-monospace, SFMono-Regular, monospace">#</text>
        </svg>
      );
    }

    // HTML / XML / SVG
    if (e === "html" || e === "htm" || e === "xml" || e === "svg") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none" stroke="#f97316" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
          <polyline points="8 6 2 12 8 18" />
          <polyline points="16 6 22 12 16 18" />
        </svg>
      );
    }

    // Markdown / Text
    if (e === "md" || e === "mdx" || e === "txt") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" class="shrink-0">
          <rect x="2" y="4" width="20" height="16" rx="2.5" fill="none" stroke="#60a5fa" stroke-width="1.8" />
          <text x="12" y="15.5" text-anchor="middle" fill="#60a5fa" font-size="9" font-weight="800" font-family="ui-monospace, SFMono-Regular, monospace">MD</text>
        </svg>
      );
    }

    // Config: TOML / YAML / PLIST / ENV
    if (e === "toml" || e === "yaml" || e === "yml" || e === "plist" || e === "env" || e === "lock") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none" stroke="#f97316" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
          <circle cx="12" cy="12" r="3" />
          <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" />
        </svg>
      );
    }

    // PDF
    if (e === "pdf") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" class="shrink-0">
          <rect x="2" y="2" width="20" height="20" rx="3.5" fill="#dc2626" />
          <text x="12" y="16" text-anchor="middle" fill="#fff" font-size="8.5" font-weight="800" font-family="ui-monospace, SFMono-Regular, monospace">PDF</text>
        </svg>
      );
    }

    // Shell / Bash / Zsh
    if (e === "sh" || e === "zsh" || e === "bash") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none" stroke="#22c55e" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
          <polyline points="4 17 10 11 4 5" />
          <line x1="12" y1="19" x2="20" y2="19" />
        </svg>
      );
    }

    // Mako
    if (e === "mako") {
      return (
        <svg width={sz} height={sz} viewBox="0 0 32 32" class="shrink-0">
          <rect width="32" height="32" rx="7" fill="#1D4ED8" />
          <path d="M7 23.5L13.2 8.5H16.6L14.2 15.8L20.8 8.5H25L22.5 23.5H19.1L20.7 13.8L14.3 20.9H11.9L13.2 14.3L10.3 23.5H7Z" fill="#FAF9F5" />
        </svg>
      );
    }

    // Default generic file
    return (
      <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none" stroke="var(--text-muted)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="shrink-0">
        <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z" />
        <polyline points="14 2 14 8 20 8" />
      </svg>
    );
  };

  return <>{renderIcon()}</>;
};
