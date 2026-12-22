use crate::ui;
use std::path::Path;
use super::ToolResult;

pub(super) fn exec_list_files(workspace: &str, path: Option<&str>) -> ToolResult {
    let dir = path
        .map(|p| Path::new(workspace).join(p))
        .unwrap_or_else(|| Path::new(workspace).to_path_buf());
    ui::print_tool_action("list", &format!("{}", dir.display()));

    let mut entries = Vec::new();
    list_dir_recursive(&dir, &dir, 0, 3, &mut entries);
    let output = entries.join("\n");
    let count = entries.len();
    ui::print_dim(&format!("    {count} entries"));
    ToolResult {
        success: true,
        output,
    }
}

pub(super) fn list_dir_recursive(
    base: &Path,
    dir: &Path,
    depth: usize,
    max_depth: usize,
    entries: &mut Vec<String>,
) {
    if depth > max_depth || entries.len() > 200 {
        return;
    }

    let skip = [
        "node_modules",
        ".git",
        "target",
        "__pycache__",
        ".next",
        "dist",
        "build",
        ".DS_Store",
        ".cache",
        "vendor",
    ];

    let mut items: Vec<_> = match std::fs::read_dir(dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => return,
    };
    items.sort_by_key(|e| e.file_name());

    for entry in items {
        let name = entry.file_name().to_string_lossy().to_string();
        if skip.contains(&name.as_str()) {
            continue;
        }
        let indent = "  ".repeat(depth);
        let rel = entry
            .path()
            .strip_prefix(base)
            .unwrap_or(&entry.path())
            .to_string_lossy()
            .to_string();

        if entry.path().is_dir() {
            entries.push(format!("{indent}{rel}/"));
            list_dir_recursive(base, &entry.path(), depth + 1, max_depth, entries);
        } else {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let size_str = if size > 1024 * 1024 {
                format!("{}MB", size / (1024 * 1024))
            } else if size > 1024 {
                format!("{}KB", size / 1024)
            } else {
                format!("{size}B")
            };
            entries.push(format!("{indent}{rel} ({size_str})"));
        }
    }
}

pub(super) fn exec_search(workspace: &str, query: &str, path: Option<&str>) -> ToolResult {
    let dir = path
        .map(|p| Path::new(workspace).join(p).to_string_lossy().to_string())
        .unwrap_or_else(|| workspace.to_string());
    ui::print_tool_action("search", &format!("\"{query}\" in {dir}"));

    let output = std::process::Command::new("grep")
        .args([
            "-rn",
            "--include=*.py",
            "--include=*.rs",
            "--include=*.ts",
            "--include=*.tsx",
            "--include=*.js",
            "--include=*.jsx",
            "--include=*.go",
            "--include=*.toml",
            "--include=*.json",
            "--include=*.md",
            "--include=*.yaml",
            "--include=*.yml",
            "--include=*.c",
            "--include=*.cpp",
            "--include=*.h",
            "--include=*.java",
            "--include=*.swift",
            "--include=*.kt",
            "--include=*.rb",
            query,
            &dir,
        ])
        .output();

    match output {
        Ok(out) => {
            let text: String = String::from_utf8_lossy(&out.stdout)
                .chars()
                .take(4096)
                .collect();
            let count = text.lines().count();
            if count > 0 {
                ui::print_dim(&format!("    {count} matches"));
            } else {
                ui::print_dim("    No matches");
            }
            ToolResult {
                success: true,
                output: text,
            }
        }
        Err(e) => ToolResult {
            success: false,
            output: format!("Search error: {e}"),
        },
    }
}

pub(super) fn exec_run_command(
    workspace: &str,
    command: &str,
    approval_mode: mako_core::guardrails::ApprovalMode,
    consecutive_auto: &mut usize,
) -> ToolResult {
    ui::print_tool_action("run", command);

    let decision = mako_core::guardrails::evaluate_command(
        command,
        approval_mode,
        workspace,
        false,
        *consecutive_auto,
    );

    let sandboxed = match decision {
        mako_core::guardrails::GuardrailDecision::AutoApprove { sandboxed } => {
            *consecutive_auto += 1;
            mako_core::audit::log_command_audit(
                workspace,
                approval_mode.as_str(),
                command,
                "auto_approved",
                sandboxed,
                None,
            );
            sandboxed
        }
        mako_core::guardrails::GuardrailDecision::RequireApproval { reason, hard_denied } => {
            *consecutive_auto = 0;
            if hard_denied {
                ui::print_error(&format!("    [!] {reason}"));
            } else {
                ui::print_dim(&format!("    [guard] {reason}"));
            }
            if !ui::confirm("Run this command?") {
                mako_core::audit::log_command_audit(
                    workspace,
                    approval_mode.as_str(),
                    command,
                    "user_denied",
                    false,
                    Some(&reason),
                );
                return ToolResult {
                    success: false,
                    output: "User declined the command".into(),
                };
            }
            mako_core::audit::log_command_audit(
                workspace,
                approval_mode.as_str(),
                command,
                "user_approved",
                false,
                Some(&reason),
            );
            false
        }
    };

    const TIMEOUT_SECS: u64 = 60;
    let ws = workspace.to_string();
    let cmd = command.to_string();
    let (tx, rx) = std::sync::mpsc::channel();

    std::thread::spawn(move || {
        let mut child = mako_core::sandbox::build_std_shell_command(&cmd, &ws, sandboxed);
        let result = child.output();
        let _ = tx.send(result);
    });

    match rx.recv_timeout(std::time::Duration::from_secs(TIMEOUT_SECS)) {
        Ok(Ok(out)) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let combined: String = format!("{stdout}{stderr}").chars().take(4096).collect();
            if out.status.success() {
                ui::print_dim(&format!("    exit 0 ({} chars)", combined.len()));
            } else {
                ui::print_error(&format!("    exit {}", out.status));
            }
            ToolResult {
                success: out.status.success(),
                output: combined,
            }
        }
        Ok(Err(e)) => ToolResult {
            success: false,
            output: format!("Command error: {e}"),
        },
        Err(_) => {
            ui::print_error(&format!("    Command timed out ({TIMEOUT_SECS}s)"));
            ToolResult {
                success: false,
                output: format!("Error: command timed out after {TIMEOUT_SECS} seconds"),
            }
        }
    }
}
