//! Claude's browser's logins, the window's side (nightshift item 1204):
//! the tab's saved-sites list and *Forget*, its *Fill from Bitwarden*, and
//! the Model panel's saved-logins list, standing allows and history. No
//! command here returns or logs a password or a cookie's value.

use std::path::PathBuf;
use std::sync::Arc;

use nightloom_service::bitwarden::{Ready, Vault, logins::LoginView};
use nightloom_service::claude_browser::{Filled, logins, logins::SavedSite};
use nightloom_service::saved_login;
use serde::Serialize;
use tauri::State;

use crate::AppState;
use crate::claude_browser::Host;

/// A browser key's chat: an aside's (`<chat>~aside~<name>`) is its chat's.
fn chat_of(session: &str) -> &str {
    session
        .split(nightloom_service::claude_browser::ASIDE_MARK)
        .next()
        .unwrap_or(session)
}

/// The chat's ask directory in the open project.
async fn ask_dir(state: &AppState, session: &str) -> Result<PathBuf, String> {
    let chat = chat_of(session);
    if !nightloom_service::store::is_log_id(chat) || chat.contains("..") {
        return Err("not a chat".into());
    }
    Ok(state.log_dir().await.join("ask").join(chat))
}

async fn logins_file(host: &Host, state: &AppState, session: &str) -> Result<PathBuf, String> {
    if let Some(f) = host.browsers.logins_file(session) {
        return Ok(f);
    }
    logins::file_for(&ask_dir(state, session).await?)
        .ok_or_else(|| "this chat keeps no logins".to_string())
}

/// The sites the chat's project keeps logins for (the tab's list).
#[tauri::command]
pub async fn claude_browser_logins(
    host: State<'_, Host>,
    state: State<'_, AppState>,
    session: String,
) -> Result<Vec<SavedSite>, String> {
    let f = logins_file(&host, &state, &session).await?;
    Ok(logins::sites(&f))
}

/// *Forget* one site, or every site (`site` null): out of the file and out
/// of every running browser of the project. The sites left.
#[tauri::command]
pub async fn claude_browser_forget_logins(
    host: State<'_, Host>,
    state: State<'_, AppState>,
    session: String,
    site: Option<String>,
) -> Result<Vec<SavedSite>, String> {
    let f = logins_file(&host, &state, &session).await?;
    let browsers = Arc::clone(&host.browsers);
    browsers.forget_logins(&f, site.as_deref()).await
}

/// What *Fill from Bitwarden* can offer for the page now: whether the
/// vault is open, the page's site, and its logins (names and usernames).
#[derive(Serialize)]
pub struct FillOptions {
    pub ready: Ready,
    pub host: String,
    pub logins: Vec<LoginView>,
    /// Why the list is empty, in words, when it is.
    pub why: Option<String>,
}

#[tauri::command]
pub async fn claude_browser_fill_options(
    host: State<'_, Host>,
    session: String,
) -> Result<FillOptions, String> {
    let url = host
        .browsers
        .status(&session)
        .map(|s| s.url)
        .unwrap_or_default();
    let site = saved_login::normal_host(&url);
    let vault = Vault::global();
    let (ready, logins, why) = tauri::async_runtime::spawn_blocking(move || {
        let ready = vault.ready();
        if ready != Ready::Unlocked {
            return (ready, Vec::new(), None);
        }
        if !url.starts_with("http") {
            return (
                ready,
                Vec::new(),
                Some("This page is not a website.".to_string()),
            );
        }
        match vault.logins_for(&url) {
            Ok(l) if l.is_empty() => (ready, l, Some("No saved login matches this site.".into())),
            Ok(l) => (ready, l, None),
            Err(e) => (ready, Vec::new(), Some(e)),
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(FillOptions {
        ready,
        host: site,
        logins,
        why,
    })
}

/// His *Fill* in the tab: the item's username and password go into the
/// page through the helper. Only which fields took them comes back.
#[tauri::command]
pub async fn claude_browser_fill(
    host: State<'_, Host>,
    session: String,
    item_id: String,
) -> Result<Filled, String> {
    let vault = Vault::global();
    let values = tauri::async_runtime::spawn_blocking(move || vault.login(&item_id))
        .await
        .map_err(|e| e.to_string())??;
    let browsers = Arc::clone(&host.browsers);
    let filled = browsers
        .fill(&session, &values.username, &values.password)
        .await;
    drop(values);
    filled
}

/// The Model panel's saved-logins section: the vault's logins by host and
/// username (what the chat could ask for), the chat's *Always for this
/// site*, and its history.
#[derive(Serialize)]
pub struct LoginsPanel {
    pub ready: Ready,
    pub logins: Vec<PanelLogin>,
    pub always: Vec<PanelAlways>,
    pub history: Vec<saved_login::HistoryEntry>,
    pub why: Option<String>,
}

#[derive(Serialize)]
pub struct PanelLogin {
    pub host: String,
    pub username: String,
    pub name: String,
}

#[derive(Serialize)]
pub struct PanelAlways {
    pub host: String,
    pub username: String,
}

#[tauri::command]
pub async fn saved_logins_panel(
    state: State<'_, AppState>,
    session: String,
) -> Result<LoginsPanel, String> {
    let dir = ask_dir(&state, &session).await?;
    let always = saved_login::always(&dir)
        .into_iter()
        .map(|(host, a)| PanelAlways {
            host,
            username: a.username,
        })
        .collect();
    let history = saved_login::history(&dir).into_iter().take(50).collect();
    let vault = Vault::global();
    let (ready, logins, why) = tauri::async_runtime::spawn_blocking(move || {
        let ready = vault.ready();
        if ready != Ready::Unlocked {
            return (ready, Vec::new(), None);
        }
        match vault.all_logins() {
            Ok(l) => (ready, l, None),
            Err(e) => (ready, Vec::new(), Some(e)),
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(LoginsPanel {
        ready,
        logins: logins
            .into_iter()
            .map(|l| PanelLogin {
                host: l.host,
                username: l.username,
                name: l.name,
            })
            .collect(),
        always,
        history,
        why,
    })
}

/// Revoke the chat's *Always for this site* for `host`.
#[tauri::command]
pub async fn saved_login_revoke(
    state: State<'_, AppState>,
    session: String,
    host: String,
) -> Result<(), String> {
    let dir = ask_dir(&state, &session).await?;
    saved_login::revoke_always(&dir, &host).map_err(|e| e.to_string())
}

/// The saved-login card's accounts for `host`: names and usernames only.
#[tauri::command]
pub async fn saved_logins_for(host: String) -> Result<FillOptions, String> {
    let vault = Vault::global();
    let site = saved_login::normal_host(&host);
    tauri::async_runtime::spawn_blocking(move || {
        let ready = vault.ready();
        if ready != Ready::Unlocked {
            return FillOptions {
                ready,
                host: site,
                logins: Vec::new(),
                why: None,
            };
        }
        let (logins, why) = match vault.logins_for(&site) {
            Ok(l) if l.is_empty() => (l, Some(format!("No saved login matches {site}."))),
            Ok(l) => (l, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        FillOptions {
            ready,
            host: site,
            logins,
            why,
        }
    })
    .await
    .map_err(|e| e.to_string())
}
