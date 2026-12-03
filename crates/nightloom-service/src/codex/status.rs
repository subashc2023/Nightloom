//! Whether the Codex CLI is installed and signed in (item 1120), for
//! Settings → Accounts — [`crate::cli_auth`]'s shape for the second CLI.
//!
//! Booleans, the binary's path and its version: nothing else leaves here.
//! `codex login status` prints who is signed in, so only its **exit code**
//! is read; its stdout and stderr go to `/dev/null` and are never returned,
//! logged or shown. Nightloom never opens Codex's stored credentials.
//!
//! `external`, learn.chatgpt.com/docs/auth.md (fetched 2026-12-03): `codex
//! login`, `codex login status`, `codex logout`. `inferred`: exit 0 means
//! signed in and non-zero signed out — to verify once Codex is installed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

/// The variable that names the Codex binary (tests, the window's harness).
/// There is no setting for it in this build.
pub const BINARY_ENV: &str = "CODEX_BINARY";

/// The three documented ways to install Codex, as text. Nightloom never
/// runs any of them.
pub const INSTALL_HINT: &str = "Install the Codex CLI one of three ways, then sign in: \
`curl -fsSL https://chatgpt.com/codex/install.sh | sh`, \
`npm install -g @openai/codex`, or `brew install --cask codex`.";

/// Where a signed-out reader is sent.
pub const SIGNED_OUT: &str =
    "ChatGPT (Codex) is signed out. Sign in from Settings \u{2192} Accounts.";

/// How long each check may take; a hung CLI must not hold the pane.
const STATUS_LIMIT: Duration = Duration::from_secs(10);

/// What Settings → Accounts shows for ChatGPT (Codex). Never an email, a
/// token or a plan id.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodexStatus {
    pub installed: bool,
    /// The CLI's absolute path, when installed — what Sign in types
    /// `login` after, so it does not depend on the shell's `PATH`.
    pub binary: Option<String>,
    pub version: Option<String>,
    /// `None` when not installed or the check could not run.
    pub signed_in: Option<bool>,
    pub install_hint: String,
}

/// The binary name or path this process is configured with:
/// `CODEX_BINARY` when set, else `codex`.
pub fn configured_binary() -> String {
    std::env::var(BINARY_ENV)
        .ok()
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| "codex".to_string())
}

/// `configured` resolved the way a connect resolves `claude`
/// ([`crate::resolve_binary`]: `PATH`, then the usual install folders) and
/// made absolute; `None` when no such file exists.
pub fn find_binary(configured: &str) -> Option<PathBuf> {
    let found = crate::cli_auth::absolute_binary(configured);
    (found.is_absolute() && found.is_file()).then_some(found)
}

/// The sentence for "Codex is not installed", with the install hint and
/// where it was looked for.
pub fn not_installed(configured: &str) -> String {
    format!(
        "The Codex CLI (`{configured}`) is not installed \u{2014} looked on {}. {INSTALL_HINT}",
        crate::searched_locations().join(", ")
    )
}

/// The status of the configured CLI. Never fails.
pub async fn codex_status() -> CodexStatus {
    status_of(&configured_binary()).await
}

/// [`codex_status`] for a named binary.
pub async fn status_of(configured: &str) -> CodexStatus {
    let Some(binary) = find_binary(configured) else {
        return CodexStatus {
            installed: false,
            binary: None,
            version: None,
            signed_in: None,
            install_hint: INSTALL_HINT.to_string(),
        };
    };
    let (version, signed_in) = tokio::join!(version(&binary), signed_in(&binary));
    CodexStatus {
        installed: true,
        binary: Some(binary.display().to_string()),
        version,
        signed_in,
        install_hint: INSTALL_HINT.to_string(),
    }
}

/// `codex --version`'s version: the last word of its first line
/// (`codex-cli 0.63.0` → `0.63.0`).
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
    let word = stdout.lines().next()?.split_whitespace().last()?;
    // A version, not a sentence: digits lead it.
    word.chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
        .then(|| word.to_string())
}

/// Whether the CLI is signed in, by `codex login status`'s exit code alone.
/// `None` when it could not run or did not end in time.
pub async fn signed_in(binary: &Path) -> Option<bool> {
    let run = tokio::process::Command::new(binary)
        .args(["login", "status"])
        .stdin(std::process::Stdio::null())
        // Both discarded unread: this command prints the account.
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status();
    let status = tokio::time::timeout(STATUS_LIMIT, run).await.ok()?.ok()?;
    // Ended by a signal is "could not tell", not "signed out".
    status.code().map(|c| c == 0)
}

/// The line Sign in types into a terminal tab: `'<absolute codex>' login`.
/// `None` when Codex is not installed.
pub fn sign_in_line(configured: &str) -> Option<String> {
    let binary = find_binary(configured)?;
    let quoted = binary.display().to_string().replace('\'', r"'\''");
    Some(format!("'{quoted}' login"))
}

/// `codex logout`. Its output is discarded; the error is a sentence.
pub async fn sign_out(configured: &str) -> Result<(), String> {
    let binary = find_binary(configured).ok_or_else(|| not_installed(configured))?;
    run_quiet(&binary, &["logout"], "Codex").await
}

/// Run `binary args…` with nothing read from it, for a sign-out: `Ok` on
/// exit 0, else a sentence naming `what` and the exit code — never the
/// command's own words, which may name the account.
pub async fn run_quiet(binary: &Path, args: &[&str], what: &str) -> Result<(), String> {
    let run = tokio::process::Command::new(binary)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status();
    let shown = args.join(" ");
    match tokio::time::timeout(STATUS_LIMIT, run).await {
        Err(_) => Err(format!("{what}'s `{shown}` did not finish in time")),
        Ok(Err(e)) => Err(format!("could not run {what}'s `{shown}`: {e}")),
        Ok(Ok(s)) if s.success() => Ok(()),
        Ok(Ok(s)) => Err(match s.code() {
            Some(code) => format!("{what}'s `{shown}` failed (exit code {code})"),
            None => format!("{what}'s `{shown}` was stopped before it finished"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_the_last_word_of_the_first_line() {
        assert_eq!(
            parse_version("codex-cli 0.63.0\n").as_deref(),
            Some("0.63.0")
        );
        assert_eq!(parse_version("0.1.0").as_deref(), Some("0.1.0"));
        assert_eq!(parse_version("error: unknown flag"), None);
        assert_eq!(parse_version(""), None);
    }

    #[tokio::test]
    async fn not_installed_reads_in_words_with_the_install_hint() {
        let missing = std::env::temp_dir()
            .join(format!("no-codex-{}", uuid::Uuid::new_v4()))
            .display()
            .to_string();
        let s = status_of(&missing).await;
        assert!(!s.installed);
        assert_eq!((s.binary, s.version, s.signed_in), (None, None, None));
        for way in [
            "install.sh",
            "npm install -g @openai/codex",
            "brew install --cask codex",
        ] {
            assert!(s.install_hint.contains(way), "{way}");
        }
        let sentence = not_installed(&missing);
        assert!(sentence.contains("is not installed"));
        assert!(sentence.contains("brew install --cask codex"));
        assert_eq!(sign_in_line(&missing), None);
        assert!(
            sign_out(&missing)
                .await
                .unwrap_err()
                .contains("not installed")
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_signed_in_cli_reads_true_and_nothing_of_the_account() {
        let fake = super::super::testkit::Fake::new("plain");
        let s = status_of(&fake.binary.display().to_string()).await;
        assert!(s.installed);
        assert_eq!(s.signed_in, Some(true));
        assert_eq!(s.version.as_deref(), Some("0.0.1-fake"));
        assert_eq!(s.binary.as_deref(), Some(fake.binary.to_str().unwrap()));
        // The fake's `login status` prints an address; none of the status is it.
        let shown = serde_json::to_string(&s).unwrap();
        assert!(!shown.contains("example.org"), "{shown}");
        assert!(!shown.contains('@') || shown.contains("@openai/codex"));
        assert_eq!(
            sign_in_line(&fake.binary.display().to_string()),
            Some(format!("'{}' login", fake.binary.display()))
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_signed_out_cli_reads_false_and_sign_out_runs_logout() {
        let fake = super::super::testkit::Fake::new("signed_out");
        let binary = fake.binary.display().to_string();
        assert_eq!(status_of(&binary).await.signed_in, Some(false));
        sign_out(&binary).await.expect("logout exits 0");
        assert!(fake.calls().iter().any(|c| c["cli"] == "logout"));
        // A failing command is a sentence with its exit code, not its output.
        let err = run_quiet(&fake.binary, &["no-such-command"], "Codex")
            .await
            .unwrap_err();
        assert_eq!(err, "Codex's `no-such-command` failed (exit code 2)");
    }
}
