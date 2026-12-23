use uuid::Uuid;
use serde_json::json;
use std::path::{Path, PathBuf};
use super::state::{truncate_utf8_head, truncate_utf8_tail};

pub(super) fn resolve_path(path: &str, workspace_dir: &str) -> String {
    if path.starts_with('/') || path.starts_with('\\') {
        path.to_string()
    } else {
        format!("{}/{}", workspace_dir, path)
    }
}

pub(super) fn effective_workspace_dir(workspace_dir: &str) -> PathBuf {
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

pub(super) fn workspace_root(workspace_dir: &str) -> Result<PathBuf, String> {
    let base = effective_workspace_dir(workspace_dir);
    std::fs::canonicalize(&base)
        .map_err(|e| format!("Failed to resolve workspace root '{}': {}", base.display(), e))
}

pub(super) fn canonicalize_existing_path(path: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(path)
        .map_err(|e| format!("Failed to resolve path '{}': {}", path.display(), e))
}

pub(super) fn canonicalize_for_write(path: &Path) -> Result<PathBuf, String> {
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

pub(super) fn ensure_path_in_workspace(path: &str, workspace_dir: &str, for_write: bool) -> Result<PathBuf, String> {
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


pub(super) fn tool_error(error_code: &str, message: impl Into<String>, retryable: bool) -> String {
    json!({
        "ok": false,
        "error_code": error_code,
        "message": message.into(),
        "retryable": retryable,
    })
    .to_string()
}

pub(super) fn tool_success(result: serde_json::Value) -> String {
    json!({
        "ok": true,
        "result": result,
    })
    .to_string()
}

/// Estimate token count for the conversation (~4 chars per token).
/// Handles string content, array/multimodal content (cached system blocks +
/// vision images), and assistant tool_calls arguments.

pub(super) fn cap_or_spill_tool_result(workspace_dir: &str, tool_call_id: &str, result: &str) -> String {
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

    let spill_dir = Path::new(workspace_dir).join(".mako").join("tool-output");
    let spill_note = if std::fs::create_dir_all(&spill_dir).is_ok() {
        let spill_path = spill_dir.join(&file_name);
        if std::fs::write(&spill_path, result).is_ok() {
            format!(
                "Full output ({} bytes) saved to .mako/tool-output/{} — use read_file with offset/limit to inspect.",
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

/// Keep head (6 KB) + tail (14 KB) of large command outputs so build/test
/// failures at the bottom of `cargo test` / `pytest` / `tsc` are never dropped.
pub(super) fn truncate_command_output(result: &str) -> String {
    const MAX_BYTES: usize = 20_000;
    if result.len() <= MAX_BYTES {
        return result.to_string();
    }
    let head = truncate_utf8_head(result, 6_000);
    let tail = truncate_utf8_tail(result, 14_000);
    let omitted = result.len().saturating_sub(head.len() + tail.len());
    format!(
        "{}\n\n... ({} bytes omitted in middle; showing first 6 KB + last 14 KB of {} total bytes) ...\n\n{}",
        head,
        omitted,
        result.len(),
        tail
    )
}

/// Format ranked symbol hits with inline definition signatures so the agent
/// often gets parameter/type info in 1 hop without a follow-up `read_file`.
pub(super) fn format_symbol_hits(
    workspace_dir: &str,
    hits: Vec<crate::commands::indexer::schema::SymbolHit>,
) -> String {
    hits.into_iter()
        .map(|h| {
            let sig = if !h.symbol.signature.is_empty() {
                h.symbol.signature
            } else {
                let full = Path::new(workspace_dir).join(&h.symbol.file);
                std::fs::read_to_string(full)
                    .ok()
                    .and_then(|c| {
                        c.lines()
                            .nth((h.symbol.line as usize).saturating_sub(1))
                            .map(|l| truncate_utf8_head(l.trim(), 140).to_string())
                    })
                    .unwrap_or_default()
            };
            if sig.is_empty() {
                format!(
                    "{}:{} — {} {} ({})",
                    h.symbol.file,
                    h.symbol.line,
                    h.symbol.kind.as_str(),
                    h.symbol.name,
                    h.symbol.language
                )
            } else {
                format!(
                    "{}:{} ({} {}) | {}",
                    h.symbol.file,
                    h.symbol.line,
                    h.symbol.kind.as_str(),
                    h.symbol.name,
                    sig
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

