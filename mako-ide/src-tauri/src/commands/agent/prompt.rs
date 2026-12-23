use crate::commands::git::get_git_context;

pub(super) fn build_system_prompt(workspace_dir: &str) -> String {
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
         - When you know the name of a function, class, struct, interface, type, enum, or constant, call find_symbol instead of search — it returns ranked file:line definitions with signatures from the local index in one hop.\n\
         - Batch independent read-only tool calls (read_file, search, find_symbol, find_file, list_files, delegate_explore) in the same turn — Mako executes them concurrently to save round-trips.\n\
         - For tasks with 3+ distinct steps, call todo_write in parallel with the first tool call (never burn a standalone turn just to write a list), mark each step completed as you go, and mark every item completed before your final reply; skip todo_write for 1-2 step tasks and avoid redundant todo_read calls.\n\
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
    let mako_rules = std::path::Path::new(workspace_dir).join(".makorules");
    let legacy_rules = std::path::Path::new(workspace_dir).join(".clifrules");
    if let Ok(rules_content) = std::fs::read_to_string(&mako_rules).or_else(|_| std::fs::read_to_string(&legacy_rules)) {
        prompt.push_str("\n\n## Project Rules (from .makorules)\n\n");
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
pub(super) fn build_runtime_context(workspace_dir: &str, context: Option<&str>) -> String {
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
pub(super) fn context_files_from_json(context: Option<&str>) -> Vec<String> {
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
pub(super) enum AgentMode {
    Agent,
    Ask,
    Plan,
}

impl AgentMode {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            AgentMode::Agent => "agent",
            AgentMode::Ask => "ask",
            AgentMode::Plan => "plan",
        }
    }
}

pub(super) fn mode_from_context(context: Option<&str>) -> AgentMode {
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

pub(super) fn approval_mode_from_context(context: Option<&str>) -> mako_core::guardrails::ApprovalMode {
    let Some(ctx) = context else {
        return mako_core::guardrails::ApprovalMode::AskEach;
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(ctx) else {
        return mako_core::guardrails::ApprovalMode::AskEach;
    };
    match parsed.get("approvalMode").and_then(|v| v.as_str()) {
        Some(raw) => mako_core::guardrails::ApprovalMode::from_str_lossy(raw),
        None => mako_core::guardrails::ApprovalMode::AskEach,
    }
}

/// Execute a tool call and return the result

pub(super) fn load_mako_ignore(workspace_dir: &str) -> Vec<String> {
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
pub(super) fn is_mako_ignored(name: &str, rel_path: &str, patterns: &[String]) -> bool {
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

pub(super) fn build_workspace_snapshot(workspace_dir: &str) -> String {
    use walkdir::WalkDir;
    let root = std::path::Path::new(workspace_dir);
    let builtin_skip = ["node_modules", ".git", "target", "dist", ".next", "__pycache__", ".venv", "build", "out"];
    // Feature #4: load user-defined ignore patterns from .clif-ignore
    let clif_ignore = load_mako_ignore(workspace_dir);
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
            if is_mako_ignored(&name, &rel, &clif_ignore) { return false; }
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

use serde_json::json;
use super::state::{track_file_read, truncate_utf8_head};
use super::tools_util::{cap_or_spill_tool_result, resolve_path};

pub(super) async fn build_initial_conversation(
    session_id: &str,
    initial_messages: &[crate::commands::ai::ChatMessage],
    provider: &str,
    workspace_dir: &str,
    context: Option<&str>,
) -> (Vec<serde_json::Value>, AgentMode) {
    let system_prompt = build_system_prompt(&workspace_dir);
    let runtime_context = build_runtime_context(&workspace_dir, context);
    let context_files = context_files_from_json(context);
    let mode = mode_from_context(context);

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

    for msg in initial_messages {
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
            // Always cap oversized tool results on replay so uncapped frontend/legacy
            // tool outputs never re-inflate the context window across user turns.
            let capped_content = cap_or_spill_tool_result(workspace_dir, tcid, &msg.content);
            let mut entry = json!({
                "role": "tool",
                "tool_call_id": tcid,
                "content": capped_content,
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
    (conversation, mode)
}

