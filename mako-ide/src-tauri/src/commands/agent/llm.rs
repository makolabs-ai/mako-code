use serde_json::json;
use tauri::Emitter;
use super::prompt::AgentMode;
use super::state::truncate_utf8_head;
use super::tools_exec::execute_tool;
use super::tools_schema::{strip_openai_fields, tool_definitions, validate_tool_args};
use super::tools_util::{cap_or_spill_tool_result, tool_error, tool_success};

pub(super) async fn send_llm_request_with_retry(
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
                    // Honor server `Retry-After` seconds header (clamped 1..=30s)
                    // so OpenRouter admission-control 429s auto-recover cleanly.
                    let retry_after_ms = resp
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.trim().parse::<u64>().ok())
                        .map(|secs| secs.clamp(1, 30) * 1000);
                    // Drain body so hyper returns the warm TCP/TLS socket to the pool
                    let _ = resp.bytes().await;
                    let wait = retry_after_ms.unwrap_or(delays_ms[attempt]);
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
pub(super) async fn run_explore_subagent(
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
        "You are an isolated read-only Codebase Explorer subagent for Mako Code.\n\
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
    let sub_session_id = format!("explore-{}", uuid::Uuid::new_v4());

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

        let resp = match send_llm_request_with_retry(
            client,
            url,
            key,
            provider,
            Some(sub_session_id.as_str()),
            &body,
            app,
            label,
        )
        .await
        {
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

        // Run all read-only subagent tool calls in this turn concurrently while
        // preserving exact original order when appending `role: "tool"` replies.
        let prepared_sub: Vec<(String, String, serde_json::Value)> = tool_calls
            .iter()
            .map(|tc| {
                let id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let name = tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let args_str = tc.pointer("/function/arguments").and_then(|v| v.as_str()).unwrap_or("{}");
                let args: serde_json::Value = serde_json::from_str(args_str)
                    .or_else(|_| serde_json::from_str(&repair_json(args_str)))
                    .unwrap_or_else(|_| json!({}));
                (id, name, args)
            })
            .collect();

        let results: Vec<String> = futures::future::join_all(prepared_sub.iter().map(|(_, name, args)| {
            let ws = workspace_dir;
            async move {
                if !readonly_names.contains(&name.as_str()) {
                    tool_error("SUBAGENT_READONLY", format!("Tool '{}' is not allowed in read-only explore subagent.", name), false)
                } else if let Err(e) = validate_tool_args(name, args) {
                    tool_error("INVALID_TOOL_ARGUMENTS", e, true)
                } else {
                    execute_tool(name, args, ws, None, AgentMode::Ask).await
                }
            }
        }))
        .await;

        for ((id, _, _), res) in prepared_sub.into_iter().zip(results.into_iter()) {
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

/// Load patterns from `.makoignore` in the workspace root.
/// Falls back to an empty list if the file doesn't exist.

pub(super) fn get_provider_url(provider: &str) -> String {
    match provider {
        "ollama" => "http://localhost:11434/v1/chat/completions".to_string(),
        _ => "https://openrouter.ai/api/v1/chat/completions".to_string(),
    }
}

/// Load API key from stored keys
pub(super) fn load_api_key(provider: &str) -> Option<String> {
    let home = std::env::var("HOME").ok()?;
    let keys_path = crate::commands::settings::mako_config_dir().map(|d| d.join("api_keys.json")).unwrap_or_else(|| std::path::PathBuf::from(format!("{}/.mako/api_keys.json", home)));
    let content = std::fs::read_to_string(keys_path).ok()?;
    let keys: serde_json::Value = serde_json::from_str(&content).ok()?;
    keys.get(provider).and_then(|k| k.as_str()).map(|s| s.to_string())
}


pub(super) fn repair_json(input: &str) -> String {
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

/// Pre-parsed tool call with repaired JSON arguments.
pub(super) struct PreparedCall {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) args_str: String,
    pub(super) args: Result<serde_json::Value, String>,
}

pub(super) fn prepare_tool_calls(
    sorted_tool_calls: &[(usize, (String, String, String))],
) -> Vec<PreparedCall> {
    sorted_tool_calls
        .iter()
        .map(|(_, (id, name, args_str))| {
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
            PreparedCall {
                id: id.clone(),
                name: name.clone(),
                args_str: args_str.clone(),
                args,
            }
        })
        .collect()
}

/// True for read-only tools (including `delegate_explore`) that never mutate
/// files or workspace state and are safe to run concurrently in any order.
pub(super) fn is_parallel_readonly_tool(name: &str) -> bool {
    matches!(
        name,
        "read_file" | "search" | "list_files" | "find_file" | "find_symbol" | "todo_read" | "delegate_explore"
    )
}

/// Partition a turn's tool calls into contiguous `(start, end, is_parallel)` runs.
/// Any contiguous run of 2+ parallel-safe calls (even after `todo_write` or
/// `edit_file`) executes concurrently while preserving exact output ordering.
pub(super) fn partition_parallel_runs(flags: &[bool]) -> Vec<(usize, usize, bool)> {
    let mut runs = Vec::new();
    let mut i = 0;
    while i < flags.len() {
        if flags[i] {
            let mut j = i + 1;
            while j < flags.len() && flags[j] {
                j += 1;
            }
            if j - i > 1 {
                runs.push((i, j, true));
            } else {
                runs.push((i, j, false));
            }
            i = j;
        } else {
            runs.push((i, i + 1, false));
            i += 1;
        }
    }
    runs
}

