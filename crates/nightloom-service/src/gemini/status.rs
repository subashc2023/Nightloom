//! Whether the Antigravity CLI is installed (item 1125), for Settings →
//! Accounts — [`crate::codex::status`]'s shape for the third engine.
//!
//! Its path and version only. There is no documented read-only "am I signed
//! in" command (`external`, antigravity.google/docs/ide/extensions/acp.md,
//! fetched 2026-12-04: a signed-out ACP request fails "Authentication
//! required", code -32000), so `signed_in` stays `None` until a turn says
//! otherwise. Nightloom never opens `~/.gemini`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

/// The variable that names the Antigravity binary (tests, the harness).
pub const BINARY_ENV: &str = "AGY_BINARY";

/// The name looked for when [`BINARY_ENV`] is not set.
const DEFAULT_NAME: &str = "agy";

/// How to get it, as text. Nightloom never installs it (spec 1125: not
/// without his OK).
pub const INSTALL_HINT: &str = "Install the Antigravity CLI (antigravity.google/docs/install), \
then sign in by running `agy` once in a terminal with your Google AI Pro account.";

/// Where a signed-out reader is sent.
pub const SIGNED_OUT: &str =
    "Gemini (Antigravity) is signed out. Run `agy` once in a terminal to sign in with Google.";

/// How long the version check may take.
const STATUS_LIMIT: Duration = Duration::from_secs(10);

/// What Settings → Accounts shows for Gemini. Never an email or a token.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GeminiStatus {
    pub installed: bool,
    pub binary: Option<String>,
    pub version: Option<String>,
    /// Always `None` in this build: no documented check reads it without
    /// starting a session.
    pub signed_in: Option<bool>,
    pub install_hint: String,
}

/// `AGY_BINARY` when set, else `agy`.
pub fn configured_binary() -> String {
    std::env::var(BINARY_ENV)
        .ok()
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_NAME.to_string())
}

/// `configured` resolved as `claude` and `codex` are; `None` when no such
/// file exists.
pub fn find_binary(configured: &str) -> Option<PathBuf> {
    let found = crate::cli_auth::absolute_binary(configured);
    (found.is_absolute() && found.is_file()).then_some(found)
}

/// The one sentence for "not installed" (1125 review: the same words as the greyed picker rows).
pub const INSTALL_FIRST: &str = "Install the Antigravity CLI first";

/// The sentence for "not installed": [`INSTALL_FIRST`] and nothing else, so a pick that
/// slips past the greyed row fails in the same words (`configured` is the binary looked for).
pub fn not_installed(_configured: &str) -> String {
    INSTALL_FIRST.to_string()
}

/// The status of the configured CLI. Never fails.
pub async fn gemini_status() -> GeminiStatus {
    status_of(&configured_binary()).await
}

/// [`gemini_status`] for a named binary.
pub async fn status_of(configured: &str) -> GeminiStatus {
    let Some(binary) = find_binary(configured) else {
        return GeminiStatus {
            installed: false,
            binary: None,
            version: None,
            signed_in: None,
            install_hint: INSTALL_HINT.to_string(),
        };
    };
    GeminiStatus {
        installed: true,
        binary: Some(binary.display().to_string()),
        version: version(&binary).await,
        signed_in: None,
        install_hint: INSTALL_HINT.to_string(),
    }
}

/// `agy --version`: the first word of its first line that starts with a
/// digit (`inferred`: the output format is not documented).
pub async fn version(binary: &Path) -> Option<String> {
    let run = tokio::process::Command::new(binary)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(STATUS_LIMIT, run).await.ok()?.ok()?;
    if !out.status.success() {
        return None;
    }
    parse_version(&String::from_utf8_lossy(&out.stdout))
}

fn parse_version(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .next()?
        .split_whitespace()
        .map(|w| w.trim_start_matches('v'))
        .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_the_first_number_on_the_first_line() {
        assert_eq!(parse_version("agy 1.5.20\n"), Some("1.5.20".into()));
        assert_eq!(parse_version("v1.6.0 (build x)"), Some("1.6.0".into()));
        assert_eq!(parse_version("Antigravity CLI"), None);
    }

    #[tokio::test]
    async fn not_installed_reads_in_words_with_the_install_hint() {
        let status = status_of("/nonexistent/agy-1125").await;
        assert!(!status.installed);
        assert_eq!(status.signed_in, None);
        assert_eq!(not_installed("agy"), INSTALL_FIRST);
        assert!(status.install_hint.contains("antigravity.google"));
    }
}
