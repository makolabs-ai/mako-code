import type { FileEntry } from "../../types/files";
import type { PaletteMode } from "../../stores/uiStore";

interface PaletteItem {
  id: string;
  title: string;
  subtitle?: string;
  badge?: string;
  shortcut?: string;
  swatch?: string;
  kind: "file" | "command" | "symbol" | "search" | "theme";
  score: number;
  action: () => void | Promise<void>;
}


function flattenFiles(entries: FileEntry[]): FileEntry[] {
  const out: FileEntry[] = [];
  const walk = (list: FileEntry[]) => {
    for (const entry of list) {
      if (!entry.is_dir) out.push(entry);
      if (entry.children && entry.children.length > 0) walk(entry.children);
    }
  };
  walk(entries);
  return out;
}

function fuzzyScore(text: string, query: string): number {
  if (!query) return 1;
  const t = text.toLowerCase();
  const q = query.toLowerCase().trim();
  if (!q) return 1;
  if (t === q) return 100;
  if (t.startsWith(q)) return 80;
  const idx = t.indexOf(q);
  if (idx !== -1) return 60 - Math.min(idx, 30);

  // Subsequence match
  let qi = 0;
  let gaps = 0;
  for (let ti = 0; ti < t.length && qi < q.length; ti++) {
    if (t[ti] === q[qi]) {
      qi++;
    } else if (qi > 0) {
      gaps++;
    }
  }
  if (qi === q.length) {
    return Math.max(10, 45 - gaps);
  }
  return 0;
}

const MODE_TABS: { id: PaletteMode; label: string; prefix: string }[] = [
  { id: "all", label: "All", prefix: "" },
  { id: "files", label: "Files", prefix: "" },
  { id: "commands", label: "Commands", prefix: ">" },
  { id: "symbols", label: "Symbols", prefix: "@" },
  { id: "search", label: "Code", prefix: "#" },
];


export type { PaletteItem };
export { flattenFiles, fuzzyScore, MODE_TABS };
