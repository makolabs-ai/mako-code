//! Shared core engine for Mako Code IDE and Mako CLI:
//! - Fail-closed command guardrails (`Ask Each` vs `Semi-Auto`)
//! - OS-level Seatbelt (`sandbox-exec`) confinement & secret env scrubbing
//! - Model-aware epoch-reset context compaction & rolling KV-cache breakpoints
//! - Append-only command audit log (`~/.mako/audit.jsonl`)

pub mod audit;
pub mod compaction;
pub mod guardrails;
#[cfg(feature = "async-runtime")]
pub mod http;
pub mod sandbox;
