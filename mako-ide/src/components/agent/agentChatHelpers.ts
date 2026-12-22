import { activeFile } from "../../stores/fileStore";
import type { AgentMessage } from "../../types/agent";
import type { FileEntry } from "../../types/files";

export type SessionTodo = {
  id: string;
  content: string;
  status: "pending" | "in_progress" | "completed" | "cancelled";
};

export function extractTodosFromToolResult(raw: string): SessionTodo[] | null {
  try {
    const parsed = JSON.parse(raw);
    const todos = parsed?.ok ? parsed?.result?.todos : parsed?.todos;
    if (!Array.isArray(todos)) return null;
    const validStatuses = new Set(["pending", "in_progress", "completed", "cancelled"]);
    return todos
      .filter((t) => t && typeof t.id === "string" && typeof t.content === "string" && typeof t.status === "string")
      .filter((t) => validStatuses.has(t.status))
      .map((t) => ({
        id: t.id,
        content: t.content,
        status: t.status as SessionTodo["status"],
      }));
  } catch {
    return null;
  }
}



export const BATCH_SIZE = 150; // Number of messages to show/load at a time

export type RenderItem =
  | { kind: "single"; msg: AgentMessage }
  | { kind: "tool_group"; id: string; msgs: AgentMessage[] };

export const SLASH_COMMANDS = [
    {
      cmd: "/explain",
      desc: "Explain the active file or current problem",
      build: () => {
        const af = activeFile();
        return af && !af.isBrowser
          ? `Explain \`${af.path}\` clearly — structure, data flow, and edge cases.`
          : "Explain how this project is structured and how the main components fit together.";
      },
    },
    {
      cmd: "/fix",
      desc: "Find and fix bugs in the active file",
      build: () => {
        const af = activeFile();
        return af && !af.isBrowser
          ? `Inspect \`${af.path}\` for bugs, edge cases, or type issues and fix them.`
          : "Check the recent changes in this workspace for bugs and fix any issues.";
      },
    },
    {
      cmd: "/test",
      desc: "Generate unit tests for the active file",
      build: () => {
        const af = activeFile();
        return af && !af.isBrowser
          ? `Write thorough unit tests for \`${af.path}\` matching the project's test conventions.`
          : "Add unit tests for the key modules in this repository.";
      },
    },
    {
      cmd: "/refactor",
      desc: "Refactor for clarity, modularity & performance",
      build: () => {
        const af = activeFile();
        return af && !af.isBrowser
          ? `Refactor \`${af.path}\` to be cleaner, more modular, and easier to maintain without changing behavior.`
          : "Identify the highest-leverage refactoring opportunity in the current workspace and apply it.";
      },
    },
    {
      cmd: "/review",
      desc: "Review uncommitted git changes",
      build: () => "Run git status/diff on the workspace and give a concise, actionable code review.",
    },
    {
      cmd: "/clear",
      desc: "Start a fresh chat tab",
      build: () => "",
    },
  ];

export type SlashCommand = (typeof SLASH_COMMANDS)[number];

export function flattenFileTree(entries: FileEntry[]): string[] {
    const result: string[] = [];
    function walk(list: FileEntry[]) {
      for (const e of list) {
        if (!e.is_dir) result.push(e.path);
        if (e.children) walk(e.children);
      }
    }
    walk(entries);
    return result;
  }

