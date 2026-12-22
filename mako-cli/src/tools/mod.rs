//! Tool definitions and execution for the Mako CLI agent.

mod fs_tools;
mod schema;
mod search_exec;

pub use schema::tool_definitions;
use fs_tools::{exec_edit_file, exec_find_file, exec_read_file, exec_write_file};
use search_exec::{exec_list_files, exec_run_command, exec_search};
use crate::ui;
use serde::{Deserialize, Serialize};

pub const MAX_TURNS: usize = 25;

/// Tool call from the API response (OpenAI format)
#[derive(Debug, Clone)]
pub struct ApiToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// Parsed tool call
#[derive(Debug, Clone)]
pub enum ToolCall {
    ReadFile {
        path: String,
        offset: Option<usize>,
    },
    FindFile {
        name: String,
        dir: Option<String>,
    },
    WriteFile {
        path: String,
        content: String,
    },
    EditFile {
        path: String,
        old_string: String,
        new_string: String,
    },
    ListFiles {
        path: Option<String>,
    },
    Search {
        query: String,
        path: Option<String>,
    },
    RunCommand {
        command: String,
    },
    ChangeDir {
        path: String,
    },
    Submit {
        summary: String,
    },
}

impl ToolCall {
    /// Whether this tool call is read-only and safe to run in parallel
    pub fn is_read_only(&self) -> bool {
        matches!(
            self,
            ToolCall::ReadFile { .. }
                | ToolCall::FindFile { .. }
                | ToolCall::ListFiles { .. }
                | ToolCall::Search { .. }
        )
    }

    pub fn from_api(call: &ApiToolCall) -> Option<Self> {
        let args: serde_json::Value = serde_json::from_str(&call.arguments).ok()?;
        match call.name.as_str() {
            "read_file" => Some(ToolCall::ReadFile {
                path: args.get("path")?.as_str()?.to_string(),
                offset: args
                    .get("offset")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as usize),
            }),
            "find_file" => Some(ToolCall::FindFile {
                name: args.get("name")?.as_str()?.to_string(),
                dir: args
                    .get("dir")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
            }),
            "write_file" => Some(ToolCall::WriteFile {
                path: args.get("path")?.as_str()?.to_string(),
                content: args.get("content")?.as_str()?.to_string(),
            }),
            "edit_file" => Some(ToolCall::EditFile {
                path: args.get("path")?.as_str()?.to_string(),
                old_string: args.get("old_string")?.as_str()?.to_string(),
                new_string: args.get("new_string")?.as_str()?.to_string(),
            }),
            "list_files" => Some(ToolCall::ListFiles {
                path: args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
            }),
            "search" => Some(ToolCall::Search {
                query: args.get("query")?.as_str()?.to_string(),
                path: args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
            }),
            "run_command" => Some(ToolCall::RunCommand {
                command: args.get("command")?.as_str()?.to_string(),
            }),
            "change_directory" => Some(ToolCall::ChangeDir {
                path: args.get("path")?.as_str()?.to_string(),
            }),
            "submit" => Some(ToolCall::Submit {
                summary: args.get("summary")?.as_str()?.to_string(),
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResult {
    pub success: bool,
    pub output: String,
}

/// OpenAI-compatible tool definitions — works with all providers

pub fn parse_api_tool_calls(resp: &serde_json::Value) -> Vec<ApiToolCall> {
    let mut calls = Vec::new();
    if let Some(tool_calls) = resp
        .pointer("/choices/0/message/tool_calls")
        .and_then(|v| v.as_array())
    {
        for tc in tool_calls {
            let id = tc
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let name = tc
                .pointer("/function/name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let arguments = tc
                .pointer("/function/arguments")
                .and_then(|v| v.as_str())
                .unwrap_or("{}")
                .to_string();
            if !name.is_empty() {
                calls.push(ApiToolCall {
                    id,
                    name,
                    arguments,
                });
            }
        }
    }
    calls
}

/// Execute a tool call.
/// `confirm_writes` — prompt Y/n before writes (suggest mode).
/// `collapse_diffs` — show collapsed diff with Ctrl+O to expand (auto-edit mode).
pub fn execute_tool(
    call: &ToolCall,
    workspace: &str,
    confirm_writes: bool,
    collapse_diffs: bool,
    approval_mode: mako_core::guardrails::ApprovalMode,
    consecutive_auto: &mut usize,
) -> ToolResult {
    match call {
        ToolCall::ReadFile { path, offset } => exec_read_file(workspace, path, *offset),
        ToolCall::FindFile { name, dir } => exec_find_file(name, dir.as_deref()),
        ToolCall::WriteFile { path, content } => {
            exec_write_file(workspace, path, content, confirm_writes, collapse_diffs)
        }
        ToolCall::EditFile {
            path,
            old_string,
            new_string,
        } => exec_edit_file(
            workspace,
            path,
            old_string,
            new_string,
            confirm_writes,
            collapse_diffs,
        ),
        ToolCall::ListFiles { path } => exec_list_files(workspace, path.as_deref()),
        ToolCall::Search { query, path } => exec_search(workspace, query, path.as_deref()),
        ToolCall::RunCommand { command } => {
            exec_run_command(workspace, command, approval_mode, consecutive_auto)
        }
        ToolCall::ChangeDir { path } => {
            // Handled in run_turn — this is a fallback
            ui::print_tool_action("cd", path);
            ToolResult {
                success: true,
                output: format!("Changed to {path}"),
            }
        }
        ToolCall::Submit { summary } => {
            ui::print_success(summary);
            ToolResult {
                success: true,
                output: format!("Task complete: {summary}"),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tool implementations
// ---------------------------------------------------------------------------

