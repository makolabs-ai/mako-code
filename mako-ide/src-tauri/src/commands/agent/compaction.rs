//! Thin re-export of shared `mako_core::compaction` so Mako Code IDE and Mako CLI
//! use the exact same model-aware epoch compaction and KV-cache breakpoint engine.

pub(super) use mako_core::compaction::{
    attach_rolling_cache_breakpoint,
    compact_conversation,
    compact_conversation_with_llm,
    estimate_conversation_tokens,
    leading_system_count,
    model_context_budget,
    supports_explicit_turn_cache_control,
};
