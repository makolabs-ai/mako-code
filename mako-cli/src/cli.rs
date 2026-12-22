use clap::{Parser, ValueEnum};
use std::path::PathBuf;
use crate::ui;

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------

#[derive(Clone, ValueEnum, Debug)]
pub(crate) enum Backend {
    /// Auto-detect: try api -> ollama -> stub
    Auto,
    /// OpenAI-compatible API (Mako Labs, New-API, OneAPI, LiteLLM, OpenRouter, OpenAI, Anthropic)
    #[value(alias = "openai-compatible", alias = "mako")]
    Api,
    /// Ollama local server
    Ollama,
    /// Testing stub (no model)
    Stub,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Autonomy {
    /// Show diff, ask Y/n before each write/edit
    Suggest,
    /// Show diff, apply automatically
    AutoEdit,
    /// Apply silently
    FullAuto,
}

impl std::fmt::Display for Autonomy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Autonomy::Suggest => write!(f, "suggest"),
            Autonomy::AutoEdit => write!(f, "auto-edit"),
            Autonomy::FullAuto => write!(f, "full-auto"),
        }
    }
}

#[derive(Parser)]
#[command(
    name = "mako",
    version = env!("CARGO_PKG_VERSION"),
    about = "Mako CLI — AI coding assistant",
    long_about = "AI coding assistant with tool-calling agent loop.\n\
        Works with any OpenAI-compatible API, Ollama, or local models.\n\
        Runs in any terminal."
)]
pub(crate) struct Cli {
    /// Backend to use
    #[arg(long, value_enum, default_value = "auto")]
    pub(crate) backend: Backend,

    /// API base URL (supports any OpenAI-compatible gateway: Mako Labs, New-API, OneAPI, LiteLLM)
    #[arg(long, alias = "base-url", env = "MAKO_API_URL")]
    pub(crate) api_url: Option<String>,

    /// API key
    #[arg(long, env = "MAKO_API_KEY")]
    pub(crate) api_key: Option<String>,

    /// Model name for API calls
    #[arg(long, alias = "model", env = "MAKO_API_MODEL")]
    pub(crate) api_model: Option<String>,

    /// Response language (e.g. auto, en, zh, zh-CN, zh-TW, ja, ko, es)
    #[arg(long, env = "MAKO_LANG")]
    pub(crate) lang: Option<String>,

    /// Working directory (defaults to cwd)
    #[arg(long, short = 'w')]
    pub(crate) workspace: Option<PathBuf>,

    /// Max tokens to generate per response
    #[arg(long, default_value = "4096")]
    pub(crate) max_tokens: usize,

    /// Non-interactive: run a single prompt and exit
    #[arg(long, short = 'p')]
    pub(crate) prompt: Option<String>,

    /// Autonomy level for file edits: suggest, auto-edit
    #[arg(long, default_value = "auto-edit")]
    pub(crate) autonomy: String,

    /// Command approval policy: ask (Ask Each) or semi-auto (Guarded + Seatbelt sandbox)
    #[arg(long, default_value = "ask")]
    pub(crate) approval: String,

    /// Resume a previous session by ID
    #[arg(long)]
    pub(crate) resume: Option<String>,
}


// ---------------------------------------------------------------------------
// Slash commands help
// ---------------------------------------------------------------------------

pub(crate) fn print_help() {
    println!();
    println!("  {}{}Commands{}", ui::BOLD, ui::WHITE, ui::RESET);
    println!(
        "  {}Type any coding task and Mako CLI will solve it.{}",
        ui::DIM,
        ui::RESET
    );
    println!();

    // Session group
    println!(
        "  {}{}\u{25c6} Session{}",
        ui::BOLD,
        ui::BRIGHT_CYAN,
        ui::RESET
    );
    let session_cmds = [
        ("new", "Start a new conversation"),
        ("sessions", "List saved sessions"),
        ("resume", "Resume a saved session"),
        ("cost", "Show token usage and cost"),
        ("clear", "Clear screen"),
        ("quit", "Exit Mako CLI"),
    ];
    for (cmd, desc) in &session_cmds {
        println!(
            "    {}{}{:<12}{} {}{}{}",
            ui::BOLD,
            ui::BRIGHT_CYAN,
            cmd,
            ui::RESET,
            ui::DIM,
            desc,
            ui::RESET
        );
    }
    println!();

    // Workspace group
    println!(
        "  {}{}\u{25c6} Workspace{}",
        ui::BOLD,
        ui::BRIGHT_MAGENTA,
        ui::RESET
    );
    let workspace_cmds = [
        ("pwd", "Print current workspace directory"),
        ("cd <dir>", "Change workspace directory"),
        ("add <file>", "Add file to context"),
        ("drop <file>", "Remove file from context"),
        ("context", "Show context files"),
    ];
    for (cmd, desc) in &workspace_cmds {
        println!(
            "    {}{}{:<12}{} {}{}{}",
            ui::BOLD,
            ui::BRIGHT_MAGENTA,
            cmd,
            ui::RESET,
            ui::DIM,
            desc,
            ui::RESET
        );
    }
    println!();

    // Tools group
    println!(
        "  {}{}\u{25c6} Settings{}",
        ui::BOLD,
        ui::BRIGHT_YELLOW,
        ui::RESET
    );
    let tools_cmds = [
        ("mode", "Switch file-edit autonomy level"),
        ("approval", "Switch command approval mode (ask / semi-auto)"),
        ("lang", "Switch response language (auto, en, zh-CN, ja, ...)"),
        ("backend", "Show current backend"),
        ("config", "Re-run provider setup"),
    ];
    for (cmd, desc) in &tools_cmds {
        println!(
            "    {}{}{:<12}{} {}{}{}",
            ui::BOLD,
            ui::BRIGHT_YELLOW,
            cmd,
            ui::RESET,
            ui::DIM,
            desc,
            ui::RESET
        );
    }
    println!();

    // Update group
    println!(
        "  {}{}\u{25c6} Updates{}",
        ui::BOLD,
        ui::BRIGHT_BLUE,
        ui::RESET
    );
    let update_cmds = [
        ("update", "Check for and install updates"),
        ("version", "Show current version"),
    ];
    for (cmd, desc) in &update_cmds {
        println!(
            "    {}{}{:<12}{} {}{}{}",
            ui::BOLD,
            ui::BRIGHT_BLUE,
            cmd,
            ui::RESET,
            ui::DIM,
            desc,
            ui::RESET
        );
    }
    println!();

    // Git group
    println!(
        "  {}{}\u{25c6} Git{}",
        ui::BOLD,
        ui::BRIGHT_GREEN,
        ui::RESET
    );
    let git_cmds = [
        ("status", "Git status"),
        ("undo", "Undo last Mako CLI commit"),
    ];
    for (cmd, desc) in &git_cmds {
        println!(
            "    {}{}{:<12}{} {}{}{}",
            ui::BOLD,
            ui::BRIGHT_GREEN,
            cmd,
            ui::RESET,
            ui::DIM,
            desc,
            ui::RESET
        );
    }

    println!();
    println!(
        "  {}{}Tip:{} {}{}{} to expand diffs in auto-edit mode",
        ui::BOLD,
        ui::WHITE,
        ui::RESET,
        ui::BOLD,
        "Ctrl+O",
        ui::RESET
    );
    println!();
}

