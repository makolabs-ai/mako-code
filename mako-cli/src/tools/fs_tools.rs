use crate::ui;
use std::path::Path;
use super::ToolResult;

pub(super) const READ_CHUNK: usize = 16000;

pub(super) fn exec_read_file(workspace: &str, path: &str, offset: Option<usize>) -> ToolResult {
    // Support absolute paths too (for find_file results)
    let full = if Path::new(path).is_absolute() {
        Path::new(path).to_path_buf()
    } else {
        Path::new(workspace).join(path)
    };
    let offset = offset.unwrap_or(0);
    ui::print_tool_action("read", &format!("{}", full.display()));
    match std::fs::read_to_string(&full) {
        Ok(content) => {
            let total = content.len();
            let chunk: String = content.chars().skip(offset).take(READ_CHUNK).collect();
            let end = offset + chunk.len();
            if offset > 0 || total > end {
                ui::print_dim(&format!(
                    "    ({total} chars total, showing {offset}..{end})"
                ));
            }
            let mut output = chunk;
            if end < total {
                output.push_str(&format!(
                    "\n\n[{} more chars remaining — call read_file with offset={} to continue]",
                    total - end,
                    end
                ));
            }
            ToolResult {
                success: true,
                output,
            }
        }
        Err(e) => {
            ui::print_error(&format!("Cannot read {}: {e}", full.display()));
            ToolResult {
                success: false,
                output: format!("Error: {e}"),
            }
        }
    }
}

pub(super) fn exec_find_file(name: &str, dir: Option<&str>) -> ToolResult {
    let search_dir = dir.unwrap_or_else(|| {
        // Default to home directory
        "~"
    });
    let expanded = if search_dir == "~" {
        std::env::var("HOME").unwrap_or_else(|_| "/".into())
    } else {
        search_dir.to_string()
    };

    ui::print_tool_action("find", &format!("\"{name}\" in {expanded}"));

    let output = std::process::Command::new("find")
        .args([
            &expanded,
            "-maxdepth",
            "5",
            "-iname",
            &format!("*{name}*"),
            "-not",
            "-path",
            "*/node_modules/*",
            "-not",
            "-path",
            "*/.git/*",
            "-not",
            "-path",
            "*/target/*",
            "-not",
            "-path",
            "*/__pycache__/*",
            "-not",
            "-path",
            "*/Library/*",
            "-not",
            "-path",
            "*/.Trash/*",
        ])
        .output();

    match output {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout);
            let results: Vec<&str> = text.lines().take(30).collect();
            let count = results.len();
            if count > 0 {
                ui::print_dim(&format!("    {count} results"));
            } else {
                ui::print_dim("    No results");
            }
            ToolResult {
                success: true,
                output: results.join("\n"),
            }
        }
        Err(e) => ToolResult {
            success: false,
            output: format!("Find error: {e}"),
        },
    }
}

pub(super) fn exec_write_file(
    workspace: &str,
    path: &str,
    content: &str,
    confirm: bool,
    collapse_diffs: bool,
) -> ToolResult {
    let full = Path::new(workspace).join(path);
    ui::print_tool_action("write", &format!("{}", full.display()));

    let old_content = std::fs::read_to_string(&full).unwrap_or_default();

    // Show diff if file exists
    if full.exists() {
        let has_changes = if collapse_diffs {
            ui::print_diff_collapsible(path, &old_content, content)
        } else {
            ui::print_diff(path, &old_content, content)
        };
        if !has_changes {
            ui::print_dim("    (no changes)");
            return ToolResult {
                success: true,
                output: format!("{path} unchanged"),
            };
        }
    }

    // Confirm in suggest mode
    if confirm && full.exists() {
        if !ui::confirm("Apply this change?") {
            return ToolResult {
                success: false,
                output: "User declined the change".into(),
            };
        }
    }

    if let Some(parent) = full.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match std::fs::write(&full, content) {
        Ok(()) => {
            let lines = content.lines().count();
            ui::print_success(&format!("  Wrote {path} ({lines} lines)"));
            ToolResult {
                success: true,
                output: format!("Wrote {path}"),
            }
        }
        Err(e) => {
            ui::print_error(&format!("Cannot write {}: {e}", full.display()));
            ToolResult {
                success: false,
                output: format!("Error: {e}"),
            }
        }
    }
}

pub(super) fn exec_edit_file(
    workspace: &str,
    path: &str,
    old_string: &str,
    new_string: &str,
    confirm: bool,
    collapse_diffs: bool,
) -> ToolResult {
    let full = Path::new(workspace).join(path);
    ui::print_tool_action("edit", &format!("{}", full.display()));

    let content = match std::fs::read_to_string(&full) {
        Ok(c) => c,
        Err(e) => {
            ui::print_error(&format!("Cannot read {}: {e}", full.display()));
            return ToolResult {
                success: false,
                output: format!("Error: {e}"),
            };
        }
    };

    // Try exact match first
    if let Some(pos) = content.find(old_string) {
        let new_content = format!(
            "{}{}{}",
            &content[..pos],
            new_string,
            &content[pos + old_string.len()..]
        );
        if collapse_diffs {
            ui::print_diff_collapsible(path, &content, &new_content);
        } else {
            ui::print_diff(path, &content, &new_content);
        }

        if confirm && !ui::confirm("Apply this change?") {
            return ToolResult {
                success: false,
                output: "User declined the change".into(),
            };
        }

        match std::fs::write(&full, &new_content) {
            Ok(()) => {
                ui::print_success(&format!("  Edited {path}"));
                ToolResult {
                    success: true,
                    output: format!("Edited {path}"),
                }
            }
            Err(e) => {
                ui::print_error(&format!("Cannot write {}: {e}", full.display()));
                ToolResult {
                    success: false,
                    output: format!("Error: {e}"),
                }
            }
        }
    } else {
        // Fuzzy fallback
        match fuzzy_find(&content, old_string) {
            Some((start, end, score)) => {
                let matched_preview: String = content[start..end].chars().take(60).collect();
                ui::print_dim(&format!(
                    "    (fuzzy match, {score}% similar: \"{matched_preview}...\")"
                ));
                let new_content = format!("{}{}{}", &content[..start], new_string, &content[end..]);
                if collapse_diffs {
                    ui::print_diff_collapsible(path, &content, &new_content);
                } else {
                    ui::print_diff(path, &content, &new_content);
                }

                if confirm && !ui::confirm("Apply this fuzzy match?") {
                    return ToolResult {
                        success: false,
                        output: "User declined the change".into(),
                    };
                }

                match std::fs::write(&full, &new_content) {
                    Ok(()) => {
                        ui::print_success(&format!("  Edited {path} (fuzzy match)"));
                        ToolResult {
                            success: true,
                            output: format!("Edited {path} (fuzzy match, {score}% similar)"),
                        }
                    }
                    Err(e) => ToolResult {
                        success: false,
                        output: format!("Error: {e}"),
                    },
                }
            }
            None => {
                ui::print_error("  String not found (exact or fuzzy)");
                ToolResult {
                    success: false,
                    output: "Error: old_string not found in file (exact and fuzzy search failed)"
                        .into(),
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Fuzzy matching for edit_file fallback
// ---------------------------------------------------------------------------

/// Find the best fuzzy match for `needle` in `haystack` using line-based sliding window.
/// Returns (start_byte, end_byte, similarity_percent) or None if <60% similar.
pub(super) fn fuzzy_find(haystack: &str, needle: &str) -> Option<(usize, usize, usize)> {
    if needle.is_empty() || haystack.is_empty() {
        return None;
    }

    let needle_lines: Vec<&str> = needle.lines().collect();
    let haystack_lines: Vec<&str> = haystack.lines().collect();

    if needle_lines.is_empty() || haystack_lines.is_empty() {
        return None;
    }

    let window = needle_lines.len();
    if window > haystack_lines.len() {
        return None;
    }

    let mut best_score = 0usize;
    let mut best_start_line = 0usize;

    for i in 0..=(haystack_lines.len() - window) {
        let candidate: String = haystack_lines[i..i + window].join("\n");
        let score = line_similarity(needle, &candidate);
        if score > best_score {
            best_score = score;
            best_start_line = i;
        }
    }

    // Require at least 60% similarity
    if best_score < 60 {
        return None;
    }

    // Convert line indices to byte offsets
    let mut start_byte = 0;
    for line in &haystack_lines[..best_start_line] {
        start_byte += line.len() + 1; // +1 for newline
    }
    let mut end_byte = start_byte;
    for line in &haystack_lines[best_start_line..best_start_line + window] {
        end_byte += line.len() + 1;
    }
    end_byte = end_byte.min(haystack.len());

    Some((start_byte, end_byte, best_score))
}

/// Line-based similarity (0-100). Compares trimmed lines.
pub(super) fn line_similarity(a: &str, b: &str) -> usize {
    let a_lines: Vec<&str> = a.lines().collect();
    let b_lines: Vec<&str> = b.lines().collect();
    let max_len = a_lines.len().max(b_lines.len());
    if max_len == 0 {
        return 100;
    }
    let matching = a_lines
        .iter()
        .zip(b_lines.iter())
        .filter(|(a, b)| a.trim() == b.trim())
        .count();
    (matching * 100) / max_len
}

// ---------------------------------------------------------------------------
// list_files and search implementations
// ---------------------------------------------------------------------------

