//! Bitwarden's logins for Claude's browser (nightshift item 1204): the
//! logins whose website matches a page, by name and username only, and the
//! one login Nightloom fills into the page — the values read here go to
//! the browser's helper and nowhere else ([`crate::claude_browser`]).

use serde::Serialize;
use serde_json::Value;

use super::{Vault, host_of, locked_words, nonempty, valid_id};

/// One login as the tab's picker, the card and the Model panel show it:
/// never a password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoginView {
    pub id: String,
    /// The item's name in the vault.
    pub name: String,
    /// The account: what the card and the model are told.
    pub username: String,
    /// Its first website's host.
    pub host: String,
}

/// A login's two values. `Debug` shows the username alone.
pub struct LoginValues {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for LoginValues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LoginValues({}, hidden)", self.username)
    }
}

/// The most logins one list returns.
pub const LIST_MAX: usize = 500;

fn login_view(item: &Value) -> Option<LoginView> {
    // Type 1 is a login; a card, a note or an identity has no password.
    if item.get("type").and_then(Value::as_u64) != Some(1) {
        return None;
    }
    let login = item.get("login")?;
    nonempty(login.get("password"))?;
    let host = login
        .get("uris")
        .and_then(Value::as_array)
        .and_then(|u| u.first())
        .and_then(|u| u.get("uri"))
        .and_then(Value::as_str)
        .map(host_of)
        .unwrap_or_default();
    Some(LoginView {
        id: item.get("id").and_then(Value::as_str)?.to_string(),
        name: item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("(no name)")
            .to_string(),
        username: nonempty(login.get("username")).unwrap_or_default(),
        host,
    })
}

/// The address `bw list items --url` is given for a host or a URL.
pub fn url_for(host_or_url: &str) -> Option<String> {
    let t = host_or_url.trim();
    if t.is_empty() || t.starts_with('-') || t.chars().any(char::is_whitespace) {
        return None;
    }
    Some(if t.contains("://") {
        t.to_string()
    } else {
        format!("https://{t}")
    })
}

impl Vault {
    fn list_logins(&self, args: &[&str]) -> Result<Vec<LoginView>, String> {
        let key = self.key().ok_or_else(locked_words)?;
        let (code, out, err) = self.run(args, Some(&key))?;
        if code != 0 {
            return Err(self.failed(&err));
        }
        let items: Vec<Value> = serde_json::from_str(out.trim())
            .map_err(|_| "Bitwarden's answer could not be read.".to_string())?;
        Ok(items.iter().filter_map(login_view).take(LIST_MAX).collect())
    }

    /// The logins whose website Bitwarden matches to `host_or_url`
    /// (`bw list items --url`, by each item's own match rule).
    pub fn logins_for(&self, host_or_url: &str) -> Result<Vec<LoginView>, String> {
        let url = url_for(host_or_url).ok_or("That is not a website.")?;
        self.list_logins(&["list", "items", "--url", &url])
    }

    /// Every login in the vault, by host and username (the Model panel's
    /// list of what a chat could ask for).
    pub fn all_logins(&self) -> Result<Vec<LoginView>, String> {
        let mut all = self.list_logins(&["list", "items"])?;
        all.sort_by(|a, b| (&a.host, &a.username).cmp(&(&b.host, &b.username)));
        Ok(all)
    }

    /// The login's username and password (`bw get item`). Never logged;
    /// an error never carries either.
    pub fn login(&self, item_id: &str) -> Result<LoginValues, String> {
        if !valid_id(item_id) {
            return Err("That is not a Bitwarden item id.".into());
        }
        let key = self.key().ok_or_else(locked_words)?;
        let (code, out, err) = self.run(&["get", "item", item_id], Some(&key))?;
        if code != 0 {
            return Err(self.failed(&err));
        }
        let item: Value = serde_json::from_str(out.trim())
            .map_err(|_| "Bitwarden's answer could not be read.".to_string())?;
        let login = item.get("login");
        let password = nonempty(login.and_then(|l| l.get("password")))
            .ok_or("That item has no password.")?;
        Ok(LoginValues {
            username: nonempty(login.and_then(|l| l.get("username"))).unwrap_or_default(),
            password,
        })
    }
}
