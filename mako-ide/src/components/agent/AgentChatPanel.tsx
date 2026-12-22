import { Component, For, Show, createSignal, createEffect, createMemo, onMount, onCleanup, type Accessor } from "solid-js";
import {
  agentMessages,
  setAgentMessages,
  agentSessionId,
  agentStreaming,
  agentTokens,
  agentStatus,
  agentThinking,
  agentTurnStartedAt,
  sendAgentMessage,
  stopAgent,
  forcePushAgent,
  startNewSession,
  initAgentListeners,
  restoreAgentHistory,
  queuedMessages,
  setQueuedMessages,
  pendingAgentDispatch,
  setPendingAgentDispatch,
  activeAgentTab,
} from "../../stores/agentStore";
import { invoke } from "@tauri-apps/api/core";
import { produce } from "solid-js/store";

import { activeFile, projectRoot, fileTree, openFile, openDiff } from "../../stores/fileStore";
import type { FileEntry } from "../../types/files";
import { currentBranch } from "../../stores/gitStore";
import { settings, updateSettings } from "../../stores/settingsStore";
import { fontSize } from "../../stores/uiStore";
import { showToast } from "../../stores/toastStore";
import { getApiKey, setApiKey as saveApiKey, agentApproveCommand, agentRevertFile, agentRevertAll, clifProjectInitialized, clifInitProject, getModels } from "../../lib/tauri";
import { createVoiceController, type VoiceController } from "../../lib/voice";
import { activeLocale } from "../../lib/i18n";
import ChatMessage from "./ChatMessage";
import type { AgentContext } from "../../types/agent";

// Extracted sub-components
import { SendIcon, StopIcon } from "./icons";
import { POPULAR_MODELS, type OpenRouterModel } from "./constants";
import ModelBrowser from "./ModelBrowser";
import AgentMarkdownStyles from "./AgentMarkdownStyles";
import ContextFilesPanel from "./ContextFilesPanel";
import MentionDropdown from "./MentionDropdown";
import AgentTabs from "./AgentTabs";
import InitProjectBanner from "./InitProjectBanner";
import ProviderModelSelector from "./ProviderModelSelector";
import EmptyState from "./EmptyState";

import {
  BATCH_SIZE, SLASH_COMMANDS, extractTodosFromToolResult, flattenFileTree,
  type SessionTodo, type SlashCommand, type RenderItem,
} from "./agentChatHelpers";
import { AgentMessageList } from "./AgentMessageList";
import { AgentTaskList } from "./AgentTaskList";
import { AgentFilesTouchedStrip } from "./AgentFilesTouchedStrip";
import { AgentComposer } from "./AgentComposer";
import { AgentHeaderBar } from "./AgentHeaderBar";
import { useModelCatalog } from "./useModelCatalog";
import { useVoiceDictation } from "./useVoiceDictation";

const AgentChatPanel: Component = () => {
  let messagesEndRef: HTMLDivElement | undefined;
  let scrollContainerRef: HTMLDivElement | undefined;
  let inputRef: HTMLTextAreaElement | undefined;
  const [isUserScrolledUp, setIsUserScrolledUp] = createSignal(false);
  // model browser state is held in signals below
  const [inputValue, setInputValue] = createSignal("");
  const [visibleCount, setVisibleCount] = createSignal(BATCH_SIZE); // how many messages to show from the end
  const [contextFiles, setContextFiles] = createSignal<string[]>([]);
  const [initialized, setInitialized] = createSignal(false);
  const {
    hasApiKey, apiKeyInput, setApiKeyInput, showSettings, setShowSettings, savingKey,
    modelDropdownOpen, setModelDropdownOpen, openRouterModels, ollamaModels,
    modelSearch, setModelSearch, fetchingModels, modelSort, setModelSort,
    modelProviderFilter, setModelProviderFilter, loadingOllamaModels,
    fetchOpenRouterModels, filteredModels, loadOllamaModels,
    checkApiKey, handleSaveApiKey, handleProviderChange, handleModelChange,
  } = useModelCatalog();
  const [thinkingExpanded, setThinkingExpanded] = createSignal(false);
  const [thinkingNow, setThinkingNow] = createSignal(Date.now());
  const { voiceState, toggleVoiceInput } = useVoiceDictation(inputValue, setInputValue, () => inputRef, autoResize);
  onMount(() => {
    const t = setInterval(() => { if (agentStreaming()) setThinkingNow(Date.now()); }, 200);
    onCleanup(() => clearInterval(t));
  });

  const [pendingCommand, setPendingCommand] = createSignal<{ sessionId: string; command: string; toolCallId: string; prefix?: string } | null>(null);
  const [clifInitializing, setClifInitializing] = createSignal(false);
  const [clifInitProgress, setClifInitProgress] = createSignal<{ step: number; total: number; message: string; elapsed_secs: number }>({ step: 0, total: 15, message: "", elapsed_secs: 0 });
  const [clifExists, setClifExists] = createSignal<boolean | null>(null); // null = checking
  const [webSearchEnabled, setWebSearchEnabled] = createSignal(false);
  const [mentionActive, setMentionActive] = createSignal(false);
  const [mentionQuery, setMentionQuery] = createSignal("");
  const [mentionIndex, setMentionIndex] = createSignal(0);
  const [mentionStart, setMentionStart] = createSignal(0);
  const [pastedImages, setPastedImages] = createSignal<string[]>([]); // base64 data URLs
  const [agentMode, setAgentMode] = createSignal<"agent" | "ask" | "plan">("agent");
  const [taskListExpanded, setTaskListExpanded] = createSignal(true);
  const [slashActive, setSlashActive] = createSignal(false);
  const [slashIndex, setSlashIndex] = createSignal(0);
  const [touchedExpanded, setTouchedExpanded] = createSignal(false);



  const slashSuggestions = createMemo(() => {
    if (!slashActive()) return [];
    const q = inputValue().trim().toLowerCase();
    return SLASH_COMMANDS.filter((s) => s.cmd.startsWith(q));
  });

  // Live "Files Touched" derived from tool calls in the current conversation
  const touchedFiles = createMemo(() => {
    const map = new Map<string, { path: string; name: string; kind: "edited" | "read" }>();
    const root = projectRoot() || "";
    for (const msg of agentMessages) {
      if (msg.role !== "tool_call") continue;
      const name = msg.toolName;
      const args = msg.toolCalls?.[0]?.arguments;
      const rawPath = typeof args?.path === "string" ? args.path : null;
      if (!rawPath) continue;
      if (name !== "edit_file" && name !== "write_file" && name !== "read_file") continue;
      const fullPath = root && !rawPath.startsWith("/") ? `${root}/${rawPath}` : rawPath;
      const fileName = fullPath.split("/").pop() || fullPath;
      const isEdit = name === "edit_file" || name === "write_file";
      const prev = map.get(fullPath);
      if (!prev || isEdit) {
        map.set(fullPath, {
          path: fullPath,
          name: fileName,
          kind: isEdit ? "edited" : prev?.kind ?? "read",
        });
      }
    }
    return Array.from(map.values());
  });

  // Consume cross-IDE dispatches (from Editor Selection, Breadcrumbs, AI Review)
  createEffect(() => {
    const req = pendingAgentDispatch();
    if (!req) return;
    setPendingAgentDispatch(null);

    if (req.context?.files && req.context.files.length > 0) {
      setContextFiles((prev) => {
        const next = new Set(prev);
        for (const f of req.context!.files!) next.add(f);
        return Array.from(next);
      });
    }

    if (req.autoSend && (hasApiKey() || settings().aiProvider === "ollama")) {
      void sendAgentMessage(req.text, { ...buildContext(), ...req.context });
    } else {
      setInputValue(req.text);
      setTimeout(() => {
        if (inputRef) {
          autoResize(inputRef);
          inputRef.focus();
        }
      }, 30);
    }
  });


  const mentionSuggestions = createMemo(() => {
    if (!mentionActive()) return [];
    const q = mentionQuery().toLowerCase();
    const root = projectRoot() || "";
    return flattenFileTree(fileTree())
      .map((p) => p.startsWith(root) ? p.slice(root.length + 1) : p)
      .filter((p) => !q || p.toLowerCase().includes(q))
      .slice(0, 15);
  });


  onMount(async () => {
    await initAgentListeners();
    setInitialized(true);
    await checkApiKey();

    // Restore persisted chat history for this project
    if (projectRoot()) {
      await restoreAgentHistory(projectRoot()!);
    }

    // Listen for run_command approval requests from the agent
    const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
    const appWindow = getCurrentWebviewWindow();
    const unlisten = await appWindow.listen<{ session_id: string; command: string; tool_call_id: string; prefix?: string }>(
      "agent_command_approval",
      (event) => {
        setPendingCommand({
          sessionId: event.payload.session_id,
          command: event.payload.command,
          toolCallId: event.payload.tool_call_id,
          prefix: event.payload.prefix,
        });
      }
    );

    // Listen for init progress and completion
    const unlistenProgress = await appWindow.listen<{ step: number; total: number; message: string; elapsed_secs: number }>("clif_init_progress", (event) => {
      setClifInitProgress(event.payload);
    });
    const unlistenDone = await appWindow.listen<{ success: boolean; message: string }>("clif_init_done", (event) => {
      setClifInitializing(false);
      setClifInitProgress({ step: 0, total: 15, message: "", elapsed_secs: 0 });
      if (event.payload.success) {
        setClifExists(true);
      }
    });

    onCleanup(() => { unlisten(); unlistenProgress(); unlistenDone(); });

    // Check if CLIF.md exists for current project
    if (projectRoot()) {
      clifProjectInitialized(projectRoot()!).then((exists) => setClifExists(exists));
    }
  });


  // Only render last N messages to keep DOM lean (user can load more)
  const visibleMessages = createMemo(() => {
    const all = agentMessages;
    const count = visibleCount();
    return all.slice(-count);
  });

  // Group consecutive tool_call messages into a single sleek collapsible "Steps" accordion


  const groupedVisibleMessages = createMemo<RenderItem[]>(() => {
    const list = visibleMessages();
    const out: RenderItem[] = [];
    let currentTools: (typeof agentMessages)[number][] = [];

    const flushTools = () => {
      if (currentTools.length === 0) return;
      if (currentTools.length === 1) {
        out.push({ kind: "single", msg: currentTools[0] });
      } else {
        out.push({
          kind: "tool_group",
          id: currentTools[0].id,
          msgs: currentTools,
        });
      }
      currentTools = [];
    };

    for (const m of list) {
      if (m.role === "tool_result") continue;
      if (m.role === "tool_call") {
        currentTools.push(m);
      } else {
        flushTools();
        out.push({ kind: "single", msg: m });
      }
    }
    flushTools();
    return out;
  });

  const [expandedGroups, setExpandedGroups] = createSignal<Record<string, boolean>>({});

  // Number of older messages not currently visible
  const hiddenCount = createMemo(() => {
    const total = agentMessages.length;
    const visible = visibleCount();
    return Math.max(0, total - visible);
  });

  // Pick the most recent tool_result that produced a todo list AND remember
  // which message produced it. The msg id lets us auto-clear per-item and
  // panel-wide dismissals when the agent writes a fresh list later.
  const sessionTodoSource = createMemo<{ todos: SessionTodo[]; msgId: string | null }>(
    () => {
      for (let i = agentMessages.length - 1; i >= 0; i--) {
        const msg = agentMessages[i];
        if (msg.role !== "tool_result") continue;
        const todos = extractTodosFromToolResult(msg.content);
        if (todos) return { todos, msgId: msg.id };
      }
      return { todos: [], msgId: null };
    },
  );

  const [taskSourceMsgId, setTaskSourceMsgId] = createSignal<string | null>(null);
  const [dismissedTodoIds, setDismissedTodoIds] = createSignal<Set<string>>(new Set());
  const [taskListDismissed, setTaskListDismissed] = createSignal(false);

  // When the agent writes a new todo list, reset local dismissals so fresh
  // tasks show up rather than being silently filtered.
  createEffect(() => {
    const src = sessionTodoSource().msgId;
    if (src && src !== taskSourceMsgId()) {
      setTaskSourceMsgId(src);
      setDismissedTodoIds(new Set<string>());
      setTaskListDismissed(false);
      setTaskListExpanded(true);
    }
  });

  const sessionTodos = createMemo<SessionTodo[]>(() => {
    const dismissed = dismissedTodoIds();
    return sessionTodoSource().todos.filter((t) => !dismissed.has(t.id));
  });

  function dismissTodo(id: string) {
    setDismissedTodoIds((prev) => {
      const next = new Set(prev);
      next.add(id);
      return next;
    });
  }

  function dismissTaskList() {
    setTaskListDismissed(true);
  }

  function undismissAll() {
    setDismissedTodoIds(new Set<string>());
    setTaskListDismissed(false);
  }

  /**
   * DISCARD — nuke the task list from the agent's context, not just the UI.
   *
   * Mutates the most recent tool_result message to report an empty todo list
   * so subsequent LLM turns see nothing (the provider re-sends the entire
   * conversation each turn; rewriting history is how we actually change what
   * the model remembers). Also clears the server-side SESSION_TODOS map so
   * `todo_read` returns empty too, and inserts a system message explaining
   * what happened.
   *
   * This is irreversible from the UI (no "restore"); that's the whole point
   * vs. plain Dismiss.
   */
  async function discardTaskList() {
    const src = sessionTodoSource();
    if (!src.msgId) return;

    // 1) Rewrite the tool_result so the agent's own history loop no longer
    //    contains the todo data.
    setAgentMessages(
      produce((msgs) => {
        const idx = msgs.findIndex((m) => m.id === src.msgId);
        if (idx >= 0) {
          msgs[idx].content = JSON.stringify({
            ok: true,
            result: { todos: [] },
            note: "User discarded the task list.",
          });
        }
        msgs.push({
          id: `sys-discard-${Date.now()}`,
          role: "system",
          content:
            "Task list discarded by user. The agent will see an empty list going forward.",
          timestamp: Date.now(),
          status: "done",
        });
      }),
    );

    // 2) Clear server-side todos so `todo_read` returns nothing.
    try {
      await invoke("agent_clear_todos", { sessionId: agentSessionId() });
    } catch {
      // Non-fatal; the mutation above is what really matters for the model.
    }

    // 3) Reset local UI state.
    setDismissedTodoIds(new Set<string>());
    setTaskListDismissed(false);
    setTaskSourceMsgId(null);
  }

  const todoCounts = createMemo(() => {
    const todos = sessionTodos();
    return {
      pending: todos.filter((t) => t.status === "pending").length,
      in_progress: todos.filter((t) => t.status === "in_progress").length,
      completed: todos.filter((t) => t.status === "completed").length,
      cancelled: todos.filter((t) => t.status === "cancelled").length,
      total: todos.length,
    };
  });

  const hasDismissedItems = createMemo(() => {
    return sessionTodoSource().todos.some((t) => dismissedTodoIds().has(t.id));
  });

  // Load older messages in batches
  function loadMoreMessages() {
    setVisibleCount(prev => prev + BATCH_SIZE);
  }

  // Track whether user has scrolled up manually
  function handleScroll() {
    if (!scrollContainerRef) return;
    const { scrollTop, scrollHeight, clientHeight } = scrollContainerRef;
    // Consider "at bottom" if within 80px of the bottom
    const atBottom = scrollHeight - scrollTop - clientHeight < 80;
    setIsUserScrolledUp(!atBottom);
  }

  // Scroll to bottom programmatically — wait for DOM paint so newly added user bubbles are fully visible
  function scrollToBottom(smooth = true) {
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        if (scrollContainerRef) {
          scrollContainerRef.scrollTo({
            top: scrollContainerRef.scrollHeight,
            behavior: smooth ? "smooth" : "instant",
          });
        } else if (messagesEndRef) {
          messagesEndRef.scrollIntoView({ behavior: smooth ? "smooth" : "instant", block: "end" });
        }
      });
    });
  }

  // Auto-scroll on new messages or live reasoning — only if user hasn't scrolled up
  createEffect(() => {
    const _len = agentMessages.length;
    const _thinking = agentThinking().length;
    if (!isUserScrolledUp()) {
      scrollToBottom(_len > 0 && _thinking === 0);
    }
  });

  function autoResize(el: HTMLTextAreaElement) {
    el.style.height = "auto";
    el.style.height = Math.min(el.scrollHeight, 150) + "px";
  }

  function buildContext(): AgentContext | undefined {
    const ctx: AgentContext = {};
    const af = activeFile();
    if (af) ctx.activeFile = af.path;
    const branch = currentBranch();
    if (branch) ctx.gitBranch = branch;
    const files = contextFiles();
    if (files.length > 0) ctx.files = files;
    ctx.agentMode = agentMode();

    return Object.keys(ctx).length > 0 ? ctx : undefined;
  }

  // Re-check CLIF.md when project changes, auto-init if missing
  createEffect(() => {
    const root = projectRoot();
    if (root) {
      // Restore chat history for new project
      restoreAgentHistory(root);

      setClifExists(null);
      clifProjectInitialized(root).then((exists) => {
        setClifExists(exists);
        // Auto-init in background if no CLIF.md and we have an API key
        if (!exists && settings().aiProvider !== "ollama") {
          handleInitProject();
        }
      });
    } else {
      setClifExists(null);
    }
  });

  async function handleInitProject() {
    const root = projectRoot();
    if (!root || clifInitializing()) return;
    const key = await getApiKey(settings().aiProvider).catch(() => null);
    setClifInitializing(true);
    setClifInitProgress({ step: 0, total: 15, message: "Starting analysis...", elapsed_secs: 0 });
    try {
      await clifInitProject(root, settings().aiModel, key, settings().aiProvider);
    } catch (e) {
      setClifInitializing(false);
      setClifInitProgress({ step: 0, total: 15, message: "", elapsed_secs: 0 });
    }
  }

  async function handleSend(force = false) {
    const text = inputValue().trim();
    const imgs = pastedImages();
    if (!text && imgs.length === 0) return;

    setInputValue("");
    if (inputRef) inputRef.style.height = "auto";
    setIsUserScrolledUp(false);
    scrollToBottom(false);
    const ctx = buildContext();
    setContextFiles([]);
    const imagesToSend = imgs.slice();
    setPastedImages([]);

    if (force) {
      // Force push: cancel current agent, clear queue, send immediately
      if (webSearchEnabled() && settings().aiProvider === "openrouter") {
        const baseModel = settings().aiModel.replace(/:online$/, "");
        await forcePushAgent(text, ctx, baseModel + ":online", imagesToSend);
      } else {
        await forcePushAgent(text, ctx, undefined, imagesToSend);
      }
    } else if (agentStreaming() || clifInitializing()) {
      // Queue the message
      sendAgentMessage(text, ctx, undefined, imagesToSend);
    } else {
      // Send immediately
      if (webSearchEnabled() && settings().aiProvider === "openrouter") {
        const baseModel = settings().aiModel.replace(/:online$/, "");
        await sendAgentMessage(text, ctx, baseModel + ":online", imagesToSend);
      } else {
        await sendAgentMessage(text, ctx, undefined, imagesToSend);
      }
    }
  }

  function selectMention(relPath: string) {
    const root = projectRoot() || "";
    const fullPath = root + "/" + relPath;
    if (!contextFiles().includes(fullPath)) {
      setContextFiles([...contextFiles(), fullPath]);
    }
    const val = inputValue();
    const before = val.slice(0, mentionStart());
    const after = val.slice(inputRef?.selectionStart ?? val.length);
    setInputValue(before + after);
    setMentionActive(false);
    inputRef?.focus();
  }


  function selectSlashCommand(item: SlashCommand) {
    setSlashActive(false);
    if (item.cmd === "/clear") {
      setInputValue("");
      if (inputRef) inputRef.style.height = "auto";
      if (!agentStreaming()) startNewSession();
      return;
    }
    const prompt = item.build();
    setInputValue(prompt);
    setTimeout(() => {
      if (inputRef) {
        autoResize(inputRef);
        inputRef.focus();
      }
    }, 10);
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (slashActive() && slashSuggestions().length > 0) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setSlashIndex((i) => Math.min(i + 1, slashSuggestions().length - 1));
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        setSlashIndex((i) => Math.max(i - 1, 0));
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        selectSlashCommand(slashSuggestions()[slashIndex()]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setSlashActive(false);
        return;
      }
    }
    if (mentionActive() && mentionSuggestions().length > 0) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setMentionIndex((i) => Math.min(i + 1, mentionSuggestions().length - 1));
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        setMentionIndex((i) => Math.max(i - 1, 0));
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        selectMention(mentionSuggestions()[mentionIndex()]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setMentionActive(false);
        return;
      }
    }
    // Enter: send message (queue if agent running)
    // Shift+Enter: newline (default browser behavior - do nothing)
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      handleSend();
    }
  }

  function handlePaste(e: ClipboardEvent) {
    const items = e.clipboardData?.items;
    if (!items) return;
    const imageItems = Array.from(items).filter((item) => item.type.startsWith("image/"));
    if (imageItems.length === 0) return;
    // We have image(s) — prevent default only if we're consuming image data
    e.preventDefault();
    imageItems.forEach((item) => {
      const blob = item.getAsFile();
      if (!blob) return;
      const reader = new FileReader();
      reader.onload = () => {
        const dataUrl = reader.result as string;
        setPastedImages((imgs) => [...imgs, dataUrl]);
      };
      reader.readAsDataURL(blob);
    });
  }

  function removePastedImage(idx: number) {
    setPastedImages((imgs) => imgs.filter((_, i) => i !== idx));
  }

  function addActiveFileAsContext() {
    const af = activeFile();
    if (af && !contextFiles().includes(af.path)) {
      setContextFiles([...contextFiles(), af.path]);
    }
  }

  function removeContextFile(path: string) {
    setContextFiles(contextFiles().filter((f) => f !== path));
  }

  // SetupView is now imported from ./SetupView

  // SettingsPanel is now imported from ./SettingsPanel

  return (
    <div
      class="flex flex-col h-full overflow-hidden"
      style={{
        background: "var(--bg-surface)",
        "font-size": "var(--ui-font-size)",
        position: "relative",
      }}
    >
      <AgentHeaderBar
        modelDropdownOpen={modelDropdownOpen}
        setModelDropdownOpen={setModelDropdownOpen}
        openRouterModels={openRouterModels}
        fetchOpenRouterModels={fetchOpenRouterModels}
        hasApiKey={hasApiKey}
        showSettings={showSettings}
        setShowSettings={setShowSettings}
        handleProviderChange={handleProviderChange}
        apiKeyInput={apiKeyInput}
        setApiKeyInput={setApiKeyInput}
        savingKey={savingKey}
        handleSaveApiKey={handleSaveApiKey}
        clifInitializing={clifInitializing}
        clifExists={clifExists}
        clifInitProgress={clifInitProgress}
        handleInitProject={handleInitProject}
        modelSearch={modelSearch}
        setModelSearch={setModelSearch}
        modelProviderFilter={modelProviderFilter}
        setModelProviderFilter={setModelProviderFilter}
        modelSort={modelSort}
        setModelSort={setModelSort}
        fetchingModels={fetchingModels}
        filteredModels={filteredModels}
        ollamaModels={ollamaModels}
        loadingOllamaModels={loadingOllamaModels}
        loadOllamaModels={loadOllamaModels}
        handleModelChange={handleModelChange}
      />

      <AgentMessageList
        setScrollContainerRef={(el) => { scrollContainerRef = el; }}
        setMessagesEndRef={(el) => { messagesEndRef = el; }}
        handleScroll={handleScroll}
        hasApiKey={hasApiKey}
        clifInitializing={clifInitializing}
        setShowSettings={setShowSettings}
        buildContext={buildContext}
        setInputValue={setInputValue}
        focusInputWithResize={() => { if (inputRef) { autoResize(inputRef); inputRef.focus(); } }}
        hiddenCount={hiddenCount}
        loadMoreMessages={loadMoreMessages}
        groupedVisibleMessages={groupedVisibleMessages}
        expandedGroups={expandedGroups}
        setExpandedGroups={setExpandedGroups}
        pendingCommand={pendingCommand}
        setPendingCommand={setPendingCommand}
        thinkingExpanded={thinkingExpanded}
        setThinkingExpanded={setThinkingExpanded}
        thinkingNow={thinkingNow}
        isUserScrolledUp={isUserScrolledUp}
        setIsUserScrolledUp={setIsUserScrolledUp}
        scrollToBottom={scrollToBottom}
      />

      {/* Files In Context Panel */}
      <Show when={contextFiles().length > 0}>
        <ContextFilesPanel
          files={contextFiles()}
          projectRoot={projectRoot() || ""}
          onRemove={removeContextFile}
          fontSize={fontSize()}
        />
      </Show>


      <AgentTaskList
        sessionTodos={sessionTodos}
        taskListDismissed={taskListDismissed}
        taskListExpanded={taskListExpanded}
        setTaskListExpanded={setTaskListExpanded}
        todoCounts={todoCounts}
        hasDismissedItems={hasDismissedItems}
        dismissedTodoIds={dismissedTodoIds}
        sessionTodoSource={sessionTodoSource}
        dismissTodo={dismissTodo}
        dismissTaskList={dismissTaskList}
        discardTaskList={discardTaskList}
        undismissAll={undismissAll}
      />

      <AgentFilesTouchedStrip
        touchedFiles={touchedFiles}
        touchedExpanded={touchedExpanded}
        setTouchedExpanded={setTouchedExpanded}
      />

      <AgentComposer
        setInputRef={(el) => { inputRef = el; }}
        inputValue={inputValue}
        setInputValue={setInputValue}
        slashActive={slashActive}
        setSlashActive={setSlashActive}
        slashIndex={slashIndex}
        setSlashIndex={setSlashIndex}
        slashSuggestions={slashSuggestions}
        selectSlashCommand={selectSlashCommand}
        mentionActive={mentionActive}
        setMentionActive={setMentionActive}
        mentionQuery={mentionQuery}
        setMentionQuery={setMentionQuery}
        mentionIndex={mentionIndex}
        setMentionIndex={setMentionIndex}
        setMentionStart={setMentionStart}
        mentionSuggestions={mentionSuggestions}
        selectMention={selectMention}
        pastedImages={pastedImages}
        removePastedImage={removePastedImage}
        contextFiles={contextFiles}
        setIsUserScrolledUp={setIsUserScrolledUp}
        scrollToBottom={scrollToBottom}
        buildContext={buildContext}
        addActiveFileAsContext={addActiveFileAsContext}
        autoResize={autoResize}
        handleKeyDown={handleKeyDown}
        handlePaste={handlePaste}
        voiceState={voiceState}
        toggleVoiceInput={toggleVoiceInput}
        handleSend={handleSend}
        clifInitializing={clifInitializing}
        agentMode={agentMode}
        setAgentMode={setAgentMode}
        webSearchEnabled={webSearchEnabled}
        setWebSearchEnabled={setWebSearchEnabled}
      />

      <AgentMarkdownStyles />
    </div>
  );
};

export default AgentChatPanel;
