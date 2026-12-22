//! Append-only JSONL command audit log at `~/.mako/audit.jsonl`.

use serde_json::json;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn audit_log_path() -> Option<PathBuf> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()?;
    Some(PathBuf::from(home).join(".mako").join("audit.jsonl"))
}

/// Best-effort append of a command execution audit record.
/// Never fails the caller; silently ignores I/O errors.
pub fn log_command_audit(
    workspace_dir: &str,
    mode: &str,
    command: &str,
    decision: &str,
    sandboxed: bool,
    reason: Option<&str>,
) {
    let Some(path) = audit_log_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let record = json!({
        "ts_ms": ts_ms,
        "workspace": workspace_dir,
        "mode": mode,
        "decision": decision,
        "sandboxed": sandboxed,
        "reason": reason,
        "command": command,
    });
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{}", record);
    }
}
