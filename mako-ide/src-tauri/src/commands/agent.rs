use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager};
use tokio::io::{AsyncBufReadExt, BufReader};
use uuid::Uuid;

use crate::commands::git::get_git_context;

static AGENT_SESSIONS: std::sync::LazyLock<Arc<Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

#[derive(Clone, Debug)]
struct CommandApproval {
    approved: bool,
    always_allow: bool,
}

// Pending command approvals: session_id -> oneshot sender
static COMMAND_APPROVALS: std::sync::LazyLock<Arc<Mutex<HashMap<String, tokio::sync::oneshot::Sender<CommandApproval>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// Per-conversation auto-approved command prefixes (e.g. "cargo", "npm", "git")
static CONV_APPROVED_PREFIXES: std::sync::LazyLock<Arc<Mutex<HashMap<String, HashSet<String>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// Per-conversation pre-edit file snapshots for 1-click Revert:
// conversation_id -> (canonical_path -> Option<original_content>; None means file did not exist before agent created it)
static CONV_CHECKPOINTS: std::sync::LazyLock<Arc<Mutex<HashMap<String, HashMap<PathBuf, Option<String>>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// session_id (transient, one per `agent_chat` invocation) -> conversation_id
// (stable across user turns, e.g. "default", "pr-123"). Populated when
// `agent_chat` starts and removed when the session ends. Lets the existing
// session-keyed helpers transparently resolve to the long-lived conversation.
static SESSION_TO_CONV: std::sync::LazyLock<Arc<Mutex<HashMap<String, String>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// Files read during a conversation: conversation_id -> canonical paths.
// Lives across user turns so `edit_file` does not lose its read-before-edit
// invariant when the user sends a follow-up message.
static CONV_READ_FILES: std::sync::LazyLock<Arc<Mutex<HashMap<String, HashSet<PathBuf>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TodoItem {
    id: String,
    content: String,
    status: String,
}

// Conversation-scoped todo lists: conversation_id -> todo items. Persists
// across user turns within the same chat tab so `todo_read` survives
// compaction and message-history replay.
static CONV_TODOS: std::sync::LazyLock<Arc<Mutex<HashMap<String, Vec<TodoItem>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

/// Resolve a transient session_id to its stable conversation_id. Returns the
/// conversation_id if mapped, else falls back to the session_id itself for
/// backward compatibility with any caller that hasn't been migrated yet.
fn conv_for_session(session_id: &str) -> String {
    SESSION_TO_CONV
        .lock()
        .ok()
        .and_then(|m| m.get(session_id).cloned())
        .unwrap_or_else(|| session_id.to_string())
}

/// Build the effective conversation key by prefixing the user-facing tab
/// id with the Tauri window label. This isolates state across windows so
/// two windows passing tab id "default" never collide. The default tab
/// is normalized to the literal "default" so legacy callers without a
/// conversation id behave identically (just per-window).
fn scoped_conversation_id(window_label: &str, conversation_id: Option<&str>) -> String {
    let tab = conversation_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
    format!("{}::{}", window_label, tab)
}

/// Soft cap on the number of distinct conversations the backend tracks.
/// At 256 conversations × ~50 paths × ~100 bytes ≈ 1.3 MB of resident
/// state, well under any realistic memory budget. If the user opens
/// more tabs than this without closing them, we drop arbitrary stale
/// entries to make room rather than letting the maps grow forever.
const MAX_TRACKED_CONVERSATIONS: usize = 256;

/// Make room in a conversation-keyed map without reaching for an LRU
/// crate. Picks an arbitrary entry whose key is NOT the one we're about
/// to insert and removes it. This is "good enough" eviction for state
/// that's only a soft optimization (read-tracking + todos) — losing one
/// stale entry just means that conversation gets a fresh start on its
/// next user turn, which is harmless.
fn evict_one_if_full<V>(map: &mut HashMap<String, V>, keep: &str) {
    if map.len() < MAX_TRACKED_CONVERSATIONS {
        return;
    }
    let victim = map
        .keys()
        .find(|k| k.as_str() != keep)
        .cloned();
    if let Some(k) = victim {
        map.remove(&k);
    }
}

/// Frontend calls this to approve or deny a pending run_command.
/// If `always_allow` is true, the command's leading binary/prefix is remembered
/// for the rest of this conversation.
#[tauri::command]
pub async fn agent_approve_command(
    session_id: String,
    approved: bool,
    always_allow: Option<bool>,
) -> Result<(), String> {
    let tx = {
        let mut map = COMMAND_APPROVALS.lock().map_err(|e| e.to_string())?;
        map.remove(&session_id)
    };
    if let Some(tx) = tx {
        let _ = tx.send(CommandApproval {
            approved,
            always_allow: always_allow.unwrap_or(false),
        });
    }
    Ok(())
}

/// Revert a single file touched by the agent in this conversation back to its
/// pre-edit checkpoint (or delete it if the agent created it).
#[tauri::command]
pub async fn agent_revert_file(
    window: tauri::Window,
    conversation_id: String,
    path: String,
) -> Result<String, String> {
    let key = scoped_conversation_id(window.label(), Some(&conversation_id));
    let target = PathBuf::from(&path);
    let canonical = std::fs::canonicalize(&target).unwrap_or(target);

    let snapshot = {
        let mut map = CONV_CHECKPOINTS.lock().map_err(|e| e.to_string())?;
        map.get_mut(&key).and_then(|files| files.remove(&canonical))
    };

    match snapshot {
        Some(Some(original)) => {
            tokio::fs::write(&canonical, original)
                .await
                .map_err(|e| format!("Failed to restore '{}': {}", canonical.display(), e))?;
            let _ = window.emit(
                "file-changed",
                json!({ "path": canonical.to_string_lossy(), "kind": "modify" }),
            );
            Ok(format!("Reverted {}", canonical.display()))
        }
        Some(None) => {
            if canonical.exists() {
                tokio::fs::remove_file(&canonical)
                    .await
                    .map_err(|e| format!("Failed to remove '{}': {}", canonical.display(), e))?;
            }
            let _ = window.emit(
                "file-changed",
                json!({ "path": canonical.to_string_lossy(), "kind": "modify" }),
            );
            Ok(format!("Removed newly created file {}", canonical.display()))
        }
        None => Err("No checkpoint found for this file in the current session.".to_string()),
    }
}

/// Revert all files touched by the agent in this conversation.
#[tauri::command]
pub async fn agent_revert_all(
    window: tauri::Window,
    conversation_id: String,
) -> Result<usize, String> {
    let key = scoped_conversation_id(window.label(), Some(&conversation_id));
    let entries: Vec<(PathBuf, Option<String>)> = {
        let mut map = CONV_CHECKPOINTS.lock().map_err(|e| e.to_string())?;
        map.remove(&key)
            .map(|m| m.into_iter().collect())
            .unwrap_or_default()
    };

    let mut count = 0usize;
    for (path, original) in entries {
        match original {
            Some(content) => {
                if tokio::fs::write(&path, content).await.is_ok() {
                    count += 1;
                    let _ = window.emit(
                        "file-changed",
                        json!({ "path": path.to_string_lossy(), "kind": "modify" }),
                    );
                }
            }
            None => {
                if !path.exists() || tokio::fs::remove_file(&path).await.is_ok() {
                    count += 1;
                    let _ = window.emit(
                        "file-changed",
                        json!({ "path": path.to_string_lossy(), "kind": "modify" }),
                    );
                }
            }
        }
    }
    Ok(count)
}

/// Kill all active agent sessions (called on window close)
pub fn kill_all_agent_sessions() {
    if let Ok(mut sessions) = AGENT_SESSIONS.lock() {
        for (_, tx) in sessions.drain() {
            let _ = tx.send(());
        }
    }
    if let Ok(mut map) = SESSION_TO_CONV.lock() {
        map.clear();
    }
    if let Ok(mut reads) = CONV_READ_FILES.lock() {
        reads.clear();
    }
    if let Ok(mut todos) = CONV_TODOS.lock() {
        todos.clear();
    }
    if let Ok(mut cps) = CONV_CHECKPOINTS.lock() {
        cps.clear();
    }
    if let Ok(mut prefs) = CONV_APPROVED_PREFIXES.lock() {
        prefs.clear();
    }
}

/// Wipe the agent's todo list for the active conversation. Called when the
/// user hits "Discard" on the task panel. The frontend passes the current
/// session_id (which we resolve to its conversation_id) so we only clear
/// the affected conversation, not the whole map.
#[tauri::command]
pub fn agent_clear_todos(session_id: Option<String>) -> Result<(), String> {
    let Ok(mut todos_map) = CONV_TODOS.lock() else {
        return Err("CONV_TODOS lock poisoned".into());
    };
    match session_id {
        Some(sid) => {
            let conv = conv_for_session(&sid);
            todos_map.remove(&conv);
        }
        None => {
            todos_map.clear();
        }
    }
    Ok(())
}

/// Drop all conversation-scoped state (read files + todos) for a given
/// chat tab. Called from the frontend when a tab is closed or the project
/// is switched, so abandoned conversations don't leak memory and a new
/// tab with the same id starts fresh. The window label is derived from
/// the invoking webview so cleanup automatically targets state owned by
/// THIS window, never another window's state under the same tab id.
#[tauri::command]
pub fn agent_clear_conversation(
    window: tauri::Window,
    conversation_id: String,
) -> Result<(), String> {
    let key = scoped_conversation_id(window.label(), Some(&conversation_id));
    if let Ok(mut reads) = CONV_READ_FILES.lock() {
        reads.remove(&key);
    }
    if let Ok(mut todos) = CONV_TODOS.lock() {
        todos.remove(&key);
    }
    if let Ok(mut cps) = CONV_CHECKPOINTS.lock() {
        cps.remove(&key);
    }
    if let Ok(mut prefs) = CONV_APPROVED_PREFIXES.lock() {
        prefs.remove(&key);
    }
    Ok(())
}

/// Record the original content of a file before the agent modifies it for the
/// first time in this conversation (idempotent — preserves the initial pre-agent state).
fn record_checkpoint(session_id: Option<&str>, path: &Path, existing_content: Option<String>) {
    let Some(sid) = session_id else { return };
    let conv = conv_for_session(sid);
    if let Ok(mut map) = CONV_CHECKPOINTS.lock() {
        evict_one_if_full(&mut map, &conv);
        let files = map.entry(conv).or_insert_with(HashMap::new);
        files.entry(path.to_path_buf()).or_insert(existing_content);
    }
}

/// Extract a stable command prefix (e.g. "cargo test", "npm", "git status") for
/// session-scoped "Always Allow" permissions.
fn command_prefix(cmd: &str) -> String {
    let trimmed = cmd.trim();
    let mut parts = trimmed.split_whitespace();
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    match (first, second) {
        ("git" | "cargo" | "npm" | "npx" | "pnpm" | "yarn" | "bun" | "pytest" | "go" | "python" | "python3", Some(sub))
            if !sub.starts_with('-') =>
        {
            format!("{} {}", first, sub)
        }
        _ => first.to_string(),
    }
}

/// Returns true if a shell command is a strictly read-only inspection command
/// without shell chaining, redirection, or subshells.
fn is_safe_readonly_command(cmd: &str) -> bool {
    let t = cmd.trim();
    if t.is_empty()
        || t.contains(';')
        || t.contains("&&")
        || t.contains("||")
        || t.contains('|')
        || t.contains('>')
        || t.contains('<')
        || t.contains('`')
        || t.contains("$(")
    {
        return false;
    }
    let parts: Vec<&str> = t.split_whitespace().collect();
    match parts.as_slice() {
        ["ls" | "pwd" | "which" | "whoami" | "uname" | "wc" | "cat" | "head" | "tail" | "rg" | "grep" | "mdfind", ..] => true,
        ["git", "status" | "diff" | "log" | "branch" | "show" | "rev-parse", ..] => true,
        ["cargo", "check" | "test" | "metadata" | "tree", ..] => true,
        ["node" | "rustc" | "cargo" | "npm" | "tsc", "--version" | "-v" | "-V"] => true,
        _ => false,
    }
}

fn is_command_auto_approved(session_id: &str, cmd: &str) -> bool {
    if is_safe_readonly_command(cmd) {
        return true;
    }
    let conv = conv_for_session(session_id);
    let prefix = command_prefix(cmd);
    if prefix.is_empty() {
        return false;
    }
    CONV_APPROVED_PREFIXES
        .lock()
        .ok()
        .and_then(|m| m.get(&conv).map(|set| set.contains(&prefix) || set.contains("*")))
        .unwrap_or(false)
}

fn remember_approved_command(session_id: &str, cmd: &str) {
    let conv = conv_for_session(session_id);
    let prefix = command_prefix(cmd);
    if prefix.is_empty() {
        return;
    }
    if let Ok(mut m) = CONV_APPROVED_PREFIXES.lock() {
        evict_one_if_full(&mut m, &conv);
        m.entry(conv).or_insert_with(HashSet::new).insert(prefix);
    }
}

/// Safe UTF-8 head slice (never panics on multi-byte char boundaries).
fn truncate_utf8_head(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Safe UTF-8 tail slice (never panics on multi-byte char boundaries).
fn truncate_utf8_tail(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut start = s.len().saturating_sub(max_bytes);
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

fn track_file_read(session_id: Option<&str>, path: &Path) {
    let Some(sid) = session_id else { return };
    let conv = conv_for_session(sid);
    if let Ok(mut reads) = CONV_READ_FILES.lock() {
        reads
            .entry(conv)
            .or_insert_with(HashSet::new)
            .insert(path.to_path_buf());
    }
}

fn has_read_file(session_id: Option<&str>, path: &Path) -> bool {
    let Some(sid) = session_id else { return true };
    let conv = conv_for_session(sid);
    let Ok(reads) = CONV_READ_FILES.lock() else { return false };
    reads
        .get(&conv)
        .map(|files| files.contains(path))
        .unwrap_or(false)
}

fn is_valid_todo_status(status: &str) -> bool {
    matches!(status, "pending" | "in_progress" | "completed" | "cancelled")
}

/// Strip OpenAI-only fields that cause 400 errors on other providers
fn strip_openai_fields(mut tools: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    for tool in &mut tools {
        if let Some(func) = tool.get_mut("function").and_then(|f| f.as_object_mut()) {
            func.remove("strict");
            if let Some(params) = func.get_mut("parameters").and_then(|p| p.as_object_mut()) {
                params.remove("additionalProperties");
            }
        }
    }
    tools
}

/// Tool definitions for OpenAI function-calling format
fn tool_definitions() -> Vec<serde_json::Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read the contents of a file. Read files before editing them. Use this to inspect code, configs, and logs before making changes. For large files, use offset and limit to read specific line ranges instead of the whole file.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "path": { "type": "string", "description": "Path to the file. Prefer paths inside the current workspace." },
                        "offset": { "type": ["integer", "null"], "description": "1-based starting line number. Omit or null to start from line 1." },
                        "limit": { "type": ["integer", "null"], "description": "Maximum number of lines to return. Omit or null to read the entire file." }
                    },
                    "required": ["path", "offset", "limit"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Write full content to a file, creating it if necessary. Use this for new files or full rewrites. Do not use this for small localized edits; prefer edit_file for targeted changes.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "path": { "type": "string", "description": "Path to the file to write. Prefer paths inside the current workspace." },
                        "content": { "type": "string", "description": "Full file content to write." }
                    },
                    "required": ["path", "content"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Make a targeted edit by replacing old_string with new_string exactly once. Read the file first. Prefer this over write_file for localized changes. old_string must match the current file contents exactly, including whitespace.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "path": { "type": "string", "description": "Path to the file to edit. Prefer paths inside the current workspace." },
                        "old_string": { "type": "string", "description": "Exact text to find and replace. Include enough surrounding context to make the match unique when possible." },
                        "new_string": { "type": "string", "description": "Replacement text." },
                        "replace_all": { "type": ["boolean", "null"], "description": "Set true to replace all matches in the file. Defaults to false (single replacement)." }
                    },
                    "required": ["path", "old_string", "new_string"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "List files and directories at a path. Use this to explore the workspace before reading or editing files.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "path": { "type": "string", "description": "Directory path to list. Prefer paths inside the current workspace." }
                    },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "search",
                "description": "Search for text in files within a directory. Prefer this over run_command for codebase exploration.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "query": { "type": "string", "description": "Text or pattern to search for." },
                        "path": { "type": "string", "description": "Directory to search in. Prefer paths inside the current workspace." }
                    },
                    "required": ["query", "path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Run a shell command and return its output. Use this mainly for build, test, lint, git, or validation tasks. Prefer read/search/list tools over shell commands for basic exploration. Safe read-only commands auto-run; mutating commands require user approval.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "command": { "type": "string", "description": "Shell command to execute." },
                        "working_dir": { "type": "string", "description": "Working directory for the command. Must stay inside the workspace if provided." },
                        "timeout_secs": { "type": ["integer", "null"], "description": "Timeout in seconds (default 120, max 300)." }
                    },
                    "required": ["command"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "find_file",
                "description": "Find files or directories by partial name anywhere in the workspace. Use this when you do not know the exact location of something.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "name": { "type": "string", "description": "File or directory name to search for, partial match allowed." },
                        "dir": { "type": "string", "description": "Starting directory. Defaults to the workspace root." }
                    },
                    "required": ["name"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "find_symbol",
                "description": "Fast lookup of function, class, struct, interface, type, enum, or constant definitions across the workspace. Uses the local codebase index — returns file path and line number for each definition. Prefer this over `search` when you know the name of the thing you are looking for.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "name": { "type": "string", "description": "Symbol name to look up (case-insensitive substring match)." },
                        "limit": { "type": "integer", "description": "Max results to return. Defaults to 10." }
                    },
                    "required": ["name"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "todo_write",
                "description": "Create or update a structured todo list for this session. Use this for multi-step tasks to track progress and verification steps.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "todos": {
                            "type": "array",
                            "description": "List of todo items.",
                            "items": {
                                "type": "object",
                                "additionalProperties": false,
                                "properties": {
                                    "id": { "type": "string", "description": "Unique id for the task." },
                                    "content": { "type": "string", "description": "Task description." },
                                    "status": { "type": "string", "description": "One of: pending, in_progress, completed, cancelled." }
                                },
                                "required": ["id", "content", "status"]
                            }
                        },
                        "merge": { "type": ["boolean", "null"], "description": "If true, merge by id into the existing todo list. If false or omitted, replace the list." }
                    },
                    "required": ["todos"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "todo_read",
                "description": "Read the current structured todo list for this session.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {},
                    "required": []
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "delegate_explore",
                "description": "Delegate a broad codebase exploration or research question to an isolated read-only subagent. Use this when investigating unfamiliar modules, tracing data flow across many files, or gathering context without polluting the main conversation window. Returns a concise findings report.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "question": { "type": "string", "description": "Specific research or exploration question for the subagent to answer." },
                        "focus_dir": { "type": ["string", "null"], "description": "Optional subdirectory inside the workspace to focus exploration on." }
                    },
                    "required": ["question"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "submit",
                "description": "Finish the task and provide a brief summary. Only call this when the user's request is complete or you are blocked and have clearly explained why.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "summary": { "type": "string", "description": "Brief summary of what was completed or what is blocking completion." }
                    },
                    "required": ["summary"]
                }
            }
        }),
    ]
}

/// Build the static system prompt (cache-friendly)
fn build_system_prompt(workspace_dir: &str) -> String {
    let mut prompt = format!(
        "You are an AI coding assistant embedded in Mako Code, a native Rust desktop code editor. \
         You help users with their code by reading files, making edits, searching codebases, and running commands.\n\n\
         The current workspace is: {}\n\n\
         CRITICAL: You MUST use function/tool calls to take action. NEVER describe or narrate using a tool \
         without actually calling it. If you need to read a file, call read_file. If you need to edit, call edit_file. \
         Do not say \"Let me read the file\" and then write text — call the tool.\n\n\
         Operating rules:\n\
         - Be concise and direct.\n\
         - Always call tools to take action — never simulate or narrate tool usage in plain text.\n\
         - Use tools to gather information before answering.\n\
         - Read relevant files before editing them.\n\
         - Prefer list_files, find_file, and search for exploration before using run_command.\n\
         - NEVER run unbounded `find /` or `find ~` commands (they crawl ~/Library and iCloud and hang). If the user explicitly asks to locate a folder or file outside the workspace on macOS, use Spotlight (`mdfind -onlyin ~ 'kMDItemFSName == \"*keyword*\"c' | head -30`), which returns in <0.1s.\n\
         - When you know the name of a function, class, struct, interface, type, enum, or constant, call find_symbol instead of search — it returns ranked file:line definitions from the local index in one hop.\n\
         - For multi-step or ambiguous tasks, call todo_write to plan the work up front and todo_read to recheck progress; skip it for one-shot edits.\n\
         - Use edit_file for small targeted changes and write_file only for new files or full rewrites.\n\
         - After meaningful code changes, run verification commands when feasible.\n\
         - If a tool returns an error, fix the arguments or approach and retry deliberately.\n\
         - Do not call submit until the user's request is complete or you are clearly blocked.\n\
         - Always confirm destructive operations before proceeding.\n\
         - Stay inside the current workspace when reading, writing, searching, or running commands unless the user explicitly asks to search elsewhere.\n\
         - Format responses in markdown.\n",
        workspace_dir
    );

    // Auto-inject .mako/MAKO.md (or legacy .clif/CLIF.md) project context if it exists
    let mako_path = std::path::Path::new(workspace_dir).join(".mako").join("MAKO.md");
    let clif_path = std::path::Path::new(workspace_dir).join(".clif").join("CLIF.md");
    if let Ok(ctx_content) = std::fs::read_to_string(&mako_path) {
        prompt.push_str("\n\n## Project Context (from .mako/MAKO.md)\n\n");
        prompt.push_str(&ctx_content);
        prompt.push_str("\n\n---\n");
    } else if let Ok(clif_content) = std::fs::read_to_string(&clif_path) {
        prompt.push_str("\n\n## Project Context (from .clif/CLIF.md)\n\n");
        prompt.push_str(&clif_content);
        prompt.push_str("\n\n---\n");
    }

    // Load .clifrules project rules file if it exists (user-defined agent instructions)
    let rules_path = std::path::Path::new(workspace_dir).join(".clifrules");
    if let Ok(rules_content) = std::fs::read_to_string(&rules_path) {
        prompt.push_str("\n\n## Project Rules (from .clifrules)\n\n");
        prompt.push_str(&rules_content);
        prompt.push_str("\n\n---\n");
    }

    // Interop: load popular instruction files when present
    let agents_path = std::path::Path::new(workspace_dir).join("AGENTS.md");
    if let Ok(agents_content) = std::fs::read_to_string(&agents_path) {
        prompt.push_str("\n\n## Project Instructions (from AGENTS.md)\n\n");
        prompt.push_str(&agents_content);
        prompt.push_str("\n\n---\n");
    }

    let claude_path = std::path::Path::new(workspace_dir).join("CLAUDE.md");
    if let Ok(claude_content) = std::fs::read_to_string(&claude_path) {
        prompt.push_str("\n\n## Project Instructions (from CLAUDE.md)\n\n");
        prompt.push_str(&claude_content);
        prompt.push_str("\n\n---\n");
    }

    prompt
}

/// Build volatile runtime context that should not be cached.
fn build_runtime_context(workspace_dir: &str, context: Option<&str>) -> String {
    let mut runtime = String::new();
    let mode = mode_from_context(context);

    runtime.push_str("## Interaction Mode\n\n");
    runtime.push_str(&format!("Current mode: {}\n", mode.as_str()));
    if mode == AgentMode::Ask {
        runtime.push_str("Constraint: Ask mode is read-only. Do not call edit_file, write_file, or run_command.\n");
    } else if mode == AgentMode::Plan {
        runtime.push_str("Constraint: Plan mode is read-only. Explore and produce a plan without editing files or running commands.\n");
    }

    let git_context = get_git_context(workspace_dir);
    runtime.push_str("## Current Git State\n\n");
    runtime.push_str(&git_context);

    if let Some(ctx) = context {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(ctx) {
            if let Some(active_file) = parsed.get("activeFile").and_then(|v| v.as_str()) {
                runtime.push_str(&format!("\nCurrently active file: {}\n", active_file));
            }
            if let Some(branch) = parsed.get("gitBranch").and_then(|v| v.as_str()) {
                runtime.push_str(&format!("Current git branch: {}\n", branch));
            }
            if let Some(files) = parsed.get("files").and_then(|v| v.as_array()) {
                let file_list: Vec<&str> = files.iter().filter_map(|v| v.as_str()).collect();
                if !file_list.is_empty() {
                    runtime.push_str(&format!("\nAttached files for context: {}\n", file_list.join(", ")));
                }
            }
            if let Some(pr) = parsed.get("reviewPr") {
                runtime.push_str("\n## PR Under Review\n\n");
                if let Some(n) = pr.get("number").and_then(|v| v.as_i64()) {
                    runtime.push_str(&format!("PR number: #{}\n", n));
                }
                if let Some(title) = pr.get("title").and_then(|v| v.as_str()) {
                    runtime.push_str(&format!("Title: {}\n", title));
                }
                if let Some(author) = pr.get("author").and_then(|v| v.as_str()) {
                    runtime.push_str(&format!("Author: @{}\n", author));
                }
                if let Some(url) = pr.get("url").and_then(|v| v.as_str()) {
                    runtime.push_str(&format!("URL: {}\n", url));
                }
                if let Some(head) = pr.get("head_ref").and_then(|v| v.as_str()) {
                    runtime.push_str(&format!("Head branch: {}\n", head));
                }
                if let Some(base) = pr.get("base_ref").and_then(|v| v.as_str()) {
                    runtime.push_str(&format!("Base branch: {}\n", base));
                }
                if let Some(tier) = pr.get("tier").and_then(|v| v.as_str()) {
                    runtime.push_str(&format!("Classification tier: {}\n", tier));
                }
                if let Some(score) = pr.get("score").and_then(|v| v.as_i64()) {
                    runtime.push_str(&format!("Classification score: {}\n", score));
                }
                if let Some(ho) = pr.get("hard_override").and_then(|v| v.as_str()) {
                    runtime.push_str(&format!("Hard override: {}\n", ho));
                }
                if let Some(fc) = pr.get("findings_count").and_then(|v| v.as_i64()) {
                    runtime.push_str(&format!("Review findings so far: {}\n", fc));
                }
                if let Some(sig) = pr.get("signals_summary").and_then(|v| v.as_str()) {
                    if !sig.is_empty() {
                        runtime.push_str(&format!("Signals summary: {}\n", sig));
                    }
                }
                if let Some(files) = pr.get("touched_files").and_then(|v| v.as_array()) {
                    let list: Vec<&str> = files.iter().filter_map(|v| v.as_str()).take(40).collect();
                    if !list.is_empty() {
                        runtime.push_str(&format!("Touched files: {}\n", list.join(", ")));
                    }
                }
                runtime.push_str("\nGuidance: When the user asks about 'this PR' or 'this branch', assume they mean the PR above. Use `gh pr diff <number>`, `gh pr view <number>`, or `git log <base>..<head>` via run_command when they need actual diffs. Prefer reading files in the repo checkout for context; do not assume the working tree is already on the PR branch unless the current git branch matches the head branch above.\n");
            }
        }
    }

    runtime
}

/// Parse attached context files from frontend context.
fn context_files_from_json(context: Option<&str>) -> Vec<String> {
    let Some(ctx) = context else { return Vec::new() };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(ctx) else {
        return Vec::new();
    };
    parsed
        .get("files")
        .and_then(|v| v.as_array())
        .map(|files| {
            files
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AgentMode {
    Agent,
    Ask,
    Plan,
}

impl AgentMode {
    fn as_str(self) -> &'static str {
        match self {
            AgentMode::Agent => "agent",
            AgentMode::Ask => "ask",
            AgentMode::Plan => "plan",
        }
    }
}

fn mode_from_context(context: Option<&str>) -> AgentMode {
    let Some(ctx) = context else { return AgentMode::Agent };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(ctx) else {
        return AgentMode::Agent;
    };
    match parsed.get("agentMode").and_then(|v| v.as_str()) {
        Some("ask") => AgentMode::Ask,
        Some("plan") => AgentMode::Plan,
        _ => AgentMode::Agent,
    }
}

/// Execute a tool call and return the result
async fn execute_run_command_live(
    app: &tauri::AppHandle,
    label: &str,
    tool_call_id: &str,
    args: &serde_json::Value,
    workspace_dir: &str,
    mode: AgentMode,
) -> String {
    if mode != AgentMode::Agent {
        return tool_error(
            "MODE_RESTRICTED",
            format!("run_command is disabled in {} mode. Switch to agent mode to run commands.", mode.as_str()),
            false,
        );
    }
    let command = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
    let working_dir = args
        .get("working_dir")
        .and_then(|v| v.as_str())
        .unwrap_or(workspace_dir);
    let safe_working_dir = match ensure_path_in_workspace(working_dir, workspace_dir, false) {
        Ok(path) => path,
        Err(e) => return tool_error("PATH_OUTSIDE_WORKSPACE", e, false),
    };

    let timeout_secs = args
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .map(|s| s.clamp(5, 300))
        .unwrap_or(120);

    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let mut child = match tokio::process::Command::new(&shell)
        .arg("-l")
        .arg("-c")
        .arg(command)
        .current_dir(&safe_working_dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return tool_error("COMMAND_FAILED", format!("Error spawning command: {}", e), true),
    };

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let started = std::time::Instant::now();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(bool, String)>();

    if let Some(out) = stdout_pipe {
        let tx_out = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx_out.send((false, line));
            }
        });
    }
    if let Some(err) = stderr_pipe {
        let tx_err = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx_err.send((true, line));
            }
        });
    }
    drop(tx);

    let mut stdout_buf = String::new();
    let mut stderr_buf = String::new();
    let mut pending_emit = String::new();
    let mut last_emit = std::time::Instant::now();

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let timed_out = loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => {
                let _ = child.kill().await;
                break true;
            }
            item = rx.recv() => {
                match item {
                    Some((is_err, line)) => {
                        if is_err {
                            if !stderr_buf.is_empty() { stderr_buf.push('\n'); }
                            stderr_buf.push_str(&line);
                        } else {
                            if !stdout_buf.is_empty() { stdout_buf.push('\n'); }
                            stdout_buf.push_str(&line);
                        }
                        if pending_emit.len() < 4096 {
                            if !pending_emit.is_empty() { pending_emit.push('\n'); }
                            pending_emit.push_str(&line);
                        }
                        if last_emit.elapsed() >= std::time::Duration::from_millis(120) || pending_emit.len() >= 1024 {
                            let chunk = std::mem::take(&mut pending_emit);
                            let _ = app.emit_to(label, "agent_tool_output", json!({
                                "tool_call_id": tool_call_id,
                                "chunk": chunk,
                                "elapsed_ms": started.elapsed().as_millis() as u64,
                            }));
                            last_emit = std::time::Instant::now();
                        }
                    }
                    None => break false,
                }
            }
        }
    };

    if !pending_emit.is_empty() {
        let _ = app.emit_to(label, "agent_tool_output", json!({
            "tool_call_id": tool_call_id,
            "chunk": pending_emit,
            "elapsed_ms": started.elapsed().as_millis() as u64,
        }));
    }

    if timed_out {
        return tool_error(
            "COMMAND_TIMEOUT",
            format!("Error: command timed out after {} seconds (pass timeout_secs up to 300 for longer builds/tests)", timeout_secs),
            true,
        );
    }

    let status = match child.wait().await {
        Ok(s) => s,
        Err(e) => return tool_error("COMMAND_FAILED", format!("Error waiting on command: {}", e), true),
    };

    let mut result = String::new();
    if !stdout_buf.is_empty() {
        result.push_str(&stdout_buf);
    }
    if !stderr_buf.is_empty() {
        if !result.is_empty() {
            result.push_str("\n--- stderr ---\n");
        }
        result.push_str(&stderr_buf);
    }
    if result.is_empty() {
        result = format!("Command completed with exit code {}", status.code().unwrap_or(-1));
    }
    if result.len() > 20000 {
        let total_bytes = result.len();
        result = format!("{}\n\n... (truncated, {} total bytes)", truncate_utf8_head(&result, 20000), total_bytes);
    }
    tool_success(json!(result))
}

async fn execute_tool(
    name: &str,
    args: &serde_json::Value,
    workspace_dir: &str,
    session_id: Option<&str>,
    mode: AgentMode,
) -> String {
    match name {
        "read_file" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let offset = args.get("offset").and_then(|v| v.as_u64()).map(|v| v as usize);
            let limit = args.get("limit").and_then(|v| v.as_u64()).map(|v| v as usize);
            let full_path = match ensure_path_in_workspace(path, workspace_dir, false) {
                Ok(path) => path,
                Err(e) => {
                    let is_missing = e.contains("No such file or directory") || e.contains("cannot find the path");
                    let code = if is_missing { "FILE_NOT_FOUND" } else { "PATH_OUTSIDE_WORKSPACE" };
                    return tool_error(code, e, is_missing);
                }
            };
            match tokio::fs::read_to_string(&full_path).await {
                Ok(content) => {
                    let all_lines: Vec<&str> = content.lines().collect();
                    let total_lines = all_lines.len();
                    let start = offset.unwrap_or(1).max(1).min(total_lines + 1) - 1;
                    let end = match limit {
                        Some(n) => (start + n).min(total_lines),
                        None => total_lines,
                    };
                    let slice = &all_lines[start..end];
                    let width = total_lines.max(1).to_string().len();
                    let numbered: String = slice
                        .iter()
                        .enumerate()
                        .map(|(i, line)| format!("{:>width$}|{}", start + i + 1, line, width = width))
                        .collect::<Vec<_>>()
                        .join("\n");

                    let is_partial = start > 0 || end < total_lines;
                    let header = if is_partial {
                        format!("[Lines {}-{} of {}]\n", start + 1, end, total_lines)
                    } else {
                        String::new()
                    };

                    let value = if numbered.len() > 60000 {
                        format!("{}{}\n\n... (truncated, {} total lines)", header, truncate_utf8_head(&numbered, 60000), total_lines)
                    } else {
                        format!("{}{}", header, numbered)
                    };
                    track_file_read(session_id, &full_path);
                    tool_success(json!(value))
                }
                Err(e) => tool_error("READ_FAILED", format!("Error reading file: {}", e), true),
            }
        }
        "write_file" => {
            if mode != AgentMode::Agent {
                return tool_error(
                    "MODE_RESTRICTED",
                    format!("write_file is disabled in {} mode. Switch to agent mode to edit files.", mode.as_str()),
                    false,
                );
            }
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let full_path = match ensure_path_in_workspace(path, workspace_dir, true) {
                Ok(path) => path,
                Err(e) => return tool_error("PATH_OUTSIDE_WORKSPACE", e, false),
            };

            if let Some(parent) = full_path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }

            // Check if file existed before write (for metadata)
            let existed = full_path.exists();
            if existed && !has_read_file(session_id, &full_path) {
                return tool_error(
                    "READ_REQUIRED",
                    format!("Read '{}' before modifying it with write_file.", path),
                    true,
                );
            }
            let existing_content = if existed {
                tokio::fs::read_to_string(&full_path).await.ok()
            } else {
                None
            };
            let old_line_count = existing_content
                .as_ref()
                .map(|c| c.lines().count())
                .unwrap_or(0);
            let new_line_count = content.lines().count();

            // Record pre-edit checkpoint before writing
            record_checkpoint(session_id, &full_path, existing_content);

            match tokio::fs::write(&full_path, content).await {
                Ok(()) => {
                    // Build a small preview of the first few lines
                    let preview_lines: Vec<&str> = content.lines().take(8).collect();
                    let preview = if content.lines().count() > 8 {
                        format!("{}\n  ... ({} more lines)", preview_lines.join("\n"), content.lines().count() - 8)
                    } else {
                        preview_lines.join("\n")
                    };

                    json!({
                        "ok": true,
                        "tool": "write_file",
                        "path": path,
                        "summary": if existed {
                            format!("Overwrote {} — {} → {} lines ({} bytes)", path, old_line_count, new_line_count, content.len())
                        } else {
                            format!("Created {} — {} lines ({} bytes)", path, new_line_count, content.len())
                        },
                        "write": {
                            "created": !existed,
                            "old_line_count": old_line_count,
                            "new_line_count": new_line_count,
                            "bytes": content.len(),
                            "preview": preview,
                        },
                    })
                    .to_string()
                }
                Err(e) => tool_error("WRITE_FAILED", format!("Error writing file: {}", e), true),
            }
        }
        "edit_file" => {
            if mode != AgentMode::Agent {
                return tool_error(
                    "MODE_RESTRICTED",
                    format!("edit_file is disabled in {} mode. Switch to agent mode to edit files.", mode.as_str()),
                    false,
                );
            }
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let old_string = args.get("old_string").and_then(|v| v.as_str()).unwrap_or("");
            let new_string = args.get("new_string").and_then(|v| v.as_str()).unwrap_or("");
            let replace_all = args.get("replace_all").and_then(|v| v.as_bool()).unwrap_or(false);
            let full_path = match ensure_path_in_workspace(path, workspace_dir, true) {
                Ok(path) => path,
                Err(e) => return tool_error("PATH_OUTSIDE_WORKSPACE", e, false),
            };
            if full_path.exists() && !has_read_file(session_id, &full_path) {
                return tool_error(
                    "READ_REQUIRED",
                    format!("Read '{}' before modifying it with edit_file.", path),
                    true,
                );
            }

            match tokio::fs::read_to_string(&full_path).await {
                Ok(content) => {
                    let mut match_found = false;
                    let mut actual_old_string = old_string.to_string();

                    if content.contains(old_string) {
                        match_found = true;
                    } else {
                        // Fallback: try whitespace-agnostic matching
                        let normalize = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
                        let norm_old = normalize(old_string);
                        
                        // Simple sliding window over lines to find a matching block
                        let lines: Vec<&str> = content.lines().collect();
                        let old_lines_count = old_string.lines().count().max(1);
                        
                        for i in 0..=lines.len().saturating_sub(old_lines_count) {
                            for j in i + 1..=lines.len().min(i + old_lines_count * 2) {
                                let block = lines[i..j].join("\n");
                                if normalize(&block) == norm_old {
                                    actual_old_string = block;
                                    match_found = true;
                                    break;
                                }
                            }
                            if match_found { break; }
                        }
                    }

                    if !match_found {
                        return tool_error(
                            "OLD_STRING_NOT_FOUND",
                            format!("old_string not found in {}. Make sure you are matching the exact indentation and whitespace.", path),
                            true
                        );
                    }

                    let occurrence_count = content.matches(&actual_old_string).count();
                    if occurrence_count > 1 && !replace_all {
                        return tool_error(
                            "MULTIPLE_MATCHES",
                            "Found multiple matches for old_string. Add more context or set replace_all=true.",
                            true,
                        );
                    }

                    // Compute line range of the first match before replacing
                    let match_byte_start = content.find(&actual_old_string).unwrap_or(0);
                    let start_line = content[..match_byte_start].lines().count().max(1);
                    let old_line_count = actual_old_string.lines().count().max(1);
                    let new_line_count = new_string.lines().count().max(1);
                    let end_line = start_line + old_line_count - 1;

                    // Build a compact unified diff preview
                    let old_lines: Vec<&str> = actual_old_string.lines().collect();
                    let new_lines: Vec<&str> = new_string.lines().collect();
                    let mut diff_preview = format!("@@ -{},{} +{},{} @@\n", start_line, old_line_count, start_line, new_line_count);
                    for l in &old_lines { diff_preview.push_str(&format!("-{}\n", l)); }
                    for l in &new_lines { diff_preview.push_str(&format!("+{}\n", l)); }

                    let new_content = if replace_all {
                        content.replace(&actual_old_string, new_string)
                    } else {
                        content.replacen(&actual_old_string, new_string, 1)
                    };
                    // Record pre-edit checkpoint before writing
                    record_checkpoint(session_id, &full_path, Some(content.clone()));
                    match tokio::fs::write(&full_path, &new_content).await {
                        Ok(()) => {
                            json!({
                                "ok": true,
                                "tool": "edit_file",
                                "path": path,
                                "summary": if replace_all {
                                    format!(
                                        "Edited {} — replaced {} occurrences (first match lines {}-{})",
                                        path, occurrence_count, start_line, end_line
                                    )
                                } else {
                                    format!("Edited {} — lines {}-{}", path, start_line, end_line)
                                },
                                "edit": {
                                    "start_line": start_line,
                                    "end_line": end_line,
                                    "old_line_count": old_line_count,
                                    "new_line_count": new_line_count,
                                    "before": old_string,
                                    "after": new_string,
                                    "replace_all": replace_all,
                                    "occurrences": occurrence_count,
                                },
                                "diff_preview": diff_preview,
                            })
                            .to_string()
                        }
                        Err(e) => tool_error("WRITE_FAILED", format!("Error writing file: {}", e), true),
                    }
                }
                Err(e) => tool_error("READ_FAILED", format!("Error reading file: {}", e), true),
            }
        }
        "list_files" => {
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let full_path = match ensure_path_in_workspace(path, workspace_dir, false) {
                Ok(path) => path,
                Err(e) => {
                    let is_missing = e.contains("No such file or directory") || e.contains("cannot find the path");
                    let code = if is_missing { "FILE_NOT_FOUND" } else { "PATH_OUTSIDE_WORKSPACE" };
                    return tool_error(code, e, is_missing);
                }
            };

            match tokio::fs::read_dir(&full_path).await {
                Ok(mut entries) => {
                    let mut items = Vec::new();
                    while let Ok(Some(entry)) = entries.next_entry().await {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if name == ".git"
                            || name == ".DS_Store"
                            || name == "node_modules"
                            || name == "target"
                            || name == ".venv"
                            || name == "__pycache__"
                        {
                            continue;
                        }
                        let is_dir = entry.file_type().await.map(|t| t.is_dir()).unwrap_or(false);
                        items.push(if is_dir { format!("{}/", name) } else { name });
                    }
                    items.sort();
                    tool_success(json!(items.join("\n")))
                }
                Err(e) => tool_error("LIST_FAILED", format!("Error listing directory: {}", e), true),
            }
        }
        "search" => {
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let full_path = match ensure_path_in_workspace(path, workspace_dir, false) {
                Ok(path) => path,
                Err(e) => {
                    let is_missing = e.contains("No such file or directory") || e.contains("cannot find the path");
                    let code = if is_missing { "FILE_NOT_FOUND" } else { "PATH_OUTSIDE_WORKSPACE" };
                    return tool_error(code, e, is_missing);
                }
            };

            // Feature #4: load .clif-ignore and filter results
            let clif_ignore = load_clif_ignore(workspace_dir);

            let results = crate::commands::search::search_files(full_path.to_string_lossy().to_string(), query.to_string(), None);
            match results {
                Ok(items) => {
                    let value = if items.is_empty() {
                        format!("No results found for '{}'", query)
                    } else {
                        items
                            .iter()
                            .filter(|r| {
                                if clif_ignore.is_empty() { return true; }
                                // Get the filename portion for pattern matching
                                let file_name = std::path::Path::new(&r.file)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                !is_clif_ignored(&file_name, &r.file, &clif_ignore)
                            })
                            .take(50)
                            .map(|r| format!("{}:{}: {}", r.file, r.line, r.content.trim()))
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    tool_success(json!(value))
                }
                Err(e) => tool_error("SEARCH_FAILED", format!("Search error: {}", e), true),
            }
        }
        "run_command" => {
            if mode != AgentMode::Agent {
                return tool_error(
                    "MODE_RESTRICTED",
                    format!("run_command is disabled in {} mode. Switch to agent mode to run commands.", mode.as_str()),
                    false,
                );
            }
            let command = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let working_dir = args
                .get("working_dir")
                .and_then(|v| v.as_str())
                .unwrap_or(workspace_dir);
            let safe_working_dir = match ensure_path_in_workspace(working_dir, workspace_dir, false) {
                Ok(path) => path,
                Err(e) => return tool_error("PATH_OUTSIDE_WORKSPACE", e, false),
            };

            let timeout_secs = args
                .get("timeout_secs")
                .and_then(|v| v.as_u64())
                .map(|s| s.clamp(5, 300))
                .unwrap_or(120);

            // Use login shell to inherit user's PATH (NVM, Homebrew, etc.)
            // This sources .zprofile/.bash_profile before running the command.
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
            let child = match tokio::process::Command::new(&shell)
                .arg("-l")
                .arg("-c")
                .arg(command)
                .current_dir(&safe_working_dir)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
            {
                Ok(c) => c,
                Err(e) => return tool_error("COMMAND_FAILED", format!("Error spawning command: {}", e), true),
            };

            let output = tokio::time::timeout(
                std::time::Duration::from_secs(timeout_secs),
                child.wait_with_output(),
            ).await;

            match output {
                Ok(Ok(out)) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let mut result = String::new();
                    if !stdout.is_empty() {
                        result.push_str(&stdout);
                    }
                    if !stderr.is_empty() {
                        if !result.is_empty() {
                            result.push_str("\n--- stderr ---\n");
                        }
                        result.push_str(&stderr);
                    }
                    if result.is_empty() {
                        result = format!("Command completed with exit code {}", out.status.code().unwrap_or(-1));
                    }
                    if result.len() > 20000 {
                        let total_bytes = result.len();
                        result = format!("{}\n\n... (truncated, {} total bytes)", truncate_utf8_head(&result, 20000), total_bytes);
                    }
                    tool_success(json!(result))
                }
                Ok(Err(e)) => tool_error("COMMAND_FAILED", format!("Error running command: {}", e), true),
                Err(_) => tool_error(
                    "COMMAND_TIMEOUT",
                    format!("Error: command timed out after {} seconds (pass timeout_secs up to 300 for longer builds/tests)", timeout_secs),
                    true,
                ),
            }
        }
        "find_file" => {
            let raw_name = args.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            let dir = args.get("dir").and_then(|v| v.as_str()).unwrap_or(".");
            let full_path = match ensure_path_in_workspace(dir, workspace_dir, false) {
                Ok(path) => path,
                Err(e) => {
                    let is_missing = e.contains("No such file or directory") || e.contains("cannot find the path");
                    let code = if is_missing { "FILE_NOT_FOUND" } else { "PATH_OUTSIDE_WORKSPACE" };
                    return tool_error(code, e, is_missing);
                }
            };

            let ws_root = workspace_root(workspace_dir).unwrap_or_else(|_| full_path.clone());
            let needle = raw_name.trim_matches('*').to_lowercase();
            let has_slash = needle.contains('/');
            let mut results: Vec<String> = Vec::new();

            for entry in walkdir::WalkDir::new(&full_path)
                .max_depth(12)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| {
                    let fname = e.file_name().to_string_lossy();
                    !(e.file_type().is_dir()
                        && matches!(
                            fname.as_ref(),
                            "node_modules" | ".git" | "target" | "__pycache__" | ".venv" | "venv" | "dist" | ".next"
                        ))
                })
                .filter_map(|e| e.ok())
            {
                if entry.depth() == 0 {
                    continue;
                }
                let p = entry.path();
                let rel = p
                    .strip_prefix(&ws_root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/");
                let fname = entry.file_name().to_string_lossy().to_lowercase();
                let matched = if needle.is_empty() {
                    true
                } else if has_slash {
                    rel.to_lowercase().contains(&needle)
                } else {
                    fname.contains(&needle) || rel.to_lowercase().ends_with(&needle)
                };
                if matched {
                    results.push(if entry.file_type().is_dir() {
                        format!("{}/", rel)
                    } else {
                        rel
                    });
                    if results.len() >= 50 {
                        break;
                    }
                }
            }

            let value = if results.is_empty() {
                format!("No files found matching '{}'", raw_name)
            } else {
                results.join("\n")
            };
            tool_success(json!(value))
        }
        "find_symbol" => {
            // Ranked symbol lookup against the local index. If the index
            // hasn't been built yet we tell the model so it falls back to
            // `search` instead of reporting a false negative.
            let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            if name.is_empty() {
                return tool_error("INVALID_ARGS", "find_symbol requires a non-empty `name`.", false);
            }
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .map(|n| n.min(50) as u32)
                .unwrap_or(10);

            // Call through to the indexer module directly — stays in-process.
            let hits = crate::commands::indexer::index_find_symbol(
                workspace_dir.to_string(),
                name.to_string(),
                Some(limit),
            );

            match hits {
                Ok(list) if list.is_empty() => {
                    tool_success(json!(format!(
                        "No symbols matching '{}' in the index. If the codebase index isn't built yet, fall back to `search`.",
                        name
                    )))
                }
                Ok(list) => {
                    let lines: Vec<String> = list
                        .into_iter()
                        .map(|h| {
                            format!(
                                "{}:{} — {} {} ({})",
                                h.symbol.file,
                                h.symbol.line,
                                h.symbol.kind.as_str(),
                                h.symbol.name,
                                h.symbol.language
                            )
                        })
                        .collect();
                    tool_success(json!(lines.join("\n")))
                }
                Err(e) => tool_error(
                    "INDEX_NOT_READY",
                    format!(
                        "Symbol index not available: {}. Use `search` as a fallback.",
                        e
                    ),
                    true,
                ),
            }
        }
        "todo_write" => {
            let Some(sid) = session_id else {
                return tool_error("SESSION_REQUIRED", "todo_write requires an active agent session.", false);
            };
            let merge = args.get("merge").and_then(|v| v.as_bool()).unwrap_or(false);
            let Some(todos_array) = args.get("todos").and_then(|v| v.as_array()) else {
                return tool_error("INVALID_ARGS", "Field 'todos' must be an array.", false);
            };
            let mut parsed: Vec<TodoItem> = Vec::new();
            for item in todos_array {
                let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                let content = item.get("content").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                let status = item.get("status").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                if id.is_empty() || content.is_empty() || !is_valid_todo_status(&status) {
                    return tool_error(
                        "INVALID_TODO_ITEM",
                        "Each todo item must include non-empty id/content and status in: pending, in_progress, completed, cancelled.",
                        false,
                    );
                }
                parsed.push(TodoItem { id, content, status });
            }

            let conv = conv_for_session(sid);
            let Ok(mut todos_map) = CONV_TODOS.lock() else {
                return tool_error("STATE_LOCK_FAILED", "Failed to lock todo state.", true);
            };
            let entry = todos_map.entry(conv).or_insert_with(Vec::new);

            if merge {
                for incoming in parsed {
                    if let Some(existing) = entry.iter_mut().find(|t| t.id == incoming.id) {
                        *existing = incoming;
                    } else {
                        entry.push(incoming);
                    }
                }
            } else {
                *entry = parsed;
            }

            let in_progress = entry.iter().filter(|t| t.status == "in_progress").count();
            let pending = entry.iter().filter(|t| t.status == "pending").count();
            let completed = entry.iter().filter(|t| t.status == "completed").count();
            tool_success(json!({
                "updated": true,
                "merge": merge,
                "counts": {
                    "total": entry.len(),
                    "pending": pending,
                    "in_progress": in_progress,
                    "completed": completed
                },
                "todos": entry,
            }))
        }
        "todo_read" => {
            let Some(sid) = session_id else {
                return tool_error("SESSION_REQUIRED", "todo_read requires an active agent session.", false);
            };
            let conv = conv_for_session(sid);
            let Ok(todos_map) = CONV_TODOS.lock() else {
                return tool_error("STATE_LOCK_FAILED", "Failed to lock todo state.", true);
            };
            let todos = todos_map.get(&conv).cloned().unwrap_or_default();
            tool_success(json!({
                "todos": todos,
                "total": todos.len(),
            }))
        }
        "submit" => {
            let summary = args.get("summary").and_then(|v| v.as_str()).unwrap_or("Task complete");
            tool_success(json!(format!("Task complete: {}", summary)))
        }
        _ => tool_error("UNKNOWN_TOOL", format!("Unknown tool: {}", name), false),
    }
}

/// Resolve a path relative to the workspace if not absolute
fn resolve_path(path: &str, workspace_dir: &str) -> String {
    if path.starts_with('/') || path.starts_with('\\') {
        path.to_string()
    } else {
        format!("{}/{}", workspace_dir, path)
    }
}

fn effective_workspace_dir(workspace_dir: &str) -> PathBuf {
    let trimmed = workspace_dir.trim();
    if !trimmed.is_empty() {
        return PathBuf::from(trimmed);
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home);
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn workspace_root(workspace_dir: &str) -> Result<PathBuf, String> {
    let base = effective_workspace_dir(workspace_dir);
    std::fs::canonicalize(&base)
        .map_err(|e| format!("Failed to resolve workspace root '{}': {}", base.display(), e))
}

fn canonicalize_existing_path(path: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(path)
        .map_err(|e| format!("Failed to resolve path '{}': {}", path.display(), e))
}

fn canonicalize_for_write(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        return canonicalize_existing_path(path);
    }

    // Walk up to the nearest existing ancestor so creating files in new nested
    // subdirectories (e.g. `src/new_dir/sub/file.ts`) succeeds while still
    // strictly validating workspace containment.
    let mut missing_segments: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = path;
    while !cursor.exists() {
        let name = cursor
            .file_name()
            .ok_or_else(|| format!("Invalid file path '{}'", path.display()))?;
        if name == ".." {
            return Err(format!("Invalid path traversal in '{}'", path.display()));
        }
        missing_segments.push(name.to_os_string());
        cursor = cursor
            .parent()
            .ok_or_else(|| format!("Path '{}' has no existing ancestor", path.display()))?;
    }

    let mut canonical = std::fs::canonicalize(cursor)
        .map_err(|e| format!("Failed to resolve ancestor '{}': {}", cursor.display(), e))?;
    for seg in missing_segments.into_iter().rev() {
        canonical.push(seg);
    }
    Ok(canonical)
}

fn ensure_path_in_workspace(path: &str, workspace_dir: &str, for_write: bool) -> Result<PathBuf, String> {
    let root = workspace_root(workspace_dir)?;
    let trimmed = path.trim();
    let joined = if trimmed.is_empty() || trimmed == "." {
        root.clone()
    } else if Path::new(trimmed).is_absolute() {
        PathBuf::from(trimmed)
    } else {
        root.join(trimmed)
    };

    let canonical = if for_write {
        canonicalize_for_write(&joined)?
    } else {
        canonicalize_existing_path(&joined)?
    };

    if canonical.starts_with(&root) {
        Ok(canonical)
    } else {
        Err(format!(
            "Path '{}' is outside the workspace '{}'",
            canonical.display(),
            root.display()
        ))
    }
}

fn validate_tool_args(name: &str, args: &serde_json::Value) -> Result<(), String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "Tool arguments must be a JSON object".to_string())?;

    let allowed: &[&str] = match name {
        "read_file" => &["path", "offset", "limit"],
        "write_file" => &["path", "content"],
        "edit_file" => &["path", "old_string", "new_string", "replace_all"],
        "list_files" => &["path"],
        "search" => &["query", "path"],
        "run_command" => &["command", "working_dir", "timeout_secs"],
        "find_file" => &["name", "dir"],
        "find_symbol" => &["name", "limit"],
        "todo_write" => &["todos", "merge"],
        "todo_read" => &[],
        "delegate_explore" => &["question", "focus_dir"],
        "submit" => &["summary"],
        _ => return Err(format!("Unknown tool: {}", name)),
    };

    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("Unexpected argument '{}' for tool '{}'", key, name));
        }
    }

    let require_string = |field: &str| -> Result<(), String> {
        match obj.get(field) {
            Some(v) if v.is_string() => Ok(()),
            Some(_) => Err(format!("Field '{}' must be a string", field)),
            None => Err(format!("Missing required field '{}'", field)),
        }
    };

    match name {
        "read_file" => {
            require_string("path")?;
            if let Some(v) = obj.get("offset") {
                if !v.is_null() && !v.is_u64() && !v.is_i64() {
                    return Err("Field 'offset' must be an integer or null".to_string());
                }
            }
            if let Some(v) = obj.get("limit") {
                if !v.is_null() && !v.is_u64() && !v.is_i64() {
                    return Err("Field 'limit' must be an integer or null".to_string());
                }
            }
            Ok(())
        }
        "list_files" => {
            if let Some(v) = obj.get("path") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'path' must be a string or null".to_string());
                }
            }
            Ok(())
        }
        "write_file" => {
            require_string("path")?;
            require_string("content")
        }
        "edit_file" => {
            require_string("path")?;
            require_string("old_string")?;
            require_string("new_string")?;
            if let Some(v) = obj.get("replace_all") {
                if !v.is_boolean() && !v.is_null() {
                    return Err("Field 'replace_all' must be a boolean or null".to_string());
                }
            }
            Ok(())
        }
        "search" => {
            require_string("query")?;
            if let Some(v) = obj.get("path") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'path' must be a string or null".to_string());
                }
            }
            Ok(())
        }
        "run_command" => {
            require_string("command")?;
            if let Some(v) = obj.get("working_dir") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'working_dir' must be a string".to_string());
                }
            }
            if let Some(v) = obj.get("timeout_secs") {
                if !v.is_null() && !v.is_u64() && !v.is_i64() {
                    return Err("Field 'timeout_secs' must be an integer or null".to_string());
                }
            }
            Ok(())
        }
        "delegate_explore" => {
            require_string("question")?;
            if let Some(v) = obj.get("focus_dir") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'focus_dir' must be a string or null".to_string());
                }
            }
            Ok(())
        }
        "find_file" => {
            require_string("name")?;
            if let Some(v) = obj.get("dir") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'dir' must be a string or null".to_string());
                }
            }
            Ok(())
        }
        "find_symbol" => {
            require_string("name")?;
            if let Some(v) = obj.get("limit") {
                if !v.is_null() && !v.is_u64() && !v.is_i64() {
                    return Err("Field 'limit' must be an integer or null".to_string());
                }
            }
            Ok(())
        }
        "todo_write" => {
            let todos = obj
                .get("todos")
                .ok_or_else(|| "Missing required field 'todos'".to_string())?;
            let arr = todos
                .as_array()
                .ok_or_else(|| "Field 'todos' must be an array".to_string())?;
            for (i, item) in arr.iter().enumerate() {
                let todo = item
                    .as_object()
                    .ok_or_else(|| format!("todos[{}] must be an object", i))?;
                let id = todo
                    .get("id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("todos[{}].id must be a string", i))?;
                let content = todo
                    .get("content")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("todos[{}].content must be a string", i))?;
                let status = todo
                    .get("status")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("todos[{}].status must be a string", i))?;
                if id.trim().is_empty() || content.trim().is_empty() {
                    return Err(format!("todos[{}].id/content cannot be empty", i));
                }
                if !is_valid_todo_status(status) {
                    return Err(format!(
                        "todos[{}].status must be one of: pending, in_progress, completed, cancelled",
                        i
                    ));
                }
            }
            if let Some(v) = obj.get("merge") {
                if !v.is_boolean() && !v.is_null() {
                    return Err("Field 'merge' must be a boolean or null".to_string());
                }
            }
            Ok(())
        }
        "todo_read" => Ok(()),
        "submit" => require_string("summary"),
        _ => Err(format!("Unknown tool: {}", name)),
    }
}

fn tool_error(error_code: &str, message: impl Into<String>, retryable: bool) -> String {
    json!({
        "ok": false,
        "error_code": error_code,
        "message": message.into(),
        "retryable": retryable,
    })
    .to_string()
}

fn tool_success(result: serde_json::Value) -> String {
    json!({
        "ok": true,
        "result": result,
    })
    .to_string()
}

/// Estimate token count for the conversation (~4 chars per token).
/// Handles string content, array/multimodal content (cached system blocks +
/// vision images), and assistant tool_calls arguments.
fn estimate_message_tokens(msg: &serde_json::Value) -> usize {
    let mut chars: usize = 0;
    let mut extra_tokens: usize = 0;

    if let Some(content) = msg.get("content") {
        if let Some(s) = content.as_str() {
            chars += s.len();
        } else if let Some(arr) = content.as_array() {
            for part in arr {
                if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                    chars += t.len();
                } else if part.get("type").and_then(|v| v.as_str()) == Some("image_url") {
                    // Vision images typically cost ~800-1200 tokens
                    extra_tokens += 1000;
                }
            }
        }
    }

    if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
        for tc in tcs {
            if let Some(args) = tc.pointer("/function/arguments").and_then(|v| v.as_str()) {
                chars += args.len();
            }
        }
    }

    ((chars + 20) / 4) + extra_tokens
}

fn estimate_conversation_tokens(conversation: &[serde_json::Value]) -> usize {
    conversation.iter().map(estimate_message_tokens).sum()
}

/// Count leading system messages (static prompt + runtime_context + attached files)
/// so compaction never drops mode constraints, git state, or attached files.
fn leading_system_count(conversation: &[serde_json::Value]) -> usize {
    conversation
        .iter()
        .take_while(|m| m.get("role").and_then(|v| v.as_str()) == Some("system"))
        .count()
        .max(1)
        .min(conversation.len())
}

/// Return `(auto_compact_trigger_tokens, tail_keep_tokens)` tuned for the
/// active model's context window and attention architecture.
///
/// - **Mako (256k hybrid linear+full attention):** trigger around 140k (~55%)
///   so recurrent/linear states stay sharp and latency stays low.
/// - **Claude (200k):** trigger at 150k (75%).
/// - **Gemini (1M):** soft cap at 200k to avoid attention degradation & cost cliff.
/// - **GPT-5/6 / o3 / o4 / 4.1:** trigger at 180k.
/// - **DeepSeek / Qwen / GLM / Kimi / MiniMax / Nemotron:** trigger at 100k.
/// - **Default / unknown / local:** trigger at 96k (overflow retry catches smaller).
fn model_context_budget(model: &str) -> (usize, usize) {
    let m = model.to_lowercase();
    if m.contains("mako") {
        (140_000, 28_000)
    } else if m.contains("claude") {
        (150_000, 30_000)
    } else if m.contains("gemini") {
        (200_000, 32_000)
    } else if m.contains("gpt-5")
        || m.contains("gpt-6")
        || m.contains("gpt-4.1")
        || m.contains("/o3")
        || m.contains("/o4")
        || m.starts_with("o3")
        || m.starts_with("o4")
    {
        (180_000, 30_000)
    } else if m.contains("deepseek")
        || m.contains("qwen")
        || m.contains("glm")
        || m.contains("kimi")
        || m.contains("minimax")
        || m.contains("nemotron")
    {
        (100_000, 22_000)
    } else {
        (96_000, 20_000)
    }
}

/// True when the provider/model supports explicit Anthropic/Gemini-style
/// `cache_control: {"type": "ephemeral"}` rolling breakpoints on conversation turns.
fn supports_explicit_turn_cache_control(provider: &str, model: &str) -> bool {
    if provider == "anthropic" {
        return true;
    }
    if provider == "openrouter" {
        let m = model.to_lowercase();
        return m.contains("claude") || m.contains("anthropic") || m.contains("gemini");
    }
    false
}

/// Attach a rolling `cache_control: {"type": "ephemeral"}` breakpoint to the
/// most recent eligible `user` message in a wire-only clone of `conversation`.
/// Never mutates `conversation` in place and never converts `role: "tool"`
/// messages into array content (which strict OpenAI-compat providers reject).
fn attach_rolling_cache_breakpoint(wire_messages: &mut [serde_json::Value]) {
    let keep_start = leading_system_count(wire_messages);
    if wire_messages.len() <= keep_start + 1 {
        return;
    }
    // Prefer the second-to-last message or the latest prior user turn so the
    // growing conversation prefix is cached on every step of a multi-turn loop.
    for msg in wire_messages[keep_start..].iter_mut().rev() {
        let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("");
        if role != "user" {
            continue;
        }
        if let Some(text) = msg.get("content").and_then(|v| v.as_str()).map(|s| s.to_string()) {
            msg["content"] = json!([{
                "type": "text",
                "text": text,
                "cache_control": { "type": "ephemeral" }
            }]);
            return;
        }
        if let Some(parts) = msg.get_mut("content").and_then(|v| v.as_array_mut()) {
            if let Some(last_obj) = parts.last_mut().and_then(|p| p.as_object_mut()) {
                last_obj.insert("cache_control".to_string(), json!({ "type": "ephemeral" }));
                return;
            }
        }
    }
}

/// Find the clean split index `keep_end` separating the compacted middle
/// (`keep_start..keep_end`) from the verbatim recent tail (`keep_end..`).
///
/// Walks backward until `tail_budget_tokens` is reached (keeping at least
/// `min_tail_msgs` messages when possible), then walks backward past any
/// leading `role: "tool"` messages so tool calls are NEVER orphaned.
fn find_compaction_split(
    conversation: &[serde_json::Value],
    keep_start: usize,
    tail_budget_tokens: usize,
    min_tail_msgs: usize,
) -> usize {
    if conversation.len() <= keep_start + min_tail_msgs {
        return keep_start;
    }

    let mut acc_tokens = 0usize;
    let mut keep_end = conversation.len();
    for idx in (keep_start..conversation.len()).rev() {
        let msg_tok = estimate_message_tokens(&conversation[idx]);
        let kept_so_far = conversation.len() - keep_end;
        if kept_so_far >= min_tail_msgs && acc_tokens + msg_tok > tail_budget_tokens {
            break;
        }
        acc_tokens += msg_tok;
        keep_end = idx;
    }

    // Never start the verbatim tail on a `role: "tool"` message (would orphan tool_call_id).
    while keep_end > keep_start
        && conversation
            .get(keep_end)
            .and_then(|m| m.get("role"))
            .and_then(|v| v.as_str())
            == Some("tool")
    {
        keep_end -= 1;
    }

    keep_end
}

/// Splice a `<context_summary>` handoff into `conversation` as a `role: "user"`
/// message (never mid-thread `role: "system"`, which breaks strict chat templates
/// and hurts prefix caching). Inserts a tiny assistant ack when the verbatim
/// tail starts with `role: "user"` so strict alternating-role providers stay valid.
fn splice_compacted_summary(
    conversation: &mut Vec<serde_json::Value>,
    keep_start: usize,
    keep_end: usize,
    summary_body: String,
) {
    let tail: Vec<_> = conversation[keep_end..].to_vec();
    let tail_starts_with_user = tail
        .first()
        .and_then(|m| m.get("role"))
        .and_then(|v| v.as_str())
        == Some("user");

    conversation.truncate(keep_start);
    conversation.push(json!({
        "role": "user",
        "content": summary_body,
    }));
    if tail_starts_with_user {
        conversation.push(json!({
            "role": "assistant",
            "content": "Understood. Continuing from the compacted context summary.",
        }));
    }
    conversation.extend(tail);
}

/// Deterministic fallback epoch-reset compaction (zero API cost).
///
/// Preserves all leading system messages verbatim (keeping index 0 prefix-cached),
/// selects a token-budgeted recent tail on a clean non-orphan boundary, and
/// replaces the compacted middle with a structured `<context_summary>` user message.
fn compact_conversation(conversation: &mut Vec<serde_json::Value>, target_tokens: usize) {
    if estimate_conversation_tokens(conversation) < target_tokens {
        return;
    }

    let keep_start = leading_system_count(conversation);
    let tail_budget = (target_tokens / 2).max(2_000);
    let keep_end = find_compaction_split(conversation, keep_start, tail_budget, 4);

    if keep_end <= keep_start {
        return;
    }

    let mut summary_parts = Vec::new();
    for msg in &conversation[keep_start..keep_end] {
        let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("?");
        let content = msg.get("content").and_then(|v| v.as_str()).unwrap_or("");
        if role == "tool" {
            let preview = truncate_utf8_head(content, 240);
            if !preview.trim().is_empty() {
                summary_parts.push(format!("[tool_result] {}", preview));
            }
            continue;
        }
        let preview = truncate_utf8_head(content, 300);
        if !preview.trim().is_empty() {
            summary_parts.push(format!("[{}] {}", role, preview));
        }
        if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
            for tc in tcs {
                let name = tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("?");
                let args = tc.pointer("/function/arguments").and_then(|v| v.as_str()).unwrap_or("");
                summary_parts.push(format!("[tool_call {}] {}", name, truncate_utf8_head(args, 160)));
            }
        }
        if summary_parts.len() >= 80 {
            break;
        }
    }

    let summary = format!(
        "<context_summary compacted_messages=\"{}\">\n{}\n</context_summary>",
        keep_end - keep_start,
        summary_parts.join("\n")
    );

    splice_compacted_summary(conversation, keep_start, keep_end, summary);
}

/// First-principles epoch-reset LLM Semantic Compaction:
///
/// Instead of mutating earlier tool outputs in place (which busts upstream KV
/// prefix caching on every subsequent turn), we stay strictly append-only until
/// the model-aware threshold is reached, then perform ONE clean epoch reset:
///   1. Keep leading system messages untouched (stays prefix-cached!).
///   2. Keep a token-budgeted recent tail (`tail_budget_tokens`) snapped to a
///      clean non-orphan boundary.
///   3. Summarize the compacted middle (including condensed tool outputs so
///      exact numbers, file paths, and findings are never lost) into a
///      structured `<context_summary>` handoff injected as `role: "user"`.
/// Falls back cleanly to `compact_conversation` if the summarization call fails.
async fn compact_conversation_with_llm(
    conversation: &mut Vec<serde_json::Value>,
    tail_budget_tokens: usize,
    client: &reqwest::Client,
    url: &str,
    key: Option<&str>,
    provider: &str,
    model: &str,
    session_id: &str,
) {
    let keep_start = leading_system_count(conversation);
    let keep_end = find_compaction_split(conversation, keep_start, tail_budget_tokens, 4);

    if keep_end <= keep_start {
        compact_conversation(conversation, tail_budget_tokens);
        return;
    }

    // Build a high-signal transcript of the compacted slice, INCLUDING condensed
    // tool results so exact numbers, file contents, and error traces survive.
    let mut transcript = String::new();
    for msg in &conversation[keep_start..keep_end] {
        let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("unknown");
        if role == "tool" {
            if let Some(c) = msg.get("content").and_then(|v| v.as_str()) {
                let trimmed = c.trim();
                if !trimmed.is_empty() {
                    if trimmed.len() <= 900 {
                        transcript.push_str(&format!("[tool_result]: {}\n", trimmed));
                    } else {
                        transcript.push_str(&format!(
                            "[tool_result]: {}\n...[omitted]...\n{}\n",
                            truncate_utf8_head(trimmed, 600),
                            truncate_utf8_tail(trimmed, 300)
                        ));
                    }
                }
            }
        } else {
            if let Some(c) = msg.get("content").and_then(|v| v.as_str()) {
                if !c.trim().is_empty() {
                    transcript.push_str(&format!("[{}]: {}\n", role, truncate_utf8_head(c, 1_600)));
                }
            }
            if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                for tc in tcs {
                    let name = tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("?");
                    let args = tc.pointer("/function/arguments").and_then(|v| v.as_str()).unwrap_or("");
                    transcript.push_str(&format!("[tool_call {}]: {}\n", name, truncate_utf8_head(args, 300)));
                }
            }
        }
        if transcript.len() > 60_000 {
            transcript.push_str("\n[...earlier transcript truncated for summarization budget...]\n");
            break;
        }
    }

    let summary_prompt = "Produce a high-fidelity, structured context handoff so the assistant can seamlessly continue this session without re-reading files or losing verified data.\n\
        Use these exact markdown sections:\n\
        ## User Goal & Constraints\n\
        ## Verified Facts, Numbers & Findings\n\
        ## Files Read, Created & Modified\n\
        ## Decisions & Dead Ends Ruled Out\n\
        ## Active Todos & Immediate Next Step\n\
        Rules: Preserve exact file paths, line numbers, symbol names, dollar amounts/metrics, commands run, and explicit user constraints. Be dense and factual, not prose.";

    let body = json!({
        "model": model,
        "messages": [
            { "role": "system", "content": summary_prompt },
            { "role": "user", "content": transcript }
        ],
        "stream": false,
        "max_tokens": 2200,
    });

    let mut req = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("X-Session-Id", format!("{}-compact", session_id));
    if let Some(k) = key {
        req = req.header("Authorization", format!("Bearer {}", k));
    }
    if provider == "openrouter" {
        req = req
            .header("HTTP-Referer", "https://makolabs.org")
            .header("X-Title", "Mako Code");
    }

    let llm_summary = match tokio::time::timeout(
        std::time::Duration::from_secs(35),
        req.json(&body).send(),
    )
    .await
    {
        Ok(Ok(resp)) if resp.status().is_success() => resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| {
                v.pointer("/choices/0/message/content")
                    .and_then(|c| c.as_str())
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| !s.is_empty()),
        _ => None,
    };

    if let Some(summary_text) = llm_summary {
        let dropped = keep_end - keep_start;
        let wrapped = format!(
            "<context_summary compacted_messages=\"{}\">\n{}\n</context_summary>",
            dropped, summary_text
        );
        splice_compacted_summary(conversation, keep_start, keep_end, wrapped);
    } else {
        compact_conversation(conversation, tail_budget_tokens);
    }
}

/// Spill oversized tool outputs to `.clif/tool-output/<id>.txt` and return a
/// UTF-8-safe head+tail preview with a pointer so the model can read the full
/// output with `read_file` instead of losing it or re-running commands.
fn cap_or_spill_tool_result(workspace_dir: &str, tool_call_id: &str, result: &str) -> String {
    const MAX_RESULT_CHARS: usize = 12_000;
    if result.len() <= MAX_RESULT_CHARS {
        return result.to_string();
    }

    let head = truncate_utf8_head(result, MAX_RESULT_CHARS / 2);
    let tail = truncate_utf8_tail(result, MAX_RESULT_CHARS / 2);

    let safe_id: String = tool_call_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(48)
        .collect();
    let file_name = if safe_id.is_empty() {
        format!("out_{}.txt", Uuid::new_v4())
    } else {
        format!("{}.txt", safe_id)
    };

    let spill_dir = Path::new(workspace_dir).join(".clif").join("tool-output");
    let spill_note = if std::fs::create_dir_all(&spill_dir).is_ok() {
        let spill_path = spill_dir.join(&file_name);
        if std::fs::write(&spill_path, result).is_ok() {
            format!(
                "Full output ({} bytes) saved to .clif/tool-output/{} — use read_file with offset/limit to inspect.",
                result.len(),
                file_name
            )
        } else {
            format!("{} bytes omitted — use read_file with offset for full content.", result.len() - MAX_RESULT_CHARS)
        }
    } else {
        format!("{} bytes omitted — use read_file with offset for full content.", result.len() - MAX_RESULT_CHARS)
    };

    format!("{}\n\n[... {} ...]\n\n{}", head, spill_note, tail)
}

/// Filter tool definitions according to the active interaction mode so read-only
/// modes (Ask / Plan) never advertise mutating tools to the model.
fn filter_tools_for_mode(tools: Vec<serde_json::Value>, mode: AgentMode) -> Vec<serde_json::Value> {
    if mode == AgentMode::Agent {
        return tools;
    }
    const MUTATING: &[&str] = &["write_file", "edit_file", "run_command"];
    tools
        .into_iter()
        .filter(|t| {
            let name = t.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("");
            !MUTATING.contains(&name)
        })
        .collect()
}

/// Detect repeating identical calls or A-B-A-B cycles ("doom loops").
struct DoomLoopTracker {
    recent: std::collections::VecDeque<String>,
}

impl DoomLoopTracker {
    fn new() -> Self {
        Self {
            recent: std::collections::VecDeque::with_capacity(12),
        }
    }

    fn record_and_check(&mut self, name: &str, args_str: &str) -> Option<String> {
        let sig = format!("{}:{}", name, args_str.trim());
        self.recent.push_back(sig.clone());
        if self.recent.len() > 12 {
            self.recent.pop_front();
        }
        let n = self.recent.len();
        // Exact 3x repeat in a row
        if n >= 3 && self.recent[n - 1] == self.recent[n - 2] && self.recent[n - 2] == self.recent[n - 3] {
            return Some(format!(
                "You called `{}` with identical arguments 3 times in a row. Stop repeating this call and either change your approach or explain what is blocking you.",
                name
            ));
        }
        // A-B-A-B cycle
        if n >= 4
            && self.recent[n - 1] == self.recent[n - 3]
            && self.recent[n - 2] == self.recent[n - 4]
            && self.recent[n - 1] != self.recent[n - 2]
        {
            return Some(format!(
                "Detected an alternating A-B-A-B tool loop involving `{}`. Break the cycle by trying a different strategy or asking the user.",
                name
            ));
        }
        None
    }
}

/// Send an LLM HTTP request with automatic exponential backoff retry on
/// transient 429 / 502 / 503 / 529 status codes.
/// Includes `X-Session-Id` for sticky KV-cache / RadixAttention routing.
async fn send_llm_request_with_retry(
    client: &reqwest::Client,
    url: &str,
    key: Option<&str>,
    provider: &str,
    session_id: Option<&str>,
    body: &serde_json::Value,
    app: &tauri::AppHandle,
    label: &str,
) -> Result<reqwest::Response, String> {
    let delays_ms = [1000u64, 2500, 5000];
    let mut attempt = 0usize;

    loop {
        let mut req_builder = client.post(url).header("Content-Type", "application/json");
        if let Some(sid) = session_id {
            req_builder = req_builder.header("X-Session-Id", sid);
        }
        if let Some(k) = key {
            req_builder = req_builder.header("Authorization", format!("Bearer {}", k));
        }
        if provider == "openrouter" {
            req_builder = req_builder
                .header("HTTP-Referer", "https://makolabs.org")
                .header("X-Title", "Mako Code");
        }

        match req_builder.json(body).send().await {
            Ok(resp) => {
                let code = resp.status().as_u16();
                if matches!(code, 429 | 502 | 503 | 529) && attempt < delays_ms.len() {
                    let wait = delays_ms[attempt];
                    attempt += 1;
                    let _ = app.emit_to(
                        label,
                        "agent_status",
                        format!("Rate limited ({}) — retrying in {:.1}s...", code, wait as f64 / 1000.0),
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                    continue;
                }
                return Ok(resp);
            }
            Err(e) => {
                if attempt < delays_ms.len() {
                    let wait = delays_ms[attempt];
                    attempt += 1;
                    let _ = app.emit_to(
                        label,
                        "agent_status",
                        format!("Network hiccup — retrying in {:.1}s...", wait as f64 / 1000.0),
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                    continue;
                }
                return Err(format!("Request failed: {}", e));
            }
        }
    }
}

/// Isolated read-only Explore subagent (`delegate_explore` tool).
/// Runs up to 12 turns on a clean context window with read-only tools only,
/// returning a concise findings report to the primary agent.
async fn run_explore_subagent(
    question: &str,
    focus_dir: Option<&str>,
    workspace_dir: &str,
    client: &reqwest::Client,
    url: &str,
    key: Option<&str>,
    provider: &str,
    model: &str,
    app: &tauri::AppHandle,
    label: &str,
) -> String {
    let scope = match focus_dir {
        Some(d) if !d.trim().is_empty() => format!("Focus directory: {}\n", d.trim()),
        _ => String::new(),
    };

    let sub_system = format!(
        "You are an isolated read-only Codebase Explorer subagent for ClifPad.\n\
         Workspace: {}\n{}\
         Use read_file, list_files, search, find_file, and find_symbol to thoroughly answer the question.\n\
         Be concise and concrete: cite exact file paths, symbol names, and line numbers. Do NOT attempt to edit files.",
        workspace_dir, scope
    );

    let readonly_names: &[&str] = &["read_file", "list_files", "search", "find_file", "find_symbol"];
    let raw_tools: Vec<serde_json::Value> = tool_definitions()
        .into_iter()
        .filter(|t| {
            let n = t.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("");
            readonly_names.contains(&n)
        })
        .collect();
    let sub_tools = if provider == "openai" {
        raw_tools
    } else {
        strip_openai_fields(raw_tools)
    };

    let mut sub_conv = vec![
        json!({ "role": "system", "content": sub_system }),
        json!({ "role": "user", "content": question }),
    ];

    for step in 0..12 {
        let _ = app.emit_to(
            label,
            "agent_status",
            format!("Subagent exploring (step {}/12)...", step + 1),
        );

        let body = json!({
            "model": model,
            "messages": sub_conv,
            "tools": sub_tools,
            "tool_choice": "auto",
            "stream": false,
        });

        let resp = match send_llm_request_with_retry(client, url, key, provider, None, &body, app, label).await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                let err = r.text().await.unwrap_or_default();
                return tool_error("SUBAGENT_API_ERROR", format!("Subagent API error: {}", truncate_utf8_head(&err, 500)), true);
            }
            Err(e) => return tool_error("SUBAGENT_FAILED", e, true),
        };

        let resp_json: serde_json::Value = match resp.json().await {
            Ok(v) => v,
            Err(e) => return tool_error("SUBAGENT_PARSE_ERROR", e.to_string(), true),
        };

        let content = resp_json
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let tool_calls = resp_json
            .pointer("/choices/0/message/tool_calls")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        if tool_calls.is_empty() {
            return tool_success(json!(if content.is_empty() {
                "Subagent completed without findings.".to_string()
            } else {
                content
            }));
        }

        sub_conv.push(json!({
            "role": "assistant",
            "content": if content.is_empty() { serde_json::Value::Null } else { json!(content) },
            "tool_calls": tool_calls,
        }));

        for tc in &tool_calls {
            let id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let name = tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let args_str = tc.pointer("/function/arguments").and_then(|v| v.as_str()).unwrap_or("{}");
            let args: serde_json::Value = serde_json::from_str(args_str)
                .or_else(|_| serde_json::from_str(&repair_json(args_str)))
                .unwrap_or_else(|_| json!({}));

            let res = if !readonly_names.contains(&name.as_str()) {
                tool_error("SUBAGENT_READONLY", format!("Tool '{}' is not allowed in read-only explore subagent.", name), false)
            } else if let Err(e) = validate_tool_args(&name, &args) {
                tool_error("INVALID_TOOL_ARGUMENTS", e, true)
            } else {
                execute_tool(&name, &args, workspace_dir, None, AgentMode::Ask).await
            };
            let capped = cap_or_spill_tool_result(workspace_dir, &id, &res);
            sub_conv.push(json!({
                "role": "tool",
                "tool_call_id": id,
                "content": capped,
            }));
        }
    }

    tool_success(json!("Subagent reached its 12-step exploration limit. Ask a narrower follow-up question or inspect the cited files directly."))
}

/// Load patterns from `.clif-ignore` in the workspace root.
/// Falls back to an empty list if the file doesn't exist.
fn load_clif_ignore(workspace_dir: &str) -> Vec<String> {
    let path = std::path::Path::new(workspace_dir).join(".clif-ignore");
    match std::fs::read_to_string(path) {
        Ok(content) => content
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Returns true if the given relative path or filename should be ignored
/// based on the patterns loaded from `.clif-ignore`.
/// Supports exact name matches and simple glob-style `*` prefix/suffix patterns.
fn is_clif_ignored(name: &str, rel_path: &str, patterns: &[String]) -> bool {
    for pattern in patterns {
        let p = pattern.as_str();
        if p == name || p == rel_path {
            return true;
        }
        // Simple glob: starts with `*` → suffix match
        if let Some(suffix) = p.strip_prefix('*') {
            if name.ends_with(suffix) || rel_path.ends_with(suffix) {
                return true;
            }
        }
        // Simple glob: ends with `*` → prefix match
        if let Some(prefix) = p.strip_suffix('*') {
            if name.starts_with(prefix) || rel_path.starts_with(prefix) {
                return true;
            }
        }
    }
    false
}

fn build_workspace_snapshot(workspace_dir: &str) -> String {
    use walkdir::WalkDir;
    let root = std::path::Path::new(workspace_dir);
    let builtin_skip = ["node_modules", ".git", "target", "dist", ".next", "__pycache__", ".venv", "build", "out"];
    // Feature #4: load user-defined ignore patterns from .clif-ignore
    let clif_ignore = load_clif_ignore(workspace_dir);
    let mut lines = Vec::new();
    let cap = 3000;

    for entry in WalkDir::new(root)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            if e.depth() > 0 && name.starts_with('.') { return false; }
            if e.file_type().is_dir() && builtin_skip.contains(&name.as_ref()) { return false; }
            // Check user-defined ignore patterns
            let rel = e.path().strip_prefix(root).unwrap_or(e.path())
                .to_string_lossy().to_string();
            if is_clif_ignored(&name, &rel, &clif_ignore) { return false; }
            true
        })
    {
        let entry = match entry { Ok(e) => e, Err(_) => continue };
        if entry.depth() == 0 { continue; }
        let _rel = entry.path().strip_prefix(root).unwrap_or(entry.path());
        let indent = "  ".repeat(entry.depth() - 1);
        let name = entry.file_name().to_string_lossy();
        let suffix = if entry.file_type().is_dir() { "/" } else { "" };
        let line = format!("{}{}{}", indent, name, suffix);
        lines.push(line);
        let total: usize = lines.iter().map(|l| l.len() + 1).sum();
        if total > cap {
            lines.push("  ... (truncated)".to_string());
            break;
        }
    }
    lines.join("\n")
}

/// Get the provider URL
fn get_provider_url(provider: &str) -> String {
    match provider {
        "ollama" => "http://localhost:11434/v1/chat/completions".to_string(),
        _ => "https://openrouter.ai/api/v1/chat/completions".to_string(),
    }
}

/// Load API key from stored keys
fn load_api_key(provider: &str) -> Option<String> {
    let home = std::env::var("HOME").ok()?;
    let keys_path = format!("{}/.clif/api_keys.json", home);
    let content = std::fs::read_to_string(keys_path).ok()?;
    let keys: serde_json::Value = serde_json::from_str(&content).ok()?;
    keys.get(provider).and_then(|k| k.as_str()).map(|s| s.to_string())
}

#[tauri::command]
pub async fn agent_chat(
    window: tauri::Window,
    messages: Vec<super::ai::ChatMessage>,
    model: String,
    api_key: Option<String>,
    provider: String,
    workspace_dir: String,
    context: Option<String>,
    conversation_id: Option<String>,
) -> Result<(), String> {
    let session_id = Uuid::new_v4().to_string();
    let app = window.app_handle().clone();
    let label = window.label().to_string();
    // Window-scope the conversation key so two ClifPad windows opened on
    // the same project (both passing tab id "default") never share a
    // read-set or todo list. The frontend's `agent_clear_conversation`
    // calls go through the same prefixing helper so cleanup stays
    // symmetric with creation.
    let conv_id = scoped_conversation_id(&label, conversation_id.as_deref());

    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel::<()>();

    {
        let mut sessions = AGENT_SESSIONS
            .lock()
            .map_err(|e| format!("Failed to lock sessions: {}", e))?;
        sessions.insert(session_id.clone(), cancel_tx);
    }
    {
        let mut map = SESSION_TO_CONV
            .lock()
            .map_err(|e| format!("Failed to lock session->conv map: {}", e))?;
        map.insert(session_id.clone(), conv_id.clone());
    }
    // Lazily ensure the conversation slots exist; do NOT clobber existing
    // state — that is the whole point of fix #2 (read-set + todos persist
    // across user turns within the same chat tab). Each map enforces a
    // soft cap so abandoned tabs cannot leak forever.
    {
        let mut reads = CONV_READ_FILES
            .lock()
            .map_err(|e| format!("Failed to lock conv read files: {}", e))?;
        evict_one_if_full(&mut reads, &conv_id);
        reads.entry(conv_id.clone()).or_insert_with(HashSet::new);
    }
    {
        let mut todos = CONV_TODOS
            .lock()
            .map_err(|e| format!("Failed to lock conv todos: {}", e))?;
        evict_one_if_full(&mut todos, &conv_id);
        todos.entry(conv_id.clone()).or_insert_with(Vec::new);
    }

    // Emit session ID to frontend so it can call agent_stop
    let _ = window.emit("agent_session_id", &session_id);

    let sid = session_id.clone();

    tokio::spawn(async move {
        let result = run_agent_loop(
            app.clone(),
            &label,
            &sid,
            messages,
            model,
            api_key,
            provider,
            workspace_dir,
            context,
            cancel_rx,
        )
        .await;

        if let Err(e) = result {
            let _ = app.emit_to(&label, "agent_error", e);
        }

        let _ = app.emit_to(&label, "agent_status", "");
        let _ = app.emit_to(&label, "agent_done", ());

        if let Ok(mut sessions) = AGENT_SESSIONS.lock() {
            sessions.remove(&sid);
        }
        // Drop only the per-session mapping. Conversation-scoped state
        // (CONV_READ_FILES, CONV_TODOS) intentionally lives until the tab
        // is closed via `agent_clear_conversation`, so the next user turn
        // still sees what was read and what is on the task list.
        if let Ok(mut map) = SESSION_TO_CONV.lock() {
            map.remove(&sid);
        }
    });

    Ok(())
}

async fn run_agent_loop(
    app: tauri::AppHandle,
    label: &str,
    session_id: &str,
    initial_messages: Vec<super::ai::ChatMessage>,
    model: String,
    api_key: Option<String>,
    provider: String,
    workspace_dir: String,
    context: Option<String>,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
) -> Result<(), String> {
    let url = get_provider_url(&provider);
    let key = api_key.or_else(|| load_api_key(&provider));

    let system_prompt = build_system_prompt(&workspace_dir);
    let runtime_context = build_runtime_context(&workspace_dir, context.as_deref());
    let context_files = context_files_from_json(context.as_deref());
    let mode = mode_from_context(context.as_deref());

    // Build conversation from initial messages
    // For OpenRouter: Use array content with cache_control for 90% cost reduction on cached prompts
    // For Ollama: Use string content (Ollama doesn't support array content for system messages)
    let use_caching = provider == "openrouter";
    
    let mut conversation: Vec<serde_json::Value> = if use_caching {
        // Build system prompt as array of text parts for cache_control support
        let mut system_parts: Vec<serde_json::Value> = vec![json!({
            "type": "text",
            "text": system_prompt
        })];

        // Tag the LAST static block with cache_control for Anthropic/OpenRouter caching
        // This enables 90% cost reduction on subsequent requests with same prefix
        if let Some(last_part) = system_parts.last_mut().and_then(|p| p.as_object_mut()) {
            last_part.insert("cache_control".to_string(), json!({"type": "ephemeral"}));
        }
        
        vec![json!({
            "role": "system",
            "content": system_parts
        })]
    } else {
        // Ollama: use simple string format (no caching, but maximum compatibility)
        let conv = vec![json!({
            "role": "system",
            "content": system_prompt,
        })];

        conv
    };

    // Add volatile runtime context after static system content to preserve cacheability.
    conversation.push(json!({
        "role": "system",
        "content": runtime_context,
    }));

    // Add attached file contents as separate volatile system messages, and
    // pre-mark them in CONV_READ_FILES so the agent can edit attached files
    // directly without a redundant read_file round-trip.
    for file_path in &context_files {
        let full_path = resolve_path(file_path, &workspace_dir);
        if let Ok(content) = tokio::fs::read_to_string(&full_path).await {
            if let Ok(canonical) = std::fs::canonicalize(&full_path) {
                track_file_read(Some(session_id), &canonical);
            }
            let truncated = if content.len() > 30000 {
                format!("{}... (truncated)", truncate_utf8_head(&content, 30000))
            } else {
                content
            };
            conversation.push(json!({
                "role": "system",
                "content": format!("Content of {}:\n```\n{}\n```", file_path, truncated),
            }));
        }
    }

    for msg in &initial_messages {
        // Branch on role so we can preserve the four wire shapes the
        // OpenAI-format APIs require:
        //
        //   1. role: "tool"      → { role, tool_call_id, content } — must
        //                          immediately follow an assistant turn that
        //                          carries the matching tool_calls entry.
        //   2. role: "assistant" with tool_calls → { role, content, tool_calls }
        //                          where content may be a string or null.
        //   3. role: "user" with images → multi-part vision array.
        //   4. role: "user"/"assistant" plain text → { role, content }.
        //
        // Anything else (e.g. stray frontend bookkeeping rows) is skipped
        // so we never inject malformed messages into the request body.
        if msg.role == "tool" {
            let Some(tcid) = msg.tool_call_id.as_deref().filter(|s| !s.is_empty()) else {
                continue;
            };
            let mut entry = json!({
                "role": "tool",
                "tool_call_id": tcid,
                "content": msg.content.clone(),
            });
            if let Some(name) = msg.name.as_deref().filter(|s| !s.is_empty()) {
                if let Some(obj) = entry.as_object_mut() {
                    obj.insert("name".to_string(), json!(name));
                }
            }
            conversation.push(entry);
            continue;
        }

        if msg.role == "assistant" {
            if let Some(tool_calls) = &msg.tool_calls {
                if !tool_calls.is_empty() {
                    let content_value = if msg.content.is_empty() {
                        serde_json::Value::Null
                    } else {
                        serde_json::Value::String(msg.content.clone())
                    };
                    conversation.push(json!({
                        "role": "assistant",
                        "content": content_value,
                        "tool_calls": tool_calls,
                    }));
                    continue;
                }
            }
        }

        // Build content as vision multi-part array when images are present,
        // otherwise use a plain string (cheaper tokens, wider model compat).
        let content_value = if let Some(images) = &msg.images {
            if !images.is_empty() {
                let mut parts: Vec<serde_json::Value> = vec![
                    json!({ "type": "text", "text": &msg.content }),
                ];
                for data_url in images {
                    // data_url is "data:image/png;base64,<b64>" — extract media type + data
                    if let Some(comma_pos) = data_url.find(',') {
                        let header = &data_url[5..comma_pos]; // strip "data:"
                        let (media_type, _) = header.split_once(';').unwrap_or((header, ""));
                        let b64_data = &data_url[comma_pos + 1..];
                        parts.push(json!({
                            "type": "image_url",
                            "image_url": {
                                "url": format!("data:{};base64,{}", media_type, b64_data)
                            }
                        }));
                    }
                }
                serde_json::Value::Array(parts)
            } else {
                serde_json::Value::String(msg.content.clone())
            }
        } else {
            serde_json::Value::String(msg.content.clone())
        };

        conversation.push(json!({
            "role": msg.role,
            "content": content_value,
        }));
    }

    let raw_tools = filter_tools_for_mode(tool_definitions(), mode);
    let tools = if provider == "openai" { raw_tools } else { strip_openai_fields(raw_tools) };
    let client = reqwest::Client::new();
    let max_turns = 200; // Safety limit — compaction handles context
    let mut doom_tracker = DoomLoopTracker::new();
    let mut overflow_retries: u8 = 0;
    let (compact_trigger_tokens, compact_tail_tokens) = model_context_budget(&model);
    let mut last_prompt_tokens: usize = 0;
    let mut est_at_last_prompt: usize = 0;
    let sticky_session_id = conv_for_session(session_id);

    for _turn in 0..max_turns {
        // Periodic context refresh (as role: "user" so we never inject mid-thread
        // role: "system" messages that break strict chat templates or prefix caches).
        if _turn > 0 && _turn % 50 == 0 {
            let snapshot = build_workspace_snapshot(&workspace_dir);
            if !snapshot.is_empty() {
                conversation.push(json!({
                    "role": "user",
                    "content": format!("<workspace_refresh>\n{}\n</workspace_refresh>", snapshot),
                }));
            }
        }
        if _turn > 0 && _turn % 100 == 0 {
            let clif_path = std::path::Path::new(&workspace_dir).join(".clif").join("CLIF.md");
            if let Ok(clif_content) = std::fs::read_to_string(&clif_path) {
                conversation.push(json!({
                    "role": "user",
                    "content": format!(
                        "<project_context_refresh>\n{}\n\n\
                         If you have made structural changes to the project during this session \
                         (new files, renamed modules, changed dependencies), update .clif/CLIF.md \
                         to reflect them using write_file.\n</project_context_refresh>",
                        clif_content
                    ),
                }));
            }
        }

        // Auto-compact using actual API `prompt_tokens` (plus local delta since
        // the last API response) against the model-aware trigger threshold.
        // Between compactions, `conversation` stays strictly append-only so KV
        // prefix caching hits 85-95% on Mako, OpenAI, Gemini, DeepSeek, and Claude.
        let current_est = estimate_conversation_tokens(&conversation);
        let effective_tokens = if last_prompt_tokens > 0 {
            last_prompt_tokens.saturating_add(current_est.saturating_sub(est_at_last_prompt))
        } else {
            current_est
        };
        if effective_tokens > compact_trigger_tokens {
            let before = effective_tokens;
            let _ = app.emit_to(label, "agent_status", "Compacting conversation context...");
            compact_conversation_with_llm(
                &mut conversation,
                compact_tail_tokens,
                &client,
                &url,
                key.as_deref(),
                &provider,
                &model,
                &sticky_session_id,
            )
            .await;
            let after = estimate_conversation_tokens(&conversation);
            last_prompt_tokens = 0;
            est_at_last_prompt = 0;
            // Emit a structured event the frontend can render as its own UI
            // card instead of appending raw text into the assistant bubble.
            let _ = app.emit_to(
                label,
                "agent_context_compacted",
                json!({
                    "reason": "auto",
                    "tokens_before": before,
                    "tokens_after": after,
                    "threshold": compact_trigger_tokens,
                }),
            );
        }
        // Check cancellation
        if cancel_rx.try_recv().is_ok() {
            return Ok(());
        }

        let status_msg = if _turn == 0 { "Thinking..." } else { "Planning next step..." };
        let _ = app.emit_to(label, "agent_status", status_msg);

        // On the first turn, check if the last user message contains images.
        // If so, use tool_choice "none" — many providers reject vision + tool_choice:"auto"
        // in the same request, and the model should describe the image first anyway.
        let has_vision_turn = _turn == 0 && conversation.iter().rev().any(|m| {
            m.get("role").and_then(|r| r.as_str()) == Some("user")
            && m.get("content").map(|c| c.is_array()).unwrap_or(false)
        });

        // Build wire messages without mutating `conversation` in place.
        // Attach a rolling `cache_control` breakpoint for Anthropic/Gemini so
        // multi-turn conversation history is cached in addition to the system prompt.
        let mut wire_messages = conversation.clone();
        if supports_explicit_turn_cache_control(&provider, &model) {
            attach_rolling_cache_breakpoint(&mut wire_messages);
        }
        let pre_send_est = estimate_conversation_tokens(&conversation);

        let mut request_body = json!({
            "model": model,
            "messages": wire_messages,
            "tools": tools,
            "tool_choice": if has_vision_turn { "none" } else { "auto" },
            "stream": true,
            "stream_options": { "include_usage": true },
        });

        if provider == "openrouter" {
            if let Some(obj) = request_body.as_object_mut() {
                // Note: Do NOT send `"transforms": ["middle-out"]` — silently
                // mutating the middle of the message array destroys KV prefix
                // caching and fights Mako Code's own epoch-reset compaction.
                obj.insert("include_reasoning".to_string(), json!(true));
            }
        }

        let response = send_llm_request_with_retry(
            &client,
            &url,
            key.as_deref(),
            &provider,
            Some(&sticky_session_id),
            &request_body,
            &app,
            label,
        )
        .await?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();

            // Context overflow — compact semantically and seamlessly retry on the next turn
            if status.as_u16() == 400
                && overflow_retries < 2
                && (body.contains("context_length")
                    || body.contains("too many tokens")
                    || body.contains("maximum context"))
            {
                overflow_retries += 1;
                let before = effective_tokens.max(estimate_conversation_tokens(&conversation));
                let _ = app.emit_to(label, "agent_status", "Context overflow — compacting and retrying...");
                compact_conversation_with_llm(
                    &mut conversation,
                    (compact_tail_tokens / 2).max(10_000),
                    &client,
                    &url,
                    key.as_deref(),
                    &provider,
                    &model,
                    &sticky_session_id,
                )
                .await;
                let after = estimate_conversation_tokens(&conversation);
                last_prompt_tokens = 0;
                est_at_last_prompt = 0;
                let _ = app.emit_to(
                    label,
                    "agent_context_compacted",
                    json!({
                        "reason": "overflow",
                        "tokens_before": before,
                        "tokens_after": after,
                        "threshold": compact_trigger_tokens,
                    }),
                );
                continue;
            }

            return Err(format!("API error {}: {}", status, body));
        }
        overflow_retries = 0;
        let _ = app.emit_to(label, "agent_status", "Connected · streaming...");

        // Parse the streaming response
        let mut stream = response.bytes_stream();
        use futures::StreamExt;

        let mut buffer = String::new();
        let mut assistant_content = String::new();
        let mut tool_calls_map: HashMap<usize, (String, String, String)> = HashMap::new();
        let mut finish_reason = String::new();
        let mut turn_prompt_tokens: u64 = 0;
        let mut turn_completion_tokens: u64 = 0;

        while let Some(chunk_result) = stream.next().await {
            // Check cancellation between chunks
            if cancel_rx.try_recv().is_ok() {
                return Ok(());
            }

            match chunk_result {
                Ok(chunk) => {
                    let chunk_str = String::from_utf8_lossy(&chunk);
                    buffer.push_str(&chunk_str);

                    while let Some(newline_pos) = buffer.find('\n') {
                        let line = buffer[..newline_pos].trim().to_string();
                        buffer = buffer[newline_pos + 1..].to_string();

                        if line.is_empty() || !line.starts_with("data: ") {
                            continue;
                        }

                        let data = &line[6..];
                        if data == "[DONE]" {
                            break;
                        }

                        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(data) {
                            // Extract usage from final chunk
                            if let Some(usage) = parsed.get("usage") {
                                if let Some(pt) = usage.get("prompt_tokens").and_then(|v| v.as_u64()) {
                                    turn_prompt_tokens = pt;
                                }
                                if let Some(ct) = usage.get("completion_tokens").and_then(|v| v.as_u64()) {
                                    turn_completion_tokens = ct;
                                }
                            }

                            if let Some(choices) = parsed.get("choices").and_then(|c| c.as_array()) {
                                if let Some(choice) = choices.first() {
                                    if let Some(fr) = choice.get("finish_reason").and_then(|v| v.as_str()) {
                                        finish_reason = fr.to_string();
                                    }

                                    if let Some(delta) = choice.get("delta") {
                                        let mut reasoning_piece: Option<String> = delta
                                            .get("reasoning")
                                            .or_else(|| delta.get("reasoning_content"))
                                            .and_then(|r| r.as_str())
                                            .map(|s| s.to_string());
                                        if reasoning_piece.is_none() {
                                            if let Some(details) = delta.get("reasoning_details").and_then(|d| d.as_array()) {
                                                let joined: String = details
                                                    .iter()
                                                    .filter_map(|item| item.get("text").or_else(|| item.get("summary")).and_then(|t| t.as_str()))
                                                    .collect::<Vec<_>>()
                                                    .join("");
                                                if !joined.is_empty() {
                                                    reasoning_piece = Some(joined);
                                                }
                                            }
                                        }
                                        if let Some(reasoning) = reasoning_piece {
                                            if !reasoning.is_empty() {
                                                let _ = app.emit_to(label, "agent_thinking", reasoning);
                                            }
                                        }

                                        if let Some(content) = delta.get("content").and_then(|c| c.as_str()) {
                                            assistant_content.push_str(content);
                                            let _ = app.emit_to(label, "agent_stream", content);
                                        }

                                        if let Some(tcs) = delta.get("tool_calls").and_then(|t| t.as_array()) {
                                            for tc in tcs {
                                                let index = tc.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                                                let entry = tool_calls_map.entry(index).or_insert_with(|| {
                                                    (String::new(), String::new(), String::new())
                                                });

                                                if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                                                    if !id.is_empty() {
                                                        entry.0 = id.to_string();
                                                    }
                                                }
                                                if let Some(func) = tc.get("function") {
                                                    if let Some(name) = func.get("name").and_then(|v| v.as_str()) {
                                                        if !name.is_empty() {
                                                            let is_new = entry.1.is_empty();
                                                            entry.1.push_str(name);
                                                            if is_new {
                                                                // INSTANT FEEDBACK: Emit tool name once when first seen
                                                                let _ = app.emit_to(label, "agent_tool_start", json!({
                                                                    "name": entry.1,
                                                                    "index": index
                                                                }));
                                                            }
                                                        }
                                                    }
                                                    if let Some(args) = func.get("arguments").and_then(|v| v.as_str()) {
                                                        entry.2.push_str(args);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    return Err(format!("Stream read error: {}", e));
                }
            }
        }

        // Emit usage for this turn and anchor real prompt_tokens for next-turn compaction
        if turn_prompt_tokens > 0 {
            last_prompt_tokens = turn_prompt_tokens as usize;
            est_at_last_prompt = pre_send_est;
        }
        if turn_prompt_tokens > 0 || turn_completion_tokens > 0 {
            let estimated_ctx = estimate_conversation_tokens(&conversation) as u64;
            let _ = app.emit_to(label, "agent_usage", json!({
                "prompt_tokens": turn_prompt_tokens,
                "completion_tokens": turn_completion_tokens,
                "estimated_context": estimated_ctx,
            }));
        }

        // If the model returned nothing at all (empty content, no tool calls) —
        // most likely a vision-incapable model silently ignored the image.
        if assistant_content.is_empty() && tool_calls_map.is_empty() {
            let hint = if has_vision_turn {
                "⚠️ The model returned an empty response. This usually means it doesn't support vision/images. Try switching to **GPT-4o**, **Claude 3.5 Sonnet**, or **Gemini 1.5 Pro** which support image input."
            } else {
                "⚠️ The model returned an empty response. Try rephrasing your message or switching models."
            };
            let _ = app.emit_to(label, "agent_stream", hint);
            let _ = app.emit_to(label, "agent_stream", "[DONE]");
            return Ok(());
        }

        // If no tool calls, check if the model narrated tool usage without calling tools.
        // Note: Do NOT gate on `finish_reason == "tool_calls"` — several OpenRouter/Gemini/Ollama
        // providers emit valid tool_calls alongside `finish_reason: "stop"`.
        let _ = &finish_reason;
        if tool_calls_map.is_empty() {
            let narrating = assistant_content.contains("Let me read")
                || assistant_content.contains("Let me edit")
                || assistant_content.contains("Let me search")
                || assistant_content.contains("Let me write")
                || assistant_content.contains("Let me run")
                || assistant_content.contains("Let me find")
                || assistant_content.contains("I'll read")
                || assistant_content.contains("I'll edit")
                || assistant_content.contains("I'll search");

            if narrating && _turn < max_turns - 1 {
                conversation.push(json!({
                    "role": "assistant",
                    "content": &assistant_content,
                }));
                conversation.push(json!({
                    "role": "system",
                    "content": "You described using tools but did not actually call them. \
                        Do not narrate — call the tool functions directly.",
                }));
                continue;
            }

            let _ = app.emit_to(label, "agent_stream", "[DONE]");
            return Ok(());
        }

        // Add assistant message with tool calls to conversation
        let mut sorted_tool_calls: Vec<(usize, (String, String, String))> =
            tool_calls_map.into_iter().collect();
        sorted_tool_calls.sort_by_key(|(idx, _)| *idx);

        let tc_json: Vec<serde_json::Value> = sorted_tool_calls
            .iter()
            .map(|(_, (id, name, args))| {
                json!({
                    "id": id,
                    "type": "function",
                    "function": {
                        "name": name,
                        "arguments": args,
                    }
                })
            })
            .collect();

        let mut assistant_msg = json!({
            "role": "assistant",
            "tool_calls": tc_json,
        });
        if !assistant_content.is_empty() {
            assistant_msg["content"] = json!(assistant_content);
        }
        conversation.push(assistant_msg);

        // ── Parallel read-only tool execution ────────────────────────────────
        // Read-only tools (read_file, search, list_files, find_file) are safe to
        // run concurrently — they never mutate files or state. When the LLM emits
        // a batch of such calls we run them in parallel then collect results in
        // original order. Write/run tools still execute sequentially to avoid
        // race conditions and to preserve the cancel/approval flow.
        const READONLY_TOOLS: &[&str] = &["read_file", "search", "list_files", "find_file", "find_symbol", "todo_read"];

        // Pre-parse and validate all args first so we can handle errors uniformly.
        // Produces Vec<(idx, id, name, args_str, parsed_args_or_err)>
        struct PreparedCall {
            id: String,
            name: String,
            args_str: String,
            args: Result<serde_json::Value, String>,
        }

        let mut prepared: Vec<PreparedCall> = Vec::new();
        for (_, (id, name, args_str)) in &sorted_tool_calls {
            let args = match serde_json::from_str::<serde_json::Value>(args_str) {
                Ok(v) => Ok(v),
                Err(_) => {
                    let repaired = repair_json(args_str);
                    match serde_json::from_str::<serde_json::Value>(&repaired) {
                        Ok(v) => {
                            log::info!("Repaired malformed JSON for tool '{}'", name);
                            Ok(v)
                        }
                        Err(e) => Err(format!(
                            "Failed to parse tool arguments for '{}': {}",
                            name, e
                        )),
                    }
                }
            };
            prepared.push(PreparedCall {
                id: id.clone(),
                name: name.clone(),
                args_str: args_str.clone(),
                args,
            });
        }

        // Partition into read-only batches (can run in parallel) and the rest
        // (must run sequentially, preserving original ordering).
        // We collect all readonly calls that don't have parse errors, emit their
        // tool_call events, run them concurrently, then emit results.
        // Sequential calls are processed in their original position so ordering
        // relative to each other is maintained.
        //
        // Strategy: find a contiguous run of readonly tools at the front, run
        // them in parallel, then fall through to sequential for the rest.
        // This is safe because LLMs almost always put reads first, then writes.
        let readonly_count = prepared.iter().take_while(|c| {
            c.args.as_ref().map(|a| validate_tool_args(&c.name, a).is_ok()).unwrap_or(false)
                && READONLY_TOOLS.contains(&c.name.as_str())
                && c.name != "submit"
        }).count();

        // Run the leading read-only batch in parallel
        if readonly_count > 1 {
            let _ = app.emit_to(label, "agent_status", "Reading files...");
            let batch = &prepared[..readonly_count];

            // Emit all tool_call events upfront so UI shows them as running
            for call in batch {
                let _ = app.emit_to(
                    label,
                    "agent_tool_call",
                    json!({ "id": call.id, "name": call.name, "arguments": call.args_str }),
                );
            }

            // Execute in parallel
            let workspace_clone = workspace_dir.clone();
            let session_id_owned = session_id.to_string();
            let mode_for_batch = mode;
            let results: Vec<String> = futures::future::join_all(batch.iter().map(|call| {
                let args = call.args.as_ref().unwrap().clone();
                let name = call.name.clone();
                let ws = workspace_clone.clone();
                let sid = session_id_owned.clone();
                async move { execute_tool(&name, &args, &ws, Some(sid.as_str()), mode_for_batch).await }
            }))
            .await;

            // Collect results, emit, and push to conversation (spill oversized outputs to disk)
            for (call, result) in batch.iter().zip(results.into_iter()) {
                let _ = app.emit_to(
                    label,
                    "agent_tool_result",
                    json!({ "tool_call_id": call.id, "result": &result }),
                );
                let context_result = cap_or_spill_tool_result(&workspace_dir, &call.id, &result);
                conversation.push(json!({
                    "role": "tool",
                    "tool_call_id": call.id,
                    "content": context_result,
                }));
            }
        }

        // Execute remaining calls sequentially (also handles readonly_count == 1)
        let sequential_start = if readonly_count > 1 { readonly_count } else { 0 };
        for call in &prepared[sequential_start..] {
            // Check cancellation before each tool execution
            if cancel_rx.try_recv().is_ok() {
                let _ = app.emit_to(label, "agent_stream", "\n*[Stopped by user]*\n");
                let _ = app.emit_to(label, "agent_stream", "[DONE]");
                return Ok(());
            }

            let args = match &call.args {
                Ok(v) => v.clone(),
                Err(e) => {
                    let result = tool_error("INVALID_TOOL_ARGUMENTS", e.clone(), true);
                    let _ = app.emit_to(
                        label,
                        "agent_tool_call",
                        json!({ "id": call.id, "name": call.name, "arguments": call.args_str }),
                    );
                    let _ = app.emit_to(
                        label,
                        "agent_tool_result",
                        json!({ "tool_call_id": call.id, "result": &result }),
                    );
                    conversation.push(json!({
                        "role": "tool",
                        "tool_call_id": call.id,
                        "content": result,
                    }));
                    continue;
                }
            };

            if let Err(e) = validate_tool_args(&call.name, &args) {
                let result = tool_error("INVALID_TOOL_ARGUMENTS", e, true);
                let _ = app.emit_to(
                    label,
                    "agent_tool_call",
                    json!({ "id": call.id, "name": call.name, "arguments": call.args_str }),
                );
                let _ = app.emit_to(
                    label,
                    "agent_tool_result",
                    json!({ "tool_call_id": call.id, "result": &result }),
                );
                conversation.push(json!({
                    "role": "tool",
                    "tool_call_id": call.id,
                    "content": result,
                }));
                continue;
            }

            // Handle submit specially — emit the summary as a final assistant
            // message rather than a tool call card, then finish the session.
            if call.name == "submit" {
                let summary = args
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Task complete.");
                let _ = app.emit_to(label, "agent_stream", summary);
                let _ = app.emit_to(label, "agent_stream", "[DONE]");
                return Ok(());
            }

            let tool_status = match call.name.as_str() {
                "read_file" => "Reading file...",
                "write_file" => "Writing file...",
                "edit_file" => "Editing file...",
                "list_files" => "Exploring files...",
                "search" => "Searching codebase...",
                "find_file" => "Finding file...",
                "find_symbol" => "Looking up symbol...",
                "todo_write" => "Updating task list...",
                "todo_read" => "Reading task list...",
                "delegate_explore" => "Subagent exploring codebase...",
                "run_command" => "Running command...",
                _ => "Working...",
            };
            let _ = app.emit_to(label, "agent_status", tool_status);

            // Emit tool_call event to frontend
            let _ = app.emit_to(
                label,
                "agent_tool_call",
                json!({ "id": call.id, "name": call.name, "arguments": call.args_str }),
            );

            // Execute delegate_explore (isolated read-only subagent) or run_command (with smart approval) or standard tool
            let result = if call.name == "delegate_explore" {
                let question = args.get("question").and_then(|v| v.as_str()).unwrap_or("");
                let focus_dir = args.get("focus_dir").and_then(|v| v.as_str());
                run_explore_subagent(
                    question,
                    focus_dir,
                    &workspace_dir,
                    &client,
                    &url,
                    key.as_deref(),
                    &provider,
                    &model,
                    &app,
                    label,
                )
                .await
            } else if call.name == "run_command" {
                let command_preview = args.get("command").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let auto_approved = is_command_auto_approved(session_id, &command_preview);

                let decision = if auto_approved {
                    CommandApproval { approved: true, always_allow: false }
                } else {
                    let (approval_tx, approval_rx) = tokio::sync::oneshot::channel::<CommandApproval>();
                    {
                        let mut approvals = COMMAND_APPROVALS.lock().unwrap_or_else(|e| e.into_inner());
                        approvals.insert(session_id.to_string(), approval_tx);
                    }

                    let _ = app.emit_to(label, "agent_command_approval", json!({
                        "session_id": session_id,
                        "command": command_preview,
                        "prefix": command_prefix(&command_preview),
                        "tool_call_id": call.id,
                    }));

                    // Wait for approval or cancel
                    tokio::select! {
                        res = approval_rx => res.unwrap_or(CommandApproval { approved: false, always_allow: false }),
                        _ = async {
                            loop {
                                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                                if cancel_rx.try_recv().is_ok() { break; }
                            }
                        } => {
                            let _ = app.emit_to(label, "agent_stream", "\n*[Stopped by user]*\n");
                            let _ = app.emit_to(label, "agent_stream", "[DONE]");
                            return Ok(());
                        }
                    }
                };

                if decision.approved && decision.always_allow {
                    remember_approved_command(session_id, &command_preview);
                }

                if !decision.approved {
                    "Command blocked by user.".to_string()
                } else {
                    // Execute with cancel-race + live stdout/stderr streaming
                    tokio::select! {
                        res = execute_run_command_live(&app, label, &call.id, &args, &workspace_dir, mode) => res,
                        _ = async {
                            loop {
                                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                                if cancel_rx.try_recv().is_ok() { break; }
                            }
                        } => {
                            let _ = app.emit_to(label, "agent_stream", "\n*[Stopped by user]*\n");
                            let _ = app.emit_to(label, "agent_stream", "[DONE]");
                            return Ok(());
                        }
                    }
                }
            } else {
                execute_tool(&call.name, &args, &workspace_dir, Some(session_id), mode).await
            };

            // Notify frontend of file changes so open tabs, git status, and file tree update
            // without relying solely on the OS file watcher (which can be delayed on macOS).
            if matches!(call.name.as_str(), "write_file" | "edit_file") {
                if let Some(path_str) = args.get("path").and_then(|v| v.as_str()) {
                    let full_path = std::path::Path::new(&workspace_dir).join(path_str);
                    let abs_path = full_path.to_string_lossy().to_string();
                    let _ = app.emit_to(label, "file-changed", json!({ "path": abs_path, "kind": "modify" }));
                }
            }

            // Emit full result to frontend (UI can scroll)
            let _ = app.emit_to(
                label,
                "agent_tool_result",
                json!({ "tool_call_id": call.id, "result": &result }),
            );

            // Spill oversized outputs to `.clif/tool-output/` so nothing is silently lost
            let context_result = cap_or_spill_tool_result(&workspace_dir, &call.id, &result);

            conversation.push(json!({
                "role": "tool",
                "tool_call_id": call.id,
                "content": context_result,
            }));

            // Doom-loop detection: nudge the model if repeating identical or A-B-A-B calls
            if let Some(loop_warning) = doom_tracker.record_and_check(&call.name, &call.args_str) {
                conversation.push(json!({
                    "role": "system",
                    "content": format!("[Loop guard] {}", loop_warning),
                }));
            }
        }
    }

    // Safety limit reached (should rarely happen with compaction)
    let _ = app.emit_to(label, "agent_stream", "\n\n*Paused — send a message to continue.*");
    let _ = app.emit_to(label, "agent_stream", "[DONE]");

    Ok(())
}

#[tauri::command]
pub async fn agent_stop(session_id: String) -> Result<(), String> {
    let cancel_tx = {
        let mut sessions = AGENT_SESSIONS
            .lock()
            .map_err(|e| format!("Failed to lock sessions: {}", e))?;
        sessions.remove(&session_id)
    };

    match cancel_tx {
        Some(tx) => {
            let _ = tx.send(());
            // Drop only the per-session indirection. Conversation-scoped
            // state stays alive so the next user message in the same tab
            // still has its read-set + todo list intact.
            if let Ok(mut map) = SESSION_TO_CONV.lock() {
                map.remove(&session_id);
            }
            Ok(())
        }
        None => Err(format!("Session not found: {}", session_id)),
    }
}

/// Check if a project has been initialized (has .clif/CLIF.md)
#[tauri::command]
pub async fn clif_project_initialized(workspace_dir: String) -> bool {
    std::path::Path::new(&workspace_dir).join(".clif").join("CLIF.md").exists()
}

/// Read CLIF.md content if it exists
#[tauri::command]
pub async fn clif_read_context(workspace_dir: String) -> Option<String> {
    let path = std::path::Path::new(&workspace_dir).join(".clif").join("CLIF.md");
    std::fs::read_to_string(path).ok()
}

/// Initialize project context — runs a focused agent pass to analyze the codebase
/// and write .clif/CLIF.md with architecture, stack, conventions, and key files.
#[tauri::command]
pub async fn clif_init_project(
    window: tauri::Window,
    workspace_dir: String,
    model: String,
    api_key: Option<String>,
    provider: String,
) -> Result<(), String> {
    let app = window.app_handle().clone();
    let label = window.label().to_string();
    let url = get_provider_url(&provider);
    let key = api_key.or_else(|| load_api_key(&provider));

    let clif_dir = std::path::Path::new(&workspace_dir).join(".clif");
    let _ = std::fs::create_dir_all(&clif_dir);

    let system_prompt = format!(
        "You are a senior engineer performing a codebase analysis for ClifPad. \
         Your ONLY job is to analyze the project at '{}' and write a concise, useful \
         CLIF.md file that will help an AI coding agent understand this project quickly.\n\n\
         Use list_files to explore the structure, read key files (README, package.json, Cargo.toml, \
         pyproject.toml, go.mod, main entry points, config files), and search for patterns.\n\n\
         Then write .clif/CLIF.md with exactly these sections:\n\
         # Project Overview\n(1-2 sentences: what this project does)\n\n\
         # Tech Stack\n(bullet list: languages, frameworks, key dependencies with versions)\n\n\
         # Architecture\n(bullet list: key directories and what they do)\n\n\
         # Key Files\n(bullet list: most important files to know about)\n\n\
         # Build & Run\n(exact commands to install, dev, build, test)\n\n\
         # Conventions\n(coding style, naming conventions, patterns used)\n\n\
         # Important Notes\n(gotchas, environment requirements, things not to break)\n\n\
         Be concise — target 300-500 words total. Focus on what an AI agent needs to \
         understand before making changes. When done, call submit with a summary.",
        workspace_dir
    );

    let messages = vec![
        json!({ "role": "system", "content": system_prompt }),
        json!({ "role": "user", "content": "Analyze this project and write .clif/CLIF.md now." }),
    ];

    let raw_tools = tool_definitions();
    let tools = if provider == "openai" { raw_tools } else { strip_openai_fields(raw_tools) };
    let client = reqwest::Client::new();
    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    let session_id = uuid::Uuid::new_v4().to_string();

    {
        let mut sessions = AGENT_SESSIONS.lock().map_err(|e| e.to_string())?;
        sessions.insert(session_id.clone(), cancel_tx);
    }

    let _ = app.emit_to(&label, "clif_init_progress", json!({
        "step": 0, "total": 15, "message": "Starting codebase analysis..."
    }));

    let mut conversation = messages;
    let max_turns = 15;
    let mut step = 0usize;
    let start_time = std::time::Instant::now();

    for _turn in 0..max_turns {
        if cancel_rx.try_recv().is_ok() {
            let _ = app.emit_to(&label, "clif_init_done", json!({ "success": false, "message": "Cancelled" }));
            return Ok(());
        }

        let body = json!({
            "model": model,
            "messages": conversation,
            "tools": tools,
            "stream": false,
        });

        let mut req = client.post(&url).header("Content-Type", "application/json");
        if let Some(ref k) = key {
            req = req.header("Authorization", format!("Bearer {}", k));
        }
        if provider == "openrouter" {
            req = req.header("HTTP-Referer", "https://clif.dev").header("X-Title", "ClifPad");
        }

        let resp = req.json(&body).send().await.map_err(|e| format!("Request failed: {}", e))?;
        if !resp.status().is_success() {
            let err = resp.text().await.unwrap_or_default();
            return Err(format!("API error: {}", err));
        }

        let resp_json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        let finish_reason = resp_json.pointer("/choices/0/finish_reason").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let content = resp_json.pointer("/choices/0/message/content").and_then(|v| v.as_str()).unwrap_or("").to_string();

        let tool_calls_raw = resp_json.pointer("/choices/0/message/tool_calls").and_then(|v| v.as_array()).cloned().unwrap_or_default();

        let assistant_msg = if tool_calls_raw.is_empty() {
            json!({ "role": "assistant", "content": content })
        } else {
            json!({ "role": "assistant", "content": serde_json::Value::Null, "tool_calls": tool_calls_raw })
        };
        conversation.push(assistant_msg);

        if tool_calls_raw.is_empty() || finish_reason != "tool_calls" {
            break;
        }

        for tc in &tool_calls_raw {
            let id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let name = tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let args_str = tc.pointer("/function/arguments").and_then(|v| v.as_str()).unwrap_or("{}").to_string();
            let args: serde_json::Value = match serde_json::from_str(&args_str) {
                Ok(v) => v,
                Err(e) => {
                    let result = tool_error(
                        "INVALID_TOOL_ARGUMENTS",
                        format!("Failed to parse tool arguments for '{}': {}", name, e),
                        true,
                    );
                    conversation.push(json!({ "role": "tool", "tool_call_id": id, "content": result }));
                    continue;
                }
            };

            if let Err(e) = validate_tool_args(&name, &args) {
                let result = tool_error("INVALID_TOOL_ARGUMENTS", e, true);
                conversation.push(json!({ "role": "tool", "tool_call_id": id, "content": result }));
                continue;
            }

            step += 1;
            let elapsed = start_time.elapsed().as_secs();
            // Human-readable label for each tool
            let friendly = match name.as_str() {
                "list_files" => {
                    let path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
                    format!("Exploring {}", path)
                }
                "read_file" => {
                    let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("a file");
                    let name_only = std::path::Path::new(path).file_name()
                        .and_then(|n| n.to_str()).unwrap_or(path);
                    format!("Reading {}", name_only)
                }
                "search" => {
                    let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("...");
                    format!("Searching for \"{}\"", q)
                }
                "write_file" => "Writing .clif/CLIF.md".to_string(),
                "run_command" => {
                    let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("...");
                    format!("Running: {}", truncate_utf8_head(cmd, 40))
                }
                "submit" => "Finalizing context file...".to_string(),
                _ => format!("{}...", name),
            };

            let _ = app.emit_to(&label, "clif_init_progress", json!({
                "step": step,
                "total": max_turns,
                "message": friendly,
                "elapsed_secs": elapsed,
            }));

            if name == "submit" {
                let summary = args.get("summary").and_then(|v| v.as_str()).unwrap_or("Project analyzed");
                let clif_path = clif_dir.join("CLIF.md");
                let exists = clif_path.exists();
                let _ = app.emit_to(&label, "clif_init_done", json!({
                    "success": exists,
                    "message": summary,
                    "path": clif_path.to_string_lossy(),
                    "elapsed_secs": start_time.elapsed().as_secs(),
                }));
                let mut sessions = AGENT_SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
                sessions.remove(&session_id);
                return Ok(());
            }

            let result = execute_tool(&name, &args, &workspace_dir, None, AgentMode::Agent).await;
            conversation.push(json!({ "role": "tool", "tool_call_id": id, "content": result }));
        }
    }

    let clif_path = clif_dir.join("CLIF.md");
    let _ = app.emit_to(&label, "clif_init_done", json!({
        "success": clif_path.exists(),
        "message": "Analysis complete",
        "path": clif_path.to_string_lossy(),
    }));
    let mut sessions = AGENT_SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions.remove(&session_id);
    Ok(())
}

/// Attempt to repair common JSON malformations from LLM output.
/// This handles issues like unescaped newlines, trailing commas, and missing brackets.
fn repair_json(input: &str) -> String {
    let mut s = input.to_string();
    
    // Fix unescaped newlines inside string values
    // This is a simple heuristic - replace actual newlines with \n escape sequence
    // but only inside quoted strings (simplified approach)
    s = s.replace("\\\n", "\\n");
    s = s.replace("\\\r", "\\r");
    s = s.replace("\\\t", "\\t");
    
    // Fix trailing commas before closing brackets
    s = s.replace(",]", "]");
    s = s.replace(",}", "}");
    
    // Fix missing closing quotes (odd number of quotes)
    let open_quotes = s.matches('"').count();
    if open_quotes % 2 != 0 {
        s.push('"');
    }
    
    // Fix missing closing braces
    let open_braces = s.matches('{').count();
    let close_braces = s.matches('}').count();
    for _ in 0..open_braces.saturating_sub(close_braces) {
        s.push('}');
    }
    
    // Fix missing closing brackets
    let open_brackets = s.matches('[').count();
    let close_brackets = s.matches(']').count();
    for _ in 0..open_brackets.saturating_sub(close_brackets) {
        s.push(']');
    }
    
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a synthetic conversation with one early text turn followed by
    /// many assistant→tool pairs near the end, sized so tier 3 must run.
    fn synthetic_conversation_with_tool_tail() -> Vec<serde_json::Value> {
        let mut conv: Vec<serde_json::Value> = vec![
            json!({ "role": "system", "content": "system prompt" }),
            json!({ "role": "user", "content": "early task" }),
            json!({ "role": "assistant", "content": "ok working on it" }),
        ];
        // Push enough text turns to bloat the conversation past tier 3's
        // KEEP_RECENT cutoff but small enough that the test runs fast.
        for i in 0..20 {
            conv.push(json!({
                "role": "user",
                "content": format!("turn {} please continue", i),
            }));
            conv.push(json!({
                "role": "assistant",
                "content": "x".repeat(2000),
            }));
        }
        // Now append the dangerous tail: assistant-with-tool_calls followed
        // by two tool results. The whole pair must stay together after
        // compaction.
        conv.push(json!({
            "role": "assistant",
            "content": serde_json::Value::Null,
            "tool_calls": [
                { "id": "tc1", "type": "function", "function": { "name": "read_file", "arguments": "{}" } },
                { "id": "tc2", "type": "function", "function": { "name": "read_file", "arguments": "{}" } }
            ]
        }));
        conv.push(json!({ "role": "tool", "tool_call_id": "tc1", "content": "result one" }));
        conv.push(json!({ "role": "tool", "tool_call_id": "tc2", "content": "result two" }));
        conv.push(json!({ "role": "assistant", "content": "all done" }));
        conv
    }

    #[test]
    fn compact_does_not_orphan_tool_messages() {
        let mut conv = synthetic_conversation_with_tool_tail();
        compact_conversation(&mut conv, 1_000); // tiny target forces full tier 3

        // Walk the result: every `role: "tool"` message must be preceded
        // (anywhere earlier in the kept conversation) by an assistant
        // message whose `tool_calls` array contains the matching id.
        let mut declared: std::collections::HashSet<String> = std::collections::HashSet::new();
        for msg in &conv {
            let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("");
            if role == "assistant" {
                if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                    for tc in tcs {
                        if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                            declared.insert(id.to_string());
                        }
                    }
                }
            } else if role == "tool" {
                let tcid = msg
                    .get("tool_call_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                assert!(
                    declared.contains(tcid),
                    "tool message tc_id={} has no preceding assistant.tool_calls in compacted conversation",
                    tcid
                );
            }
        }
    }

    #[test]
    fn compact_preserves_system_prompt_at_index_zero() {
        let mut conv = synthetic_conversation_with_tool_tail();
        compact_conversation(&mut conv, 1_000);
        assert_eq!(
            conv[0]
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            "system",
            "compaction must keep the system prompt as the first message"
        );
        // No mid-thread role: "system" messages after index 0
        for (i, msg) in conv.iter().enumerate().skip(1) {
            assert_ne!(
                msg.get("role").and_then(|v| v.as_str()).unwrap_or(""),
                "system",
                "mid-thread system message at index {} breaks strict chat templates and prefix caches",
                i
            );
        }
    }

    #[test]
    fn model_context_budget_matches_architectures() {
        assert_eq!(model_context_budget("mako/mako-1-flash"), (140_000, 28_000));
        assert_eq!(model_context_budget("anthropic/claude-sonnet-5.5"), (150_000, 30_000));
        assert_eq!(model_context_budget("google/gemini-4-neon"), (200_000, 32_000));
        assert_eq!(model_context_budget("deepseek/deepseek-v4.1-flash"), (100_000, 22_000));
        assert_eq!(model_context_budget("local-custom-model"), (96_000, 20_000));
    }

    #[test]
    fn rolling_cache_breakpoint_tags_latest_user_without_touching_tools() {
        let mut conv = vec![
            json!({ "role": "system", "content": "sys" }),
            json!({ "role": "user", "content": "first ask" }),
            json!({ "role": "assistant", "content": "working", "tool_calls": [{ "id": "t1", "type": "function", "function": { "name": "read_file", "arguments": "{}" } }] }),
            json!({ "role": "tool", "tool_call_id": "t1", "content": "file body" }),
        ];
        attach_rolling_cache_breakpoint(&mut conv);
        // Tool message remains plain string
        assert!(conv[3].get("content").and_then(|v| v.as_str()).is_some());
        // User message got ephemeral cache_control
        assert_eq!(
            conv[1].pointer("/content/0/cache_control/type").and_then(|v| v.as_str()),
            Some("ephemeral")
        );
    }

    #[test]
    fn conv_for_session_falls_back_to_session_id() {
        // Unmapped session id should round-trip as itself for back-compat.
        let unique = format!("test-session-{}", uuid::Uuid::new_v4());
        assert_eq!(conv_for_session(&unique), unique);
    }

    #[test]
    fn conv_for_session_resolves_mapped_id() {
        let sid = format!("sess-{}", uuid::Uuid::new_v4());
        let cid = format!("conv-{}", uuid::Uuid::new_v4());
        SESSION_TO_CONV
            .lock()
            .unwrap()
            .insert(sid.clone(), cid.clone());
        assert_eq!(conv_for_session(&sid), cid);
        SESSION_TO_CONV.lock().unwrap().remove(&sid);
    }

    #[test]
    fn scoped_conversation_id_prefixes_window_label() {
        // Two windows passing the same tab id must produce distinct keys.
        assert_eq!(
            scoped_conversation_id("main", Some("default")),
            "main::default"
        );
        assert_eq!(
            scoped_conversation_id("review", Some("default")),
            "review::default"
        );
        assert_ne!(
            scoped_conversation_id("main", Some("default")),
            scoped_conversation_id("review", Some("default"))
        );
    }

    #[test]
    fn scoped_conversation_id_normalizes_missing_and_empty_tab() {
        // Missing or whitespace-only tab id collapses to "default" so legacy
        // callers (and pre-fix #2 frontends) end up on the same per-window
        // bucket as new callers passing the literal "default".
        assert_eq!(scoped_conversation_id("main", None), "main::default");
        assert_eq!(scoped_conversation_id("main", Some("")), "main::default");
        assert_eq!(scoped_conversation_id("main", Some("   ")), "main::default");
        assert_eq!(
            scoped_conversation_id("main", Some("pr-123")),
            "main::pr-123"
        );
    }

    #[test]
    fn evict_one_if_full_is_a_noop_below_cap() {
        // Below the cap nothing should be removed regardless of which key
        // is being inserted next.
        let mut map: HashMap<String, u32> = HashMap::new();
        for i in 0..10 {
            map.insert(format!("k{}", i), i);
        }
        let before = map.len();
        evict_one_if_full(&mut map, "k_new");
        assert_eq!(map.len(), before);
    }

    #[test]
    fn evict_one_if_full_drops_some_other_entry_at_cap() {
        // At the cap, inserting a new key requires evicting one existing
        // entry — and never the key we're about to insert.
        let mut map: HashMap<String, u32> = HashMap::new();
        for i in 0..MAX_TRACKED_CONVERSATIONS {
            map.insert(format!("k{}", i), i as u32);
        }
        let keep = "incoming-key".to_string();
        evict_one_if_full(&mut map, &keep);
        assert_eq!(map.len(), MAX_TRACKED_CONVERSATIONS - 1);
        assert!(!map.contains_key(&keep), "must not evict the incoming key");
    }

    #[test]
    fn truncate_utf8_handles_multibyte_boundaries_safely() {
        let s = "hello 🚀 world 日本語 test";
        // Cut right in the middle of the 4-byte emoji and 3-byte kanji
        for max_bytes in 0..=s.len() + 5 {
            let head = truncate_utf8_head(s, max_bytes);
            assert!(head.len() <= max_bytes);
            assert!(s.starts_with(head));

            let tail = truncate_utf8_tail(s, max_bytes);
            assert!(tail.len() <= max_bytes);
            assert!(s.ends_with(tail));
        }
    }

    #[test]
    fn doom_loop_tracker_detects_repeats_and_oscillation() {
        let mut tracker = DoomLoopTracker::new();
        assert!(tracker.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_none());
        assert!(tracker.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_none());
        // 3rd identical call triggers loop guard
        assert!(tracker.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_some());

        let mut osc = DoomLoopTracker::new();
        assert!(osc.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_none());
        assert!(osc.record_and_check("edit_file", r#"{"path":"a.rs"}"#).is_none());
        assert!(osc.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_none());
        // A-B-A-B triggers loop guard
        assert!(osc.record_and_check("edit_file", r#"{"path":"a.rs"}"#).is_some());
    }

    #[test]
    fn filter_tools_for_mode_strips_mutating_tools_in_ask_and_plan() {
        let all = tool_definitions();
        let ask_tools = filter_tools_for_mode(all.clone(), AgentMode::Ask);
        let plan_tools = filter_tools_for_mode(all.clone(), AgentMode::Plan);
        let agent_tools = filter_tools_for_mode(all, AgentMode::Agent);

        let names = |v: &[serde_json::Value]| -> Vec<String> {
            v.iter()
                .filter_map(|t| t["function"]["name"].as_str().map(|s| s.to_string()))
                .collect()
        };

        for restricted in [names(&ask_tools), names(&plan_tools)] {
            assert!(!restricted.contains(&"write_file".to_string()));
            assert!(!restricted.contains(&"edit_file".to_string()));
            assert!(!restricted.contains(&"run_command".to_string()));
            assert!(restricted.contains(&"read_file".to_string()));
            assert!(restricted.contains(&"delegate_explore".to_string()));
        }
        assert!(names(&agent_tools).contains(&"write_file".to_string()));
        assert!(names(&agent_tools).contains(&"run_command".to_string()));
    }

    #[test]
    fn is_safe_readonly_command_allows_readonly_and_blocks_mutations() {
        assert!(is_safe_readonly_command("git status"));
        assert!(is_safe_readonly_command("git diff --stat"));
        assert!(is_safe_readonly_command("ls -la src"));
        assert!(is_safe_readonly_command("rg foo src"));
        assert!(is_safe_readonly_command("cargo check"));

        // Chaining, redirection, subshells, and mutating commands must be blocked
        assert!(!is_safe_readonly_command("git status && rm -rf /"));
        assert!(!is_safe_readonly_command("ls > out.txt"));
        assert!(!is_safe_readonly_command("git push origin main"));
        assert!(!is_safe_readonly_command("rm -rf build"));
        assert!(!is_safe_readonly_command("echo $(whoami)"));
    }

    #[test]
    fn leading_system_count_and_epoch_compaction_preserves_tool_findings() {
        let mut conv = vec![
            json!({"role": "system", "content": "main system"}),
            json!({"role": "system", "content": "runtime context"}),
            json!({"role": "user", "content": "check 2025 totals"}),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"totals.txt\"}"}}]}),
            json!({"role": "tool", "tool_call_id": "c1", "content": format!("VERIFIED_TOTAL_95413 {}", "x".repeat(5000))}),
            json!({"role": "assistant", "content": "noted first file"}),
            json!({"role": "user", "content": "now check second file"}),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c2", "type": "function", "function": {"name": "read_file", "arguments": "{}"}}]}),
            json!({"role": "tool", "tool_call_id": "c2", "content": "y".repeat(5000)}),
            json!({"role": "assistant", "content": "done"}),
        ];
        assert_eq!(leading_system_count(&conv), 2);
        compact_conversation(&mut conv, 2_000);
        // Leading system prompts stay untouched at indices 0..2
        assert_eq!(leading_system_count(&conv), 2);
        // Compacted summary is injected as role: "user" with <context_summary> and preserves tool finding
        assert_eq!(conv[2]["role"].as_str(), Some("user"));
        let summary = conv[2]["content"].as_str().unwrap_or("");
        assert!(summary.contains("<context_summary"));
        assert!(summary.contains("VERIFIED_TOTAL_95413"));
    }

    #[test]
    fn canonicalize_for_write_allows_new_nested_dirs_and_blocks_escape() {
        let tmp = std::env::temp_dir().join(format!("clif_canon_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let ws = tmp.to_string_lossy().to_string();

        // New nested file inside workspace should succeed
        let ok_res = ensure_path_in_workspace("new_dir/sub/file.txt", &ws, true);
        assert!(ok_res.is_ok(), "expected nested new path to succeed: {:?}", ok_res);

        // Traversal outside workspace must fail
        let bad_res = ensure_path_in_workspace("../../outside_clif_test.txt", &ws, true);
        assert!(bad_res.is_err(), "expected traversal outside workspace to fail");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
