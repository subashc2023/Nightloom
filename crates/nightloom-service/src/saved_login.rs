//! `use_saved_login` (nightshift item 1204 (c), 2026-12-06). His model:
//! "there's a list of logins that are saved and each time there's a login
//! screen… [it] can ask me whether it's allowed to use one of the logins
//! and it's not able to see it but it works".
//!
//! The model calls `use_saved_login(host, username?)` on a sign-in page of
//! Claude's browser. Its own gate defers the call in every position (a rule
//! never answers it); the turn shows a card — *Fill saved credentials in
//! Browser*: the site, the account (username only), **Allow once**,
//! **Always for this site**, **Deny**. On an Allow the turn (never the
//! model, never the window) reads the login from Bitwarden and fills it
//! into the chat's browser page, then notes the username here; the tool
//! reads the note and says "Filled as <username>". The model never receives
//! a password: not in the call, the result, the card or the transcript.
//!
//! **Always for this site** is per chat ([`ALWAYS_FILE`] in the chat's ask
//! directory) and the Model panel lists and revokes it. Every answer is
//! kept in the chat's history ([`HISTORY_FILE`]): title, site, account,
//! outcome, when — what the Model panel's list shows.

use std::path::Path;

use nightloom_core::ToolDef;
use nightloom_core::tool::{CancellationToken, Effect, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The tool's name: `mcp__nightloom__use_saved_login` on the CLI.
pub const TOOL_NAME: &str = "use_saved_login";

/// Its gate's `PreToolUse` matcher, kept out of the Ask hook's own
/// (`ask::MATCHER`) as `request_secret`'s is.
pub const GATE_MATCHER: &str = "mcp__nightloom__use_saved_login";

/// The note of fills the turn made, in the chat's ask directory:
/// `{"<host>": {"username", "at"}}` — usernames, never a password.
pub const FILLED_FILE: &str = "logins-filled.json";

/// The chat's *Always for this site*: `{"<host>": {"item_id", "username"}}`.
pub const ALWAYS_FILE: &str = "logins-always.json";

/// The chat's answers, one JSON object per line ([`HistoryEntry`]).
pub const HISTORY_FILE: &str = "logins-history.jsonl";

/// The card's title (his reference, 2026-12-06).
pub const TITLE: &str = "Fill saved credentials in Browser";

pub const DECLINED: &str = "The user declined: the login was not filled. Do not ask again for this site in this reply unless they say to; ask them to sign in themselves in the browser tab if it is needed.";

pub const SUBAGENT_REFUSED: &str = "Not run: only the main chat can ask the user to use a saved login. Say in your report which site needs signing in.";

pub const SIDE_REFUSED: &str = "A saved login can be filled only from the main chat, where its card shows; ask the user to sign in in this browser tab, or leave it to the main conversation.";

/// A deny the turn writes when the fill could not happen.
pub fn not_filled(why: &str) -> String {
    format!("Not filled: {why}. The login was not used.")
}

/// The host the model named, normalised: `github.com` from
/// `https://www.github.com/login`. `Err` with the reason otherwise.
pub fn requested_host(input: &Value) -> Result<String, String> {
    let raw = input
        .get("host")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    let h = normal_host(raw);
    if h.is_empty() || h.starts_with('-') || !h.contains('.') {
        return Err(
            "use_saved_login needs `host`: the sign-in page's site, like github.com.".into(),
        );
    }
    Ok(h)
}

/// The account the model named, if any.
pub fn requested_username(input: &Value) -> Option<String> {
    input
        .get("username")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// `https://www.Example.com:443/a` → `example.com`.
pub fn normal_host(raw: &str) -> String {
    let rest = raw.split_once("://").map(|(_, r)| r).unwrap_or(raw);
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    let host = host
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    host.strip_prefix("www.")
        .map(str::to_string)
        .unwrap_or(host)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .collect()
}

/// One *Always for this site*.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Always {
    pub item_id: String,
    pub username: String,
}

fn read_map<T: for<'de> Deserialize<'de>>(path: &Path) -> std::collections::BTreeMap<String, T> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_json(path: &Path, v: &impl Serialize) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    crate::claude_browser::logins::write_private(path, &serde_json::to_vec(v)?)
}

/// The chat's standing allows, by host.
pub fn always(chat_dir: &Path) -> std::collections::BTreeMap<String, Always> {
    read_map(&chat_dir.join(ALWAYS_FILE))
}

/// The standing allow for `host` (or a site it is a subdomain of).
pub fn always_for(chat_dir: &Path, host: &str) -> Option<Always> {
    always(chat_dir)
        .into_iter()
        .find(|(h, _)| crate::claude_browser::logins::same_site(h, host))
        .map(|(_, a)| a)
}

pub fn set_always(chat_dir: &Path, host: &str, a: Always) -> std::io::Result<()> {
    let mut m = always(chat_dir);
    m.insert(host.to_string(), a);
    write_json(&chat_dir.join(ALWAYS_FILE), &m)
}

/// Revoke `host`'s standing allow (the Model panel's ×).
pub fn revoke_always(chat_dir: &Path, host: &str) -> std::io::Result<()> {
    let mut m = always(chat_dir);
    m.remove(host);
    write_json(&chat_dir.join(ALWAYS_FILE), &m)
}

/// The turn filled `host` as `username` (`partial`: the page had no
/// password field, a two-step sign-in): the tool reads it once.
pub fn note_filled(
    chat_dir: &Path,
    host: &str,
    username: &str,
    partial: bool,
) -> std::io::Result<()> {
    let mut m: std::collections::BTreeMap<String, Value> = read_map(&chat_dir.join(FILLED_FILE));
    m.insert(
        host.to_string(),
        json!({"username": username, "partial": partial, "at": chrono::Utc::now().to_rfc3339()}),
    );
    write_json(&chat_dir.join(FILLED_FILE), &m)
}

/// The note for `host` — the username and whether only it went in —
/// removed as it is read.
pub fn take_filled(chat_dir: &Path, host: &str) -> Option<(String, bool)> {
    let path = chat_dir.join(FILLED_FILE);
    let mut m: std::collections::BTreeMap<String, Value> = read_map(&path);
    let v = m.remove(host)?;
    let _ = write_json(&path, &m);
    Some((
        v["username"].as_str().unwrap_or_default().to_string(),
        v["partial"] == true,
    ))
}

/// Which login to fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginPick {
    /// This vault item (an *Always for this site*).
    Item(String),
    /// The site's login for this account, or its only one.
    Account(Option<String>),
}

/// What a fill did: the item and the account, never a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilledLogin {
    pub item_id: String,
    pub username: String,
    /// Only the username went in (no password field on the page).
    pub partial: bool,
}

/// What the app says when no browser can be filled from here (the away
/// server, a test).
pub const NO_BROWSER: &str = "Claude's browser is not running on this computer";

/// Fill `pick`'s login for `host` into `session`'s browser (item 1204):
/// Bitwarden is read here, the values go to the browser's helper, and only
/// the item and the account come back. Used by the desktop's turn.
pub async fn fill_with(
    vault: std::sync::Arc<crate::bitwarden::Vault>,
    browsers: &crate::claude_browser::Browsers,
    session: &str,
    host: &str,
    pick: &LoginPick,
) -> Result<FilledLogin, String> {
    let item_id = match pick {
        LoginPick::Item(id) => id.clone(),
        LoginPick::Account(want) => {
            let (v, h) = (vault.clone(), host.to_string());
            let all = tokio::task::spawn_blocking(move || v.logins_for(&h))
                .await
                .map_err(|_| "Bitwarden could not be read".to_string())??;
            let found: Vec<_> = all
                .into_iter()
                .filter(|l| {
                    want.as_deref()
                        .is_none_or(|u| l.username.eq_ignore_ascii_case(u))
                })
                .collect();
            match found.as_slice() {
                [] => {
                    return Err(match want {
                        Some(u) => format!("the user has no saved login for {host} as {u}"),
                        None => format!("the user has no saved login for {host}"),
                    });
                }
                [one] => one.id.clone(),
                many => {
                    let names: Vec<&str> = many.iter().map(|l| l.username.as_str()).collect();
                    return Err(format!(
                        "the user has {} saved logins for {host} ({}); call again with `username` set to the one to use",
                        many.len(),
                        names.join(", ")
                    ));
                }
            }
        }
    };
    let (v, id) = (vault.clone(), item_id.clone());
    let values = tokio::task::spawn_blocking(move || v.login(&id))
        .await
        .map_err(|_| "Bitwarden could not be read".to_string())??;
    let filled = browsers
        .fill(session, &values.username, &values.password)
        .await?;
    drop(values.password);
    if !filled.user && !filled.pass {
        return Err("no sign-in field on this page".into());
    }
    Ok(FilledLogin {
        item_id,
        username: values.username,
        partial: !filled.pass,
    })
}

/// What became of one card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    AllowedOnce,
    Always,
    /// Filled with no card, by an *Always for this site*.
    ByAlways,
    Denied,
    TimedOut,
    /// Allowed, but nothing could be filled (locked vault, no field…).
    Failed,
}

/// One line of the chat's history: never a password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub title: String,
    pub host: String,
    #[serde(default)]
    pub username: String,
    pub outcome: Outcome,
    /// RFC 3339.
    pub at: String,
}

pub fn record(chat_dir: &Path, host: &str, username: &str, outcome: Outcome) {
    use std::io::Write as _;
    let e = HistoryEntry {
        title: TITLE.into(),
        host: host.into(),
        username: username.into(),
        outcome,
        at: chrono::Utc::now().to_rfc3339(),
    };
    let _ = std::fs::create_dir_all(chat_dir);
    if let (Ok(mut f), Ok(line)) = (
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(chat_dir.join(HISTORY_FILE)),
        serde_json::to_string(&e),
    ) {
        let _ = writeln!(f, "{line}");
    }
}

/// The chat's history, newest first.
pub fn history(chat_dir: &Path) -> Vec<HistoryEntry> {
    let mut v: Vec<HistoryEntry> = std::fs::read_to_string(chat_dir.join(HISTORY_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    v.reverse();
    v
}

/// The tool, served beside `request_secret`. It fills nothing itself: the
/// turn does, on his answer, and notes the username for it.
pub struct UseSavedLogin {
    chat_dir: std::path::PathBuf,
}

impl UseSavedLogin {
    pub fn new(chat_dir: impl Into<std::path::PathBuf>) -> Self {
        Self {
            chat_dir: chat_dir.into(),
        }
    }
}

#[async_trait::async_trait]
impl Tool for UseSavedLogin {
    fn effect(&self) -> Effect {
        Effect::Mutating
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: TOOL_NAME.into(),
            description: "On a sign-in page in your Playwright browser, ask the user to fill \
                 one of their saved logins (Bitwarden). They approve on a card; Nightloom fills \
                 the username and password into the page — you never see the password — and you \
                 get back the username it signed in as, or that they declined. Then press the \
                 page's sign-in button yourself. `host` is the page's site, like github.com; \
                 `username` picks an account when they have several. Never ask the user to type \
                 a password into the chat."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "host": {"type": "string", "description": "The sign-in page's site, like github.com."},
                    "username": {"type": "string", "description": "Which account, when the user has several for the site (optional)."}
                },
                "required": ["host"]
            }),
        }
    }

    async fn call(&self, input: Value, _cancel: &CancellationToken) -> Result<String, String> {
        let host = requested_host(&input)?;
        match take_filled(&self.chat_dir, &host) {
            Some((u, true)) => Ok(format!(
                "Filled the username {u} on {host}; this page has no password field. Press Next, then call use_saved_login again on the password page."
            )),
            Some((u, false)) if u.is_empty() => Ok(format!(
                "Filled the saved login for {host} (it has no username). Press the page's sign-in button."
            )),
            Some((u, false)) => Ok(format!(
                "Filled as {u} on {host}. Press the page's sign-in button; a code page after it is the user's to answer."
            )),
            None => Err(DECLINED.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_normalised_and_bad_ones_refused() {
        let h = |s: &str| requested_host(&json!({ "host": s }));
        assert_eq!(h("https://www.GitHub.com/login?x=1").unwrap(), "github.com");
        assert_eq!(h("accounts.google.com").unwrap(), "accounts.google.com");
        assert_eq!(h("user@site.org:8443").unwrap(), "site.org");
        assert!(h("").is_err());
        assert!(h("localhost").is_err());
        assert!(requested_host(&json!({})).is_err());
    }

    #[tokio::test]
    async fn the_tool_reads_the_note_once_and_otherwise_says_declined() {
        let d = std::env::temp_dir().join(format!("nl-1204-tool-{}", uuid::Uuid::new_v4()));
        let t = UseSavedLogin::new(&d);
        let c = CancellationToken::new();
        let input = json!({"host": "github.com"});
        assert_eq!(t.call(input.clone(), &c).await.unwrap_err(), DECLINED);
        note_filled(&d, "github.com", "octo", false).unwrap();
        let ok = t.call(input.clone(), &c).await.unwrap();
        assert!(ok.starts_with("Filled as octo on github.com"), "{ok}");
        assert!(t.call(input, &c).await.is_err(), "read once");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn always_is_per_chat_matches_subdomains_and_revokes() {
        let d = std::env::temp_dir().join(format!("nl-1204-always-{}", uuid::Uuid::new_v4()));
        let a = Always {
            item_id: "i1".into(),
            username: "octo".into(),
        };
        set_always(&d, "github.com", a.clone()).unwrap();
        assert_eq!(always_for(&d, "github.com"), Some(a.clone()));
        assert_eq!(always_for(&d, "gist.github.com"), Some(a));
        assert_eq!(always_for(&d.join("other"), "github.com"), None);
        revoke_always(&d, "github.com").unwrap();
        assert_eq!(always_for(&d, "github.com"), None);
        record(&d, "github.com", "octo", Outcome::Denied);
        record(&d, "github.com", "octo", Outcome::AllowedOnce);
        let h = history(&d);
        assert_eq!(h[0].outcome, Outcome::AllowedOnce);
        assert_eq!(h[1].outcome, Outcome::Denied);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(all(test, unix))]
#[path = "saved_login_1204_tests.rs"]
mod turn_tests;
