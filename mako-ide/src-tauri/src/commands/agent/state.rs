use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(super) static AGENT_SESSIONS: std::sync::LazyLock<Arc<Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// Latest active session_id per Tauri window label so a superseded/stopped run
// never emits stale `[DONE]` or `agent_done` events over a force-pushed run.
pub(super) static ACTIVE_WINDOW_SESSION: std::sync::LazyLock<Mutex<HashMap<String, String>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

pub(super) fn set_active_window_session(label: &str, session_id: &str) {
    if let Ok(mut map) = ACTIVE_WINDOW_SESSION.lock() {
        map.insert(label.to_string(), session_id.to_string());
    }
}

pub(super) fn is_active_window_session(label: &str, session_id: &str) -> bool {
    ACTIVE_WINDOW_SESSION
        .lock()
        .ok()
        .and_then(|m| m.get(label).map(|cur| cur == session_id))
        .unwrap_or(true)
}

#[derive(Clone, Debug)]
pub(super) struct CommandApproval {
    pub(super) approved: bool,
    pub(super) always_allow: bool,
}

// Pending command approvals: session_id -> oneshot sender
pub(super) static COMMAND_APPROVALS: std::sync::LazyLock<Arc<Mutex<HashMap<String, tokio::sync::oneshot::Sender<CommandApproval>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// Per-conversation auto-approved command prefixes (e.g. "cargo", "npm", "git")
pub(super) static CONV_APPROVED_PREFIXES: std::sync::LazyLock<Arc<Mutex<HashMap<String, HashSet<String>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// Per-conversation pre-edit file snapshots for 1-click Revert:
// conversation_id -> (canonical_path -> Option<original_content>; None means file did not exist before agent created it)
pub(super) static CONV_CHECKPOINTS: std::sync::LazyLock<Arc<Mutex<HashMap<String, HashMap<PathBuf, Option<String>>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// session_id (transient, one per `agent_chat` invocation) -> conversation_id
// (stable across user turns, e.g. "default", "pr-123"). Populated when
// `agent_chat` starts and removed when the session ends. Lets the existing
// session-keyed helpers transparently resolve to the long-lived conversation.
pub(super) static SESSION_TO_CONV: std::sync::LazyLock<Arc<Mutex<HashMap<String, String>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// Files read during a conversation: conversation_id -> canonical paths.
// Lives across user turns so `edit_file` does not lose its read-before-edit
// invariant when the user sends a follow-up message.
pub(super) static CONV_READ_FILES: std::sync::LazyLock<Arc<Mutex<HashMap<String, HashSet<PathBuf>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct TodoItem {
    pub(super) id: String,
    pub(super) content: String,
    pub(super) status: String,
}

// Conversation-scoped todo lists: conversation_id -> todo items. Persists
// across user turns within the same chat tab so `todo_read` survives
// compaction and message-history replay.
pub(super) static CONV_TODOS: std::sync::LazyLock<Arc<Mutex<HashMap<String, Vec<TodoItem>>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

/// Resolve a transient session_id to its stable conversation_id. Returns the
/// conversation_id if mapped, else falls back to the session_id itself for
/// backward compatibility with any caller that hasn't been migrated yet.
pub(super) fn conv_for_session(session_id: &str) -> String {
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
pub(super) fn scoped_conversation_id(window_label: &str, conversation_id: Option<&str>) -> String {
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
pub(super) const MAX_TRACKED_CONVERSATIONS: usize = 256;

/// Make room in a conversation-keyed map without reaching for an LRU
/// crate. Picks an arbitrary entry whose key is NOT the one we're about
/// to insert and removes it. This is "good enough" eviction for state
/// that's only a soft optimization (read-tracking + todos) — losing one
/// stale entry just means that conversation gets a fresh start on its
/// next user turn, which is harmless.
pub(super) fn evict_one_if_full<V>(map: &mut HashMap<String, V>, keep: &str) {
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

pub(super) fn record_checkpoint(session_id: Option<&str>, path: &Path, existing_content: Option<String>) {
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
pub(super) fn command_prefix(cmd: &str) -> String {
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
/// without shell chaining, redirection, or subshells (delegates to `mako-core`).
pub(super) fn is_safe_readonly_command(cmd: &str) -> bool {
    mako_core::guardrails::is_safe_readonly_command(cmd)
}

/// Returns true if the user explicitly clicked "Always (<prefix>)" for this command's prefix.
pub(super) fn is_prefix_always_allowed(session_id: &str, cmd: &str) -> bool {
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

pub(super) fn remember_approved_command(session_id: &str, cmd: &str) {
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
pub(super) fn truncate_utf8_head(s: &str, max_bytes: usize) -> &str {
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
pub(super) fn truncate_utf8_tail(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut start = s.len().saturating_sub(max_bytes);
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

pub(super) fn track_file_read(session_id: Option<&str>, path: &Path) {
    let Some(sid) = session_id else { return };
    let conv = conv_for_session(sid);
    if let Ok(mut reads) = CONV_READ_FILES.lock() {
        reads
            .entry(conv)
            .or_insert_with(HashSet::new)
            .insert(path.to_path_buf());
    }
}

pub(super) fn has_read_file(session_id: Option<&str>, path: &Path) -> bool {
    let Some(sid) = session_id else { return true };
    let conv = conv_for_session(sid);
    let Ok(reads) = CONV_READ_FILES.lock() else { return false };
    reads
        .get(&conv)
        .map(|files| files.contains(path))
        .unwrap_or(false)
}

pub(super) fn is_valid_todo_status(status: &str) -> bool {
    matches!(status, "pending" | "in_progress" | "completed" | "cancelled")
}

/// Strip OpenAI-only fields that cause 400 errors on other providers

pub(super) struct DoomLoopTracker {
    recent: std::collections::VecDeque<String>,
}

impl DoomLoopTracker {
    pub(super) fn new() -> Self {
        Self {
            recent: std::collections::VecDeque::with_capacity(12),
        }
    }

    pub(super) fn record_and_check(&mut self, name: &str, args_str: &str) -> Option<String> {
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

