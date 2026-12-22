//! Mako CLI — AI coding assistant.
//!
//! A TUI that runs in any terminal.
//! Supports multiple backends:
//!   - API: OpenRouter, OpenAI, Anthropic, or any OpenAI-compatible endpoint
//!   - Ollama: local LLM server
//!   - Stub: testing mode (no model needed)
//!
//! Install: cargo install --path mako
//! Usage:
//!   mako                                    # auto-detect backend
//!   mako --backend api --api-model gpt-4o
//!   mako --backend ollama --api-model codellama

mod backend;
mod config;
mod git;
mod repomap;
mod session;
mod tools;
mod ui;
mod update;

mod cli;
mod conversation;
mod runner;

use anyhow::Result;
use clap::Parser;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

pub use cli::Autonomy;
use cli::{print_help, Cli};
use conversation::Conversation;
use runner::{chrono_now, resolve_backend, run_turn};

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn main() -> Result<()> {
    // Ctrl+C handler — ensure clean exit even if raw mode is active
    ctrlc::set_handler(move || {
        // Restore terminal state before exiting
        let _ = crossterm::terminal::disable_raw_mode();
        print!("\x1b[0m"); // reset ANSI
        println!();
        println!("  \x1b[2mInterrupted.\x1b[0m");
        std::process::exit(0);
    })
    .ok();

    let cli = Cli::parse();

    let workspace = cli
        .workspace
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let workspace = workspace.canonicalize().unwrap_or(workspace);
    let mut workspace_str = workspace.to_string_lossy().to_string();

    let mut autonomy = match cli.autonomy.as_str() {
        "suggest" => Autonomy::Suggest,
        "full" | "full-auto" => Autonomy::FullAuto,
        _ => Autonomy::AutoEdit,
    };
    let mut approval_mode = mako_core::guardrails::ApprovalMode::from_str_lossy(&cli.approval);

    let mut lang = cli
        .lang
        .clone()
        .or_else(config::saved_lang)
        .unwrap_or_else(|| "auto".to_string());

    // Non-interactive mode
    if cli.prompt.is_some() {
        let bk = resolve_backend(&cli)?;
        let mut conv = Conversation::new(&workspace_str, &autonomy, &[], &lang);
        let one_shot_sid = session::new_session_id();
        let usage = run_turn(
            &bk,
            &mut conv,
            cli.prompt.as_ref().unwrap(),
            &mut workspace_str,
            &autonomy,
            approval_mode,
            &one_shot_sid,
        )?;
        if usage.prompt_tokens > 0 || usage.completion_tokens > 0 {
            ui::print_usage(usage.prompt_tokens, usage.completion_tokens);
        }
        return Ok(());
    }

    // Interactive mode
    ui::print_logo();
    let mut bk = resolve_backend(&cli)?;

    // Background update check (non-blocking, cached 24h)
    let update_rx = update::check_in_background();
    let mut pending_update: Option<(String, String)> = None;

    let mut context_files: Vec<String> = Vec::new();
    let mut session_prompt_tokens: usize = 0;
    let mut session_completion_tokens: usize = 0;
    let mut session_id = session::new_session_id();

    // Persistent conversation — remembers context across turns
    let mut conv;

    // Resume previous session if requested
    if let Some(ref resume_id) = cli.resume {
        match session::load_session(resume_id) {
            Ok(s) => {
                session_id = s.id.clone();
                workspace_str = s.workspace.clone();
                context_files = s.context_files.clone();
                autonomy = match s.autonomy.as_str() {
                    "suggest" => Autonomy::Suggest,
                    "full-auto" => Autonomy::FullAuto,
                    _ => Autonomy::AutoEdit,
                };
                conv = Conversation {
                    messages: s.messages,
                };
                ui::print_success(&format!("  Resumed session {resume_id}"));
            }
            Err(e) => {
                ui::print_error(&format!("  Cannot resume: {e}"));
                conv = Conversation::new(&workspace_str, &autonomy, &context_files, &lang);
            }
        }
    } else {
        conv = Conversation::new(&workspace_str, &autonomy, &context_files, &lang);
    }

    println!();
    ui::print_banner(
        &workspace_str,
        bk.name(),
        &autonomy.to_string(),
        update::current_version(),
    );

    // Show update notification if the background check found a newer version
    if let Ok(info) = update_rx.try_recv() {
        update::print_update_notification(&info.0);
        pending_update = Some(info);
    }

    let stdin = io::stdin();
    loop {
        ui::print_prompt();

        let mut input = String::new();
        if stdin.lock().read_line(&mut input)? == 0 {
            break;
        }
        let input = input.trim();
        if input.is_empty() {
            continue;
        }

        // Normalize: strip leading `/`, lowercase for command matching
        let cmd = input.trim_start_matches('/').to_lowercase();
        let parts: Vec<&str> = cmd.splitn(2, ' ').collect();

        match parts[0] {
            "quit" | "exit" | "q" => {
                println!("  {}Goodbye.{}", ui::DIM, ui::RESET);
                break;
            }
            "help" | "h" | "?" => {
                print_help();
                continue;
            }
            "new" | "reset" => {
                session_id = session::new_session_id();
                conv = Conversation::new(&workspace_str, &autonomy, &context_files, &lang);
                session_prompt_tokens = 0;
                session_completion_tokens = 0;
                ui::print_dim("  New conversation started.");
                continue;
            }
            "sessions" => {
                let sessions = session::list_sessions();
                if sessions.is_empty() {
                    ui::print_dim("  No saved sessions.");
                } else {
                    println!();
                    println!("  {}Saved sessions{}", ui::BOLD, ui::RESET);
                    for (id, date, preview) in &sessions {
                        println!(
                            "  {}{}{} {}{}{} {}",
                            ui::CYAN,
                            id,
                            ui::RESET,
                            ui::DIM,
                            date,
                            ui::RESET,
                            preview
                        );
                    }
                    println!();
                }
                continue;
            }
            "resume" => {
                let resume_id = if let Some(id) = parts.get(1) {
                    id.trim().to_string()
                } else {
                    // Show sessions and let user pick
                    let sessions = session::list_sessions();
                    if sessions.is_empty() {
                        ui::print_dim("  No saved sessions.");
                        continue;
                    }
                    println!();
                    for (i, (id, date, preview)) in sessions.iter().enumerate() {
                        println!(
                            "  {}{}.{} {}{}{} {} {}",
                            ui::CYAN,
                            i + 1,
                            ui::RESET,
                            ui::DIM,
                            date,
                            ui::RESET,
                            id,
                            preview
                        );
                    }
                    println!();
                    let choice = ui::prompt_input("  Session #:");
                    let idx: usize = match choice.parse::<usize>() {
                        Ok(n) if n >= 1 && n <= sessions.len() => n - 1,
                        _ => {
                            ui::print_error("  Invalid selection.");
                            continue;
                        }
                    };
                    sessions[idx].0.clone()
                };
                match session::load_session(&resume_id) {
                    Ok(s) => {
                        session_id = s.id.clone();
                        workspace_str = s.workspace.clone();
                        context_files = s.context_files.clone();
                        autonomy = match s.autonomy.as_str() {
                            "suggest" => Autonomy::Suggest,
                            "full-auto" => Autonomy::FullAuto,
                            _ => Autonomy::AutoEdit,
                        };
                        conv = Conversation {
                            messages: s.messages,
                        };
                        session_prompt_tokens = 0;
                        session_completion_tokens = 0;
                        ui::print_success(&format!("  Resumed session {resume_id}"));
                    }
                    Err(e) => {
                        ui::print_error(&format!("  Cannot resume: {e}"));
                    }
                }
                continue;
            }
            "pwd" => {
                println!("  {}", workspace_str);
                continue;
            }
            "cd" => {
                if let Some(dir) = parts.get(1) {
                    let dir = dir.trim();
                    let target = if dir.starts_with('/') || dir.starts_with('~') {
                        let expanded = dir.replace('~', &std::env::var("HOME").unwrap_or_default());
                        PathBuf::from(expanded)
                    } else {
                        PathBuf::from(&workspace_str).join(dir)
                    };
                    if target.is_dir() {
                        let canonical = target.canonicalize().unwrap_or(target);
                        workspace_str = canonical.to_string_lossy().to_string();
                        conv = Conversation::new(&workspace_str, &autonomy, &context_files, &lang);
                        context_files.clear();
                        ui::print_success(&format!("  Workspace: {workspace_str}"));
                    } else {
                        ui::print_error(&format!("  Not a directory: {}", target.display()));
                    }
                } else {
                    // cd with no args → go home
                    workspace_str = std::env::var("HOME").unwrap_or_else(|_| ".".into());
                    conv = Conversation::new(&workspace_str, &autonomy, &context_files, &lang);
                    context_files.clear();
                    ui::print_success(&format!("  Workspace: {workspace_str}"));
                }
                continue;
            }
            "add" => {
                if let Some(file) = parts.get(1) {
                    let file = file.trim().to_string();
                    let full = std::path::Path::new(&workspace_str).join(&file);
                    if full.exists() {
                        if !context_files.contains(&file) {
                            context_files.push(file.clone());
                        }
                        ui::print_success(&format!("  Added {file} to context"));
                    } else {
                        ui::print_error(&format!("  File not found: {file}"));
                    }
                } else {
                    ui::print_dim("  Usage: add <file>");
                }
                continue;
            }
            "drop" => {
                if let Some(file) = parts.get(1) {
                    let file = file.trim();
                    context_files.retain(|f| f != file);
                    ui::print_success(&format!("  Dropped {file} from context"));
                } else {
                    ui::print_dim("  Usage: drop <file>");
                }
                continue;
            }
            "context" | "ctx" => {
                let msg_count = conv.messages.len() - 1; // minus system prompt
                if context_files.is_empty() && msg_count == 0 {
                    ui::print_dim("  Empty conversation. No context files.");
                } else {
                    println!();
                    println!(
                        "  {}Conversation:{} {} messages",
                        ui::BOLD,
                        ui::RESET,
                        msg_count
                    );
                    if !context_files.is_empty() {
                        println!("  {}Files:{}", ui::BOLD, ui::RESET);
                        for f in &context_files {
                            println!("    {}{}{}", ui::CYAN, f, ui::RESET);
                        }
                    }
                    println!();
                }
                continue;
            }
            "mode" => {
                let modes = &["suggest", "auto-edit"];
                if let Some(choice) = ui::select_menu("File-edit autonomy:", modes) {
                    autonomy = match choice {
                        0 => Autonomy::Suggest,
                        _ => Autonomy::AutoEdit,
                    };
                    ui::print_success(&format!("  Mode: {autonomy}"));
                }
                continue;
            }
            "approval" => {
                let policies = &[
                    "ask (Ask Each before non-readonly commands)",
                    "semi-auto (Guarded + macOS Seatbelt sandbox)",
                ];
                if let Some(choice) = ui::select_menu("Command approval mode:", policies) {
                    approval_mode = match choice {
                        1 => mako_core::guardrails::ApprovalMode::SemiAuto,
                        _ => mako_core::guardrails::ApprovalMode::AskEach,
                    };
                    ui::print_success(&format!("  Approval: {}", approval_mode.as_str()));
                }
                continue;
            }
            "lang" | "language" => {
                let next_lang = if let Some(arg) = parts.get(1) {
                    Some(arg.trim().to_string())
                } else {
                    let langs = &["auto", "en", "zh-CN", "zh-TW", "ja", "ko", "es"];
                    ui::select_menu("Response language:", langs).map(|i| langs[i].to_string())
                };
                if let Some(new_lang) = next_lang {
                    lang = new_lang;
                    config::save_lang(&lang);
                    // Refresh system prompt so the new language takes effect immediately
                    let fresh = Conversation::new(&workspace_str, &autonomy, &context_files, &lang);
                    if let Some(sys) = fresh.messages.into_iter().next() {
                        if !conv.messages.is_empty() {
                            conv.messages[0] = sys;
                        }
                    }
                    ui::print_success(&format!("  Language: {lang} (saved)"));
                }
                continue;
            }
            "undo" => {
                match git::git_undo(&workspace_str) {
                    Ok(msg) => ui::print_success(&format!("  {msg}")),
                    Err(e) => ui::print_error(&format!("  {e}")),
                }
                continue;
            }
            "status" | "st" => {
                match git::git_status(&workspace_str) {
                    Ok(s) if s.is_empty() => ui::print_dim("  Clean working tree"),
                    Ok(s) => {
                        println!();
                        for line in s.lines() {
                            println!("    {line}");
                        }
                        println!();
                    }
                    Err(e) => ui::print_error(&format!("  {e}")),
                }
                continue;
            }
            "backend" => {
                println!();
                match &bk {
                    backend::ModelBackend::Api { url, model, .. } => {
                        println!("  Backend: {}api{}", ui::CYAN, ui::RESET);
                        println!("  Model:   {}{}{}", ui::CYAN, model, ui::RESET);
                        println!("  URL:     {}{}{}", ui::DIM, url, ui::RESET);
                    }
                    backend::ModelBackend::Stub => {
                        println!("  Backend: {}stub{} (testing)", ui::YELLOW, ui::RESET);
                    }
                }
                println!();
                continue;
            }
            "config" | "setup" => {
                if let Some((key, url, model)) = config::interactive_setup() {
                    let key_opt = if key.is_empty() { None } else { Some(key) };
                    bk = backend::ModelBackend::Api {
                        url: url.clone(),
                        key: key_opt,
                        model: model.clone(),
                        max_tokens: cli.max_tokens,
                    };
                    println!();
                    ui::print_success(&format!(
                        "  Switched to {}{}{} via {}",
                        ui::CYAN,
                        model,
                        ui::RESET,
                        url
                    ));
                }
                println!();
                continue;
            }
            "cost" | "usage" | "tokens" => {
                ui::print_session_cost(session_prompt_tokens, session_completion_tokens);
                continue;
            }
            "update" | "upgrade" => {
                if pending_update.is_none() {
                    ui::print_dim("  Checking for updates...");
                    pending_update = update::check_for_update();
                }
                match &pending_update {
                    Some((version, url)) => match update::perform_update(url, version) {
                        Ok(()) => {}
                        Err(e) => ui::print_error(&e),
                    },
                    None => {
                        ui::print_success(&format!(
                            "  Already on latest version ({})",
                            update::current_version()
                        ));
                    }
                }
                continue;
            }
            "version" | "ver" | "v" => {
                println!(
                    "  {}Mako CLI{} v{}",
                    ui::BOLD,
                    ui::RESET,
                    update::current_version()
                );
                continue;
            }
            "clear" | "cls" => {
                print!("\x1b[2J\x1b[H");
                io::stdout().flush().unwrap();
                ui::print_logo();
                println!();
                ui::print_banner(
                    &workspace_str,
                    bk.name(),
                    &autonomy.to_string(),
                    update::current_version(),
                );
                continue;
            }
            _ => {}
        }

        // It's a message — send to the ongoing conversation
        match run_turn(
            &bk,
            &mut conv,
            input,
            &mut workspace_str,
            &autonomy,
            approval_mode,
            &session_id,
        ) {
            Ok(usage) => {
                if usage.prompt_tokens > 0 || usage.completion_tokens > 0 {
                    ui::print_usage(usage.prompt_tokens, usage.completion_tokens);
                    session_prompt_tokens += usage.prompt_tokens;
                    session_completion_tokens += usage.completion_tokens;
                }
            }
            Err(e) => {
                ui::print_error(&format!("  Error: {e}"));
            }
        }

        // Auto-save session after each turn
        let _ = session::save_session(&session::Session {
            id: session_id.clone(),
            workspace: workspace_str.clone(),
            messages: conv.messages.clone(),
            context_files: context_files.clone(),
            autonomy: autonomy.to_string(),
            created_at: chrono_now(),
        });

        println!();
    }

    Ok(())
}
