use serde_json::json;
use tauri::Emitter;
use tokio::io::{AsyncBufReadExt, BufReader};
use super::prompt::{is_clif_ignored, load_clif_ignore, AgentMode};
use super::state::*;
use super::tools_util::*;

pub(super) async fn execute_run_command_live(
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

pub(super) async fn execute_tool(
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

