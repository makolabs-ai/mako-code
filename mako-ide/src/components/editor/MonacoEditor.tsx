import { Component, Show, createSignal, onMount, onCleanup, createEffect } from "solid-js";
import * as monaco from "monaco-editor";
import { activeFile, updateFileContent, saveActiveFile, projectRoot, pendingReveal, setPendingReveal } from "../../stores/fileStore";
import { theme, fontSize, setEditorCursor, setShowInlineAi, showInlineAi, showPanel, editorCursor } from "../../stores/uiStore";
import { settings } from "../../stores/settingsStore";
import { monacoThemes } from "../../lib/themes";
import { registerGhostTextProvider } from "./GhostText";
import { showToast } from "../../stores/toastStore";
import { startLspForFile, stopAllLspClients } from "../../lib/lsp";
import { dispatchToAgent } from "../../stores/agentStore";
import InlineAiWidget, { type InlineAiApplyPayload } from "./InlineAiWidget";
import type { Theme } from "../../stores/uiStore";

// Model + viewstate cache
const modelCache = new Map<string, monaco.editor.ITextModel>();
const viewStateCache = new Map<string, monaco.editor.ICodeEditorViewState>();

const LARGE_FILE_THRESHOLD = 512 * 1024; // 512 KB

function isLargeFile(content: string): boolean {
  return content.length >= LARGE_FILE_THRESHOLD;
}

function getOrCreateModel(path: string, content: string, language: string): monaco.editor.ITextModel {
  const existing = modelCache.get(path);
  if (existing && !existing.isDisposed()) {
    const currentLang = existing.getLanguageId();
    if (currentLang !== language) {
      monaco.editor.setModelLanguage(existing, language);
    }
    // For large files, compare length first to avoid expensive getValue()
    const needsUpdate = isLargeFile(content)
      ? existing.getValueLength() !== content.length
      : existing.getValue() !== content;
    if (needsUpdate) {
      existing.setValue(content);
    }
    return existing;
  }

  const uri = monaco.Uri.parse(`file://${path}`);
  const existingByUri = monaco.editor.getModel(uri);
  if (existingByUri) {
    modelCache.set(path, existingByUri);
    return existingByUri;
  }

  const model = monaco.editor.createModel(content, language, uri);
  modelCache.set(path, model);
  return model;
}

function getMonacoThemeName(t: Theme): string {
  return `mako-${t}`;
}

const MonacoEditor: Component = () => {
  let containerRef!: HTMLDivElement;
  let editorInstance: monaco.editor.IStandaloneCodeEditor | undefined;
  let ghostTextDisposable: monaco.IDisposable | undefined;
  let cursorDisposable: monaco.IDisposable | undefined;
  let currentPath: string | null = null;
  let onChangeDisposable: monaco.IDisposable | undefined;
  let highlightDecorations: string[] = [];
  const [selectionPillPos, setSelectionPillPos] = createSignal<{ top: number; left: number } | null>(null);

  function updateCursorAndPill() {
    const editor = editorInstance;
    if (!editor) return;
    const pos = editor.getPosition();
    const sel = editor.getSelection();
    const model = editor.getModel();
    if (!pos || !model) return;

    const selectedText = sel && !sel.isEmpty() ? model.getValueInRange(sel) : "";
    setEditorCursor({
      line: pos.lineNumber,
      column: pos.column,
      selectedText,
      startLine: sel ? sel.startLineNumber : pos.lineNumber,
      endLine: sel ? sel.endLineNumber : pos.lineNumber,
      selectionChars: selectedText.length,
    });

    if (sel && !sel.isEmpty() && selectedText.trim().length >= 3 && !showInlineAi()) {
      const coords = editor.getScrolledVisiblePosition({
        lineNumber: sel.startLineNumber,
        column: sel.startColumn,
      });
      if (coords && coords.top >= 0) {
        const clampedTop = Math.max(8, coords.top - 34);
        const clampedLeft = Math.max(16, Math.min(coords.left, (containerRef?.clientWidth || 400) - 260));
        setSelectionPillPos({ top: clampedTop, left: clampedLeft });
        return;
      }
    }
    setSelectionPillPos(null);
  }

  function getSelectionContext() {
    const editor = editorInstance;
    const file = activeFile();
    if (!editor || !file) return null;
    const model = editor.getModel();
    const sel = editor.getSelection();
    const pos = editor.getPosition();
    if (!model || !pos) return null;

    const startLine = sel && !sel.isEmpty() ? sel.startLineNumber : pos.lineNumber;
    const endLine = sel && !sel.isEmpty() ? sel.endLineNumber : pos.lineNumber;
    const selectedText = sel && !sel.isEmpty() ? model.getValueInRange(sel) : "";

    const beforeStart = Math.max(1, startLine - 40);
    const beforeEnd = Math.max(1, startLine - 1);
    const beforeContext = startLine > 1
      ? model.getValueInRange({
          startLineNumber: beforeStart,
          startColumn: 1,
          endLineNumber: beforeEnd,
          endColumn: model.getLineMaxColumn(beforeEnd),
        })
      : "";

    const totalLines = model.getLineCount();
    const afterStart = Math.min(totalLines, endLine + 1);
    const afterEnd = Math.min(totalLines, endLine + 30);
    const afterContext = endLine < totalLines
      ? model.getValueInRange({
          startLineNumber: afterStart,
          startColumn: 1,
          endLineNumber: afterEnd,
          endColumn: model.getLineMaxColumn(afterEnd),
        })
      : "";

    return {
      selectedText,
      startLine,
      endLine,
      beforeContext,
      afterContext,
      language: file.language,
      filePath: file.path,
    };
  }

  function applyInlineAiEdit(payload: InlineAiApplyPayload) {
    const editor = editorInstance;
    const model = editor?.getModel();
    if (!editor || !model) return;

    const range = payload.isReplace
      ? new monaco.Range(
          payload.startLine,
          1,
          payload.endLine,
          model.getLineMaxColumn(payload.endLine)
        )
      : new monaco.Range(
          payload.startLine,
          model.getLineMaxColumn(payload.startLine),
          payload.startLine,
          model.getLineMaxColumn(payload.startLine)
        );

    const text = payload.isReplace ? payload.code : `\n${payload.code}`;
    editor.pushUndoStop();
    editor.executeEdits("mako-inline-ai", [{ range, text, forceMoveMarkers: true }]);
    editor.pushUndoStop();
    editor.focus();
  }

  function sendSelectionToAgent(action: "ask" | "explain" | "fix") {
    const file = activeFile();
    const cur = editorCursor();
    if (!file || !cur.selectedText.trim()) return;
    const rangeStr = `${file.path}:${cur.startLine}-${cur.endLine}`;
    const snippet = `\`\`\`${file.language || ""}\n${cur.selectedText}\n\`\`\``;
    let prompt = "";
    if (action === "explain") {
      prompt = `Explain what this code in \`${rangeStr}\` does:\n\n${snippet}`;
    } else if (action === "fix") {
      prompt = `Review \`${rangeStr}\` for bugs or edge cases and fix any issues:\n\n${snippet}`;
    } else {
      prompt = `Regarding \`${rangeStr}\`:\n\n${snippet}\n\n`;
    }
    showPanel("agent");
    dispatchToAgent(
      prompt,
      { activeFile: file.path, files: [file.path] },
      action !== "ask"
    );
    setSelectionPillPos(null);
  }

  onMount(() => {
    // Register all 5 themes
    for (const [name, themeData] of Object.entries(monacoThemes)) {
      monaco.editor.defineTheme(`mako-${name}`, themeData);
    }

    editorInstance = monaco.editor.create(containerRef, {
      fontSize: fontSize(),
      fontFamily: "JetBrains Mono, Menlo, Monaco, 'Courier New', monospace",
      fontLigatures: true,
      minimap: { enabled: true },
      scrollBeyondLastLine: false,
      renderWhitespace: "selection",
      cursorBlinking: "smooth",
      cursorSmoothCaretAnimation: "on",
      smoothScrolling: true,
      padding: { top: 8 },
      bracketPairColorization: { enabled: true },
      guides: { bracketPairs: true },
      lineNumbers: "on",
      roundedSelection: true,
      tabSize: 2,
      automaticLayout: true,
      theme: getMonacoThemeName(theme()),
      // Enable inline AI ghost text suggestions (Tab to accept)
      inlineSuggest: {
        enabled: true,
        mode: "prefix",
      },
      quickSuggestions: {
        other: true,
        comments: false,
        strings: false,
      },
    });

    // Register FIM ghost text completions
    ghostTextDisposable = registerGhostTextProvider(editorInstance);

    // Register Cmd+S / Ctrl+S to save
    editorInstance.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => {
      saveActiveFile();
    });

    // Register Cmd+K / Ctrl+K for Inline AI Edit
    editorInstance.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyK, () => {
      setSelectionPillPos(null);
      setShowInlineAi(true);
    });

    cursorDisposable = editorInstance.onDidChangeCursorSelection(() => {
      updateCursorAndPill();
    });
  });

  // Watch active file changes
  createEffect(() => {
    const file = activeFile();
    const editor = editorInstance;
    if (!editor) return;

    if (currentPath) {
      const state = editor.saveViewState();
      if (state) {
        viewStateCache.set(currentPath, state);
      }
    }

    if (onChangeDisposable) {
      onChangeDisposable.dispose();
      onChangeDisposable = undefined;
    }

    if (!file) {
      editor.setModel(null);
      currentPath = null;
      return;
    }

    const large = isLargeFile(file.content);
    const model = getOrCreateModel(file.path, file.content, file.language);
    editor.setModel(model);

    if (large) {
      const sizeMB = (file.content.length / (1024 * 1024)).toFixed(1);
      showToast(`Large file (${sizeMB} MB) — some features disabled for performance`, "warn");
    }

    // Toggle performance options based on file size
    editor.updateOptions({
      minimap: { enabled: !large },
      folding: !large,
      wordWrap: large ? "off" : (settings().wordWrap as "on" | "off"),
      renderWhitespace: large ? "none" : "selection",
      guides: { bracketPairs: !large },
      bracketPairColorization: { enabled: !large },
      occurrencesHighlight: large ? "off" : "multiFile",
    });

    const savedState = viewStateCache.get(file.path);
    if (savedState) {
      editor.restoreViewState(savedState);
    }

    currentPath = file.path;

    onChangeDisposable = model.onDidChangeContent(() => {
      const value = model.getValue();
      updateFileContent(file.path, value);
    });

    // Start LSP for this file's language if not already running
    const root = projectRoot();
    if (root && editorInstance) {
      startLspForFile(file.path, root, editorInstance);
    }

    updateCursorAndPill();
  });

  // Jump-to-line reveal handler
  createEffect(() => {
    const rev = pendingReveal();
    const file = activeFile();
    const editor = editorInstance;
    if (!rev || !file || !editor || file.path !== rev.path) return;

    const model = editor.getModel();
    if (!model) return;
    const clampedLine = Math.max(1, Math.min(rev.line, model.getLineCount()));
    const col = rev.column ?? 1;
    editor.revealLineInCenter(clampedLine);
    editor.setPosition({ lineNumber: clampedLine, column: col });
    editor.focus();

    highlightDecorations = editor.deltaDecorations(highlightDecorations, [
      {
        range: new monaco.Range(clampedLine, 1, clampedLine, 1),
        options: {
          isWholeLine: true,
          className: "line-insert",
        },
      },
    ]);
    setTimeout(() => {
      if (editorInstance) {
        highlightDecorations = editorInstance.deltaDecorations(highlightDecorations, []);
      }
    }, 1400);
    setPendingReveal(null);
  });

  // Watch theme changes
  createEffect(() => {
    const t = theme();
    if (editorInstance) {
      monaco.editor.setTheme(getMonacoThemeName(t));
    }
  });

  // Watch font size changes
  createEffect(() => {
    const size = fontSize();
    if (editorInstance) {
      editorInstance.updateOptions({ fontSize: size });
    }
  });

  // Watch editor font changes
  createEffect(() => {
    const font = settings().editorFont;
    if (editorInstance) {
      editorInstance.updateOptions({ fontFamily: `${font}, Menlo, Monaco, 'Courier New', monospace` });
    }
  });

  // Watch inline AI toggle
  createEffect(() => {
    const enabled = settings().inlineAiEnabled;
    if (editorInstance) {
      editorInstance.updateOptions({
        inlineSuggest: { enabled, mode: "prefix" },
      });
    }
  });

  onCleanup(() => {
    if (currentPath && editorInstance) {
      const state = editorInstance.saveViewState();
      if (state) {
        viewStateCache.set(currentPath, state);
      }
    }

    if (ghostTextDisposable) {
      ghostTextDisposable.dispose();
    }

    if (cursorDisposable) {
      cursorDisposable.dispose();
    }

    stopAllLspClients();

    if (onChangeDisposable) {
      onChangeDisposable.dispose();
    }

    if (editorInstance) {
      editorInstance.dispose();
    }

    modelCache.forEach((model) => {
      if (!model.isDisposed()) {
        model.dispose();
      }
    });
    modelCache.clear();
    viewStateCache.clear();
  });

  return (
    <div class="relative flex-1 w-full h-full overflow-hidden">
      <div
        ref={containerRef}
        class="w-full h-full overflow-hidden"
      />

      {/* Floating Selection Action Pill */}
      <Show when={selectionPillPos() && !showInlineAi()}>
        <div
          class="absolute z-30 flex items-center gap-1 rounded-full px-2 py-1 animate-float-in"
          style={{
            top: `${selectionPillPos()!.top}px`,
            left: `${selectionPillPos()!.left}px`,
            background: "var(--bg-overlay)",
            border: "1px solid var(--border-default)",
            "box-shadow": "var(--shadow-lg)",
            "backdrop-filter": "blur(14px)",
            "-webkit-backdrop-filter": "blur(14px)",
            "font-size": "11px",
          }}
        >
          <button
            class="flex items-center gap-1 px-2 py-0.5 rounded-full font-semibold transition-colors"
            style={{
              background: "var(--accent-primary)",
              color: "var(--accent-text, #fff)",
              border: "none",
              cursor: "pointer",
            }}
            onClick={() => {
              setSelectionPillPos(null);
              setShowInlineAi(true);
            }}
          >
            <span>Edit</span>
            <span style={{ opacity: 0.85, "font-family": "var(--font-mono)" }}>⌘K</span>
          </button>
          <button
            class="px-2 py-0.5 rounded-full transition-colors"
            style={{ background: "transparent", color: "var(--text-primary)", border: "none", cursor: "pointer" }}
            onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
            onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "transparent"; }}
            onClick={() => sendSelectionToAgent("explain")}
          >
            Explain
          </button>
          <button
            class="px-2 py-0.5 rounded-full transition-colors"
            style={{ background: "transparent", color: "var(--text-primary)", border: "none", cursor: "pointer" }}
            onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
            onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "transparent"; }}
            onClick={() => sendSelectionToAgent("fix")}
          >
            Fix
          </button>
          <button
            class="px-2 py-0.5 rounded-full transition-colors"
            style={{ background: "transparent", color: "var(--text-secondary)", border: "none", cursor: "pointer" }}
            onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--bg-hover)"; }}
            onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "transparent"; }}
            onClick={() => sendSelectionToAgent("ask")}
          >
            Ask Mako
          </button>
        </div>
      </Show>

      {/* Inline AI Edit Widget (⌘K) */}
      <InlineAiWidget
        getSelectionContext={getSelectionContext}
        onApply={applyInlineAiEdit}
      />
    </div>
  );
};

export default MonacoEditor;
