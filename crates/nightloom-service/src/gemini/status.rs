//! Whether the Antigravity CLI is installed (item 1125), for Settings →
//! Accounts — [`crate::codex::status`]'s shape for the third engine.
//!
//! [`status_of`] is its path and version only (the model picker reads it).
//! [`account_of`] (item 1326, Settings → Accounts) adds whether it is signed
//! in, asked of `agy acp` without a prompt — no model tokens: ACP's
//! `auth/status` when the CLI offers it (`external`, agentclientprotocol.com
//! /protocol/schema, read 2026-12-16), else a `session/new` that a signed-out
//! CLI refuses "Authentication required", code -32000 (`external`,
//! antigravity.google/docs/ide/extensions/acp.md, fetched 2026-12-04); the
//! empty session is closed at once. Nightloom never opens `~/.gemini`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use super::translate::{self, ErrorKind};
use crate::codex::{Client, ClientError, ClientInfo, Handshake};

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
    /// `None` from [`status_of`] (not asked) and when the check could not
    /// tell; [`account_of`] fills it.
    pub signed_in: Option<bool>,
    /// The CLI offers ACP's `logout` (`agentCapabilities.auth.logout`), so
    /// Settings' Sign out can run it (item 1326). Only [`account_of`] asks.
    pub can_sign_out: bool,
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
            can_sign_out: false,
            install_hint: INSTALL_HINT.to_string(),
        };
    };
    GeminiStatus {
        installed: true,
        binary: Some(binary.display().to_string()),
        version: version(&binary).await,
        signed_in: None,
        can_sign_out: false,
        install_hint: INSTALL_HINT.to_string(),
    }
}

/// How long the signed-in check's request may take (`agy acp` 1.5.32
/// answered `session/new` in ~1 s, measured 2026-12-16).
const CHECK_LIMIT: Duration = Duration::from_secs(15);
/// How long closing the check's empty session may take; it is dropped anyway.
const CLOSE_LIMIT: Duration = Duration::from_secs(3);

/// [`status_of`] plus whether it is signed in and can sign out (item 1326).
/// Never fails; an answer it cannot read leaves `signed_in` `None`.
pub async fn account_of(configured: &str) -> GeminiStatus {
    let mut status = status_of(configured).await;
    let Some(binary) = status.binary.as_deref().map(PathBuf::from) else {
        return status;
    };
    if let Some((signed_in, can_sign_out)) = check(&binary).await {
        status.signed_in = signed_in;
        status.can_sign_out = can_sign_out;
    }
    status
}

/// [`account_of`] for the configured CLI.
pub async fn gemini_account() -> GeminiStatus {
    account_of(&configured_binary()).await
}

/// The folder `agy acp` starts in for a check or a sign-out: an empty one
/// of Nightloom's own, so no project is read.
fn quiet_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("nightloom-gemini-check");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Start `agy acp` and greet it; the client and its capabilities.
async fn start(binary: &Path) -> Result<(Client, Value), ClientError> {
    let info = ClientInfo::nightloom();
    let handshake = Handshake {
        initialize: json!({
            "protocolVersion": super::engine::PROTOCOL_VERSION,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false,
            },
            "clientInfo": { "name": info.name, "title": info.title, "version": info.version },
        }),
        initialized: false,
        jsonrpc: true,
    };
    let (client, answer) =
        Client::spawn_with(binary, &["acp"], Some(&quiet_dir()), &handshake).await?;
    let caps = answer
        .get("agentCapabilities")
        .cloned()
        .unwrap_or(Value::Null);
    Ok((client, caps))
}

/// Whether `caps` offers `path` (ACP: omitted or `null` is "no", `{}` is "yes").
fn offers(caps: &Value, path: &str) -> bool {
    caps.pointer(path).is_some_and(|v| !v.is_null())
}

/// `(signed in, can sign out)`; `None` when `agy acp` would not start.
async fn check(binary: &Path) -> Option<(Option<bool>, bool)> {
    let (client, caps) = start(binary).await.ok()?;
    let can_sign_out = offers(&caps, "/auth/logout");
    if offers(&caps, "/auth/status") {
        let state = client
            .request_within("auth/status", json!({}), CHECK_LIMIT)
            .await
            .ok()
            .and_then(|a| a.get("state").and_then(Value::as_str).map(String::from));
        let signed_in = match state.as_deref() {
            Some("authenticated") | Some("not_required") => Some(true),
            Some("unauthenticated") => Some(false),
            _ => None,
        };
        if signed_in.is_some() {
            return Some((signed_in, can_sign_out));
        }
    }
    let cwd = quiet_dir().to_string_lossy().into_owned();
    let answer = client
        .request_within(
            "session/new",
            json!({ "cwd": cwd, "mcpServers": [] }),
            CHECK_LIMIT,
        )
        .await;
    let signed_in = signed_in_from(&answer);
    let made = answer
        .as_ref()
        .ok()
        .and_then(|a| a.get("sessionId"))
        .and_then(Value::as_str);
    if let Some(id) = made
        && offers(&caps, "/sessionCapabilities/close")
    {
        let _ = client
            .request_within("session/close", json!({ "sessionId": id }), CLOSE_LIMIT)
            .await;
    }
    Some((signed_in, can_sign_out))
}

/// What a `session/new` answer says: made → signed in; refused as signed
/// out → signed out; anything else (a timeout, another error) → unknown.
fn signed_in_from(answer: &Result<Value, ClientError>) -> Option<bool> {
    match answer {
        Ok(_) => Some(true),
        Err(ClientError::Rpc { code, message, .. })
            if translate::error_kind(*code, message) == ErrorKind::SignedOut =>
        {
            Some(false)
        }
        Err(_) => None,
    }
}

/// Sign out through ACP's `logout` (item 1326). `Err` is a sentence.
pub async fn sign_out(configured: &str) -> Result<(), String> {
    let Some(binary) = find_binary(configured) else {
        return Err(not_installed(configured));
    };
    let (client, caps) = start(&binary)
        .await
        .map_err(|e| format!("Antigravity's ACP server did not start: {e}"))?;
    if !offers(&caps, "/auth/logout") {
        return Err("this Antigravity CLI has no sign-out Nightloom can run".into());
    }
    client
        .request_within("logout", json!({}), CHECK_LIMIT)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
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

    // Item 1326: Settings knows signed in from signed out (the old build never read it).
    use super::super::testkit::Fake;

    #[tokio::test]
    async fn a_signed_in_cli_reads_signed_in_and_its_check_session_is_closed() {
        let fake = Fake::new("text");
        let s = account_of(&fake.binary.display().to_string()).await;
        assert!(s.installed);
        assert_eq!(s.signed_in, Some(true));
        assert!(s.can_sign_out);
        assert!(
            fake.requests("session/prompt").is_empty(),
            "no prompt, no tokens"
        );
        assert_eq!(fake.requests("session/new").len(), 1);
        assert_eq!(fake.requests("session/close").len(), 1);
    }

    #[tokio::test]
    async fn a_signed_out_cli_reads_signed_out() {
        let fake = Fake::new("signed-out");
        let s = account_of(&fake.binary.display().to_string()).await;
        assert_eq!(s.signed_in, Some(false));
        assert!(fake.requests("session/close").is_empty());
    }

    #[tokio::test]
    async fn auth_status_is_asked_first_when_offered() {
        let fake = Fake::new("signed-out");
        fake.flag("auth-status");
        let s = account_of(&fake.binary.display().to_string()).await;
        assert_eq!(s.signed_in, Some(false));
        assert_eq!(fake.requests("auth/status").len(), 1);
        assert!(fake.requests("session/new").is_empty());
    }

    #[test]
    fn an_answer_it_cannot_read_is_unknown() {
        let late = Err(ClientError::Timeout("session/new".into()));
        assert_eq!(signed_in_from(&late), None);
        let other = ClientError::Rpc {
            code: -32603,
            message: "internal".into(),
            data: None,
        };
        assert_eq!(signed_in_from(&Err(other)), None);
        let out = ClientError::Rpc {
            code: -32000,
            message: "Authentication required".into(),
            data: None,
        };
        assert_eq!(signed_in_from(&Err(out)), Some(false));
    }

    #[tokio::test]
    async fn sign_out_runs_acp_logout_and_then_reads_signed_out() {
        let fake = Fake::new("text");
        let bin = fake.binary.display().to_string();
        sign_out(&bin).await.unwrap();
        assert_eq!(fake.requests("logout").len(), 1);
        assert_eq!(account_of(&bin).await.signed_in, Some(false));
    }
}
