//! OS-level kernel confinement for `Semi-Auto` commands.
//!
//! On macOS, wraps commands in `/usr/bin/sandbox-exec` (Seatbelt) so the kernel
//! itself enforces:
//! - Writes strictly inside `workspace_dir`, `/private/tmp`, `/tmp`, and `$TMPDIR`
//! - Explicit read-deny on sensitive credential paths (`~/.ssh`, `~/.aws`,
//!   `~/.gnupg`, `~/.mako/api_keys.json`, `~/.clif/api_keys.json`, `~/.npmrc`,
//!   `~/.netrc`, `~/.kube`)
//! - Outbound network denied by default (blocks silent exfiltration)

use std::path::Path;
use std::sync::OnceLock;

/// Probe once whether macOS `sandbox-exec` can apply a Seatbelt profile in this
/// environment (returns `false` inside nested sandboxes/CI where `sandbox_apply`
/// returns EPERM, and `true` on normal macOS user sessions).
pub fn can_use_seatbelt() -> bool {
    #[cfg(target_os = "macos")]
    {
        static AVAILABLE: OnceLock<bool> = OnceLock::new();
        *AVAILABLE.get_or_init(|| {
            if !Path::new("/usr/bin/sandbox-exec").exists() {
                return false;
            }
            std::process::Command::new("/usr/bin/sandbox-exec")
                .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

fn escape_sb_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Build a macOS Seatbelt `.sb` profile scoped to `workspace_dir`.
pub fn build_macos_seatbelt_profile(workspace_dir: &str) -> String {
    let ws = std::fs::canonicalize(workspace_dir)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| workspace_dir.to_string());
    let home = std::env::var("HOME").unwrap_or_else(|_| "/Users".to_string());
    let tmpdir = std::env::var("TMPDIR").unwrap_or_else(|_| "/private/var/folders".to_string());

    let ws_esc = escape_sb_string(&ws);
    let home_esc = escape_sb_string(&home);
    let tmp_esc = escape_sb_string(&tmpdir);

    format!(
        r#"(version 1)
(allow default)
(deny network-outbound)
(allow network-outbound (local ip "localhost:*"))
(deny file-write*)
(allow file-write*
    (subpath "{ws}")
    (subpath "/private/tmp")
    (subpath "/tmp")
    (subpath "{tmp}")
    (subpath "/dev/null")
    (subpath "/dev/tty")
    (subpath "/private/var/folders")
)
(deny file-read*
    (subpath "{home}/.ssh")
    (subpath "{home}/.aws")
    (subpath "{home}/.gnupg")
    (subpath "{home}/.kube")
    (literal "{home}/.npmrc")
    (literal "{home}/.netrc")
    (literal "{home}/.mako/api_keys.json")
    (literal "{home}/.clif/api_keys.json")
)
"#,
        ws = ws_esc,
        home = home_esc,
        tmp = tmp_esc
    )
}

/// Build a `std::process::Command` wrapped in Seatbelt on macOS when `sandboxed` is true.
pub fn build_std_shell_command(
    command: &str,
    workspace_dir: &str,
    sandboxed: bool,
) -> std::process::Command {
    #[cfg(target_os = "macos")]
    let mut cmd = if sandboxed && can_use_seatbelt() {
        let profile = build_macos_seatbelt_profile(workspace_dir);
        let mut c = std::process::Command::new("/usr/bin/sandbox-exec");
        c.arg("-p").arg(profile).arg("sh").arg("-c").arg(command);
        c
    } else {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(command);
        c
    };

    #[cfg(not(target_os = "macos"))]
    let mut cmd = {
        let _ = sandboxed;
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(command);
        c
    };

    if Path::new(workspace_dir).is_dir() {
        cmd.current_dir(workspace_dir);
    }
    // Force unbuffered Python stdout/stderr so live output streams immediately
    cmd.env("PYTHONUNBUFFERED", "1");
    crate::guardrails::scrub_secret_env_std(&mut cmd);
    cmd
}

/// Build a `tokio::process::Command` wrapped in Seatbelt on macOS when `sandboxed` is true.
/// Uses the user's login shell (`$SHELL -l -c`) so GUI apps inherit Homebrew/NVM/Cargo PATH.
#[cfg(feature = "async-runtime")]
pub fn build_tokio_shell_command(
    command: &str,
    workspace_dir: &str,
    sandboxed: bool,
) -> tokio::process::Command {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    #[cfg(target_os = "macos")]
    let mut cmd = if sandboxed && can_use_seatbelt() {
        let profile = build_macos_seatbelt_profile(workspace_dir);
        let mut c = tokio::process::Command::new("/usr/bin/sandbox-exec");
        c.arg("-p").arg(profile).arg(&shell).arg("-l").arg("-c").arg(command);
        c
    } else {
        let mut c = tokio::process::Command::new(&shell);
        c.arg("-l").arg("-c").arg(command);
        c
    };

    #[cfg(not(target_os = "macos"))]
    let mut cmd = {
        let _ = sandboxed;
        let mut c = tokio::process::Command::new(&shell);
        c.arg("-l").arg("-c").arg(command);
        c
    };

    if Path::new(workspace_dir).is_dir() {
        cmd.current_dir(workspace_dir);
    }
    // Force unbuffered Python stdout/stderr so live output streams immediately
    cmd.env("PYTHONUNBUFFERED", "1");
    crate::guardrails::scrub_secret_env_tokio(&mut cmd);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seatbelt_profile_confines_writes_and_blocks_secrets() {
        let sb = build_macos_seatbelt_profile("/tmp");
        assert!(sb.contains("(deny file-write*)"));
        assert!(sb.contains("(deny network-outbound)"));
        assert!(sb.contains("/.ssh"));
        assert!(sb.contains("/.aws"));
        assert!(sb.contains("api_keys.json"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn seatbelt_actually_blocks_writes_outside_workspace() {
        if !can_use_seatbelt() {
            // Nested sandbox environment (e.g. CI or outer Seatbelt): skip kernel apply test
            return;
        }
        let ws = std::env::temp_dir().join("mako_sb_test_ws");
        let _ = std::fs::create_dir_all(&ws);
        // Writing inside workspace succeeds
        let ok = build_std_shell_command("echo ok > inside.txt", ws.to_str().unwrap(), true)
            .output()
            .expect("run sandbox-exec");
        assert!(ok.status.success(), "write inside workspace failed: {:?}", ok);

        // Attempting to read ~/.ssh or write outside workspace fails with non-zero exit
        let outside = std::env::var("HOME").unwrap() + "/.mako_sandbox_should_fail.tmp";
        let blocked = build_std_shell_command(
            &format!("echo nope > \"{}\"", outside),
            ws.to_str().unwrap(),
            true,
        )
        .output()
        .expect("run sandbox-exec");
        assert!(!blocked.status.success(), "sandbox should have blocked write outside workspace!");
        let _ = std::fs::remove_dir_all(&ws);
    }
}
