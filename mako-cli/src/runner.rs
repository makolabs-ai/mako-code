use anyhow::Result;
use crate::{backend, config, git, repomap, session, tools, ui};
use crate::cli::{Autonomy, Backend, Cli};
use crate::conversation::Conversation;

// ---------------------------------------------------------------------------
// Agent loop — operates on a persistent conversation
// ---------------------------------------------------------------------------

pub(crate) fn run_turn(
    bk: &backend::ModelBackend,
    conv: &mut Conversation,
    input: &str,
    workspace: &mut String,
    autonomy: &Autonomy,
    approval_mode: mako_core::guardrails::ApprovalMode,
    session_id: &str,
) -> Result<backend::TokenUsage> {
    // Add the user message to the ongoing conversation
    conv.messages
        .push(serde_json::json!({"role": "user", "content": input}));

    let tool_defs = tools::tool_definitions();
    let confirm_writes = *autonomy == Autonomy::Suggest;
    let collapse_diffs = *autonomy == Autonomy::AutoEdit;
    let (compact_trigger, _) = session::model_budget(bk.name());
    let mut consecutive_auto: usize = 0;
    let mut files_changed = Vec::new();
    let mut turn_usage = backend::TokenUsage::default();

    for turn in 1..=tools::MAX_TURNS {
        ui::print_turn_indicator(turn, tools::MAX_TURNS);
        ui::print_thinking();

        // Compact before sending using model-aware epoch compaction (stays append-only below threshold)
        session::compact_messages(&mut conv.messages, compact_trigger);

        // Use streaming for API backend — tokens print live
        let response = match bk.chat_stream(&conv.messages, Some(&tool_defs), Some(session_id)) {
            Ok(r) => r,
            Err(e) => {
                let msg = format!("{e}");
                if msg.contains("status code 400")
                    || msg.contains("context_length")
                    || msg.contains("too many tokens")
                {
                    ui::clear_thinking();
                    ui::print_dim("  (context too large — compacting and retrying...)");
                    session::compact_messages(&mut conv.messages, 24_000);
                    ui::print_thinking();
                    match bk.chat_stream(&conv.messages, Some(&tool_defs), Some(session_id)) {
                        Ok(r) => r,
                        Err(e2) => {
                            let msg2 = format!("{e2}");
                            if msg2.contains("status code 400") || msg2.contains("context_length") {
                                ui::clear_thinking();
                                ui::print_dim("  (still too large — aggressive compaction...)");
                                session::compact_messages(&mut conv.messages, 10_000);
                                ui::print_thinking();
                                bk.chat_stream(&conv.messages, Some(&tool_defs), Some(session_id))?
                            } else {
                                return Err(e2);
                            }
                        }
                    }
                } else {
                    return Err(e);
                }
            }
        };
        ui::clear_thinking();

        // Accumulate token usage
        if let Some(ref u) = response.usage {
            turn_usage.prompt_tokens += u.prompt_tokens;
            turn_usage.completion_tokens += u.completion_tokens;
        }

        // Only print via render_markdown if content wasn't already streamed
        if !response.content.is_empty() && !response.streamed {
            ui::print_assistant(&response.content);
        }

        // No tool calls — model just responded with text, conversation continues
        if response.tool_calls.is_empty() {
            conv.messages.push(response.raw_message);
            return Ok(turn_usage);
        }

        conv.messages.push(response.raw_message.clone());

        // Parse all tool calls, track order for message insertion
        let parsed: Vec<(usize, &tools::ApiToolCall, Option<tools::ToolCall>)> = response
            .tool_calls
            .iter()
            .enumerate()
            .map(|(i, api_call)| (i, api_call, tools::ToolCall::from_api(api_call)))
            .collect();

        // Allocate result slots (index -> tool message JSON)
        let mut result_slots: Vec<Option<serde_json::Value>> = vec![None; parsed.len()];

        // --- Phase 1: Handle control-flow calls (submit, change_directory) immediately ---
        for (idx, api_call, tool_call) in &parsed {
            if let Some(tools::ToolCall::Submit { ref summary }) = tool_call {
                if response.content.is_empty() {
                    ui::print_assistant(summary);
                }
                conv.messages.push(serde_json::json!({
                    "role": "tool",
                    "tool_call_id": api_call.id,
                    "content": format!("Task complete: {summary}")
                }));
                if !files_changed.is_empty() && git::is_git_repo(workspace) {
                    if ui::confirm("Commit changes?") {
                        let msg =
                            format!("Mako CLI: {}", summary.chars().take(72).collect::<String>());
                        match git::git_commit_with_confirmation(workspace, &msg) {
                            Ok(hash) => ui::print_dim(&format!("    [committed {hash}]")),
                            Err(e) => ui::print_dim(&format!("    [commit skipped: {e}]")),
                        }
                    }
                }
                return Ok(turn_usage);
            }

            if let Some(tools::ToolCall::ChangeDir { ref path }) = tool_call {
                let target = std::path::Path::new(path);
                if target.is_dir() {
                    let canonical = target
                        .canonicalize()
                        .unwrap_or_else(|_| target.to_path_buf());
                    *workspace = canonical.to_string_lossy().to_string();
                    ui::print_tool_action("cd", workspace);
                    ui::print_success(&format!("  Workspace: {workspace}"));
                    result_slots[*idx] = Some(serde_json::json!({
                        "role": "tool",
                        "tool_call_id": api_call.id,
                        "content": format!("Changed workspace to {}. The repo map for this directory:\n{}", workspace, repomap::scan_workspace(workspace))
                    }));
                } else {
                    ui::print_error(&format!("  Not a directory: {path}"));
                    result_slots[*idx] = Some(serde_json::json!({
                        "role": "tool",
                        "tool_call_id": api_call.id,
                        "content": format!("Error: {path} is not a directory")
                    }));
                }
            }
        }

        // --- Phase 2: Partition remaining into parallel (read-only) and sequential ---
        let mut parallel_indices = Vec::new();
        let mut sequential_indices = Vec::new();

        for (idx, api_call, tool_call) in &parsed {
            if result_slots[*idx].is_some() {
                continue; // Already handled (change_directory)
            }
            match tool_call {
                None => {
                    result_slots[*idx] = Some(serde_json::json!({
                        "role": "tool",
                        "tool_call_id": api_call.id,
                        "content": format!("Unknown tool: {}", api_call.name)
                    }));
                }
                Some(tc) if tc.is_read_only() => {
                    parallel_indices.push(*idx);
                }
                Some(_) => {
                    sequential_indices.push(*idx);
                }
            }
        }

        // --- Phase 3: Run parallel batch on threads ---
        if parallel_indices.len() > 1 {
            let ws: &str = workspace;
            let parallel_items: Vec<(usize, &tools::ToolCall, &str)> = parallel_indices
                .iter()
                .filter_map(|&idx| {
                    parsed[idx]
                        .2
                        .as_ref()
                        .map(|tc| (idx, tc, parsed[idx].1.id.as_str()))
                })
                .collect();

            let results: Vec<(usize, String, String)> = std::thread::scope(|s| {
                let handles: Vec<_> = parallel_items
                    .iter()
                    .map(|&(idx, tc, call_id)| {
                        s.spawn(move || {
                            let mut dummy_auto = 0usize;
                            let result = tools::execute_tool(
                                tc,
                                ws,
                                false,
                                false,
                                approval_mode,
                                &mut dummy_auto,
                            );
                            let json = serde_json::to_string(&result).unwrap_or_default();
                            (idx, call_id.to_string(), json)
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().unwrap()).collect()
            });

            for (idx, call_id, result_json) in results {
                result_slots[idx] = Some(serde_json::json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": result_json
                }));
            }
        } else if parallel_indices.len() == 1 {
            // Single read-only call — no need for threads
            let idx = parallel_indices[0];
            if let Some(ref tc) = parsed[idx].2 {
                let result = tools::execute_tool(
                    tc,
                    workspace,
                    confirm_writes,
                    collapse_diffs,
                    approval_mode,
                    &mut consecutive_auto,
                );
                let result_json = serde_json::to_string(&result)?;
                result_slots[idx] = Some(serde_json::json!({
                    "role": "tool",
                    "tool_call_id": parsed[idx].1.id,
                    "content": result_json
                }));
            }
        }

        // --- Phase 4: Run sequential batch in order ---
        for idx in sequential_indices {
            if let Some(ref tc) = parsed[idx].2 {
                // Track file changes
                match tc {
                    tools::ToolCall::WriteFile { path, .. }
                    | tools::ToolCall::EditFile { path, .. } => {
                        if !files_changed.contains(path) {
                            files_changed.push(path.clone());
                        }
                    }
                    _ => {}
                }

                let result = tools::execute_tool(
                    tc,
                    workspace,
                    confirm_writes,
                    collapse_diffs,
                    approval_mode,
                    &mut consecutive_auto,
                );
                let result_json = serde_json::to_string(&result)?;
                result_slots[idx] = Some(serde_json::json!({
                    "role": "tool",
                    "tool_call_id": parsed[idx].1.id,
                    "content": result_json
                }));
            }
        }

        // --- Phase 5: Push results in original order ---
        for slot in result_slots {
            if let Some(msg) = slot {
                conv.messages.push(msg);
            }
        }

        // Model-aware epoch compaction
        session::compact_messages(&mut conv.messages, compact_trigger);
    }

    ui::print_dim("  (reached turn limit)");

    if !files_changed.is_empty() && git::is_git_repo(workspace) {
        if ui::confirm("Commit changes?") {
            let msg = format!("Mako CLI: modified {}", files_changed.join(", "));
            match git::git_commit_with_confirmation(workspace, &msg) {
                Ok(hash) => ui::print_dim(&format!("    [committed {hash}]")),
                Err(e) => ui::print_dim(&format!("    [commit skipped: {e}]")),
            }
        }
    }

    Ok(turn_usage)
}

/// Simple ISO-ish timestamp without external deps
pub(crate) fn chrono_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // Convert to rough YYYY-MM-DD HH:MM (good enough for session listing)
    let days = secs / 86400;
    let time_of_day = secs % 86400;
    let hours = time_of_day / 3600;
    let minutes = (time_of_day % 3600) / 60;
    // Days since 1970-01-01 → approximate date
    let mut y = 1970i64;
    let mut remaining = days as i64;
    loop {
        let days_in_year = if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) {
            366
        } else {
            365
        };
        if remaining < days_in_year {
            break;
        }
        remaining -= days_in_year;
        y += 1;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let mdays = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut m = 0;
    for (i, &d) in mdays.iter().enumerate() {
        if remaining < d {
            m = i + 1;
            break;
        }
        remaining -= d;
    }
    let day = remaining + 1;
    format!("{y:04}-{m:02}-{day:02} {hours:02}:{minutes:02}")
}

// ---------------------------------------------------------------------------
// Backend resolution
// ---------------------------------------------------------------------------

pub(crate) fn resolve_backend(cli: &Cli) -> Result<backend::ModelBackend> {
    match cli.backend {
        Backend::Api => {
            let url = cli
                .api_url
                .clone()
                .unwrap_or_else(|| "https://openrouter.ai/api/v1".into());
            let key = cli.api_key.clone();
            let model = cli
                .api_model
                .clone()
                .unwrap_or_else(|| "anthropic/claude-sonnet-4".into());
            Ok(backend::ModelBackend::Api {
                url,
                key,
                model,
                max_tokens: cli.max_tokens,
            })
        }
        Backend::Ollama => {
            let url = cli
                .api_url
                .clone()
                .unwrap_or_else(|| "http://localhost:11434/v1".into());
            let model = cli
                .api_model
                .clone()
                .unwrap_or_else(|| "qwen2.5-coder:7b".into());
            Ok(backend::ModelBackend::Api {
                url,
                key: None,
                model,
                max_tokens: cli.max_tokens,
            })
        }
        Backend::Stub => Ok(backend::ModelBackend::Stub),
        Backend::Auto => {
            // 1. CLI/env API key
            if cli.api_key.is_some() {
                let url = cli
                    .api_url
                    .clone()
                    .unwrap_or_else(|| "https://openrouter.ai/api/v1".into());
                let model = cli
                    .api_model
                    .clone()
                    .unwrap_or_else(|| "anthropic/claude-sonnet-4".into());
                return Ok(backend::ModelBackend::Api {
                    url,
                    key: cli.api_key.clone(),
                    model,
                    max_tokens: cli.max_tokens,
                });
            }
            // 3. Saved config
            if let Some(key) = config::saved_api_key() {
                let url = cli
                    .api_url
                    .clone()
                    .or_else(config::saved_api_url)
                    .unwrap_or_else(|| "https://openrouter.ai/api/v1".into());
                let model = cli
                    .api_model
                    .clone()
                    .or_else(config::saved_api_model)
                    .unwrap_or_else(|| "anthropic/claude-sonnet-4".into());
                return Ok(backend::ModelBackend::Api {
                    url,
                    key: Some(key),
                    model,
                    max_tokens: cli.max_tokens,
                });
            }
            // 4. Ollama
            if backend::detect_ollama() {
                let model = cli
                    .api_model
                    .clone()
                    .unwrap_or_else(|| "qwen2.5-coder:7b".into());
                return Ok(backend::ModelBackend::Api {
                    url: "http://localhost:11434/v1".into(),
                    key: None,
                    model,
                    max_tokens: cli.max_tokens,
                });
            }
            // 5. Interactive setup
            if let Some((key, url, model)) = config::interactive_setup() {
                return Ok(backend::ModelBackend::Api {
                    url,
                    key: Some(key),
                    model,
                    max_tokens: cli.max_tokens,
                });
            }
            // 6. Stub fallback
            Ok(backend::ModelBackend::Stub)
        }
    }
}

