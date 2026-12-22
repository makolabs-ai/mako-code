use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Once;

static MIGRATE_ONCE: Once = Once::new();

fn copy_dir_missing(src: &Path, dst: &Path) {
    let Ok(entries) = fs::read_dir(src) else { return };
    let _ = fs::create_dir_all(dst);
    for entry in entries.flatten() {
        let s = entry.path();
        let d = dst.join(entry.file_name());
        if s.is_dir() {
            copy_dir_missing(&s, &d);
        } else if !d.exists() {
            let _ = fs::copy(&s, &d);
        }
    }
}

/// Idempotently copy legacy `~/.clif` settings, API keys, and chat sessions
/// into `~/.mako` if not already present (leaving `~/.clif` untouched as backup).
pub fn migrate_legacy_clif_dir_once() {
    MIGRATE_ONCE.call_once(|| {
        let Some(home) = get_home_dir() else { return };
        let legacy = home.join(".clif");
        let target = home.join(".mako");
        if legacy.is_dir() {
            copy_dir_missing(&legacy, &target);
        }
    });
}

/// Canonical Mako Code user data directory (`~/.mako`), auto-migrating from
/// legacy `~/.clif` on first access so no saved sessions or keys are lost.
pub fn mako_config_dir() -> Option<PathBuf> {
    migrate_legacy_clif_dir_once();
    Some(get_home_dir()?.join(".mako"))
}

/// Get the path to the settings file
fn get_settings_path() -> Result<PathBuf, String> {
    let config_dir = mako_config_dir().ok_or_else(|| "Could not determine home directory".to_string())?;
    if !config_dir.exists() {
        fs::create_dir_all(&config_dir)
            .map_err(|e| format!("Failed to create config directory: {}", e))?;
    }
    Ok(config_dir.join("settings.json"))
}

/// Helper to get the home directory cross-platform
fn get_home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        std::env::var("HOME").ok().map(PathBuf::from)
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var("USERPROFILE").ok().map(PathBuf::from)
    }
    #[cfg(target_os = "linux")]
    {
        std::env::var("HOME").ok().map(PathBuf::from)
    }
}

#[tauri::command]
pub fn get_settings() -> Result<serde_json::Value, String> {
    let settings_path = get_settings_path()?;

    if !settings_path.exists() {
        // Return default settings
        return Ok(serde_json::json!({
            "theme": "dark",
            "fontSize": 14,
            "fontFamily": "JetBrains Mono, Fira Code, monospace",
            "tabSize": 4,
            "wordWrap": false,
            "minimap": true,
            "lineNumbers": true,
            "aiProvider": "openrouter",
            "aiModel": "anthropic/claude-sonnet-4",
            "autoSave": true,
            "autoSaveDelay": 1000,
        }));
    }

    let content = fs::read_to_string(&settings_path)
        .map_err(|e| format!("Failed to read settings: {}", e))?;

    let settings: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| format!("Failed to parse settings: {}", e))?;

    Ok(settings)
}

#[tauri::command]
pub fn set_settings(settings: serde_json::Value) -> Result<(), String> {
    let settings_path = get_settings_path()?;

    let content = serde_json::to_string_pretty(&settings)
        .map_err(|e| format!("Failed to serialize settings: {}", e))?;

    fs::write(&settings_path, content)
        .map_err(|e| format!("Failed to write settings: {}", e))?;

    Ok(())
}

/// Save agent chat history for a given workspace project (async, atomic write
/// via temp file + rename so crashes never corrupt saved sessions).
#[tauri::command]
pub async fn save_agent_history(workspace_dir: String, data: serde_json::Value) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let config_dir = mako_config_dir().ok_or("Could not determine home directory")?;
        let sessions_dir = config_dir.join("agent_sessions");
        fs::create_dir_all(&sessions_dir)
            .map_err(|e| format!("Failed to create sessions dir: {}", e))?;

        let key = format!("{:x}", md5_hash(&workspace_dir));
        let path = sessions_dir.join(format!("{}.json", key));
        let tmp_path = sessions_dir.join(format!("{}.json.tmp", key));

        let content = serde_json::to_string(&data)
            .map_err(|e| format!("Failed to serialize: {}", e))?;
        fs::write(&tmp_path, content)
            .map_err(|e| format!("Failed to write temp session: {}", e))?;
        fs::rename(&tmp_path, &path)
            .map_err(|e| format!("Failed to finalize session write: {}", e))?;

        Ok(())
    })
    .await
    .map_err(|e| format!("Save session task failed: {}", e))?
}

/// Load agent chat history for a given workspace project (async, non-blocking).
#[tauri::command]
pub async fn load_agent_history(workspace_dir: String) -> Option<serde_json::Value> {
    tokio::task::spawn_blocking(move || {
        let config_dir = mako_config_dir()?;
        let key = format!("{:x}", md5_hash(&workspace_dir));
        let path = config_dir.join("agent_sessions").join(format!("{}.json", key));
        let content = fs::read_to_string(path).ok()?;
        serde_json::from_str(&content).ok()
    })
    .await
    .ok()
    .flatten()
}

fn archive_path_for(workspace_dir: &str, tab_id: &str) -> Option<PathBuf> {
    let config_dir = mako_config_dir()?;
    let key = format!("{:x}", md5_hash(workspace_dir));
    let safe_tab: String = tab_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(48)
        .collect();
    let tab_part = if safe_tab.is_empty() { "default".to_string() } else { safe_tab };
    Some(
        config_dir
            .join("agent_sessions")
            .join(format!("{}_{}.archive.jsonl", key, tab_part)),
    )
}

#[derive(serde::Serialize)]
pub struct ArchivePage {
    pub messages: Vec<serde_json::Value>,
    pub remaining: usize,
    pub total: usize,
}

/// Append older visible chat messages to an on-disk JSONL archive so long chats
/// stay lean in JS heap RAM without losing scrollable history.
#[tauri::command]
pub async fn append_agent_archive(
    workspace_dir: String,
    tab_id: String,
    messages: Vec<serde_json::Value>,
) -> Result<usize, String> {
    tokio::task::spawn_blocking(move || {
        use std::io::Write;
        let path = archive_path_for(&workspace_dir, &tab_id)
            .ok_or("Could not determine home directory")?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create sessions dir: {}", e))?;
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("Failed to open archive: {}", e))?;
        for msg in &messages {
            let line = serde_json::to_string(msg)
                .map_err(|e| format!("Failed to serialize archived msg: {}", e))?;
            writeln!(file, "{}", line)
                .map_err(|e| format!("Failed to write archive line: {}", e))?;
        }
        let total = fs::read_to_string(&path)
            .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(messages.len());
        Ok(total)
    })
    .await
    .map_err(|e| format!("Archive append task failed: {}", e))?
}

/// Load a page of archived messages counting backward from the end of the JSONL archive.
#[tauri::command]
pub async fn load_agent_archive_page(
    workspace_dir: String,
    tab_id: String,
    offset_from_end: usize,
    limit: usize,
) -> Result<ArchivePage, String> {
    tokio::task::spawn_blocking(move || {
        let Some(path) = archive_path_for(&workspace_dir, &tab_id) else {
            return Ok(ArchivePage { messages: vec![], remaining: 0, total: 0 });
        };
        if !path.exists() {
            return Ok(ArchivePage { messages: vec![], remaining: 0, total: 0 });
        }
        let content = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read archive: {}", e))?;
        let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
        let total = lines.len();
        let end = total.saturating_sub(offset_from_end);
        let start = end.saturating_sub(limit);
        let mut messages = Vec::with_capacity(end.saturating_sub(start));
        for line in &lines[start..end] {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
                messages.push(v);
            }
        }
        Ok(ArchivePage {
            messages,
            remaining: start,
            total,
        })
    })
    .await
    .map_err(|e| format!("Archive load task failed: {}", e))?
}

/// Simple deterministic hash for workspace path → filename
fn md5_hash(s: &str) -> u64 {
    let mut hash: u64 = 14695981039346656037;
    for byte in s.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    hash
}
