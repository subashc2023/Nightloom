//! A write-mode helper's approvals on the calling chat's card (nightshift
//! item 1216, slice 3, 2026-12-14).
//!
//! A helper on another engine runs outside the app (the Claude chat's hook,
//! or the `--ask-engine` server a ChatGPT or Gemini chat spawns); each edit
//! or command it wants waits as a file in its gate folder under the chat's
//! `forks/` (`nightloom_service::agent::cross_gate`). For the length of the
//! chat's turn this watches those folders and puts each waiting call on the
//! chat's ordinary approval card — the `tool-approval` event and the
//! `approve_call` gate every Codex and Gemini card uses, which the phone
//! (Away) receives too — then writes his answer back for the helper.
//!
//! "Always" on a helper's card is taken as once: a standing grant would let
//! later helper calls run without his click, which slice 3 never does.

use crate::*;
use nightloom_service::agent::cross_gate::{self, Pending};
use std::collections::HashSet;
use std::path::PathBuf;

/// How often the chat's helpers' gate folders are looked at.
const TICK: std::time::Duration = std::time::Duration::from_millis(300);

/// Watch `dir`'s helpers for the turn whose Stop is `cancel`, showing each
/// waiting call on `chat`'s card. Aborted when the turn ends.
pub(crate) fn watch(
    app: AppHandle,
    chat: String,
    dir: PathBuf,
    cancel: CancellationToken,
) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let mut shown: HashSet<String> = HashSet::new();
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(TICK) => {}
            }
            let found = {
                let d = dir.clone();
                tauri::async_runtime::spawn_blocking(move || cross_gate::pending(&d))
                    .await
                    .unwrap_or_default()
            };
            for p in found {
                if shown.insert(p.card_id()) {
                    tauri::async_runtime::spawn(card(app.clone(), chat.clone(), p, cancel.clone()));
                }
            }
        }
    })
}

/// One helper call on the chat's card, until he answers, the helper stops
/// waiting, or the turn is stopped.
async fn card(app: AppHandle, chat: String, p: Pending, cancel: CancellationToken) {
    let state = app.state::<AppState>();
    let id = p.card_id();
    let mut input = p.call.input.clone();
    if let Some(o) = input.as_object_mut() {
        // Which helper asks, for the card's words.
        o.entry("helper")
            .or_insert_with(|| serde_json::Value::String(p.call.engine.clone()));
    }
    let approver = super::codex::CodexApprover {
        pending: &state.gate.pending,
        calls: &state.codex_calls,
        answers: &state.gate.answers,
        chat: &chat,
        cancel: &cancel,
        show: |request: ApprovalRequest<'_>| app.emit("tool-approval", request).is_ok(),
    };
    let call = PendingCall {
        id: &id,
        name: &p.call.name,
        input: &input,
        effect: nightloom_core::Effect::Mutating,
    };
    let gone = async {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let q = p.clone();
            let waiting =
                tauri::async_runtime::spawn_blocking(move || cross_gate::still_waiting(&q))
                    .await
                    .unwrap_or(false);
            if !waiting {
                break;
            }
        }
    };
    let decision = tokio::select! {
        d = approver.approve(&call) => Some(d),
        _ = gone => None,
    };
    let Some(decision) = decision else {
        // The helper stopped waiting (it ended, timed out or was killed):
        // the card can do nothing now.
        state
            .gate
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        state
            .codex_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        return;
    };
    let (allow, reason) = match decision {
        Decision::Allow | Decision::AllowAlways => (true, None),
        Decision::Deny(why) => (
            false,
            Some(if cancel.is_cancelled() {
                cross_gate::STOPPED.to_string()
            } else if why.trim().is_empty() || why == "the user declined this call" {
                cross_gate::DECLINED.to_string()
            } else {
                format!("{} (the user's words: {why})", cross_gate::DECLINED)
            }),
        ),
    };
    let _ =
        tauri::async_runtime::spawn_blocking(move || cross_gate::answer(&p, allow, reason)).await;
}

/// A turn's helper cards: the watch, aborted when the turn ends; every
/// helper call still waiting then is refused (its helper is being stopped).
pub(crate) struct HelperCards {
    dir: PathBuf,
    watch: tauri::async_runtime::JoinHandle<()>,
}

impl HelperCards {
    pub(crate) fn arm(
        app: &AppHandle,
        chat: &str,
        dir: PathBuf,
        cancel: &CancellationToken,
    ) -> Self {
        Self {
            watch: watch(app.clone(), chat.to_string(), dir.clone(), cancel.clone()),
            dir,
        }
    }
}

impl Drop for HelperCards {
    fn drop(&mut self) {
        self.watch.abort();
        for p in cross_gate::pending(&self.dir) {
            let _ = cross_gate::answer(&p, false, Some(cross_gate::STOPPED.into()));
        }
    }
}
