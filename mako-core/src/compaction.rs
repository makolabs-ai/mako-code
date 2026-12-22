//! Shared first-principles epoch-reset context compaction & universal KV-cache helpers
//! used by both Mako Code IDE and Mako CLI.
//!
//! Key guarantees:
//! - Strictly append-only between compactions (zero in-place pruning that busts KV cache).
//! - Model-aware trigger & tail budgets (`model_context_budget`).
//! - Generous `max_tokens: 8000` + `"reasoning": { "effort": "low" }` on OpenRouter so
//!   reasoning models never exhaust their output budget on hidden thinking and cut off
//!   `<context_summary>` mid-sentence.
//! - Head + newest-tail transcript assembly (120,000 chars) so prior `<context_summary>`
//!   and the most recent compacted turns are never dropped.

use serde_json::json;

pub fn truncate_utf8_head(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

pub fn truncate_utf8_tail(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut start = s.len() - max_bytes;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

pub fn estimate_message_tokens(msg: &serde_json::Value) -> usize {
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

pub fn estimate_conversation_tokens(conversation: &[serde_json::Value]) -> usize {
    conversation.iter().map(estimate_message_tokens).sum()
}

/// Count leading `role: "system"` messages so index 0 stays untouched and cached.
pub fn leading_system_count(conversation: &[serde_json::Value]) -> usize {
    conversation
        .iter()
        .take_while(|m| m.get("role").and_then(|v| v.as_str()) == Some("system"))
        .count()
        .max(1)
        .min(conversation.len())
}

/// Return `(auto_compact_trigger_tokens, tail_keep_tokens)` tuned per model family.
pub fn model_context_budget(model: &str) -> (usize, usize) {
    let m = model.to_lowercase();
    if m.contains("mako") {
        (140_000, 32_000)
    } else if m.contains("claude") {
        (150_000, 34_000)
    } else if m.contains("gemini") {
        (200_000, 36_000)
    } else if m.contains("gpt-5")
        || m.contains("gpt-6")
        || m.contains("gpt-4.1")
        || m.contains("/o3")
        || m.contains("/o4")
        || m.starts_with("o3")
        || m.starts_with("o4")
    {
        (180_000, 34_000)
    } else if m.contains("deepseek")
        || m.contains("qwen")
        || m.contains("glm")
        || m.contains("kimi")
        || m.contains("minimax")
        || m.contains("nemotron")
    {
        (100_000, 28_000)
    } else {
        (96_000, 24_000)
    }
}

pub fn supports_explicit_turn_cache_control(provider: &str, model: &str) -> bool {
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
/// latest `user` message in a wire-only clone of `conversation`.
pub fn attach_rolling_cache_breakpoint(wire_messages: &mut [serde_json::Value]) {
    let keep_start = leading_system_count(wire_messages);
    if wire_messages.len() <= keep_start + 1 {
        return;
    }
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

/// Find a clean split index `keep_end` separating the compacted middle from the
/// verbatim recent tail (`keep_end..`), never starting on `role: "tool"`.
pub fn find_compaction_split(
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

pub fn splice_compacted_summary(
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

fn format_msg_for_transcript(msg: &serde_json::Value) -> String {
    let mut entry = String::new();
    let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("unknown");
    if role == "tool" {
        if let Some(c) = msg.get("content").and_then(|v| v.as_str()) {
            let trimmed = c.trim();
            if !trimmed.is_empty() {
                if trimmed.len() <= 1_000 {
                    entry.push_str(&format!("[tool_result]: {}\n", trimmed));
                } else {
                    entry.push_str(&format!(
                        "[tool_result]: {}\n...[omitted]...\n{}\n",
                        truncate_utf8_head(trimmed, 650),
                        truncate_utf8_tail(trimmed, 350)
                    ));
                }
            }
        }
    } else {
        if let Some(c) = msg.get("content").and_then(|v| v.as_str()) {
            if !c.trim().is_empty() {
                // Keep prior <context_summary> entries intact up to 16k chars so
                // rolling compactions never lose earlier verified facts.
                let limit = if c.contains("<context_summary") { 16_000 } else { 2_400 };
                entry.push_str(&format!("[{}]: {}\n", role, truncate_utf8_head(c, limit)));
            }
        }
        if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
            for tc in tcs {
                let name = tc.pointer("/function/name").and_then(|v| v.as_str()).unwrap_or("?");
                let args = tc.pointer("/function/arguments").and_then(|v| v.as_str()).unwrap_or("");
                entry.push_str(&format!("[tool_call {}]: {}\n", name, truncate_utf8_head(args, 320)));
            }
        }
    }
    entry
}

/// Build a head+tail summarization transcript up to `max_chars` (120,000 chars):
/// always keeps the head (prior `<context_summary>` + original user goal) and
/// fills the remaining budget from the NEWEST messages backward so recent facts
/// and decisions are never dropped.
pub fn build_summarization_transcript(slice: &[serde_json::Value], max_chars: usize) -> String {
    let entries: Vec<String> = slice
        .iter()
        .map(format_msg_for_transcript)
        .filter(|s| !s.is_empty())
        .collect();
    let total: usize = entries.iter().map(|s| s.len()).sum();
    if total <= max_chars {
        return entries.concat();
    }

    // Reserve up to 30% for the head (prior summary + initial user request)
    let head_budget = max_chars * 30 / 100;
    let mut head_parts = Vec::new();
    let mut head_used = 0usize;
    let mut head_count = 0usize;
    for e in &entries {
        if head_used + e.len() > head_budget && head_count > 0 {
            break;
        }
        head_parts.push(e.as_str());
        head_used += e.len();
        head_count += 1;
    }

    // Fill the remaining 70% from the newest compacted turns backward
    let tail_budget = max_chars.saturating_sub(head_used + 128);
    let mut tail_parts = Vec::new();
    let mut tail_used = 0usize;
    for e in entries[head_count..].iter().rev() {
        if tail_used + e.len() > tail_budget && !tail_parts.is_empty() {
            break;
        }
        tail_parts.push(e.as_str());
        tail_used += e.len();
    }
    tail_parts.reverse();

    let omitted = entries.len().saturating_sub(head_count + tail_parts.len());
    format!(
        "{}\n[... {} middle turns omitted for summarization budget ...]\n{}",
        head_parts.concat(),
        omitted,
        tail_parts.concat()
    )
}

/// Deterministic fallback epoch-reset compaction (works synchronously in CLI too).
pub fn compact_conversation(conversation: &mut Vec<serde_json::Value>, target_tokens: usize) {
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
        if summary_parts.len() >= 100 {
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

#[cfg(feature = "async-runtime")]
pub async fn compact_conversation_with_llm(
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

    let transcript = build_summarization_transcript(&conversation[keep_start..keep_end], 120_000);

    let summary_prompt = "Produce a complete, high-fidelity structured context handoff so the assistant can seamlessly continue this session without re-reading files or losing ANY verified facts, numbers, or constraints.\n\
        Use these exact markdown sections:\n\
        ## User Goal & Constraints\n\
        ## Verified Facts, Numbers & Findings\n\
        ## Files Read, Created & Modified\n\
        ## Decisions & Dead Ends Ruled Out\n\
        ## Active Todos & Immediate Next Step\n\
        Rules: Preserve exact file paths, line numbers, symbol names, dollar amounts/metrics, tax/domain facts, commands run, and explicit user constraints. Be dense, structured, and complete — do NOT cut off early.";

    let mut body = json!({
        "model": model,
        "messages": [
            { "role": "system", "content": summary_prompt },
            { "role": "user", "content": transcript }
        ],
        "stream": false,
        "max_tokens": 8000,
    });

    if provider == "openrouter" {
        if let Some(obj) = body.as_object_mut() {
            // Keep thinking overhead low on compaction so hidden reasoning tokens
            // never starve the visible structured handoff.
            obj.insert("reasoning".to_string(), json!({ "effort": "low" }));
        }
    }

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
        std::time::Duration::from_secs(45),
        req.json(&body).send(),
    )
    .await
    {
        Ok(Ok(resp)) if resp.status().is_success() => resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| {
                let text = v
                    .pointer("/choices/0/message/content")
                    .and_then(|c| c.as_str())
                    .map(|s| s.trim().to_string())?;
                if text.is_empty() {
                    return None;
                }
                let hit_len = v
                    .pointer("/choices/0/finish_reason")
                    .and_then(|f| f.as_str())
                    == Some("length");
                Some(if hit_len {
                    format!("{}\n\n[Note: summary reached output token limit]", text)
                } else {
                    text
                })
            }),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_and_tail_transcript_preserves_prior_summary_and_newest_turns() {
        let mut msgs = vec![
            json!({ "role": "user", "content": "<context_summary>FIRST_CRITICAL_FACT</context_summary>" }),
        ];
        for i in 0..80 {
            msgs.push(json!({ "role": "user", "content": format!("middle_turn_{} {}", i, "x".repeat(400)) }));
        }
        msgs.push(json!({ "role": "user", "content": "LATEST_CRITICAL_DECISION_2025" }));

        let transcript = build_summarization_transcript(&msgs, 4_000);
        assert!(transcript.contains("FIRST_CRITICAL_FACT"));
        assert!(transcript.contains("LATEST_CRITICAL_DECISION_2025"));
    }
}
