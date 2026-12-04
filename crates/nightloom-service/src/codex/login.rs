//! Sign in to ChatGPT inside Nightloom (item 1121 wave 2; his 4:44 PM ask
//! "shouldnt this be done thru the nightloom app tho?"): no terminal tab.
//!
//! The app-server's own login: `account/login/start {type: "chatgpt"}`
//! answers `{loginId, authUrl}` and listens on localhost for the browser's
//! return; `account/login/completed {loginId, success, error}` ends it;
//! `account/login/cancel {loginId}` stops it. `external`: the Codex
//! 0.173.0 schema; measured live signed out with a temp `CODEX_HOME`
//! 2026-12-04 1:15 AM (start → URL; cancel → `{status: "canceled"}` then
//! `completed {success: false, error: "Login server error: Login was not
//! completed"}`).
//!
//! Nothing here reads a token, an email or an account id: the completion
//! carries none, and Codex writes its credentials itself, only on success.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::client::{Client, ClientInfo, Incoming};

/// How long the browser is waited for before the login gives up.
pub const WAIT_LIMIT: Duration = Duration::from_secs(10 * 60);

/// How long `account/login/start` and `/cancel` may take to answer.
const ASK_LIMIT: Duration = Duration::from_secs(20);

/// How a sign-in ended.
#[derive(Debug, Clone, PartialEq)]
pub enum LoginEnd {
    /// Codex says the login succeeded.
    SignedIn,
    /// He pressed Cancel.
    Canceled,
    /// The browser was not finished within [`WAIT_LIMIT`].
    TimedOut,
    /// It failed: a sentence for the row.
    Failed(String),
}

/// Codex's own failure words, cut to one short line (they name no account:
/// the completion carries only `error`).
fn said(error: Option<&str>) -> String {
    let raw = error
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    let cut: String = raw.chars().take(140).collect();
    if cut.is_empty() {
        "ChatGPT did not finish the sign-in".to_string()
    } else {
        format!("ChatGPT did not finish the sign-in: {cut}")
    }
}

/// Run one sign-in on `binary`'s app-server: start it, hand the browser
/// address to `open` (the app opens his browser; a test records it), then
/// wait for Codex's answer, his Cancel (`cancel`) or `limit`.
pub async fn sign_in(
    binary: &Path,
    open: impl FnOnce(&str) -> Result<(), String>,
    cancel: &CancellationToken,
    limit: Duration,
) -> LoginEnd {
    let mut client =
        match Client::spawn(binary, &["app-server"], None, &ClientInfo::nightloom()).await {
            Ok(c) => c,
            Err(e) => return LoginEnd::Failed(format!("Could not start Codex to sign in: {e}")),
        };
    let started = match client
        .request_within(
            "account/login/start",
            json!({ "type": "chatgpt" }),
            ASK_LIMIT,
        )
        .await
    {
        Ok(v) => v,
        Err(e) => return LoginEnd::Failed(format!("Codex would not start a sign-in: {e}")),
    };
    let text = |k: &str| started.get(k).and_then(Value::as_str).map(String::from);
    let (Some(login), Some(url)) = (text("loginId"), text("authUrl")) else {
        return LoginEnd::Failed("Codex did not give a sign-in address".to_string());
    };
    if let Err(e) = open(&url) {
        stop(&client, &login).await;
        return LoginEnd::Failed(format!("Could not open the browser: {e}"));
    }
    let deadline = tokio::time::sleep(limit);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                stop(&client, &login).await;
                return LoginEnd::Canceled;
            }
            _ = &mut deadline => {
                stop(&client, &login).await;
                return LoginEnd::TimedOut;
            }
            next = client.next() => match next {
                None => return LoginEnd::Failed("Codex stopped before the sign-in finished".to_string()),
                Some(Incoming::Notification { method, params }) if method == "account/login/completed" => {
                    // Another login's end (none is started here) is not this one's.
                    let id = params.get("loginId").and_then(Value::as_str);
                    if id.is_some_and(|id| id != login) {
                        continue;
                    }
                    if params.get("success").and_then(Value::as_bool) == Some(true) {
                        return LoginEnd::SignedIn;
                    }
                    return LoginEnd::Failed(said(params.get("error").and_then(Value::as_str)));
                }
                Some(_) => {}
            }
        }
    }
}

/// Ask Codex to stop listening for the browser; the process goes when the
/// client drops either way.
async fn stop(client: &Client, login: &str) {
    let _ = client
        .request_within(
            "account/login/cancel",
            json!({ "loginId": login }),
            ASK_LIMIT,
        )
        .await;
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Seen = Arc<Mutex<Vec<String>>>;

    fn opened() -> (Seen, impl FnOnce(&str) -> Result<(), String>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s = seen.clone();
        (seen, move |u: &str| {
            s.lock().unwrap().push(u.to_string());
            Ok(())
        })
    }

    #[tokio::test]
    async fn a_finished_browser_signs_in_and_the_address_is_opened() {
        let fake = super::super::testkit::Fake::new("login_ok");
        let (seen, open) = opened();
        let end = sign_in(
            &fake.binary,
            open,
            &CancellationToken::new(),
            Duration::from_secs(20),
        )
        .await;
        assert_eq!(end, LoginEnd::SignedIn);
        let urls = seen.lock().unwrap().clone();
        assert_eq!(urls.len(), 1);
        assert!(urls[0].starts_with("https://auth.openai.com/"), "{urls:?}");
        assert_eq!(
            fake.requests("account/login/start")[0]["params"]["type"],
            "chatgpt"
        );
    }

    #[tokio::test]
    async fn cancel_stops_the_login_and_says_canceled() {
        let fake = super::super::testkit::Fake::new("login_wait");
        let cancel = CancellationToken::new();
        let c = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            c.cancel();
        });
        let (_, open) = opened();
        let end = sign_in(&fake.binary, open, &cancel, Duration::from_secs(20)).await;
        assert_eq!(end, LoginEnd::Canceled);
        let asked = fake.requests("account/login/cancel");
        assert_eq!(asked.len(), 1);
        let started = fake.requests("account/login/start");
        assert!(!started.is_empty());
    }

    #[tokio::test]
    async fn a_browser_never_finished_times_out_and_cancels() {
        let fake = super::super::testkit::Fake::new("login_wait");
        let (_, open) = opened();
        let end = sign_in(
            &fake.binary,
            open,
            &CancellationToken::new(),
            Duration::from_millis(500),
        )
        .await;
        assert_eq!(end, LoginEnd::TimedOut);
        assert_eq!(fake.requests("account/login/cancel").len(), 1);
    }

    #[tokio::test]
    async fn a_failed_login_says_why_in_one_line() {
        let fake = super::super::testkit::Fake::new("login_fail");
        let (_, open) = opened();
        let end = sign_in(
            &fake.binary,
            open,
            &CancellationToken::new(),
            Duration::from_secs(20),
        )
        .await;
        assert_eq!(
            end,
            LoginEnd::Failed(
                "ChatGPT did not finish the sign-in: Login server error: Login was not completed"
                    .into()
            )
        );
    }

    #[tokio::test]
    async fn a_browser_that_will_not_open_cancels_the_login() {
        let fake = super::super::testkit::Fake::new("login_wait");
        let end = sign_in(
            &fake.binary,
            |_: &str| Err("no browser".to_string()),
            &CancellationToken::new(),
            Duration::from_secs(20),
        )
        .await;
        assert_eq!(
            end,
            LoginEnd::Failed("Could not open the browser: no browser".into())
        );
        assert_eq!(fake.requests("account/login/cancel").len(), 1);
    }

    #[test]
    fn codex_words_are_cut_to_one_line() {
        assert_eq!(said(None), "ChatGPT did not finish the sign-in");
        assert!(said(Some("a\nb")).ends_with(": a"));
        assert!(said(Some(&"x".repeat(500))).chars().count() < 200);
    }

    /// Live, signed out: the real `codex app-server` with a temp `CODEX_HOME`
    /// (set on the command line; never ~/.codex), the binary named by
    /// `CODEX_BINARY`. The address is recorded, never opened; Cancel ends it.
    /// `CODEX_HOME=$(mktemp -d) CODEX_BINARY=… cargo test … live_signed_out -- --ignored`
    #[tokio::test]
    #[ignore = "live: the real Codex, signed out, temp CODEX_HOME"]
    async fn live_signed_out_sign_in_and_plan_read() {
        let home = std::env::var("CODEX_HOME").expect("a temp CODEX_HOME");
        assert!(!home.ends_with(".codex"), "never his own Codex home");
        let binary = std::path::PathBuf::from(std::env::var("CODEX_BINARY").expect("CODEX_BINARY"));
        let cancel = CancellationToken::new();
        let c = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await;
            c.cancel();
        });
        let (seen, open) = opened();
        let end = sign_in(&binary, open, &cancel, Duration::from_secs(60)).await;
        assert_eq!(end, LoginEnd::Canceled);
        let urls = seen.lock().unwrap().clone();
        assert!(urls[0].starts_with("https://auth.openai.com/"), "{urls:?}");
        let err = super::super::limits::read(&binary).await.unwrap_err();
        eprintln!("signed-out plan read: {err}");
        assert!(err.contains("authentication required"), "{err}");
    }
}
