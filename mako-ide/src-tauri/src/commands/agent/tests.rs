use serde_json::json;
use std::collections::HashMap;
        use super::compaction::*;
    use super::prompt::*;
    use super::state::*;
    use super::tools_schema::*;
    use super::tools_util::*;

    /// Build a synthetic conversation with one early text turn followed by
    /// many assistant→tool pairs near the end, sized so tier 3 must run.
    fn synthetic_conversation_with_tool_tail() -> Vec<serde_json::Value> {
        let mut conv: Vec<serde_json::Value> = vec![
            json!({ "role": "system", "content": "system prompt" }),
            json!({ "role": "user", "content": "early task" }),
            json!({ "role": "assistant", "content": "ok working on it" }),
        ];
        // Push enough text turns to bloat the conversation past tier 3's
        // KEEP_RECENT cutoff but small enough that the test runs fast.
        for i in 0..20 {
            conv.push(json!({
                "role": "user",
                "content": format!("turn {} please continue", i),
            }));
            conv.push(json!({
                "role": "assistant",
                "content": "x".repeat(2000),
            }));
        }
        // Now append the dangerous tail: assistant-with-tool_calls followed
        // by two tool results. The whole pair must stay together after
        // compaction.
        conv.push(json!({
            "role": "assistant",
            "content": serde_json::Value::Null,
            "tool_calls": [
                { "id": "tc1", "type": "function", "function": { "name": "read_file", "arguments": "{}" } },
                { "id": "tc2", "type": "function", "function": { "name": "read_file", "arguments": "{}" } }
            ]
        }));
        conv.push(json!({ "role": "tool", "tool_call_id": "tc1", "content": "result one" }));
        conv.push(json!({ "role": "tool", "tool_call_id": "tc2", "content": "result two" }));
        conv.push(json!({ "role": "assistant", "content": "all done" }));
        conv
    }

    #[test]
    fn compact_does_not_orphan_tool_messages() {
        let mut conv = synthetic_conversation_with_tool_tail();
        compact_conversation(&mut conv, 1_000); // tiny target forces full tier 3

        // Walk the result: every `role: "tool"` message must be preceded
        // (anywhere earlier in the kept conversation) by an assistant
        // message whose `tool_calls` array contains the matching id.
        let mut declared: std::collections::HashSet<String> = std::collections::HashSet::new();
        for msg in &conv {
            let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("");
            if role == "assistant" {
                if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                    for tc in tcs {
                        if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                            declared.insert(id.to_string());
                        }
                    }
                }
            } else if role == "tool" {
                let tcid = msg
                    .get("tool_call_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                assert!(
                    declared.contains(tcid),
                    "tool message tc_id={} has no preceding assistant.tool_calls in compacted conversation",
                    tcid
                );
            }
        }
    }

    #[test]
    fn compact_preserves_system_prompt_at_index_zero() {
        let mut conv = synthetic_conversation_with_tool_tail();
        compact_conversation(&mut conv, 1_000);
        assert_eq!(
            conv[0]
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            "system",
            "compaction must keep the system prompt as the first message"
        );
        // No mid-thread role: "system" messages after index 0
        for (i, msg) in conv.iter().enumerate().skip(1) {
            assert_ne!(
                msg.get("role").and_then(|v| v.as_str()).unwrap_or(""),
                "system",
                "mid-thread system message at index {} breaks strict chat templates and prefix caches",
                i
            );
        }
    }

    #[test]
    fn model_context_budget_matches_architectures() {
        assert_eq!(model_context_budget("mako/mako-1-flash"), (140_000, 32_000));
        assert_eq!(model_context_budget("anthropic/claude-sonnet-5.5"), (150_000, 34_000));
        assert_eq!(model_context_budget("google/gemini-4-neon"), (200_000, 36_000));
        assert_eq!(model_context_budget("deepseek/deepseek-v4.1-flash"), (100_000, 28_000));
        assert_eq!(model_context_budget("local-custom-model"), (96_000, 24_000));
    }

    #[test]
    fn rolling_cache_breakpoint_tags_latest_user_without_touching_tools() {
        let mut conv = vec![
            json!({ "role": "system", "content": "sys" }),
            json!({ "role": "user", "content": "first ask" }),
            json!({ "role": "assistant", "content": "working", "tool_calls": [{ "id": "t1", "type": "function", "function": { "name": "read_file", "arguments": "{}" } }] }),
            json!({ "role": "tool", "tool_call_id": "t1", "content": "file body" }),
        ];
        attach_rolling_cache_breakpoint(&mut conv);
        // Tool message remains plain string
        assert!(conv[3].get("content").and_then(|v| v.as_str()).is_some());
        // User message got ephemeral cache_control
        assert_eq!(
            conv[1].pointer("/content/0/cache_control/type").and_then(|v| v.as_str()),
            Some("ephemeral")
        );
    }

    #[test]
    fn conv_for_session_falls_back_to_session_id() {
        // Unmapped session id should round-trip as itself for back-compat.
        let unique = format!("test-session-{}", uuid::Uuid::new_v4());
        assert_eq!(conv_for_session(&unique), unique);
    }

    #[test]
    fn conv_for_session_resolves_mapped_id() {
        let sid = format!("sess-{}", uuid::Uuid::new_v4());
        let cid = format!("conv-{}", uuid::Uuid::new_v4());
        SESSION_TO_CONV
            .lock()
            .unwrap()
            .insert(sid.clone(), cid.clone());
        assert_eq!(conv_for_session(&sid), cid);
        SESSION_TO_CONV.lock().unwrap().remove(&sid);
    }

    #[test]
    fn scoped_conversation_id_prefixes_window_label() {
        // Two windows passing the same tab id must produce distinct keys.
        assert_eq!(
            scoped_conversation_id("main", Some("default")),
            "main::default"
        );
        assert_eq!(
            scoped_conversation_id("review", Some("default")),
            "review::default"
        );
        assert_ne!(
            scoped_conversation_id("main", Some("default")),
            scoped_conversation_id("review", Some("default"))
        );
    }

    #[test]
    fn scoped_conversation_id_normalizes_missing_and_empty_tab() {
        // Missing or whitespace-only tab id collapses to "default" so legacy
        // callers (and pre-fix #2 frontends) end up on the same per-window
        // bucket as new callers passing the literal "default".
        assert_eq!(scoped_conversation_id("main", None), "main::default");
        assert_eq!(scoped_conversation_id("main", Some("")), "main::default");
        assert_eq!(scoped_conversation_id("main", Some("   ")), "main::default");
        assert_eq!(
            scoped_conversation_id("main", Some("pr-123")),
            "main::pr-123"
        );
    }

    #[test]
    fn evict_one_if_full_is_a_noop_below_cap() {
        // Below the cap nothing should be removed regardless of which key
        // is being inserted next.
        let mut map: HashMap<String, u32> = HashMap::new();
        for i in 0..10 {
            map.insert(format!("k{}", i), i);
        }
        let before = map.len();
        evict_one_if_full(&mut map, "k_new");
        assert_eq!(map.len(), before);
    }

    #[test]
    fn evict_one_if_full_drops_some_other_entry_at_cap() {
        // At the cap, inserting a new key requires evicting one existing
        // entry — and never the key we're about to insert.
        let mut map: HashMap<String, u32> = HashMap::new();
        for i in 0..MAX_TRACKED_CONVERSATIONS {
            map.insert(format!("k{}", i), i as u32);
        }
        let keep = "incoming-key".to_string();
        evict_one_if_full(&mut map, &keep);
        assert_eq!(map.len(), MAX_TRACKED_CONVERSATIONS - 1);
        assert!(!map.contains_key(&keep), "must not evict the incoming key");
    }

    #[test]
    fn truncate_utf8_handles_multibyte_boundaries_safely() {
        let s = "hello 🚀 world 日本語 test";
        // Cut right in the middle of the 4-byte emoji and 3-byte kanji
        for max_bytes in 0..=s.len() + 5 {
            let head = truncate_utf8_head(s, max_bytes);
            assert!(head.len() <= max_bytes);
            assert!(s.starts_with(head));

            let tail = truncate_utf8_tail(s, max_bytes);
            assert!(tail.len() <= max_bytes);
            assert!(s.ends_with(tail));
        }
    }

    #[test]
    fn doom_loop_tracker_detects_repeats_and_oscillation() {
        let mut tracker = DoomLoopTracker::new();
        assert!(tracker.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_none());
        assert!(tracker.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_none());
        // 3rd identical call triggers loop guard
        assert!(tracker.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_some());

        let mut osc = DoomLoopTracker::new();
        assert!(osc.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_none());
        assert!(osc.record_and_check("edit_file", r#"{"path":"a.rs"}"#).is_none());
        assert!(osc.record_and_check("read_file", r#"{"path":"a.rs"}"#).is_none());
        // A-B-A-B triggers loop guard
        assert!(osc.record_and_check("edit_file", r#"{"path":"a.rs"}"#).is_some());
    }

    #[test]
    fn filter_tools_for_mode_strips_mutating_tools_in_ask_and_plan() {
        let all = tool_definitions();
        let ask_tools = filter_tools_for_mode(all.clone(), AgentMode::Ask);
        let plan_tools = filter_tools_for_mode(all.clone(), AgentMode::Plan);
        let agent_tools = filter_tools_for_mode(all, AgentMode::Agent);

        let names = |v: &[serde_json::Value]| -> Vec<String> {
            v.iter()
                .filter_map(|t| t["function"]["name"].as_str().map(|s| s.to_string()))
                .collect()
        };

        for restricted in [names(&ask_tools), names(&plan_tools)] {
            assert!(!restricted.contains(&"write_file".to_string()));
            assert!(!restricted.contains(&"edit_file".to_string()));
            assert!(!restricted.contains(&"run_command".to_string()));
            assert!(restricted.contains(&"read_file".to_string()));
            assert!(restricted.contains(&"delegate_explore".to_string()));
        }
        assert!(names(&agent_tools).contains(&"write_file".to_string()));
        assert!(names(&agent_tools).contains(&"run_command".to_string()));
    }

    #[test]
    fn is_safe_readonly_command_allows_readonly_and_blocks_mutations() {
        assert!(is_safe_readonly_command("git status"));
        assert!(is_safe_readonly_command("git diff --stat"));
        assert!(is_safe_readonly_command("ls -la src"));
        assert!(is_safe_readonly_command("rg foo src"));
        assert!(is_safe_readonly_command("cargo check"));

        // Chaining, redirection, subshells, and mutating commands must be blocked
        assert!(!is_safe_readonly_command("git status && rm -rf /"));
        assert!(!is_safe_readonly_command("ls > out.txt"));
        assert!(!is_safe_readonly_command("git push origin main"));
        assert!(!is_safe_readonly_command("rm -rf build"));
        assert!(!is_safe_readonly_command("echo $(whoami)"));
    }

    #[test]
    fn leading_system_count_and_epoch_compaction_preserves_tool_findings() {
        let mut conv = vec![
            json!({"role": "system", "content": "main system"}),
            json!({"role": "system", "content": "runtime context"}),
            json!({"role": "user", "content": "check 2025 totals"}),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"totals.txt\"}"}}]}),
            json!({"role": "tool", "tool_call_id": "c1", "content": format!("VERIFIED_TOTAL_95413 {}", "x".repeat(5000))}),
            json!({"role": "assistant", "content": "noted first file"}),
            json!({"role": "user", "content": "now check second file"}),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c2", "type": "function", "function": {"name": "read_file", "arguments": "{}"}}]}),
            json!({"role": "tool", "tool_call_id": "c2", "content": "y".repeat(5000)}),
            json!({"role": "assistant", "content": "done"}),
        ];
        assert_eq!(leading_system_count(&conv), 2);
        compact_conversation(&mut conv, 2_000);
        // Leading system prompts stay untouched at indices 0..2
        assert_eq!(leading_system_count(&conv), 2);
        // Compacted summary is injected as role: "user" with <context_summary> and preserves tool finding
        assert_eq!(conv[2]["role"].as_str(), Some("user"));
        let summary = conv[2]["content"].as_str().unwrap_or("");
        assert!(summary.contains("<context_summary"));
        assert!(summary.contains("VERIFIED_TOTAL_95413"));
    }

    #[test]
    fn canonicalize_for_write_allows_new_nested_dirs_and_blocks_escape() {
        let tmp = std::env::temp_dir().join(format!("mako_canon_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let ws = tmp.to_string_lossy().to_string();

        // New nested file inside workspace should succeed
        let ok_res = ensure_path_in_workspace("new_dir/sub/file.txt", &ws, true);
        assert!(ok_res.is_ok(), "expected nested new path to succeed: {:?}", ok_res);

        // Traversal outside workspace must fail
        let bad_res = ensure_path_in_workspace("../../outside_mako_test.txt", &ws, true);
        assert!(bad_res.is_err(), "expected traversal outside workspace to fail");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn partition_parallel_runs_handles_mixed_todo_read_explore_and_writes() {
        use super::llm::{is_parallel_readonly_tool, partition_parallel_runs};
        assert!(is_parallel_readonly_tool("read_file"));
        assert!(is_parallel_readonly_tool("delegate_explore"));
        assert!(!is_parallel_readonly_tool("todo_write"));
        assert!(!is_parallel_readonly_tool("edit_file"));
        assert!(!is_parallel_readonly_tool("run_command"));

        // [todo_write, read_file, read_file, edit_file, delegate_explore, delegate_explore, read_file]
        let flags = [false, true, true, false, true, true, true];
        let runs = partition_parallel_runs(&flags);
        assert_eq!(
            runs,
            vec![
                (0, 1, false),
                (1, 3, true),
                (3, 4, false),
                (4, 7, true),
            ]
        );
    }

    #[test]
    fn truncate_command_output_keeps_head_and_tail_errors() {
        let mut big = String::from("HEADER_START\n");
        big.push_str(&"x".repeat(25_000));
        big.push_str("\nFINAL_TEST_FAILURE: assertion failed at line 99");
        let out = truncate_command_output(&big);
        assert!(out.contains("HEADER_START"));
        assert!(out.contains("FINAL_TEST_FAILURE: assertion failed at line 99"));
        assert!(out.len() < big.len());
    }

    #[test]
    fn find_symbol_auto_builds_and_includes_signature_for_rust_and_mako() {
        let tmp = std::env::temp_dir().join(format!("mako_sym_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(
            tmp.join("engine.rs"),
            "pub async fn run_fast_pipeline(x: usize) -> bool {\n    true\n}\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("kernel.mako"),
            "gpu task fused_softmax\n    takes x\n",
        )
        .unwrap();
        let ws = tmp.to_string_lossy().to_string();

        let rs_hits = crate::commands::indexer::index_find_symbol(
            ws.clone(),
            "run_fast_pipeline".to_string(),
            Some(5),
        )
        .expect("auto-build find_symbol should succeed without prior manual build");
        assert!(!rs_hits.is_empty());
        assert_eq!(rs_hits[0].symbol.name, "run_fast_pipeline");
        assert!(rs_hits[0].symbol.signature.contains("pub async fn run_fast_pipeline"));

        let mako_hits = crate::commands::indexer::index_find_symbol(
            ws.clone(),
            "fused_softmax".to_string(),
            Some(5),
        )
        .expect("mako symbol lookup should hit in-memory cache");
        assert!(!mako_hits.is_empty());
        assert_eq!(mako_hits[0].symbol.language, "mako");

        let _ = std::fs::remove_dir_all(&tmp);
    }

