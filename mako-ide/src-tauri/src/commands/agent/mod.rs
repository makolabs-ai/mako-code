use serde_json::json;
use std::collections::HashSet;
use std::path::PathBuf;
use tauri::{Emitter, Manager};
use uuid::Uuid;

mod compaction;
mod llm;
mod loop_runner;
mod prompt;
mod state;
mod tools_exec;
mod tools_schema;
mod tools_util;
#[cfg(test)]
mod tests;

use llm::{get_provider_url, load_api_key};
use prompt::AgentMode;
use tools_exec::execute_tool;
use tools_schema::{strip_openai_fields, tool_definitions, validate_tool_args};
use tools_util::tool_error;
use loop_runner::run_agent_loop;
use state::*;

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

#[tauri::command]
pub async fn agent_chat(
    window: tauri::Window,
    messages: Vec<crate::commands::ai::ChatMessage>,
    model: String,
    api_key: Option<String>,
    provider: String,
    workspace_dir: String,
    context: Option<String>,
    conversation_id: Option<String>,
) -> Result<String, String> {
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

    // Mark this session as the latest active run for this window before spawning
    set_active_window_session(&label, &session_id);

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

        if is_active_window_session(&label, &sid) {
            if let Err(e) = result {
                let _ = app.emit_to(&label, "agent_error", e);
            }

            let _ = app.emit_to(&label, "agent_status", "");
            let _ = app.emit_to(&label, "agent_done", &sid);
        }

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

    Ok(session_id)
}


#[tauri::command]
pub async fn agent_stop(session_id: String) -> Result<(), String> {
    let cancel_tx = {
        let mut sessions = AGENT_SESSIONS
            .lock()
            .map_err(|e| format!("Failed to lock sessions: {}", e))?;
        sessions.remove(&session_id)
    };

    // Wake any pending command-approval wait immediately when stopping
    if let Ok(mut approvals) = COMMAND_APPROVALS.lock() {
        approvals.remove(&session_id);
    }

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

/// Check if a project has been initialized (has .mako/MAKO.md)
#[tauri::command]
pub async fn mako_project_initialized(workspace_dir: String) -> bool {
    std::path::Path::new(&workspace_dir).join(".mako").join("MAKO.md").exists() || std::path::Path::new(&workspace_dir).join(".mako").join("CLIF.md").exists()
}

/// Read CLIF.md content if it exists
#[tauri::command]
pub async fn mako_read_context(workspace_dir: String) -> Option<String> {
    let mako_path = std::path::Path::new(&workspace_dir).join(".mako").join("MAKO.md");
    let legacy_path = std::path::Path::new(&workspace_dir).join(".mako").join("CLIF.md");
    std::fs::read_to_string(mako_path).or_else(|_| std::fs::read_to_string(legacy_path)).ok()
}

/// Initialize project context — runs a focused agent pass to analyze the codebase
/// and write .mako/MAKO.md with architecture, stack, conventions, and key files.
#[tauri::command]
pub async fn mako_init_project(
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

    let clif_dir = std::path::Path::new(&workspace_dir).join(".mako");
    let _ = std::fs::create_dir_all(&clif_dir);

    let system_prompt = format!(
        "You are a senior engineer performing a codebase analysis for ClifPad. \
         Your ONLY job is to analyze the project at '{}' and write a concise, useful \
         CLIF.md file that will help an AI coding agent understand this project quickly.\n\n\
         Use list_files to explore the structure, read key files (README, package.json, Cargo.toml, \
         pyproject.toml, go.mod, main entry points, config files), and search for patterns.\n\n\
         Then write .mako/MAKO.md with exactly these sections:\n\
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
        json!({ "role": "user", "content": "Analyze this project and write .mako/MAKO.md now." }),
    ];

    let raw_tools = tool_definitions();
    let tools = if provider == "openai" { raw_tools } else { strip_openai_fields(raw_tools) };
    let client = mako_core::http::shared_http_client();
    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    let session_id = uuid::Uuid::new_v4().to_string();

    {
        let mut sessions = AGENT_SESSIONS.lock().map_err(|e| e.to_string())?;
        sessions.insert(session_id.clone(), cancel_tx);
    }

    let _ = app.emit_to(&label, "mako_init_progress", json!({
        "step": 0, "total": 15, "message": "Starting codebase analysis..."
    }));

    let mut conversation = messages;
    let max_turns = 15;
    let mut step = 0usize;
    let start_time = std::time::Instant::now();

    for _turn in 0..max_turns {
        if cancel_rx.try_recv().is_ok() {
            let _ = app.emit_to(&label, "mako_init_done", json!({ "success": false, "message": "Cancelled" }));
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
            req = req.header("HTTP-Referer", "https://makolabs.org").header("X-Title", "Mako Code");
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
                "write_file" => "Writing .mako/MAKO.md".to_string(),
                "run_command" => {
                    let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("...");
                    format!("Running: {}", truncate_utf8_head(cmd, 40))
                }
                "submit" => "Finalizing context file...".to_string(),
                _ => format!("{}...", name),
            };

            let _ = app.emit_to(&label, "mako_init_progress", json!({
                "step": step,
                "total": max_turns,
                "message": friendly,
                "elapsed_secs": elapsed,
            }));

            if name == "submit" {
                let summary = args.get("summary").and_then(|v| v.as_str()).unwrap_or("Project analyzed");
                let mako_path = clif_dir.join("MAKO.md");
                let clif_path = clif_dir.join("CLIF.md");
                let exists = mako_path.exists() || clif_path.exists();
                let out_path = if mako_path.exists() { mako_path } else { clif_path };
                let _ = app.emit_to(&label, "mako_init_done", json!({
                    "success": exists,
                    "message": summary,
                    "path": out_path.to_string_lossy(),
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

    let mako_path = clif_dir.join("MAKO.md");
    let clif_path = clif_dir.join("CLIF.md");
    let exists = mako_path.exists() || clif_path.exists();
    let out_path = if mako_path.exists() { mako_path } else { clif_path };
    let _ = app.emit_to(&label, "mako_init_done", json!({
        "success": exists,
        "message": "Analysis complete",
        "path": out_path.to_string_lossy(),
    }));
    let mut sessions = AGENT_SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions.remove(&session_id);
    Ok(())
}

