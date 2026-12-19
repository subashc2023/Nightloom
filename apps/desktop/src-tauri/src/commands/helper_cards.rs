//! A write-mode helper's approvals on the calling chat's card (nightshift
//! item 1216, slice 3, 2026-12-14).
//!
//! A helper on another engine runs outside the app (the Claude chat's hook,
//! or the `--ask-engine` server a ChatGPT or Gemini chat spawns); each edit
//! or command it wants waits as a file in its gate folder under the chat's
//! `forks/` (`nightloom_service::agent::cross_gate`). For the length of the
//! chat's turn — or an aside's (item 1216d) — this watches those folders
//! and puts each waiting call on the chat's ordinary approval card — the
//! `tool-approval` event and the `approve_call` gate every Codex and Gemini
//! card uses, which the phone (Away) receives too — then writes his answer
//! back for the helper.
//!
//! "Always" on a helper's card is taken as once: a standing grant would let
//! later helper calls run without his click, which slice 3 never does.
//!
//! A card whose helper stopped waiting (it ended, timed out, was killed, or
//! its turn let go of it) is withdrawn from the window and the phone by an
//! `approval-nudge` of stage `withdrawn` (item 1216d) — never left up for a
//! click that does nothing.

use crate::*;
use nightloom_service::agent::cross_gate::{self, Pending, Scope};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// How often the chat's helpers' gate folders are looked at.
const TICK: std::time::Duration = std::time::Duration::from_millis(300);

/// Every helper card up now, app-wide: a chat's turn and its aside may
/// both watch one folder (a holding aside covers the chat's `forks/`), and
/// one call gets one card.
static UP: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Claim `id` for one card; `false` when another watch already shows it.
fn claim(id: &str) -> bool {
    UP.lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_or_insert_with(HashSet::new)
        .insert(id.to_string())
}

fn release(id: &str) {
    if let Some(up) = UP.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        up.remove(id);
    }
}

fn is_up(id: &str) -> bool {
    UP.lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .is_some_and(|up| up.contains(id))
}

/// What the window and the phone are told when a helper's card goes
/// without his answer (item 1216d): its card comes down.
#[derive(Clone, serde::Serialize)]
struct Withdrawn<'a> {
    id: &'a str,
    name: &'a str,
    chat: &'a str,
    stage: &'static str,
}

/// The `approval-nudge` stage of a withdrawn helper card.
pub(crate) const WITHDRAWN: &str = "withdrawn";

/// Watch `dir`'s helpers in `scope` for the turn whose Stop is `cancel`,
/// showing each waiting call on `chat`'s card. Aborted when the turn ends.
fn watch(
    app: AppHandle,
    chat: String,
    dir: PathBuf,
    scope: Scope,
    cancel: CancellationToken,
    shown: Arc<Mutex<HashSet<String>>>,
) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(TICK) => {}
            }
            let found = {
                let d = dir.clone();
                tauri::async_runtime::spawn_blocking(move || cross_gate::pending_in(&d, scope))
                    .await
                    .unwrap_or_default()
            };
            for p in found {
                let id = p.card_id();
                if shown
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .contains(&id)
                    || !claim(&id)
                {
                    continue;
                }
                shown.lock().unwrap_or_else(|e| e.into_inner()).insert(id);
                tauri::async_runtime::spawn(card(app.clone(), chat.clone(), p, cancel.clone()));
            }
        }
    })
}

/// One helper call on the chat's card, until he answers, the helper stops
/// waiting, or the turn is stopped.
async fn card(app: AppHandle, chat: String, p: Pending, cancel: CancellationToken) {
    let state = app.state::<AppState>();
    let id = p.card_id();
    let approver = super::codex::CodexApprover {
        pending: &state.gate.pending,
        calls: &state.codex_calls,
        answers: &state.gate.answers,
        chat: &chat,
        cancel: &cancel,
        show: |request: ApprovalRequest<'_>| app.emit("tool-approval", request).is_ok(),
    };
    if settle(&approver, &p, &cancel, HELPER_GONE_POLL).await == Settled::Withdrawn {
        let _ = app.emit(
            "approval-nudge",
            Withdrawn {
                id: &id,
                name: &p.call.name,
                chat: &chat,
                stage: WITHDRAWN,
            },
        );
    }
    release(&id);
}

/// How often an open card looks whether its helper still waits.
const HELPER_GONE_POLL: std::time::Duration = std::time::Duration::from_millis(500);

/// How one helper card ended.
#[derive(Debug, Clone, PartialEq)]
enum Settled {
    /// His answer (or the turn's Stop) went back to the helper: allowed or not.
    Answered(bool),
    /// The helper stopped waiting first: nothing was written back, and the
    /// card comes down.
    Withdrawn,
}

/// The card's part that needs no window (item 1216d): `p` on `approver`'s
/// card until he answers — written back to the helper's gate — or the
/// helper stops waiting, when the card's entries are dropped.
async fn settle<F>(
    approver: &super::codex::CodexApprover<'_, F>,
    p: &Pending,
    cancel: &CancellationToken,
    gone_poll: std::time::Duration,
) -> Settled
where
    F: Fn(ApprovalRequest<'_>) -> bool + Send + Sync,
{
    let id = p.card_id();
    let mut input = p.call.input.clone();
    if let Some(o) = input.as_object_mut() {
        // Which helper asks, for the card's words.
        o.entry("helper")
            .or_insert_with(|| serde_json::Value::String(p.call.engine.clone()));
    }
    let call = PendingCall {
        id: &id,
        name: &p.call.name,
        input: &input,
        effect: nightloom_core::Effect::Mutating,
    };
    let gone = async {
        loop {
            tokio::time::sleep(gone_poll).await;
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
        // The helper stopped waiting (it ended, timed out, was killed, or
        // its turn refused it): the card can do nothing now — taken down.
        for key in [id.clone(), format!("{id}@{}", approver.chat)] {
            approver
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&key);
            approver
                .calls
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&key);
        }
        return Settled::Withdrawn;
    };
    let (allow, reason) = match decision {
        Decision::Allow | Decision::AllowAlways => (true, None),
        Decision::Deny(why) => (false, Some(refusal(&why, cancel.is_cancelled()))),
    };
    let q = p.clone();
    let _ =
        tauri::async_runtime::spawn_blocking(move || cross_gate::answer(&q, allow, reason)).await;
    Settled::Answered(allow)
}

/// What a helper's model reads for a refused card (item 1216d review):
/// his own words only when they are his — no window to show the card, a
/// card dropped unanswered, or Later (passed on as is) are not "the
/// user's words".
fn refusal(why: &str, stopped: bool) -> String {
    let why = why.trim();
    if stopped {
        cross_gate::STOPPED.to_string()
    } else if why == nightloom_service::approval::CARD_NOT_SHOWN
        || why == "the approval prompt was dismissed"
    {
        cross_gate::UNANSWERED.to_string()
    } else if why == nightloom_service::agent::ask::LATER_REASON {
        // Later: set aside, asked again when the helper calls again.
        why.to_string()
    } else if why.is_empty() || why == "the user declined this call" {
        cross_gate::DECLINED.to_string()
    } else {
        format!("{} (the user's words: {why})", cross_gate::DECLINED)
    }
}

/// A turn's (or an aside's) helper cards: the watch, aborted when it ends;
/// every helper call in its scope still waiting then is refused (its
/// helper is being stopped, and the window clears a turn's cards at its
/// end) — but never one another live watch shows.
pub(crate) struct HelperCards {
    dir: PathBuf,
    scope: Scope,
    shown: Arc<Mutex<HashSet<String>>>,
    watch: tauri::async_runtime::JoinHandle<()>,
}

impl HelperCards {
    /// A chat turn's helpers (`<dir>/forks`).
    pub(crate) fn arm(
        app: &AppHandle,
        chat: &str,
        dir: PathBuf,
        cancel: &CancellationToken,
    ) -> Self {
        Self::arm_in(app, chat, dir, Scope::CHAT, cancel)
    }

    /// An aside's (item 1216d): `dir` and `scope` from
    /// [`cross_gate::aside_watch`] — the chat's folder in [`Scope::ALL`] for
    /// an aside that holds the chat, a pinned one's own seat folder in
    /// [`Scope::CHAT`] (item 1216e).
    pub(crate) fn arm_in(
        app: &AppHandle,
        chat: &str,
        dir: PathBuf,
        scope: Scope,
        cancel: &CancellationToken,
    ) -> Self {
        let shown = Arc::new(Mutex::new(HashSet::new()));
        Self {
            watch: watch(
                app.clone(),
                chat.to_string(),
                dir.clone(),
                scope,
                cancel.clone(),
                shown.clone(),
            ),
            dir,
            scope,
            shown,
        }
    }
}

impl Drop for HelperCards {
    fn drop(&mut self) {
        self.watch.abort();
        let mine = self.shown.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for p in cross_gate::pending_in(&self.dir, self.scope) {
            let id = p.card_id();
            // Its own cards, and any not shown yet; another watch's stays.
            if mine.contains(&id) || !is_up(&id) {
                let _ = cross_gate::answer(&p, false, Some(cross_gate::STOPPED.into()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Item 1216d: a chat's turn and its aside watching one folder show a
    /// call once; the card's end frees it for nobody else to re-show.
    #[test]
    fn one_call_gets_one_card_across_watches() {
        let id = format!("helper:test-{}:t1", std::process::id());
        assert!(!is_up(&id));
        assert!(claim(&id), "the first watch shows it");
        assert!(!claim(&id), "the second does not");
        assert!(is_up(&id));
        release(&id);
        assert!(!is_up(&id));
    }
}

/// Item 1216d's card test: a helper's write request on each engine through
/// the gate to the card and back.
#[cfg(all(test, unix))]
#[path = "helper_cards_card_test.rs"]
mod card_test;
