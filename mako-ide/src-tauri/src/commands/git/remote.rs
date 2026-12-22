use std::process::Command;
use super::GitBranch;

#[tauri::command]
pub fn git_branches(path: String) -> Result<Vec<GitBranch>, String> {
    let output = Command::new("git")
        .args(["branch", "--list"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git branch: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git branch failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let branches: Vec<GitBranch> = stdout
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let is_current = line.starts_with('*');
            let name = line
                .trim_start_matches('*')
                .trim()
                .to_string();
            GitBranch { name, is_current }
        })
        .collect();

    Ok(branches)
}

#[tauri::command]
pub fn git_checkout(path: String, branch: String) -> Result<(), String> {
    let output = Command::new("git")
        .args(["checkout", &branch])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git checkout: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git checkout failed: {}", stderr));
    }

    Ok(())
}

#[tauri::command]
pub fn git_fetch(path: String) -> Result<String, String> {
    let output = Command::new("git")
        .args(["fetch", "--all"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git fetch: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git fetch failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    // git fetch writes progress to stderr
    Ok(if stdout.is_empty() { stderr } else { stdout })
}

#[tauri::command]
pub async fn git_pull(path: String) -> Result<String, String> {
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        tokio::process::Command::new("git")
            .args(["pull"])
            .current_dir(&path)
            .output(),
    )
    .await
    .map_err(|_| "git pull timed out after 60s".to_string())?
    .map_err(|e| format!("Failed to run git pull: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git pull failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(stdout)
}

#[tauri::command]
pub async fn git_push(path: String) -> Result<String, String> {
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        tokio::process::Command::new("git")
            .args(["push"])
            .current_dir(&path)
            .output(),
    )
    .await
    .map_err(|_| "git push timed out after 60s".to_string())?
    .map_err(|e| format!("Failed to run git push: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git push failed: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    Ok(if stdout.is_empty() { stderr } else { stdout })
}

#[tauri::command]
pub fn git_create_branch(path: String, branch: String) -> Result<(), String> {
    let output = Command::new("git")
        .args(["checkout", "-b", &branch])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git checkout -b: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git checkout -b failed: {}", stderr));
    }

    Ok(())
}


#[tauri::command]
pub fn git_remote_url(path: String) -> Result<Option<String>, String> {
    let output = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(&path)
        .output()
        .map_err(|e| format!("Failed to run git remote get-url: {}", e))?;

    if !output.status.success() {
        // No remote configured
        return Ok(None);
    }

    let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if url.is_empty() {
        return Ok(None);
    }

    // Normalize SSH URLs to HTTPS: git@github.com:user/repo.git -> https://github.com/user/repo
    let normalized = if url.starts_with("git@") {
        url.trim_start_matches("git@")
            .replacen(':', "/", 1)
            .trim_end_matches(".git")
            .to_string()
            .replace("//", "/")
    } else {
        url.trim_end_matches(".git").to_string()
    };

    let https_url = if normalized.starts_with("https://") || normalized.starts_with("http://") {
        normalized
    } else {
        format!("https://{}", normalized)
    };

    Ok(Some(https_url))
}


fn derive_repo_slug(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches('/');
    let after_last = trimmed
        .rsplit(|c: char| c == '/' || c == ':')
        .next()?
        .to_string();
    let slug = after_last.trim_end_matches(".git").to_string();
    if slug.is_empty() { None } else { Some(slug) }
}

#[derive(serde::Serialize)]
pub struct CloneResult {
    pub target_path: String,
    pub slug: String,
}

/// Clone a git repo into `<parent_dir>/<slug>`. Returns the target path so the
/// frontend can open it as a workspace.
///
/// `depth` options:
///   - "shallow": `--depth 1 --single-branch` (default; fastest, lowest disk)
///   - "single":  `--single-branch` (default branch history, no other branches)
///   - "full":    no depth/branch flags (everything)
#[tauri::command]
pub async fn git_clone(
    url: String,
    parent_dir: String,
    folder_name: Option<String>,
    depth: Option<String>,
) -> Result<CloneResult, String> {
    let slug = folder_name
        .and_then(|s| if s.trim().is_empty() { None } else { Some(s.trim().to_string()) })
        .or_else(|| derive_repo_slug(&url))
        .ok_or_else(|| "Could not derive a folder name from the URL".to_string())?;

    // Validate parent dir
    let parent = std::path::Path::new(&parent_dir);
    if !parent.is_dir() {
        return Err(format!("Parent directory does not exist: {}", parent_dir));
    }
    let target = parent.join(&slug);
    if target.exists() {
        return Err(format!(
            "Target already exists: {}. Pick a different folder name.",
            target.display()
        ));
    }

    let mut flags: Vec<&str> = Vec::new();
    match depth.as_deref().unwrap_or("shallow") {
        "full" => {}
        "single" => {
            flags.push("--single-branch");
        }
        _ => {
            // shallow (default)
            flags.push("--depth");
            flags.push("1");
            flags.push("--single-branch");
        }
    }

    // Use a login shell so PATH finds git even when launched from Finder.
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let flags_str = if flags.is_empty() {
        String::new()
    } else {
        format!(" {}", flags.join(" "))
    };
    let cmd = format!(
        "git clone{} {} {}",
        flags_str,
        shell_escape(&url),
        shell_escape(&target.to_string_lossy())
    );
    let output = tokio::process::Command::new(&shell)
        .arg("-l")
        .arg("-c")
        .arg(&cmd)
        .output()
        .await
        .map_err(|e| format!("Failed to spawn git clone: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        return Err(format!(
            "git clone failed:\n{}\n{}",
            stderr.trim(),
            stdout.trim()
        )
        .trim()
        .to_string());
    }

    Ok(CloneResult {
        target_path: target.to_string_lossy().to_string(),
        slug,
    })
}

fn shell_escape(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "/_.:-@+=".contains(c)) {
        s.to_string()
    } else {
        let escaped = s.replace('\'', "'\\''");
        format!("'{}'", escaped)
    }
}

