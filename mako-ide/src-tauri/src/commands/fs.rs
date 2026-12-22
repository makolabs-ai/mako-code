use crate::services::file_watcher::WatcherState;
use std::fs;
use std::path::Path;
use tauri::Manager;

#[derive(serde::Serialize, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub extension: Option<String>,
    pub children: Option<Vec<FileEntry>>,
}

#[tauri::command]
pub async fn read_dir(path: String) -> Result<Vec<FileEntry>, String> {
    tokio::task::spawn_blocking(move || {
        let dir_path = Path::new(&path);

        if !dir_path.exists() {
            return Err(format!("Directory does not exist: {}", path));
        }

        if !dir_path.is_dir() {
            return Err(format!("Path is not a directory: {}", path));
        }

        let mut entries: Vec<FileEntry> = Vec::new();

        let read_result = fs::read_dir(dir_path).map_err(|e| format!("Failed to read directory: {}", e))?;

        for entry_res in read_result {
            let entry = match entry_res {
                Ok(e) => e,
                Err(_) => continue,
            };
            let file_name = entry.file_name().to_string_lossy().to_string();

            // Skip noisy system/build directories (keep useful dotfiles visible via search/tools)
            if file_name.starts_with('.') {
                continue;
            }
            if file_name == "node_modules" || file_name == "target" || file_name == "dist" {
                continue;
            }

            let is_dir = entry
                .file_type()
                .map(|t| t.is_dir())
                .unwrap_or_else(|_| entry.metadata().map(|m| m.is_dir()).unwrap_or(false));
            let file_path = entry.path().to_string_lossy().to_string();
            let extension = if is_dir {
                None
            } else {
                entry
                    .path()
                    .extension()
                    .map(|ext| ext.to_string_lossy().to_string())
            };

            entries.push(FileEntry {
                name: file_name,
                path: file_path,
                is_dir,
                extension,
                children: None,
            });
        }

        // Sort: directories first, then alphabetical by name (case-insensitive)
        entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        });

        Ok(entries)
    })
    .await
    .map_err(|e| format!("Directory read task failed: {}", e))?
}

#[tauri::command]
pub fn read_file(path: String) -> Result<String, String> {
    let file_path = Path::new(&path);

    if !file_path.exists() {
        return Err(format!("File does not exist: {}", path));
    }

    if !file_path.is_file() {
        return Err(format!("Path is not a file: {}", path));
    }

    fs::read_to_string(file_path).map_err(|e| format!("Failed to read file: {}", e))
}

#[tauri::command]
pub fn write_file(path: String, content: String) -> Result<(), String> {
    let file_path = Path::new(&path);

    // Ensure parent directory exists
    if let Some(parent) = file_path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create parent directories: {}", e))?;
        }
    }

    fs::write(file_path, content).map_err(|e| format!("Failed to write file: {}", e))
}

#[tauri::command]
pub fn create_file(path: String) -> Result<(), String> {
    let file_path = Path::new(&path);

    if file_path.exists() {
        return Err(format!("File already exists: {}", path));
    }

    // Ensure parent directory exists
    if let Some(parent) = file_path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create parent directories: {}", e))?;
        }
    }

    fs::File::create(file_path).map_err(|e| format!("Failed to create file: {}", e))?;
    Ok(())
}

#[tauri::command]
pub fn create_dir(path: String) -> Result<(), String> {
    let dir_path = Path::new(&path);

    if dir_path.exists() {
        return Err(format!("Directory already exists: {}", path));
    }

    fs::create_dir_all(dir_path).map_err(|e| format!("Failed to create directory: {}", e))
}

#[tauri::command]
pub fn rename_entry(old_path: String, new_path: String) -> Result<(), String> {
    let old = Path::new(&old_path);
    let new = Path::new(&new_path);

    if !old.exists() {
        return Err(format!("Source path does not exist: {}", old_path));
    }

    if new.exists() {
        return Err(format!("Destination path already exists: {}", new_path));
    }

    fs::rename(old, new).map_err(|e| format!("Failed to rename: {}", e))
}

#[tauri::command]
pub fn delete_entry(path: String) -> Result<(), String> {
    let entry_path = Path::new(&path);

    if !entry_path.exists() {
        return Err(format!("Path does not exist: {}", path));
    }

    if entry_path.is_dir() {
        fs::remove_dir_all(entry_path).map_err(|e| format!("Failed to delete directory: {}", e))
    } else {
        fs::remove_file(entry_path).map_err(|e| format!("Failed to delete file: {}", e))
    }
}

#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Failed to reveal in Finder: {}", e))?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", &path))
            .spawn()
            .map_err(|e| format!("Failed to reveal in Explorer: {}", e))?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(Path::new(&path).parent().unwrap_or(Path::new(&path)).to_string_lossy().to_string())
            .spawn()
            .map_err(|e| format!("Failed to reveal in file manager: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn paste_file(
    target_dir: String,
    file_name: String,
    contents: Vec<u8>,
) -> Result<String, String> {
    let dir = Path::new(&target_dir);
    if !dir.is_dir() {
        return Err(format!("Target directory does not exist: {}", target_dir));
    }
    let dest = dir.join(&file_name);
    if dest.exists() {
        return Err(format!("File already exists: {}", dest.display()));
    }
    tokio::fs::write(&dest, &contents)
        .await
        .map_err(|e| format!("Failed to write file: {}", e))?;
    Ok(dest.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn watch_dir(
    path: String,
    window: tauri::Window,
) -> Result<(), String> {
    let app = window.app_handle().clone();
    let label = window.label().to_string();
    tokio::task::spawn_blocking(move || {
        let watcher_state = app.state::<WatcherState>();
        crate::services::file_watcher::start_watching(&app, &watcher_state, &path, &label)
    })
    .await
    .map_err(|e| format!("Watcher task failed: {}", e))?
}

#[derive(serde::Serialize)]
pub struct ImageDataPayload {
    pub data_url: String,
    pub mime: String,
    pub bytes: usize,
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

#[tauri::command]
pub async fn read_image_data_url(path: String) -> Result<ImageDataPayload, String> {
    tokio::task::spawn_blocking(move || {
        const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;
        let p = Path::new(&path);
        let meta = fs::metadata(p).map_err(|e| format!("Failed to stat image: {}", e))?;
        if meta.len() > MAX_IMAGE_BYTES {
            return Err(format!("Image is too large to preview ({:.1} MB, max 25 MB)", meta.len() as f64 / 1_048_576.0));
        }

        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();

        let (raw_bytes, mime): (Vec<u8>, &'static str) = match ext.as_str() {
            "png" => (fs::read(p).map_err(|e| format!("Failed to read image: {}", e))?, "image/png"),
            "jpg" | "jpeg" => (fs::read(p).map_err(|e| format!("Failed to read image: {}", e))?, "image/jpeg"),
            "webp" => (fs::read(p).map_err(|e| format!("Failed to read image: {}", e))?, "image/webp"),
            "gif" => (fs::read(p).map_err(|e| format!("Failed to read image: {}", e))?, "image/gif"),
            "svg" => (fs::read(p).map_err(|e| format!("Failed to read image: {}", e))?, "image/svg+xml"),
            "bmp" => (fs::read(p).map_err(|e| format!("Failed to read image: {}", e))?, "image/bmp"),
            "ico" => (fs::read(p).map_err(|e| format!("Failed to read image: {}", e))?, "image/x-icon"),
            "avif" => (fs::read(p).map_err(|e| format!("Failed to read image: {}", e))?, "image/avif"),
            "heic" | "heif" | "tif" | "tiff" => {
                #[cfg(target_os = "macos")]
                {
                    let tmp_out = std::env::temp_dir().join(format!(
                        "mako_preview_{}.jpg",
                        uuid::Uuid::new_v4()
                    ));
                    let status = std::process::Command::new("/usr/bin/sips")
                        .args(["-s", "format", "jpeg", "-s", "formatOptions", "88"])
                        .arg(p)
                        .arg("--out")
                        .arg(&tmp_out)
                        .output()
                        .map_err(|e| format!("Failed to run macOS sips converter: {}", e))?;
                    if !status.status.success() {
                        let _ = fs::remove_file(&tmp_out);
                        return Err(format!(
                            "Failed to convert {} image: {}",
                            ext.to_uppercase(),
                            String::from_utf8_lossy(&status.stderr).trim()
                        ));
                    }
                    let converted = fs::read(&tmp_out)
                        .map_err(|e| format!("Failed to read converted preview: {}", e));
                    let _ = fs::remove_file(&tmp_out);
                    (converted?, "image/jpeg")
                }
                #[cfg(not(target_os = "macos"))]
                {
                    return Err(format!("{} preview requires macOS sips conversion", ext.to_uppercase()));
                }
            }
            _ => return Err(format!("Unsupported image format: .{}", ext)),
        };

        let original_size = meta.len() as usize;
        let b64 = base64_encode(&raw_bytes);
        Ok(ImageDataPayload {
            data_url: format!("data:{};base64,{}", mime, b64),
            mime: mime.to_string(),
            bytes: original_size,
        })
    })
    .await
    .map_err(|e| format!("Image load task failed: {}", e))?
}

#[derive(serde::Serialize)]
pub struct PdfDataPayload {
    pub base64: String,
    pub bytes: usize,
}

#[tauri::command]
pub async fn read_pdf_base64(path: String) -> Result<PdfDataPayload, String> {
    tokio::task::spawn_blocking(move || {
        const MAX_PDF_BYTES: u64 = 50 * 1024 * 1024;
        let p = Path::new(&path);
        let meta = fs::metadata(p).map_err(|e| format!("Failed to stat PDF: {}", e))?;
        if meta.len() > MAX_PDF_BYTES {
            return Err(format!(
                "PDF is too large to preview in-editor ({:.1} MB, max 50 MB)",
                meta.len() as f64 / 1_048_576.0
            ));
        }
        let raw = fs::read(p).map_err(|e| format!("Failed to read PDF: {}", e))?;
        let bytes = raw.len();
        Ok(PdfDataPayload {
            base64: base64_encode(&raw),
            bytes,
        })
    })
    .await
    .map_err(|e| format!("PDF load task failed: {}", e))?
}

#[tauri::command]
pub fn open_in_default_app(path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {}", e))?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &path])
            .spawn()
            .map_err(|e| format!("Failed to open file: {}", e))?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {}", e))?;
    }
    Ok(())
}

/// Returns true when WebKit SpeechRecognition / getUserMedia can safely run
/// without macOS TCC aborting the process with SIGABRT.
/// On macOS, TCC checks the Info.plist of the responsible app bundle; bare
/// `cargo run` / `tauri dev` binaries inherit the parent terminal/IDE's
/// responsible-process identity (which lacks NSSpeechRecognitionUsageDescription),
/// causing an immediate kernel SIGABRT. Bundled `.app` builds pass TCC cleanly.
#[tauri::command]
pub fn can_use_webview_speech() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}
