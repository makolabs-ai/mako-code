import { t } from "../../lib/i18n";
import {
  THEMES, theme, applyTheme, toggleTerminal, toggleSidebar, toggleAgentPanel,
  toggleEditor, toggleZenMode, isZenMode, terminalVisible, sidebarVisible,
  agentVisible, setSidebarTab, showPanel, setShowInlineAi,
} from "../../stores/uiStore";
import { projectRoot, activeFile, saveActiveFile, openBrowser, togglePreview, openDiff } from "../../stores/fileStore";
import { settings, updateSettings } from "../../stores/settingsStore";
import { startNewSession } from "../../stores/agentStore";
import { buildIndex } from "../../stores/indexStore";
import { setSecurityShowModal } from "../../stores/securityStore";
import { isGitRepo, fetchRemote, pullRemote, pushRemote, stageAll } from "../../stores/gitStore";
import { createTerminalTab } from "../../stores/terminalStore";
import type { Theme } from "../../stores/uiStore";
import type { PaletteItem } from "./paletteSearch";

export interface CommandCatalogDeps {
  onOpenFolder: () => void;
  onCloneRepo: () => void;
  onShowAbout: () => void;
  close: () => void;
}

export function buildCommandCatalog(props: CommandCatalogDeps): Omit<PaletteItem, "score">[] {
  const close = props.close;
    const root = projectRoot();
    const af = activeFile();
    const list: Omit<PaletteItem, "score">[] = [
      {
        id: "cmd:inline-ai",
        title: "Inline AI Edit Selection",
        subtitle: "Edit or generate code directly in the editor",
        badge: "AI",
        shortcut: "⌘K",
        kind: "command",
        action: () => {
          close();
          if (af && !af.isBrowser && !af.isDiff) {
            setShowInlineAi(true);
          }
        },
      },
      {
        id: "cmd:new-chat",
        title: "Agent: Start New Chat",
        subtitle: "Archive current chat into a tab and open a fresh session",
        badge: "AI",
        kind: "command",
        action: () => {
          close();
          showPanel("agent");
          startNewSession();
        },
      },
      {
        id: "cmd:zen",
        title: isZenMode() ? "View: Exit Zen Focus Mode" : "View: Enter Zen Focus Mode",
        subtitle: "Hide peripheral panels to focus solely on the editor",
        badge: "View",
        kind: "command",
        action: () => {
          close();
          toggleZenMode();
        },
      },
      {
        id: "cmd:toggle-agent",
        title: agentVisible() ? "View: Hide Agent Panel" : "View: Show Agent Panel",
        badge: "View",
        kind: "command",
        action: () => {
          close();
          toggleAgentPanel();
        },
      },
      {
        id: "cmd:toggle-sidebar",
        title: sidebarVisible() ? "View: Hide Sidebar" : "View: Show Sidebar",
        shortcut: "⌘B",
        badge: "View",
        kind: "command",
        action: () => {
          close();
          toggleSidebar();
        },
      },
      {
        id: "cmd:toggle-terminal",
        title: terminalVisible() ? "View: Hide Terminal" : "View: Show Terminal",
        shortcut: "⌘`",
        badge: "View",
        kind: "command",
        action: () => {
          close();
          toggleTerminal();
        },
      },
      {
        id: "cmd:new-terminal",
        title: "Terminal: New Terminal Tab",
        shortcut: "⌘⇧`",
        badge: "Terminal",
        kind: "command",
        action: () => {
          close();
          showPanel("terminal");
          createTerminalTab();
        },
      },
      {
        id: "cmd:search-workspace",
        title: "Search: Find in Workspace Files",
        subtitle: "Open full-text search across the repository",
        shortcut: "⌘⇧F",
        badge: "Search",
        kind: "command",
        action: () => {
          close();
          showPanel("files");
          setSidebarTab("search");
        },
      },
      {
        id: "cmd:git-tab",
        title: "Git: Open Source Control",
        badge: "Git",
        kind: "command",
        action: () => {
          close();
          showPanel("files");
          setSidebarTab("git");
        },
      },
      {
        id: "cmd:analyze-tab",
        title: "Security & AI Code Review",
        badge: "Analyze",
        kind: "command",
        action: () => {
          close();
          showPanel("files");
          setSidebarTab("analyze");
        },
      },
      {
        id: "cmd:open-folder",
        title: "File: Open Folder...",
        badge: "File",
        kind: "command",
        action: () => {
          close();
          props.onOpenFolder();
        },
      },
      {
        id: "cmd:clone-repo",
        title: "Git: Clone Repository...",
        badge: "Git",
        kind: "command",
        action: () => {
          close();
          props.onCloneRepo();
        },
      },
      {
        id: "cmd:open-browser",
        title: "View: Open Built-in Browser",
        badge: "View",
        kind: "command",
        action: () => {
          close();
          openBrowser();
        },
      },
      {
        id: "cmd:word-wrap",
        title: `Editor: Toggle Word Wrap (${settings().wordWrap === "on" ? "On" : "Off"})`,
        badge: "Editor",
        kind: "command",
        action: () => {
          close();
          updateSettings({ wordWrap: settings().wordWrap === "on" ? "off" : "on" });
        },
      },
      {
        id: "cmd:inline-ghost",
        title: `AI: Toggle Inline Ghost Text (${settings().inlineAiEnabled ? "On" : "Off"})`,
        badge: "AI",
        kind: "command",
        action: () => {
          close();
          updateSettings({ inlineAiEnabled: !settings().inlineAiEnabled });
        },
      },
      {
        id: "cmd:toggle-editor",
        title: "View: Toggle Editor Pane",
        badge: "View",
        kind: "command",
        action: () => {
          close();
          toggleEditor();
        },
      },
      {
        id: "cmd:about",
        title: t("palette.about"),
        badge: "Help",
        kind: "command",
        action: () => {
          close();
          props.onShowAbout();
        },
      },
    ];

    if (af) {
      list.unshift({
        id: "cmd:save",
        title: "File: Save Active File",
        shortcut: "⌘S",
        badge: "File",
        kind: "command",
        action: () => {
          close();
          saveActiveFile();
        },
      });
      if (af.path.endsWith(".md")) {
        list.push({
          id: "cmd:md-preview",
          title: "Markdown: Toggle Preview",
          shortcut: "⌘⇧V",
          badge: "Editor",
          kind: "command",
          action: () => {
            close();
            togglePreview();
          },
        });
      }
      if (root && !af.isBrowser && !af.isPreview) {
        list.push({
          id: "cmd:open-diff",
          title: "Git: View Current File Diff",
          badge: "Git",
          kind: "command",
          action: () => {
            close();
            void openDiff(af.path.replace(/::diff$/, ""), root);
          },
        });
      }
    }

    if (root) {
      list.push(
        {
          id: "cmd:build-index",
          title: "Index: Rebuild Workspace Codebase Index",
          badge: "Index",
          kind: "command",
          action: () => {
            close();
            void buildIndex(root);
          },
        },
        {
          id: "cmd:security-scan",
          title: "Security: Run Repository Security Scan",
          badge: "Security",
          kind: "command",
          action: () => {
            close();
            setSecurityShowModal(true);
          },
        },
      );
    }

    if (isGitRepo()) {
      list.push(
        {
          id: "cmd:git-stage-all",
          title: "Git: Stage All Changes",
          badge: "Git",
          kind: "command",
          action: () => {
            close();
            void stageAll();
          },
        },
        {
          id: "cmd:git-fetch",
          title: "Git: Fetch from Remote",
          badge: "Git",
          kind: "command",
          action: () => {
            close();
            void fetchRemote();
          },
        },
        {
          id: "cmd:git-pull",
          title: "Git: Pull from Remote",
          badge: "Git",
          kind: "command",
          action: () => {
            close();
            void pullRemote();
          },
        },
        {
          id: "cmd:git-push",
          title: "Git: Push to Remote",
          badge: "Git",
          kind: "command",
          action: () => {
            close();
            void pushRemote();
          },
        },
      );
    }

    // Add all 20 themes
    for (const key of Object.keys(THEMES) as Theme[]) {
      const meta = THEMES[key];
      list.push({
        id: `theme:${key}`,
        title: `Theme: ${meta.label}`,
        subtitle: meta.isDark ? "Dark theme" : "Light theme",
        badge: theme() === key ? "Active" : undefined,
        swatch: meta.accent,
        kind: "theme",
        action: () => {
          applyTheme(key);
          updateSettings({ theme: key });
          close();
        },
      });
    }

    return list;
}
