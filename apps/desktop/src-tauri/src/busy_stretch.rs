//! The busy-stretch swap (nightshift item 1271): the shell's half of
//! `nightloom_service::busy_stretch`, which has the rule and the why.
//!
//! [`sent`] and [`replied`] (called from the auto-compact clock's own
//! hooks, for a chat and a pinned aside) keep each one's stretch. [`look`]
//! and [`look_aside`] run inside the clock's tick: when the rule says so,
//! the summary is made in the background (`compact_cc::prepare_swap`, the
//! aside's `prepare_swap`) — nothing written. Once it is back and the chat
//! has not moved, it is held here and a `busy-swap` event puts the card in
//! every window (and the phone asks through `busy_swap_offer`). His
//! "Continue from summary" writes it as his Compact would
//! ([`busy_swap_accept`]); so does his next send (item 1355,
//! [`swap_at_send`], called by `send_agent` and `ask_aside` before they
//! take the chat's locks): the message then goes out on the swapped chat
//! and the window shows Undo. Only "Not now" drops it for the stretch. A
//! send while it is being made cancels it; the next idle tries again.
//! (Rewritten 2026-12-18 for item 1355: a send no longer passes the card
//! over.)

use nightloom_core::{Session, SessionEvent};
use nightloom_service::auto_compact::Facts;
use nightloom_service::busy_stretch::{self as rule, Figures, Row, Step, Stretch};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

/// The summary held for a chat or a thread.
enum Held {
    Chat {
        held: Box<crate::commands::compact_cc::Held>,
    },
    Aside {
        held: Box<crate::auto_compact_aside::Held>,
        t: Box<crate::auto_compact_aside::Tracked>,
        sends: u64,
    },
}

enum Job {
    Making(CancellationToken),
    Ready {
        offer: Offer,
        held: Held,
        shown_ms: i64,
    },
}

/// The card, as every window and the phone read it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Offer {
    pub chat: String,
    /// A pinned aside's thread; `None` for the chat itself.
    pub thread: Option<String>,
    pub figures: Figures,
}

/// The `busy-swap` event: the card for `chat` / `thread`, or none.
#[derive(Debug, Clone, Serialize)]
struct Event {
    chat: String,
    thread: Option<String>,
    offer: Option<Offer>,
}

#[derive(Default)]
struct Inner {
    stretches: HashMap<String, Stretch>,
    jobs: HashMap<String, Job>,
}

/// Every chat's and thread's stretch and held summary (keyed by chat id,
/// or the aside's keep-warm key).
#[derive(Default, Clone)]
pub struct Busy(Arc<Mutex<Inner>>);

impl Busy {
    fn guard(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn row(kind: &str, chat: &str, thread: Option<&str>) -> Row {
    Row {
        at: chrono::Utc::now(),
        kind: kind.into(),
        chat: chat.into(),
        thread: thread.map(str::to_string),
        reason: None,
        surface: None,
        figures: None,
        ledger_ms: None,
        shown_ms: None,
    }
}

fn record(r: Row) {
    // Off the runtime's thread: a file append.
    std::thread::spawn(move || rule::record(&r));
}

fn emit(app: &AppHandle, chat: &str, thread: Option<&str>, offer: Option<Offer>) {
    let _ = app.emit(
        "busy-swap",
        Event {
            chat: chat.into(),
            thread: thread.map(str::to_string),
            offer,
        },
    );
}

/// Item 1299: a pinned aside's automatic compaction is being written for `chat` / `thread` (`on`), or has ended
/// (`!on`, whatever came of it): the window holds a Send in its queue meanwhile. Not for this module's own summary:
/// it is made unseen in the background and a send is meant to cancel it (see the module doc).
#[derive(Debug, Clone, Serialize)]
struct HoldEvent {
    chat: String,
    thread: Option<String>,
    on: bool,
}

pub(crate) fn emit_hold(app: &AppHandle, chat: &str, thread: Option<&str>, on: bool) {
    let _ = app.emit(
        "compact-hold",
        HoldEvent {
            chat: chat.into(),
            thread: thread.map(str::to_string),
            on,
        },
    );
}

/// The `(chat, thread)` a key names: an aside's key is the keep-warm one.
fn names(job: &Job, key: &str) -> (String, Option<String>) {
    match job {
        Job::Ready { offer, .. } => (offer.chat.clone(), offer.thread.clone()),
        Job::Making(_) => (key.to_string(), None),
    }
}

/// Requests the newest turn made: its assistant messages since his last
/// message (one per request, item 1271's pace).
pub fn requests_of_last_turn(session: &Session) -> Option<u32> {
    let mut n = 0u32;
    for (_, e) in session.live_events().iter().rev() {
        match e {
            SessionEvent::AssistantMessage { .. } => n += 1,
            SessionEvent::UserMessage { .. } => break,
            _ => {}
        }
    }
    (n > 0).then_some(n)
}

/// His message (or an aside question) is going out under `key`: the
/// stretch counts it; a summary being made is cancelled (one ready was
/// swapped in just before, by [`swap_at_send`], unless his switch is off).
pub fn sent(app: &AppHandle, key: &str) {
    let Some(busy) = app.try_state::<Busy>() else {
        return;
    };
    let job = {
        let mut inner = busy.guard();
        inner
            .stretches
            .entry(key.to_string())
            .or_default()
            .sent(now_ms());
        inner.jobs.remove(key)
    };
    match job {
        Some(Job::Making(cancel)) => cancel.cancel(),
        Some(Job::Ready {
            offer, shown_ms, ..
        }) => {
            // Item 1355: a ready one reaches here only when it was not
            // swapped in ([`swap_at_send`]: his switch went off).
            let mut r = row("ignore", &offer.chat, offer.thread.as_deref());
            r.reason = Some("sent-unswapped".into());
            r.shown_ms = Some(now_ms() - shown_ms);
            r.figures = Some(offer.figures);
            record(r);
            emit(app, &offer.chat, offer.thread.as_deref(), None);
        }
        None => {}
    }
}

/// A reply ended under `key` with `context`, on a model with `floor`.
pub fn replied(
    app: &AppHandle,
    key: &str,
    context: u64,
    floor: Option<u64>,
    requests: Option<u32>,
) {
    if let Some(busy) = app.try_state::<Busy>() {
        busy.guard()
            .stretches
            .entry(key.to_string())
            .or_default()
            .replied(now_ms(), context, floor, requests);
    }
}

/// Whether to start a summary for `key` now; if so it is marked as being
/// made (one try) and its cancel token returned.
fn start(app: &AppHandle, key: &str, facts: &Facts) -> Option<(CancellationToken, Stretch)> {
    let busy = app.try_state::<Busy>()?;
    let mut inner = busy.guard();
    if inner.jobs.contains_key(key) {
        return None;
    }
    let s = inner.stretches.get_mut(key)?;
    if rule::decide(s, facts) != Step::Prepare {
        return None;
    }
    s.try_started();
    let snapshot = s.clone();
    let cancel = CancellationToken::new();
    inner
        .jobs
        .insert(key.to_string(), Job::Making(cancel.clone()));
    Some((cancel, snapshot))
}

/// The card's figures for a summary that cost `ledger_usd`.
fn price(
    s: &Stretch,
    context: u64,
    ledger_usd: f64,
    model: Option<&str>,
    fallback: f64,
) -> Figures {
    let seed = nightloom_service::compact_telemetry::default_dir()
        .map(|d| nightloom_service::compact_telemetry::price_facts(&d))
        .and_then(|f| f.next_tokens);
    let (read, write) = rule::rates(model).unwrap_or((0.0, 0.0));
    rule::figures(
        context,
        s.sends,
        ledger_usd,
        seed,
        s.pace(fallback),
        read,
        write,
    )
}

/// The summary came back (`out`): hold it and show the card, or let the
/// next idle try again.
fn landed(
    app: &AppHandle,
    key: &str,
    out: Result<(Held, Offer, u64), String>,
    cancel: &CancellationToken,
) {
    let Some(busy) = app.try_state::<Busy>() else {
        return;
    };
    let mut inner = busy.guard();
    // A send cancelled it and took its place in `jobs` away already.
    let still = matches!(inner.jobs.get(key), Some(Job::Making(c)) if !c.is_cancelled());
    match out {
        Ok((held, offer, ledger_ms)) if still && !cancel.is_cancelled() => {
            let mut r = row("offer", &offer.chat, offer.thread.as_deref());
            r.figures = Some(offer.figures);
            r.ledger_ms = Some(ledger_ms);
            record(r);
            inner.jobs.insert(
                key.to_string(),
                Job::Ready {
                    offer: offer.clone(),
                    held,
                    shown_ms: now_ms(),
                },
            );
            drop(inner);
            let (chat, thread) = (offer.chat.clone(), offer.thread.clone());
            emit(app, &chat, thread.as_deref(), Some(offer));
        }
        other => {
            if still {
                inner.jobs.remove(key);
            }
            let (chat, thread) = match &other {
                Ok((_, o, _)) => (o.chat.clone(), o.thread.clone()),
                Err(_) => (key.to_string(), None),
            };
            let mut r = row("cancel", &chat, thread.as_deref());
            r.reason = Some(match other {
                Ok(_) => "sent".into(),
                Err(e) => e,
            });
            record(r);
        }
    }
}

/// The chat clock's tick, for chat `chat`: start its summary when the
/// rule says so; drop a held one if a compaction began.
pub fn look(
    app: &AppHandle,
    chat: &str,
    project: Option<String>,
    facts: &Facts,
    model: Option<&str>,
) {
    if crate::commands::compact_cc::running(chat) {
        drop_held(app, chat, "compacted", None);
        return;
    }
    let Some((cancel, s)) = start(app, chat, facts) else {
        return;
    };
    let context = facts.reply.map_or(0, |r| r.context);
    let (app, chat, model) = (app.clone(), chat.to_string(), model.map(str::to_string));
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<crate::AppState>() else {
            return;
        };
        let out = crate::commands::compact_cc::prepare_swap(
            &app,
            &state,
            &chat,
            project.as_deref(),
            &cancel,
        )
        .await
        .map(|held| {
            let figures = price(
                &s,
                context,
                held.ledger_usd,
                model.as_deref(),
                rule::CHAT_PACE,
            );
            let ms = held.ledger_ms;
            (
                Held::Chat {
                    held: Box::new(held),
                },
                Offer {
                    chat: chat.clone(),
                    thread: None,
                    figures,
                },
                ms,
            )
        });
        landed(&app, &chat, out, &cancel);
    });
}

/// The same for pinned aside `key` (its thread `t`).
pub fn look_aside(
    app: &AppHandle,
    key: &str,
    t: &crate::auto_compact_aside::Tracked,
    facts: &Facts,
) {
    let Some((cancel, s)) = start(app, key, facts) else {
        return;
    };
    let sends = crate::auto_compact_aside::sends_now(app, key);
    let context = facts.reply.map_or(0, |r| r.context);
    let (app, key, t) = (app.clone(), key.to_string(), t.clone());
    tauri::async_runtime::spawn(async move {
        let out = crate::auto_compact_aside::prepare_swap(&app, &t, &cancel)
            .await
            .map(|held| {
                let figures = price(
                    &s,
                    context,
                    held.ledger_usd,
                    t.model.as_deref(),
                    rule::ASIDE_PACE,
                );
                let ms = held.ledger_ms;
                let offer = Offer {
                    chat: t.chat.clone(),
                    thread: Some(t.thread.clone()),
                    figures,
                };
                (
                    Held::Aside {
                        held: Box::new(held),
                        t: Box::new(t.clone()),
                        sends,
                    },
                    offer,
                    ms,
                )
            });
        landed(&app, &key, out, &cancel);
    });
}

/// Drop a held summary (or one being made) for `key`: `reason` in its
/// telemetry row, `surface` when his click did it.
fn drop_held(app: &AppHandle, key: &str, reason: &str, surface: Option<&str>) -> bool {
    let Some(busy) = app.try_state::<Busy>() else {
        return false;
    };
    let job = busy.guard().jobs.remove(key);
    let Some(job) = job else {
        return false;
    };
    let (chat, thread) = names(&job, key);
    match job {
        Job::Making(cancel) => cancel.cancel(),
        Job::Ready {
            offer, shown_ms, ..
        } => {
            let mut r = row("ignore", &chat, thread.as_deref());
            r.reason = Some(reason.into());
            r.surface = surface.map(str::to_string);
            r.shown_ms = Some(now_ms() - shown_ms);
            r.figures = Some(offer.figures);
            record(r);
            emit(app, &chat, thread.as_deref(), None);
        }
    }
    true
}

/// The key a window names a card by.
fn key_of(chat: &str, thread: Option<&str>) -> String {
    match thread {
        Some(t) => nightloom_service::keep_warm::aside_key(chat, t),
        None => chat.to_string(),
    }
}

/// The card for `chat` (or its pinned aside `thread`), if one is up.
#[tauri::command]
pub fn busy_swap_offer(app: AppHandle, chat: String, thread: Option<String>) -> Option<Offer> {
    let busy = app.try_state::<Busy>()?;
    let key = key_of(&chat, thread.as_deref());
    match busy.guard().jobs.get(&key) {
        Some(Job::Ready { offer, .. }) => Some(offer.clone()),
        _ => None,
    }
}

/// His "Not now": the summary is dropped; no new one, and no swap at a
/// send, this stretch.
#[tauri::command]
pub fn busy_swap_dismiss(
    app: AppHandle,
    chat: String,
    thread: Option<String>,
    surface: Option<String>,
) {
    let key = key_of(&chat, thread.as_deref());
    if let Some(busy) = app.try_state::<Busy>()
        && let Some(s) = busy.guard().stretches.get_mut(&key)
    {
        s.declined = true;
    }
    drop_held(
        &app,
        &key,
        "not-now",
        Some(surface.as_deref().unwrap_or("mac")),
    );
}

/// His "Continue from summary": the chat (or thread) swapped in place, as
/// his Compact would. The sentence to show, or why nothing changed.
#[tauri::command]
pub async fn busy_swap_accept(
    app: AppHandle,
    state: State<'_, crate::AppState>,
    chat: String,
    thread: Option<String>,
    surface: Option<String>,
) -> Result<String, String> {
    let surface = surface.unwrap_or_else(|| "mac".into());
    let key = key_of(&chat, thread.as_deref());
    let busy = app.try_state::<Busy>().ok_or("the app is closing")?;
    let job = busy.guard().jobs.remove(&key);
    let Some(Job::Ready {
        offer,
        held,
        shown_ms,
    }) = job
    else {
        return Err("The summary is gone — a message went in, or it was passed over".into());
    };
    swap(&app, &state, &key, offer, held, shown_ms, Some(surface))
        .await
        .map(|turn| format!("Continued from the summary at {turn}"))
}

/// Write the held summary for `key` as his Compact would (the card goes
/// first). `surface`: his click's (`mac` / `phone`); `None` is the swap at
/// his send (item 1355), whose window event says so for its Undo toast.
async fn swap(
    app: &AppHandle,
    state: &crate::AppState,
    key: &str,
    offer: Offer,
    held: Held,
    shown_ms: i64,
    surface: Option<String>,
) -> Result<String, String> {
    let at_send = surface.is_none();
    emit(app, &offer.chat, offer.thread.as_deref(), None);
    let out = match held {
        Held::Chat { held } => crate::commands::compact_cc::accept_swap(
            app,
            state,
            &offer.chat,
            *held,
            surface.as_deref().unwrap_or("send"),
            at_send,
        )
        .await
        .map(|r| r.turn().to_string()),
        Held::Aside { held, t, sends } => {
            let claim =
                crate::auto_compact_aside::claim(key).ok_or("This aside is compacting already")?;
            let out = if crate::auto_compact_aside::sends_now(app, key) != sends {
                Err("A question went in — nothing changed".to_string())
            } else {
                crate::auto_compact_aside::finish(app, key, &t, sends, *held, rule::TRIGGER).await
            };
            drop(claim);
            let told = out.as_ref().map(|(m, _)| m.clone()).map_err(Clone::clone);
            crate::auto_compact_aside::tell_done(app, &t, &told, at_send);
            out.map(|(_, turn)| turn)
        }
    };
    let kind = match (&out, at_send) {
        (Err(_), _) => "ignore",
        (Ok(_), true) => "auto",
        (Ok(_), false) => "accept",
    };
    let mut r = row(kind, &offer.chat, offer.thread.as_deref());
    r.surface = surface;
    r.shown_ms = Some(now_ms() - shown_ms);
    r.figures = Some(offer.figures);
    if let Err(e) = &out {
        r.reason = Some(format!("failed: {e}"));
    }
    record(r);
    out
}

/// Item 1355: his message (or a pinned aside's question) is about to go
/// out under `key`, before its chat's locks are taken: a summary that is
/// ready is swapped in now ([`rule::at_send`]), so the message goes on the
/// swapped chat. Whether it went in; on failure (the chat moved another
/// way) the message goes on the full chat and the next idle makes a new
/// summary. A summary still being made is left to [`sent`], which
/// cancels it; so is a ready one while a turn runs in the chat (item 1362:
/// never waited on — the first idle after the turn makes a fresh one).
pub async fn swap_at_send(app: &AppHandle, state: &crate::AppState, key: &str) -> bool {
    let Some(busy) = app.try_state::<Busy>() else {
        return false;
    };
    let on = nightloom_service::auto_compact::load_default(
        nightloom_service::project::config_dir().as_deref(),
    );
    // Item 1362: a turn holds the chat's log for its length; the swap would
    // wait on it (holding this send) and then find the log moved.
    let running = state.chats.running().iter().any(|c| c == key);
    let taken = {
        let mut inner = busy.guard();
        let summary = match inner.jobs.get(key) {
            None => rule::Summary::None,
            Some(Job::Making(_)) => rule::Summary::Making,
            Some(Job::Ready { .. }) => rule::Summary::Ready,
        };
        let s = inner.stretches.get(key).cloned().unwrap_or_default();
        if rule::at_send(&s, on, summary, running) != rule::AtSend::Swap {
            return false;
        }
        inner.jobs.remove(key)
    };
    let Some(Job::Ready {
        offer,
        held,
        shown_ms,
    }) = taken
    else {
        return false;
    };
    swap(app, state, key, offer, held, shown_ms, None)
        .await
        .is_ok()
}
