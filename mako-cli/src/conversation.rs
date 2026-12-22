use crate::{repomap, tools, ui, Autonomy};

// ---------------------------------------------------------------------------
// Conversation state
// ---------------------------------------------------------------------------

pub(crate) struct Conversation {
    pub(crate) messages: Vec<serde_json::Value>,
}

fn language_directive(lang: &str) -> String {
    match lang.trim().to_lowercase().as_str() {
        "zh" | "zh-cn" | "zh_cn" | "chinese" => {
            "LANGUAGE REQUIREMENT: Always respond in Simplified Chinese (简体中文), including explanations, reasoning summaries, and user-facing messages, while keeping code identifiers and file paths intact.".to_string()
        }
        "zh-tw" | "zh_tw" | "zh-hk" => {
            "LANGUAGE REQUIREMENT: Always respond in Traditional Chinese (繁體中文), while keeping code identifiers and file paths intact.".to_string()
        }
        "ja" | "jp" | "japanese" => {
            "LANGUAGE REQUIREMENT: Always respond in Japanese (日本語), while keeping code identifiers and file paths intact.".to_string()
        }
        "ko" | "korean" => {
            "LANGUAGE REQUIREMENT: Always respond in Korean (한국어), while keeping code identifiers and file paths intact.".to_string()
        }
        "es" | "spanish" => {
            "LANGUAGE REQUIREMENT: Always respond in Spanish, while keeping code identifiers and file paths intact.".to_string()
        }
        "en" | "en-us" | "english" => {
            "LANGUAGE REQUIREMENT: Respond in English.".to_string()
        }
        "" | "auto" => {
            "LANGUAGE REQUIREMENT: Always respond in the same language the user writes in (e.g., Simplified Chinese if the user writes in Chinese).".to_string()
        }
        other => {
            format!("LANGUAGE REQUIREMENT: Always respond in {other}, while keeping code identifiers and file paths intact.")
        }
    }
}

impl Conversation {
    pub(crate) fn new(workspace: &str, autonomy: &Autonomy, context_files: &[String], lang: &str) -> Self {
        let repo_map = repomap::scan_workspace(workspace);
        let auto_ctx = repomap::auto_context(workspace);

        let mut system_parts = vec![
            format!(
                "You are Mako Code (formerly ClifCode), an AI assistant that helps with coding and file tasks.\n\
                 Workspace: {workspace}\n\
                 Mode: {autonomy}\n\
                 Max turns: {}\n\n\
                 {}\n\n\
                 CRITICAL BEHAVIOR RULES:\n\
                 1. BE PROACTIVE. When the user asks a question, READ files to find the answer. NEVER say \"could you provide more details\" or \"let me know\" when you can look it up yourself.\n\
                 2. When the user asks \"which is best/most likely/top\", READ the relevant data files and ANALYZE them. Give a direct answer with reasoning.\n\
                 3. If a file was truncated, use read_file with offset to get the rest. Read the ENTIRE file before answering.\n\
                 4. Use find_file to locate files by name when you don't know the path.\n\
                 5. Use change_directory when the user wants to switch to a different folder.\n\
                 6. Prefer edit_file for targeted changes, write_file for new files.\n\
                 7. Call submit when a coding task is done.\n\
                 8. Remember context from earlier in the conversation.\n\
                 9. NEVER ask the user to clarify something you can figure out from the files.\n\
                 10. READ COMPREHENSIVELY. When asked to analyze, summarize, or make recommendations about a directory or project, FIRST use list_files to see everything available, THEN read ALL relevant files — not just 1-2. Read every doc, every config, every data file that could inform your answer. Use multiple read_file calls in the same turn. Partial reading leads to bad answers.\n\
                 11. When creating a file based on analysis, make sure you have read ALL source material first. If there are 10 relevant files, read all 10 before writing your summary.",
                tools::MAX_TURNS,
                language_directive(lang),
            ),
            format!("Repo map:\n{repo_map}"),
        ];

        // Auto-context: inject project identity files (README, Cargo.toml, etc.)
        if !auto_ctx.is_empty() {
            let names: Vec<&str> = auto_ctx.iter().map(|(n, _)| n.as_str()).collect();
            ui::print_dim(&format!("  Auto-context: {}", names.join(", ")));
            for (name, content) in &auto_ctx {
                system_parts.push(format!("Project file {name}:\n```\n{content}\n```"));
            }
        }

        // Manually added context files
        for file_path in context_files {
            let full = std::path::Path::new(workspace).join(file_path);
            if let Ok(content) = std::fs::read_to_string(&full) {
                let truncated: String = content.chars().take(4000).collect();
                system_parts.push(format!("File {file_path}:\n```\n{truncated}\n```"));
            }
        }

        // Load .clifrules project rules file if it exists
        let rules_path = std::path::Path::new(workspace).join(".clifrules");
        if let Ok(rules_content) = std::fs::read_to_string(&rules_path) {
            system_parts.push(format!("Project Rules (.clifrules):\n{rules_content}"));
        }

        let system_content = system_parts.join("\n\n");

        Conversation {
            messages: vec![serde_json::json!({"role": "system", "content": system_content})],
        }
    }
}

