use serde_json::json;
use super::prompt::AgentMode;
use super::state::is_valid_todo_status;

pub(super) fn strip_openai_fields(mut tools: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    for tool in &mut tools {
        if let Some(func) = tool.get_mut("function").and_then(|f| f.as_object_mut()) {
            func.remove("strict");
            if let Some(params) = func.get_mut("parameters").and_then(|p| p.as_object_mut()) {
                params.remove("additionalProperties");
            }
        }
    }
    tools
}

/// Tool definitions for OpenAI function-calling format
pub(super) fn tool_definitions() -> Vec<serde_json::Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read the contents of a file. Read files before editing them. Use this to inspect code, configs, and logs before making changes. For large files, use offset and limit to read specific line ranges instead of the whole file.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "path": { "type": "string", "description": "Path to the file. Prefer paths inside the current workspace." },
                        "offset": { "type": ["integer", "null"], "description": "1-based starting line number. Omit or null to start from line 1." },
                        "limit": { "type": ["integer", "null"], "description": "Maximum number of lines to return. Omit or null to read the entire file." }
                    },
                    "required": ["path", "offset", "limit"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Write full content to a file, creating it if necessary. Use this for new files or full rewrites. Do not use this for small localized edits; prefer edit_file for targeted changes.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "path": { "type": "string", "description": "Path to the file to write. Prefer paths inside the current workspace." },
                        "content": { "type": "string", "description": "Full file content to write." }
                    },
                    "required": ["path", "content"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Make a targeted edit by replacing old_string with new_string exactly once. Read the file first. Prefer this over write_file for localized changes. old_string must match the current file contents exactly, including whitespace.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "path": { "type": "string", "description": "Path to the file to edit. Prefer paths inside the current workspace." },
                        "old_string": { "type": "string", "description": "Exact text to find and replace. Include enough surrounding context to make the match unique when possible." },
                        "new_string": { "type": "string", "description": "Replacement text." },
                        "replace_all": { "type": ["boolean", "null"], "description": "Set true to replace all matches in the file. Defaults to false (single replacement)." }
                    },
                    "required": ["path", "old_string", "new_string"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "List files and directories at a path. Use this to explore the workspace before reading or editing files.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "path": { "type": "string", "description": "Directory path to list. Prefer paths inside the current workspace." }
                    },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "search",
                "description": "Search for text in files within a directory. Prefer this over run_command for codebase exploration.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "query": { "type": "string", "description": "Text or pattern to search for." },
                        "path": { "type": "string", "description": "Directory to search in. Prefer paths inside the current workspace." }
                    },
                    "required": ["query", "path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Run a shell command and return its output. Use this mainly for build, test, lint, git, or validation tasks. Prefer read/search/list tools over shell commands for basic exploration. Safe read-only commands auto-run; mutating commands require user approval.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "command": { "type": "string", "description": "Shell command to execute." },
                        "working_dir": { "type": "string", "description": "Working directory for the command. Must stay inside the workspace if provided." },
                        "timeout_secs": { "type": ["integer", "null"], "description": "Timeout in seconds (default 120, max 300)." }
                    },
                    "required": ["command"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "find_file",
                "description": "Find files or directories by partial name anywhere in the workspace. Use this when you do not know the exact location of something.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "name": { "type": "string", "description": "File or directory name to search for, partial match allowed." },
                        "dir": { "type": "string", "description": "Starting directory. Defaults to the workspace root." }
                    },
                    "required": ["name"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "find_symbol",
                "description": "Fast lookup of function, class, struct, interface, type, enum, or constant definitions across the workspace. Uses the local codebase index — returns file path and line number for each definition. Prefer this over `search` when you know the name of the thing you are looking for.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "name": { "type": "string", "description": "Symbol name to look up (case-insensitive substring match)." },
                        "limit": { "type": "integer", "description": "Max results to return. Defaults to 10." }
                    },
                    "required": ["name"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "todo_write",
                "description": "Create or update a structured todo list for this session. Use this for multi-step tasks to track progress and verification steps.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "todos": {
                            "type": "array",
                            "description": "List of todo items.",
                            "items": {
                                "type": "object",
                                "additionalProperties": false,
                                "properties": {
                                    "id": { "type": "string", "description": "Unique id for the task." },
                                    "content": { "type": "string", "description": "Task description." },
                                    "status": { "type": "string", "description": "One of: pending, in_progress, completed, cancelled." }
                                },
                                "required": ["id", "content", "status"]
                            }
                        },
                        "merge": { "type": ["boolean", "null"], "description": "If true, merge by id into the existing todo list. If false or omitted, replace the list." }
                    },
                    "required": ["todos"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "todo_read",
                "description": "Read the current structured todo list for this session.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {},
                    "required": []
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "delegate_explore",
                "description": "Delegate a broad codebase exploration or research question to an isolated read-only subagent. Use this when investigating unfamiliar modules, tracing data flow across many files, or gathering context without polluting the main conversation window. Returns a concise findings report.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "question": { "type": "string", "description": "Specific research or exploration question for the subagent to answer." },
                        "focus_dir": { "type": ["string", "null"], "description": "Optional subdirectory inside the workspace to focus exploration on." }
                    },
                    "required": ["question"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "submit",
                "description": "Finish the task and provide a brief summary. Only call this when the user's request is complete or you are blocked and have clearly explained why.",
                "strict": true,
                "parameters": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "summary": { "type": "string", "description": "Brief summary of what was completed or what is blocking completion." }
                    },
                    "required": ["summary"]
                }
            }
        }),
    ]
}

/// Build the static system prompt (cache-friendly)

pub(super) fn validate_tool_args(name: &str, args: &serde_json::Value) -> Result<(), String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "Tool arguments must be a JSON object".to_string())?;

    let allowed: &[&str] = match name {
        "read_file" => &["path", "offset", "limit"],
        "write_file" => &["path", "content"],
        "edit_file" => &["path", "old_string", "new_string", "replace_all"],
        "list_files" => &["path"],
        "search" => &["query", "path"],
        "run_command" => &["command", "working_dir", "timeout_secs"],
        "find_file" => &["name", "dir"],
        "find_symbol" => &["name", "limit"],
        "todo_write" => &["todos", "merge"],
        "todo_read" => &[],
        "delegate_explore" => &["question", "focus_dir"],
        "submit" => &["summary"],
        _ => return Err(format!("Unknown tool: {}", name)),
    };

    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("Unexpected argument '{}' for tool '{}'", key, name));
        }
    }

    let require_string = |field: &str| -> Result<(), String> {
        match obj.get(field) {
            Some(v) if v.is_string() => Ok(()),
            Some(_) => Err(format!("Field '{}' must be a string", field)),
            None => Err(format!("Missing required field '{}'", field)),
        }
    };

    match name {
        "read_file" => {
            require_string("path")?;
            if let Some(v) = obj.get("offset") {
                if !v.is_null() && !v.is_u64() && !v.is_i64() {
                    return Err("Field 'offset' must be an integer or null".to_string());
                }
            }
            if let Some(v) = obj.get("limit") {
                if !v.is_null() && !v.is_u64() && !v.is_i64() {
                    return Err("Field 'limit' must be an integer or null".to_string());
                }
            }
            Ok(())
        }
        "list_files" => {
            if let Some(v) = obj.get("path") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'path' must be a string or null".to_string());
                }
            }
            Ok(())
        }
        "write_file" => {
            require_string("path")?;
            require_string("content")
        }
        "edit_file" => {
            require_string("path")?;
            require_string("old_string")?;
            require_string("new_string")?;
            if let Some(v) = obj.get("replace_all") {
                if !v.is_boolean() && !v.is_null() {
                    return Err("Field 'replace_all' must be a boolean or null".to_string());
                }
            }
            Ok(())
        }
        "search" => {
            require_string("query")?;
            if let Some(v) = obj.get("path") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'path' must be a string or null".to_string());
                }
            }
            Ok(())
        }
        "run_command" => {
            require_string("command")?;
            if let Some(v) = obj.get("working_dir") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'working_dir' must be a string".to_string());
                }
            }
            if let Some(v) = obj.get("timeout_secs") {
                if !v.is_null() && !v.is_u64() && !v.is_i64() {
                    return Err("Field 'timeout_secs' must be an integer or null".to_string());
                }
            }
            Ok(())
        }
        "delegate_explore" => {
            require_string("question")?;
            if let Some(v) = obj.get("focus_dir") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'focus_dir' must be a string or null".to_string());
                }
            }
            Ok(())
        }
        "find_file" => {
            require_string("name")?;
            if let Some(v) = obj.get("dir") {
                if !v.is_string() && !v.is_null() {
                    return Err("Field 'dir' must be a string or null".to_string());
                }
            }
            Ok(())
        }
        "find_symbol" => {
            require_string("name")?;
            if let Some(v) = obj.get("limit") {
                if !v.is_null() && !v.is_u64() && !v.is_i64() {
                    return Err("Field 'limit' must be an integer or null".to_string());
                }
            }
            Ok(())
        }
        "todo_write" => {
            let todos = obj
                .get("todos")
                .ok_or_else(|| "Missing required field 'todos'".to_string())?;
            let arr = todos
                .as_array()
                .ok_or_else(|| "Field 'todos' must be an array".to_string())?;
            for (i, item) in arr.iter().enumerate() {
                let todo = item
                    .as_object()
                    .ok_or_else(|| format!("todos[{}] must be an object", i))?;
                let id = todo
                    .get("id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("todos[{}].id must be a string", i))?;
                let content = todo
                    .get("content")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("todos[{}].content must be a string", i))?;
                let status = todo
                    .get("status")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| format!("todos[{}].status must be a string", i))?;
                if id.trim().is_empty() || content.trim().is_empty() {
                    return Err(format!("todos[{}].id/content cannot be empty", i));
                }
                if !is_valid_todo_status(status) {
                    return Err(format!(
                        "todos[{}].status must be one of: pending, in_progress, completed, cancelled",
                        i
                    ));
                }
            }
            if let Some(v) = obj.get("merge") {
                if !v.is_boolean() && !v.is_null() {
                    return Err("Field 'merge' must be a boolean or null".to_string());
                }
            }
            Ok(())
        }
        "todo_read" => Ok(()),
        "submit" => require_string("summary"),
        _ => Err(format!("Unknown tool: {}", name)),
    }
}


pub(super) fn filter_tools_for_mode(tools: Vec<serde_json::Value>, mode: AgentMode) -> Vec<serde_json::Value> {
    if mode == AgentMode::Agent {
        return tools;
    }
    const MUTATING: &[&str] = &["write_file", "edit_file", "run_command"];
    tools
        .into_iter()
        .filter(|t| {
            let name = t.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("");
            !MUTATING.contains(&name)
        })
        .collect()
}

