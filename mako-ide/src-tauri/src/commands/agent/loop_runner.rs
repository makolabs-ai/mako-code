use serde_json::json;
use std::collections::HashMap;
use tauri::Emitter;
use super::compaction::*;
use super::llm::*;
use super::prompt::*;
use super::state::*;
use super::tools_exec::{execute_run_command_live, execute_tool};
use super::tools_schema::{filter_tools_for_mode, strip_openai_fields, tool_definitions, validate_tool_args};
use super::tools_util::{cap_or_spill_tool_result, tool_error};

pub(super) async fn run_agent_loop(
    app: tauri::AppHandle,
    label: &str,
    session_id: &str,
    initial_messages: Vec<crate::commands::ai::ChatMessage>,
    model: String,
    api_key: Option<String>,
    provider: String,
    workspace_dir: String,
    context: Option<String>,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
) -> Result<(), String> {
    let url = get_provider_url(&provider);
    let key = api_key.or_else(|| load_api_key(&provider));

    let (mut conversation, mode) = build_initial_conversation(
        session_id,
        &initial_messages,
        &provider,
        &workspace_dir,
        context.as_deref(),
    )
    .await;
    let approval_mode = approval_mode_from_context(context.as_deref());
    let mut consecutive_auto_cmds: usize = 0;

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
            let mako_path = std::path::Path::new(&workspace_dir).join(".mako").join("MAKO.md");
            let legacy_path = std::path::Path::new(&workspace_dir).join(".clif").join("CLIF.md");
            if let Ok(clif_content) = std::fs::read_to_string(&mako_path).or_else(|_| std::fs::read_to_string(&legacy_path)) {
                conversation.push(json!({
                    "role": "user",
                    "content": format!(
                        "<project_context_refresh>\n{}\n\n\
                         If you have made structural changes to the project during this session \
                         (new files, renamed modules, changed dependencies), update .mako/MAKO.md \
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
            let keep_start = leading_system_count(&conversation);
            let compacted_messages: Vec<serde_json::Value> =
                conversation[keep_start..].to_vec();
            last_prompt_tokens = 0;
            est_at_last_prompt = 0;
            // Emit a structured event the frontend can render as its own UI
            // card AND persist `compacted_messages` so follow-up user turns
            // replay from the exact post-compaction epoch (preserving KV cache).
            let _ = app.emit_to(
                label,
                "agent_context_compacted",
                json!({
                    "reason": "auto",
                    "tokens_before": before,
                    "tokens_after": after,
                    "threshold": compact_trigger_tokens,
                    "compacted_messages": compacted_messages,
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
                obj.insert("usage".to_string(), json!({ "include": true }));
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
                let keep_start = leading_system_count(&conversation);
                let compacted_messages: Vec<serde_json::Value> =
                    conversation[keep_start..].to_vec();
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
                        "compacted_messages": compacted_messages,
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
        let mut turn_cached_tokens: u64 = 0;
        let mut turn_cost_usd: Option<f64> = None;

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
                            // Extract usage from final chunk (including real USD cost & cached tokens)
                            if let Some(usage) = parsed.get("usage") {
                                if let Some(pt) = usage.get("prompt_tokens").and_then(|v| v.as_u64()) {
                                    turn_prompt_tokens = pt;
                                }
                                if let Some(ct) = usage.get("completion_tokens").and_then(|v| v.as_u64()) {
                                    turn_completion_tokens = ct;
                                }
                                if let Some(cached) = usage
                                    .pointer("/prompt_tokens_details/cached_tokens")
                                    .or_else(|| usage.get("cached_tokens"))
                                    .and_then(|v| v.as_u64())
                                {
                                    turn_cached_tokens = cached;
                                }
                                if let Some(c) = usage.get("cost").and_then(|v| v.as_f64()) {
                                    turn_cost_usd = Some(c);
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
                "cached_tokens": turn_cached_tokens,
                "cost_usd": turn_cost_usd,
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
                if is_active_window_session(label, session_id) {
                    let _ = app.emit_to(label, "agent_stream", "\n*[Stopped by user]*\n");
                    let _ = app.emit_to(label, "agent_stream", "[DONE]");
                }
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
                let prefix_allowed = is_prefix_always_allowed(session_id, &command_preview);
                let eval = mako_core::guardrails::evaluate_command(
                    &command_preview,
                    approval_mode,
                    &workspace_dir,
                    prefix_allowed,
                    consecutive_auto_cmds,
                );

                let (approved, sandboxed) = match eval {
                    mako_core::guardrails::GuardrailDecision::AutoApprove { sandboxed } => {
                        consecutive_auto_cmds += 1;
                        mako_core::audit::log_command_audit(&workspace_dir, approval_mode.as_str(), &command_preview, "auto_approved", sandboxed, None);
                        (true, sandboxed)
                    }
                    mako_core::guardrails::GuardrailDecision::RequireApproval { reason, hard_denied } => {
                        consecutive_auto_cmds = 0;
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
                            "reason": reason,
                            "hard_denied": hard_denied,
                        }));
                        let decision = tokio::select! {
                            res = approval_rx => res.unwrap_or(CommandApproval { approved: false, always_allow: false }),
                            _ = async {
                                loop {
                                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                                    if cancel_rx.try_recv().is_ok() { break; }
                                }
                            } => {
                                if is_active_window_session(label, session_id) {
                                    let _ = app.emit_to(label, "agent_stream", "\n*[Stopped by user]*\n");
                                    let _ = app.emit_to(label, "agent_stream", "[DONE]");
                                }
                                return Ok(());
                            }
                        };
                        if decision.approved && decision.always_allow && !hard_denied {
                            remember_approved_command(session_id, &command_preview);
                        }
                        let tag = if decision.approved { "user_approved" } else { "user_denied" };
                        mako_core::audit::log_command_audit(&workspace_dir, approval_mode.as_str(), &command_preview, tag, false, Some(&reason));
                        (decision.approved, false)
                    }
                };

                if !approved {
                    "Command blocked by user.".to_string()
                } else {
                    // Execute with cancel-race + live stdout/stderr streaming
                    tokio::select! {
                        res = execute_run_command_live(&app, label, &call.id, &args, &workspace_dir, mode, sandboxed) => res,
                        _ = async {
                            loop {
                                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                                if cancel_rx.try_recv().is_ok() { break; }
                            }
                        } => {
                            if is_active_window_session(label, session_id) {
                                let _ = app.emit_to(label, "agent_stream", "\n*[Stopped by user]*\n");
                                let _ = app.emit_to(label, "agent_stream", "[DONE]");
                            }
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
                    let _ = app.emit_to(
                        label,
                        "file-changed",
                        json!({ "path": abs_path, "kind": "modify", "source": "agent" }),
                    );
                }
            }

            // Emit full result to frontend (UI can scroll)
            let _ = app.emit_to(
                label,
                "agent_tool_result",
                json!({ "tool_call_id": call.id, "result": &result }),
            );

            // Spill oversized outputs to `.mako/tool-output/` so nothing is silently lost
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

