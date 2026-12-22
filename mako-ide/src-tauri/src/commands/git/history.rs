use std::process::Command;

#[tauri::command]
pub fn git_ahead_behind(path: String) -> Result<(usize, usize), String> {
    let output = Command::new("git")
        .args(["rev-list", "--count", "--left-right", "@{upstream}...HEAD"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git rev-list: {}", e))?;

    if !output.status.success() {
        // No upstream configured — return (0, 0)
        return Ok((0, 0));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = stdout.trim().split('\t').collect();
    if parts.len() == 2 {
        let behind = parts[0].parse::<usize>().unwrap_or(0);
        let ahead = parts[1].parse::<usize>().unwrap_or(0);
        Ok((ahead, behind))
    } else {
        Ok((0, 0))
    }
}

#[derive(serde::Serialize)]
pub struct GitDiffStat {
    pub files_changed: usize,
    pub insertions: usize,
    pub deletions: usize,
}

#[tauri::command]
pub fn git_diff_stat(path: String) -> Result<GitDiffStat, String> {
    // Unstaged changes
    let unstaged = Command::new("git")
        .args(["diff", "--shortstat"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git diff: {}", e))?;

    // Staged changes
    let staged = Command::new("git")
        .args(["diff", "--cached", "--shortstat"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git diff --cached: {}", e))?;

    let mut files_changed = 0usize;
    let mut insertions = 0usize;
    let mut deletions = 0usize;

    for output in [&unstaged, &staged] {
        let text = String::from_utf8_lossy(&output.stdout);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        // Parse: " 3 files changed, 10 insertions(+), 2 deletions(-)"
        for part in text.split(',') {
            let part = part.trim();
            if let Some(num_str) = part.split_whitespace().next() {
                if let Ok(num) = num_str.parse::<usize>() {
                    if part.contains("file") {
                        files_changed += num;
                    } else if part.contains("insertion") {
                        insertions += num;
                    } else if part.contains("deletion") {
                        deletions += num;
                    }
                }
            }
        }
    }

    Ok(GitDiffStat {
        files_changed,
        insertions,
        deletions,
    })
}


#[derive(serde::Serialize)]
pub struct GitLogEntry {
    pub hash: String,
    pub short_hash: String,
    pub message: String,
    pub author: String,
    pub date: String,
    pub refs: Vec<String>,
    pub is_head: bool,
    pub parents: Vec<String>,
}

#[tauri::command]
pub fn git_log(path: String, count: Option<usize>) -> Result<Vec<GitLogEntry>, String> {
    let n = count.unwrap_or(50);
    let output = Command::new("git")
        .args([
            "log",
            &format!("--max-count={}", n),
            "--format=%H\x1f%h\x1f%s\x1f%an\x1f%ar\x1f%D\x1f%P",
        ])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git log: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git log failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let entries: Vec<GitLogEntry> = stdout
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let parts: Vec<&str> = line.split('\x1f').collect();
            let refs_str = parts.get(5).unwrap_or(&"");
            let refs: Vec<String> = if refs_str.is_empty() {
                vec![]
            } else {
                refs_str.split(", ").map(|s| s.trim().to_string()).collect()
            };
            let is_head = refs.iter().any(|r| r.contains("HEAD"));
            let parents_str = parts.get(6).unwrap_or(&"");
            let parents: Vec<String> = if parents_str.is_empty() {
                vec![]
            } else {
                parents_str.split(' ').map(|s| s.to_string()).collect()
            };

            GitLogEntry {
                hash: parts.first().unwrap_or(&"").to_string(),
                short_hash: parts.get(1).unwrap_or(&"").to_string(),
                message: parts.get(2).unwrap_or(&"").to_string(),
                author: parts.get(3).unwrap_or(&"").to_string(),
                date: parts.get(4).unwrap_or(&"").to_string(),
                refs,
                is_head,
                parents,
            }
        })
        .collect();

    Ok(entries)
}

#[derive(serde::Serialize)]
pub struct GitFileNumstat {
    pub path: String,
    pub insertions: i64,
    pub deletions: i64,
}

#[tauri::command]
pub fn git_diff_numstat(path: String) -> Result<Vec<GitFileNumstat>, String> {
    let mut stats: std::collections::HashMap<String, (i64, i64)> = std::collections::HashMap::new();

    // Unstaged changes
    let unstaged = Command::new("git")
        .args(["diff", "--numstat"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git diff --numstat: {}", e))?;

    if unstaged.status.success() {
        let stdout = String::from_utf8_lossy(&unstaged.stdout);
        for line in stdout.lines() {
            if let Some(stat) = parse_numstat_line(line) {
                let entry = stats.entry(stat.path.clone()).or_insert((0, 0));
                entry.0 += stat.insertions;
                entry.1 += stat.deletions;
            }
        }
    }

    // Staged changes
    let staged = Command::new("git")
        .args(["diff", "--cached", "--numstat"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git diff --cached --numstat: {}", e))?;

    if staged.status.success() {
        let stdout = String::from_utf8_lossy(&staged.stdout);
        for line in stdout.lines() {
            if let Some(stat) = parse_numstat_line(line) {
                let entry = stats.entry(stat.path.clone()).or_insert((0, 0));
                entry.0 += stat.insertions;
                entry.1 += stat.deletions;
            }
        }
    }

    let result: Vec<GitFileNumstat> = stats
        .into_iter()
        .map(|(path, (ins, del))| GitFileNumstat {
            path,
            insertions: ins,
            deletions: del,
        })
        .collect();

    Ok(result)
}

fn parse_numstat_line(line: &str) -> Option<GitFileNumstat> {
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() < 3 {
        return None;
    }
    // Binary files show "-" for insertions/deletions
    let insertions = parts[0].parse::<i64>().unwrap_or(-1);
    let deletions = parts[1].parse::<i64>().unwrap_or(-1);
    let path = parts[2].to_string();
    Some(GitFileNumstat {
        path,
        insertions,
        deletions,
    })
}

#[tauri::command]
pub fn git_show(path: String, file: String, revision: Option<String>) -> Result<String, String> {
    let rev = revision.unwrap_or_else(|| "HEAD".to_string());
    let spec = format!("{}:{}", rev, file);
    let output = Command::new("git")
        .args(["show", &spec])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git show: {}", e))?;

    if !output.status.success() {
        // File doesn't exist in this revision (new/untracked file)
        return Err("File not found in revision".to_string());
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(stdout)
}


pub fn get_git_context(workspace_dir: &str) -> String {
    let mut context = String::new();

    // Get current branch
    let branch_output = Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(workspace_dir)
        .output();

    if let Ok(output) = branch_output {
        if output.status.success() {
            let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !branch.is_empty() {
                context.push_str(&format!("Current branch: {}\n", branch));
            }
        }
    }

    // Get modified/untracked files (last 10)
    let status_output = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(workspace_dir)
        .output();

    if let Ok(output) = status_output {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let files: Vec<&str> = stdout.lines().filter(|l| !l.is_empty()).take(10).collect();
            if !files.is_empty() {
                context.push_str("\nModified/untracked files:\n");
                for file in files {
                    // Parse porcelain format: "XY filename"
                    let file_path = if file.len() > 3 { &file[3..] } else { file };
                    let status_char = file.chars().next().unwrap_or(' ');
                    let status_label = match status_char {
                        'M' => "modified",
                        'A' => "added",
                        'D' => "deleted",
                        '?' => "untracked",
                        'R' => "renamed",
                        _ => "changed",
                    };
                    context.push_str(&format!("  [{}] {}\n", status_label, file_path));
                }
                if stdout.lines().count() > 10 {
                    context.push_str(&format!("  ... and {} more files\n", stdout.lines().count() - 10));
                }
            }
        }
    }

    // Get recent commits (last 5)
    let log_output = Command::new("git")
        .args(["log", "--oneline", "-5"])
        .current_dir(workspace_dir)
        .output();

    if let Ok(output) = log_output {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let commits: Vec<&str> = stdout.lines().filter(|l| !l.is_empty()).collect();
            if !commits.is_empty() {
                context.push_str("\nRecent commits:\n");
                for commit in commits {
                    context.push_str(&format!("  {}\n", commit));
                }
            }
        }
    }

    if context.is_empty() {
        "No git repository found or no changes.".to_string()
    } else {
        context
    }
}

