//! The Mac's half of a compaction the away server made while the Mac was
//! closed (nightshift item 1063b; `nightloom_service::fly_compact`).
//!
//! The heartbeat's answer names a kit with a `compaction`; [`offered`]
//! fetches it, applies it through `compact_cc::apply_fly` (the chat idle
//! and unmoved at that moment, his switches still on — the same locks and
//! checks as the Mac's own compaction), and tells the server it was applied
//! or discarded. A busy chat is asked again at the next heartbeat. Every
//! answer goes to the wake log; the compaction's telemetry line (applied or
//! discarded, `trigger` and `surface` `fly`) is `compact_cc`'s.

use crate::AppState;
use crate::commands::compact_cc::{self, FlyApplied};
use nightloom_service::fly_compact::Taken;
use nightloom_service::fly_warm::HereKit;
use nightloom_service::sync::Client;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use tauri::{AppHandle, Manager};

/// Chats whose offered compaction is being handled now (two heartbeats in
/// flight must not apply one twice).
static HANDLING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
/// The answer given for each chat's last compaction, by its `made_ms`: a
/// `taken` that did not reach the server is sent again as it was, rather
/// than the chat (now on its ledger) reading as moved.
static ANSWERED: LazyLock<Mutex<HashMap<String, Taken>>> = LazyLock::new(Mutex::default);

struct Handling(String);

impl Handling {
    fn take(chat: &str) -> Option<Self> {
        HANDLING
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(chat.to_string())
            .then(|| Self(chat.to_string()))
    }
}

impl Drop for Handling {
    fn drop(&mut self) {
        HANDLING
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.0);
    }
}

fn log(chat: &str, text: &str) {
    crate::wake::log("fly-compact", &format!("chat {chat}: {text}"));
}

/// The heartbeat's answer says the server holds a compaction for `kit`'s
/// chat: fetch it, apply it if the chat has not moved, tell the server.
pub async fn offered(app: &AppHandle, client: &Client, kit: &HereKit) {
    if kit.compaction.is_null() {
        return;
    }
    let chat = kit.chat.as_str();
    let Some(_handling) = Handling::take(chat) else {
        return;
    };
    let r = match client.warm_compaction(chat).await {
        Ok(r) => r,
        Err(e) => {
            log(
                chat,
                &format!("the away server's compaction could not be fetched: {e}"),
            );
            return;
        }
    };
    if r.chat != chat {
        log(
            chat,
            "the away server sent another chat's compaction; not applied",
        );
        return;
    }
    let again = ANSWERED
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(chat)
        .filter(|t| t.made_ms == r.made_ms)
        .cloned();
    let t = match again {
        Some(t) => t,
        None => {
            let Some(state) = app.try_state::<AppState>() else {
                return;
            };
            let ask_dir = PathBuf::from(&kit.ask_dir);
            let project = nightloom_service::cache_miss::project_of(&ask_dir);
            let out =
                compact_cc::apply_fly(app, &state, chat, project.as_deref(), &ask_dir, &r).await;
            let (applied, why) = match out {
                FlyApplied::Applied(message) => {
                    log(
                        chat,
                        &format!("compacted while the Mac was closed, applied: {message}"),
                    );
                    (true, None)
                }
                FlyApplied::Dropped(why) => {
                    log(
                        chat,
                        &format!("the away server's compaction, not applied: {why}"),
                    );
                    (false, Some(why))
                }
                FlyApplied::Later(why) => {
                    log(
                        chat,
                        &format!("the away server's compaction waits for the next look: {why}"),
                    );
                    return;
                }
            };
            let t = Taken {
                made_ms: r.made_ms,
                at_ms: chrono::Utc::now().timestamp_millis(),
                applied,
                why,
            };
            ANSWERED
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(chat.to_string(), t.clone());
            t
        }
    };
    if let Err(e) = client.warm_compaction_taken(chat, &t).await {
        log(
            chat,
            &format!("the away server was not told (it is asked again at the next heartbeat): {e}"),
        );
    }
}
