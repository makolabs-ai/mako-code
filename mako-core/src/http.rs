//! Shared keep-alive HTTP client pool for Mako Code IDE & agent loops.
//!
//! Reuses warm TCP + TLS + HTTP/2 connections across user prompts, parallel
//! `delegate_explore` subagents, compaction calls, FIM completions, and
//! code reviews instead of paying a fresh handshake (~100-250ms) per call.

#[cfg(feature = "async-runtime")]
use std::sync::OnceLock;
#[cfg(feature = "async-runtime")]
use std::time::Duration;

#[cfg(feature = "async-runtime")]
pub fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            // Keep warm sockets alive between user turns
            .pool_idle_timeout(Duration::from_secs(90))
            // Allow concurrent main stream + parallel subagents + FIM
            .pool_max_idle_per_host(16)
            // Flush small requests & SSE chunks immediately (disable Nagle)
            .tcp_nodelay(true)
            .tcp_keepalive(Duration::from_secs(30))
            // Periodic HTTP/2 PINGs prevent NAT/proxy/OpenRouter silent idle drops
            .http2_keep_alive_interval(Duration::from_secs(15))
            .http2_keep_alive_timeout(Duration::from_secs(10))
            .http2_keep_alive_while_idle(true)
            .http2_adaptive_window(true)
            // Fail fast on dead networks, but never cap total SSE stream duration
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

#[cfg(all(test, feature = "async-runtime"))]
mod tests {
    use super::*;

    #[test]
    fn shared_http_client_returns_singleton_instance() {
        let a = shared_http_client();
        let b = shared_http_client();
        assert!(std::ptr::eq(a, b));
    }
}
