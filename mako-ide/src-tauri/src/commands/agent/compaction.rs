use serde_json::json;
use super::state::{truncate_utf8_head, truncate_utf8_tail};

pub(super) fn estimate_message_tokens(msg: &serde_json::Value) -> usize {
    let mut chars: usize = 0;
    let mut extra_tokens: usize = 0;

    if let Some(content) = msg.get("content") {
        if let Some(s) = content.as_str() {
            chars += s.len();
        } else if let Some(arr) = content.as_array() {
            for part in arr {
                if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                    chars += t.len();
                } else if part.get("type").and_then(|v| v.as_str()) == Some("image_url") {
                    // Vision images typically cost ~800-1200 tokens
                    extra_tokens += 1000;
                }
            }
        }
    }

    if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
        for tc in tcs {
            if let Some(args) = tc.pointer("/function/arguments").and_then(|v| v.as_str()) {
                chars += args.len();
            }
        }
    }

    ((chars + 20) / 4) + extra_tokens
}

pub(super) fn estimate_conversation_tokens(conversation: &[serde_json::Value]) -> usize {
    conversation.iter().map(estimate_message_tokens).sum()
}

/// Count leading system messages (static prompt + runtime_context + attached files)
/// so compaction never drops mode constraints, git state, or attached files.
pub(super) fn leading_system_count(conversation: &[serde_json::Value]) -> usize {
    conversation
        .iter()
        .take_while(|m| m.get("role").and_then(|v| v.as_str()) == Some("system"))
        .count()
        .max(1)
        .min(conversation.len())
}

/// Return `(auto_compact_trigger_tokens, tail_keep_tokens)` tuned for the
/// active model's context window and attention architecture.
///
/// - **Mako (256k hybrid linear+full attention):** trigger around 140k (~55%)
///   so recurrent/linear states stay sharp and latency stays low.
/// - **Claude (200k):** trigger at 150k (75%).
/// - **Gemini (1M):** soft cap at 200k to avoid attention degradation & cost cliff.
/// - **GPT-5/6 / o3 / o4 / 4.1:** trigger at 180k.
/// - **DeepSeek / Qwen / GLM / Kimi / MiniMax / Nemotron:** trigger at 100k.
/// - **Default / unknown / local:** trigger at 96k (overflow retry catches smaller).
pub(super) fn model_context_budget(model: &str) -> (usize, usize) {
    let m = model.to_lowercase();
    if m.contains("mako") {
        (140_000, 28_000)
    } else if m.contains("claude") {
        (150_000, 30_000)
    } else if m.contains("gemini") {
        (200_000, 32_000)
    } else if m.contains("gpt-5")
        || m.contains("gpt-6")
        || m.contains("gpt-4.1")
        || m.contains("/o3")
        || m.contains("/o4")
        || m.starts_with("o3")
        || m.starts_with("o4")
    {
        (180_000, 30_000)
    } else if m.contains("deepseek")
        || m.contains("qwen")
        || m.contains("glm")
        || m.contains("kimi")
        || m.contains("minimax")
        || m.contains("nemotron")
    {
        (100_000, 22_000)
    } else {
        (96_000, 20_000)
    }
}

/// True when the provider/model supports explicit Anthropic/Gemini-style
/// `cache_control: {"type": "ephemeral"}` rolling breakpoints on conversation turns.
pub(super) fn supports_explicit_turn_cache_control(provider: &str, model: &str) -> bool {
    if provider == "anthropic" {
        return true;
    }
    if provider == "openrouter" {
        let m = model.to_lowercase();
        return m.contains("claude") || m.contains("anthropic") || m.contains("gemini");
    }
    false
}

/// Attach a rolling `cache_control: {"type": "ephemeral"}` breakpoint to the
/// most recent eligible `user` message in a wire-only clone of `conversation`.
/// Never mutates `conversation` in place and never converts `role: "tool"`
/// messages into array content (which strict OpenAI-compat providers reject).
pub(super) fn attach_rolling_cache_breakpoint(wire_messages: &mut [serde_json::Value]) {
    let keep_start = leading_system_count(wire_messages);
    if wire_messages.len() <= keep_start + 1 {
        return;
    }
    // Prefer the second-to-last message or the latest prior user turn so the
    // growing conversation prefix is cached on every step of a multi-turn loop.
    for msg in wire_messages[keep_start..].iter_mut().rev() {
        let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("");
        if role != "user" {
            continue;
        }
        if let Some(text) = msg.get("content").and_then(|v| v.as_str()).map(|s| s.to_string()) {
            msg["content"] = json!([{
                "type": "text",
                "text": text,
                "cache_control": { "type": "ephemeral" }
            }]);
            return;
        }
        if let Some(parts) = msg.get_mut("content").and_then(|v| v.as_array_mut()) {
            if let Some(last_obj) = parts.last_mut().and_then(|p| p.as_object_mut()) {
                last_obj.insert("cache_control".to_string(), json!({ "type": "ephemeral" }));
                return;
            }
        }
    }
}

/// Find the clean split index `keep_end` separating the compacted middle
/// (`keep_start..keep_end`) from the verbatim recent tail (`keep_end..`).
///
/// Walks backward until `tail_budget_tokens` is reached (keeping at least
/// `min_tail_msgs` messages when possible), then walks backward past any
/// leading `role: "tool"` messages so tool calls are NEVER orphaned.
pub(super) fn find_compaction_split(
    conversation: &[serde_json::Value],
    keep_start: usize,
    tail_budget_tokens: usize,
    min_tail_msgs: usize,
) -> usize {
    if conversation.len() <= keep_start + min_tail_msgs {
        return keep_start;
    }

    let mut acc_tokens = 0usize;
    let mut keep_end = conversation.len();
    for idx in (keep_start..conversation.len()).rev() {
        let msg_tok = estimate_message_tokens(&conversation[idx]);
        let kept_so_far = conversation.len() - keep_end;
        if kept_so_far >= min_tail_msgs && acc_tokens + msg_tok > tail_budget_tokens {
            break;
        }
        acc_tokens += msg_tok;
        keep_end = idx;
    }

    // Never start the verbatim tail on a `role: "tool"` message (would orphan tool_call_id).
    while keep_end > keep_start
        && conversation
            .get(keep_end)
            .and_then(|m| m.get("role"))
            .and_then(|v| v.as_str())
            == Some("tool")
    {
        keep_end -= 1;
    }

    keep_end
}

/// Splice a `<context_summary>` handoff into `conversation` as a `role: "user"`
/// message (never mid-thread `role: "system"`, which breaks strict chat templates
/// and hurts prefix caching). Inserts a tiny assistant ack when the verbatim
/// tail starts with `role: "user"` so strict alternating-role providers stay valid.
pub(super) fn splice_compacted_summary(
    conversation: &mut Vec<serde_json::Value>,
    keep_start: usize,
    keep_end: usize,
    summary_body: String,
) {
    let tail: Vec<_> = conversation[keep_end..].to_vec();
    let tail_starts_with_user = tail
        .first()
        .and_then(|m| m.get("role"))
        .and_then(|v| v.as_str())
        == Some("user");

    conversation.truncate(keep_start);
    conversation.push(json!({
        "role": "user",
        "content": summary_body,
    }));
    if tail_starts_with_user {
        conversation.push(json!({
            "role": "assistant",
            "content": "Understood. Continuing from the compacted context summary.",
        }));
    }
    conversation.extend(tail);
}

/// Deterministic fallback epoch-reset compaction (zero API cost).
///
/// Preserves all leading system messages verbatim (keeping index 0 prefix-cached),
/// selects a token-budgeted recent tail on a clean non-orphan boundary, and
/// replaces the compacted middle with a structured `<context_summary>` user message.
pub(super) fn compact_conversation(conversation: &mut Vec<serde_json::Value>, target_tokens: usize) {
    if estimate_conversation_tokens(conversation) < target_tokens {
        return;
    }

    let keep_start = leading_system_count(conversation);
    let tail_budget = (target_tokens / 2).max(2_000);
    let keep_end = find_compaction_split(conversation, keep_start, tail_budget, 4);

    if keep_end <= keep_start {
        return;
    }

    let mut summary_parts = Vec::new();
    for msg in &conversation[keep_start..keep_end] {
        let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("?");
        let content = msg.get("content").and_then(|v| v.as_str()).unwrap_or("");
        if role == "tool" {
            let preview = truncate_utf8_head(content, 240);
            if !preview.trim().is_empty() {
                summary_parts.push(format!("[tool_result] {}", preview));
            }
            continue;
        }
        let preview = truncate_utf8_head(content, 300);
        if !preview.trim().is_empty() {
            summary_parts.push(format!("[{}] {}", role, preview));
        }
        if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
            for tc in tcs {
                let name = tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("?");
                let args = tc.pointer("/function/arguments").and_then(|v| v.as_str()).unwrap_or("");
                summary_parts.push(format!("[tool_call {}] {}", name, truncate_utf8_head(args, 160)));
            }
        }
        if summary_parts.len() >= 80 {
            break;
        }
    }

    let summary = format!(
        "<context_summary compacted_messages=\"{}\">\n{}\n</context_summary>",
        keep_end - keep_start,
        summary_parts.join("\n")
    );

    splice_compacted_summary(conversation, keep_start, keep_end, summary);
}

/// First-principles epoch-reset LLM Semantic Compaction:
///
/// Instead of mutating earlier tool outputs in place (which busts upstream KV
/// prefix caching on every subsequent turn), we stay strictly append-only until
/// the model-aware threshold is reached, then perform ONE clean epoch reset:
///   1. Keep leading system messages untouched (stays prefix-cached!).
///   2. Keep a token-budgeted recent tail (`tail_budget_tokens`) snapped to a
///      clean non-orphan boundary.
///   3. Summarize the compacted middle (including condensed tool outputs so
///      exact numbers, file paths, and findings are never lost) into a
///      structured `<context_summary>` handoff injected as `role: "user"`.
/// Falls back cleanly to `compact_conversation` if the summarization call fails.
pub(super) async fn compact_conversation_with_llm(
    conversation: &mut Vec<serde_json::Value>,
    tail_budget_tokens: usize,
    client: &reqwest::Client,
    url: &str,
    key: Option<&str>,
    provider: &str,
    model: &str,
    session_id: &str,
) {
    let keep_start = leading_system_count(conversation);
    let keep_end = find_compaction_split(conversation, keep_start, tail_budget_tokens, 4);

    if keep_end <= keep_start {
        compact_conversation(conversation, tail_budget_tokens);
        return;
    }

    // Build a high-signal transcript of the compacted slice, INCLUDING condensed
    // tool results so exact numbers, file contents, and error traces survive.
    let mut transcript = String::new();
    for msg in &conversation[keep_start..keep_end] {
        let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("unknown");
        if role == "tool" {
            if let Some(c) = msg.get("content").and_then(|v| v.as_str()) {
                let trimmed = c.trim();
                if !trimmed.is_empty() {
                    if trimmed.len() <= 900 {
                        transcript.push_str(&format!("[tool_result]: {}\n", trimmed));
                    } else {
                        transcript.push_str(&format!(
                            "[tool_result]: {}\n...[omitted]...\n{}\n",
                            truncate_utf8_head(trimmed, 600),
                            truncate_utf8_tail(trimmed, 300)
                        ));
                    }
                }
            }
        } else {
            if let Some(c) = msg.get("content").and_then(|v| v.as_str()) {
                if !c.trim().is_empty() {
                    transcript.push_str(&format!("[{}]: {}\n", role, truncate_utf8_head(c, 1_600)));
                }
            }
            if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                for tc in tcs {
                    let name = tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("?");
                    let args = tc.pointer("/function/arguments").and_then(|v| v.as_str()).unwrap_or("");
                    transcript.push_str(&format!("[tool_call {}]: {}\n", name, truncate_utf8_head(args, 300)));
                }
            }
        }
        if transcript.len() > 60_000 {
            transcript.push_str("\n[...earlier transcript truncated for summarization budget...]\n");
            break;
        }
    }

    let summary_prompt = "Produce a high-fidelity, structured context handoff so the assistant can seamlessly continue this session without re-reading files or losing verified data.\n\
        Use these exact markdown sections:\n\
        ## User Goal & Constraints\n\
        ## Verified Facts, Numbers & Findings\n\
        ## Files Read, Created & Modified\n\
        ## Decisions & Dead Ends Ruled Out\n\
        ## Active Todos & Immediate Next Step\n\
        Rules: Preserve exact file paths, line numbers, symbol names, dollar amounts/metrics, commands run, and explicit user constraints. Be dense and factual, not prose.";

    let body = json!({
        "model": model,
        "messages": [
            { "role": "system", "content": summary_prompt },
            { "role": "user", "content": transcript }
        ],
        "stream": false,
        "max_tokens": 2200,
    });

    let mut req = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("X-Session-Id", format!("{}-compact", session_id));
    if let Some(k) = key {
        req = req.header("Authorization", format!("Bearer {}", k));
    }
    if provider == "openrouter" {
        req = req
            .header("HTTP-Referer", "https://makolabs.org")
            .header("X-Title", "Mako Code");
    }

    let llm_summary = match tokio::time::timeout(
        std::time::Duration::from_secs(35),
        req.json(&body).send(),
    )
    .await
    {
        Ok(Ok(resp)) if resp.status().is_success() => resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| {
                v.pointer("/choices/0/message/content")
                    .and_then(|c| c.as_str())
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| !s.is_empty()),
        _ => None,
    };

    if let Some(summary_text) = llm_summary {
        let dropped = keep_end - keep_start;
        let wrapped = format!(
            "<context_summary compacted_messages=\"{}\">\n{}\n</context_summary>",
            dropped, summary_text
        );
        splice_compacted_summary(conversation, keep_start, keep_end, wrapped);
    } else {
        compact_conversation(conversation, tail_budget_tokens);
    }
}

