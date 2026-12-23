use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use serde_json::Value;
use tauri::{AppHandle, Emitter, State};

// ─── Types ───────────────────────────────────────────────────────────────────

#[derive(Debug)]
struct LspProcess {
    child: Child,
    stdin: ChildStdin,
}

#[derive(Default)]
pub struct LspState {
    processes: Mutex<HashMap<String, LspProcess>>,
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

/// Resolved server invocation: `(binary, args, optional_pythonpath)`.
struct ServerSpec {
    bin: String,
    args: Vec<String>,
    pythonpath: Option<String>,
}

/// Resolve the Mako language server binary (`mako-lsp` on PATH, or `python3 -m compiler.lsp_server`).
fn resolve_mako_server(workspace_root: &str) -> Option<ServerSpec> {
    if server_available("mako-lsp") {
        return Some(ServerSpec {
            bin: "mako-lsp".to_string(),
            args: vec![],
            pythonpath: None,
        });
    }

    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if !workspace_root.is_empty() {
        candidates.push(std::path::PathBuf::from(workspace_root));
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(std::path::PathBuf::from(home).join("makolabs-ai").join("mako-lang"));
    }

    if server_available("python3") {
        for dir in candidates {
            if dir.join("compiler").join("lsp_server.py").is_file() {
                return Some(ServerSpec {
                    bin: "python3".to_string(),
                    args: vec!["-m".to_string(), "compiler.lsp_server".to_string()],
                    pythonpath: Some(dir.to_string_lossy().to_string()),
                });
            }
        }
    }

    if server_available("mako") {
        return Some(ServerSpec {
            bin: "mako".to_string(),
            args: vec!["lsp".to_string()],
            pythonpath: None,
        });
    }

    None
}

/// Detect which language server binary to use for a given language ID.
fn server_command(language: &str, workspace_root: &str) -> Option<ServerSpec> {
    if language == "mako" {
        return resolve_mako_server(workspace_root);
    }
    let (bin, args): (&str, Vec<&str>) = match language {
        "typescript" | "javascript" | "typescriptreact" | "javascriptreact" => {
            ("typescript-language-server", vec!["--stdio"])
        }
        "rust" => ("rust-analyzer", vec![]),
        "python" => ("pylsp", vec![]),
        "go" => ("gopls", vec!["serve"]),
        "css" | "scss" | "less" => ("vscode-css-language-server", vec!["--stdio"]),
        "html" => ("vscode-html-language-server", vec!["--stdio"]),
        "json" => ("vscode-json-language-server", vec!["--stdio"]),
        _ => return None,
    };
    Some(ServerSpec {
        bin: bin.to_string(),
        args: args.into_iter().map(|s| s.to_string()).collect(),
        pythonpath: None,
    })
}

/// Check whether a language server binary is available on PATH.
fn server_available(bin: &str) -> bool {
    which::which(bin).is_ok()
}

/// Encode a JSON-RPC message as LSP framed bytes.
fn encode_message(msg: &Value) -> Vec<u8> {
    let body = msg.to_string();
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut out = header.into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// Spawn a reader thread that forwards server → client messages as Tauri events.
fn spawn_reader(language: String, stdout: ChildStdout, app: AppHandle) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            // Read Content-Length header
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                break; // EOF
            }
            let header = header.trim().to_string();
            if header.is_empty() {
                continue;
            }

            // Parse content length
            let len: usize = if let Some(rest) = header.strip_prefix("Content-Length: ") {
                rest.parse().unwrap_or(0)
            } else {
                continue;
            };

            // Consume the blank line between header and body
            let mut blank = String::new();
            if reader.read_line(&mut blank).unwrap_or(0) == 0 {
                break;
            }

            // Read exactly `len` bytes of JSON body
            let mut body = vec![0u8; len];
            use std::io::Read;
            if reader.read_exact(&mut body).is_err() {
                break;
            }

            if let Ok(text) = String::from_utf8(body) {
                // Emit to frontend as "lsp-message" with the language as prefix
                let event = format!("lsp-message-{}", language);
                let _ = app.emit(&event, text);
            }
        }
    });
}

// ─── Tauri Commands ──────────────────────────────────────────────────────────

/// Start a language server for the given language and workspace root.
/// Returns the list of capabilities reported by the server after initialize.
#[tauri::command]
pub async fn lsp_start(
    language: String,
    workspace_root: String,
    app: AppHandle,
    state: State<'_, LspState>,
) -> Result<String, String> {
    let mut processes = state.processes.lock().unwrap();

    // Already running?
    if processes.contains_key(&language) {
        return Ok("already_running".to_string());
    }

    let spec = server_command(&language, &workspace_root)
        .ok_or_else(|| format!("No language server configured for '{}'", language))?;

    if !server_available(&spec.bin) {
        return Err(format!(
            "Language server '{}' not found. Install it to enable LSP for {}.",
            spec.bin, language
        ));
    }

    let mut cmd = Command::new(&spec.bin);
    cmd.args(&spec.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(pp) = &spec.pythonpath {
        cmd.env("PYTHONPATH", pp);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn '{}': {}", spec.bin, e))?;

    let stdout = child.stdout.take().unwrap();
    let stdin = child.stdin.take().unwrap();

    // Spawn background reader thread
    spawn_reader(language.clone(), stdout, app.clone());

    // Send LSP initialize request
    let init_msg = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "processId": std::process::id(),
            "rootUri": format!("file://{}", workspace_root),
            "capabilities": {
                "textDocument": {
                    "completion": {
                        "completionItem": {
                            "snippetSupport": true,
                            "documentationFormat": ["plaintext", "markdown"]
                        }
                    },
                    "hover": {
                        "contentFormat": ["plaintext", "markdown"]
                    },
                    "definition": {},
                    "references": {},
                    "documentSymbol": {},
                    "publishDiagnostics": {
                        "relatedInformation": true
                    },
                    "signatureHelp": {
                        "signatureInformation": {
                            "documentationFormat": ["plaintext", "markdown"]
                        }
                    },
                    "rename": {},
                    "codeAction": {}
                },
                "workspace": {
                    "workspaceFolders": true,
                    "symbol": {}
                }
            },
            "workspaceFolders": [{
                "uri": format!("file://{}", workspace_root),
                "name": std::path::Path::new(&workspace_root)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("workspace")
            }]
        }
    });

    let mut process = LspProcess { child, stdin };
    let encoded = encode_message(&init_msg);
    process
        .stdin
        .write_all(&encoded)
        .map_err(|e| format!("Failed to write to LSP stdin: {}", e))?;

    processes.insert(language.clone(), process);
    Ok("started".to_string())
}

/// Send a JSON-RPC message to the language server for the given language.
#[tauri::command]
pub async fn lsp_send(
    language: String,
    message: String,
    state: State<'_, LspState>,
) -> Result<(), String> {
    let mut processes = state.processes.lock().unwrap();
    let process = processes
        .get_mut(&language)
        .ok_or_else(|| format!("No LSP running for '{}'", language))?;

    let msg: Value = serde_json::from_str(&message)
        .map_err(|e| format!("Invalid JSON-RPC message: {}", e))?;

    let encoded = encode_message(&msg);
    process
        .stdin
        .write_all(&encoded)
        .map_err(|e| format!("LSP write error: {}", e))?;

    Ok(())
}

/// Stop the language server for the given language.
#[tauri::command]
pub async fn lsp_stop(
    language: String,
    state: State<'_, LspState>,
) -> Result<(), String> {
    let mut processes = state.processes.lock().unwrap();
    if let Some(mut process) = processes.remove(&language) {
        let _ = process.child.kill();
    }
    Ok(())
}

/// Check which language servers are installed on this machine.
#[tauri::command]
pub async fn lsp_check_servers() -> Result<HashMap<String, bool>, String> {
    let servers = vec![
        ("typescript", "typescript-language-server"),
        ("rust", "rust-analyzer"),
        ("python", "pylsp"),
        ("go", "gopls"),
        ("css", "vscode-css-language-server"),
        ("html", "vscode-html-language-server"),
        ("json", "vscode-json-language-server"),
    ];

    let mut result = HashMap::new();
    for (lang, bin) in servers {
        result.insert(lang.to_string(), server_available(bin));
    }
    result.insert("mako".to_string(), resolve_mako_server("").is_some());
    Ok(result)
}
