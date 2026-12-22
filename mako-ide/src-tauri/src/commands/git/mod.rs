use std::process::Command;

pub mod history;
pub mod remote;

pub use history::*;
pub use remote::*;

#[derive(serde::Serialize)]
pub struct GitFileStatus {
    pub path: String,
    pub status: String,
    pub staged: bool,
}

#[derive(serde::Serialize)]
pub struct GitBranch {
    pub name: String,
    pub is_current: bool,
}

/// Parse a git status porcelain line into one or two GitFileStatus entries.
///
/// When a file has BOTH staged changes (index column) and unstaged changes
/// (worktree column) — e.g. `MM`, `MD`, `AD` — we return two entries:
/// one with `staged: true` and one with `staged: false`.  This lets the UI
/// show the file correctly in both the "Staged" and "Changes" sections, and
/// ensures that `git commit` only commits the already-staged portion.
fn parse_status_line(line: &str) -> Vec<GitFileStatus> {
    if line.len() < 4 {
        return vec![];
    }

    let index_status = match line.chars().nth(0) {
        Some(c) => c,
        None => return vec![],
    };
    let worktree_status = match line.chars().nth(1) {
        Some(c) => c,
        None => return vec![],
    };
    let file_path = line[3..].to_string();

    // Files that are both staged AND have additional unstaged changes:
    // emit two entries so both UI sections show the file.
    let both_staged_and_unstaged = matches!(
        (index_status, worktree_status),
        ('M', 'M')
            | ('M', 'D')
            | ('A', 'M')
            | ('A', 'D')
            | ('R', 'M')
            | ('R', 'D')
            | ('C', 'M')
            | ('C', 'D')
    );

    if both_staged_and_unstaged {
        let staged_status = match index_status {
            'A' => "added",
            'R' => "renamed",
            'C' => "copied",
            _ => "modified",
        };
        let unstaged_status = match worktree_status {
            'D' => "deleted",
            _ => "modified",
        };
        return vec![
            GitFileStatus { path: file_path.clone(), status: staged_status.to_string(), staged: true },
            GitFileStatus { path: file_path, status: unstaged_status.to_string(), staged: false },
        ];
    }

    let (status, staged) = match (index_status, worktree_status) {
        ('?', '?') => ("untracked".to_string(), false),
        ('A', _) => ("added".to_string(), true),
        ('M', ' ') => ("modified".to_string(), true),
        (' ', 'M') => ("modified".to_string(), false),
        ('D', ' ') => ("deleted".to_string(), true),
        (' ', 'D') => ("deleted".to_string(), false),
        ('D', _) => ("deleted".to_string(), true),
        ('R', _) => ("renamed".to_string(), true),
        ('C', _) => ("copied".to_string(), true),
        ('U', _) | (_, 'U') => ("unmerged".to_string(), false),
        ('!', '!') => ("ignored".to_string(), false),
        _ => ("unknown".to_string(), false),
    };

    vec![GitFileStatus {
        path: file_path,
        status,
        staged,
    }]
}

#[tauri::command]
pub fn git_status(path: String) -> Result<Vec<GitFileStatus>, String> {
    let output = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git status: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git status failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let statuses: Vec<GitFileStatus> = stdout
        .lines()
        .filter(|line| !line.is_empty())
        .flat_map(|line| parse_status_line(line))
        .collect();

    Ok(statuses)
}

#[tauri::command]
pub fn git_diff(path: String, file: Option<String>) -> Result<String, String> {
    let mut args = vec!["diff".to_string()];

    if let Some(ref file_path) = file {
        args.push("--".to_string());
        args.push(file_path.clone());
    }

    let output = Command::new("git")
        .args(&args)
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git diff: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git diff failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(stdout)
}

#[tauri::command]
pub fn git_diff_cached(path: String) -> Result<String, String> {
    let output = Command::new("git")
        .args(["diff", "--cached"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git diff --cached: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git diff --cached failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(stdout)
}

#[tauri::command]
pub fn git_commit(path: String, message: String) -> Result<String, String> {
    // Commit only what is already staged — do NOT run `git add -A`.
    // The caller is responsible for staging files explicitly via git_stage_file.
    let commit_output = Command::new("git")
        .args(["commit", "-m", &message])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git commit: {}", e))?;

    if !commit_output.status.success() {
        let stderr = String::from_utf8_lossy(&commit_output.stderr);
        return Err(format!("git commit failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&commit_output.stdout).to_string();
    Ok(stdout)
}


#[tauri::command]
pub fn git_unstage(path: String, files: Vec<String>) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }

    let mut args = vec!["reset".to_string(), "HEAD".to_string(), "--".to_string()];
    args.extend(files);

    let output = Command::new("git")
        .args(&args)
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git reset: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git reset failed: {}", stderr));
    }

    Ok(())
}

#[tauri::command]
pub fn git_init(path: String) -> Result<String, String> {
    let output = Command::new("git")
        .args(["init"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git init: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git init failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(stdout)
}


#[tauri::command]
pub fn git_stage(path: String, files: Vec<String>) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }

    let mut args = vec!["add".to_string()];
    args.extend(files);

    let output = Command::new("git")
        .args(&args)
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git add: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git add failed: {}", stderr));
    }

    Ok(())
}

