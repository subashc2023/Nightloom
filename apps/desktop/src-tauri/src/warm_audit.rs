//! The keep-warm check over lid closes (nightshift item 1270): the shell's
//! half of `nightloom_service::warm_audit`, which has the rules.
//!
//! [`watch`] looks every [`LOOP`]: it keeps the chats whose cache is warm
//! now, and a pass much later than [`LOOP`] is a wake — each chat warm at
//! the last pass before it becomes a pending case. [`sent`] (from
//! `keep_warm::sent`, before keep-warm hears of the send) notes what the
//! chip's status said; [`replied`] (from the turn's end) reads the first
//! round, judges, writes the line, and raises a toast only for a chat that
//! should have stayed warm and did not (or did and was shown cold).

use nightloom_service::keep_warm::{self, Policy};
use nightloom_service::warm_audit::{self as wa, Case, Warm};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const LOOP: Duration = Duration::from_secs(15);
/// A pass this much later than [`LOOP`] means the Mac slept.
const WAKE_GAP_MS: i64 = 60_000;

#[derive(Default)]
struct Watch {
    last_ms: Option<i64>,
    warm: Vec<Warm>,
}

static WATCH: LazyLock<Mutex<Watch>> = LazyLock::new(|| Mutex::new(Watch::default()));
/// Serializes the pending file's read-modify-write.
static PENDING: Mutex<()> = Mutex::new(());

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn config() -> Option<PathBuf> {
    nightloom_service::project::config_dir()
}

fn policy() -> Policy {
    Policy::load(config().as_deref())
}

/// The chats warm at `now`, by keep-warm's status (what the chip reads).
fn warm_now(app: &AppHandle, now: i64) -> Vec<Warm> {
    let Some(holder) = app.try_state::<crate::keep_warm::Holder>() else {
        return Vec::new();
    };
    let p = policy();
    holder
        .0
        .on()
        .into_iter()
        .filter_map(|chat| {
            let st = holder.0.status(&chat, None, &p, now);
            let until = st.warm_until_ms.filter(|u| *u > now)?;
            Some(Warm {
                dir: holder.0.dir_of(&chat)?,
                chat,
                warm_until_ms: until,
            })
        })
        .collect()
}

pub fn watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(LOOP).await;
            pass(&app);
        }
    });
}

fn pass(app: &AppHandle) {
    let now = now_ms();
    let (slept, before) = {
        let w = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        (w.last_ms, w.warm.clone())
    };
    if let Some(slept) = slept
        && now - slept > LOOP.as_millis() as i64 + WAKE_GAP_MS
    {
        woke(&before, slept, now);
    }
    let warm = warm_now(app, now);
    let mut w = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    w.last_ms = Some(now);
    w.warm = warm;
}

fn woke(before: &[Warm], slept: i64, now: i64) {
    let Some(cfg) = config() else {
        return;
    };
    let _g = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let mut pending = wa::load_pending(&cfg);
    // A case still open from an earlier wake: closed unsent once stale or
    // replaced by this wake's case for the same chat.
    let fresh = wa::on_wake(before, slept, now);
    let mut keep = Vec::new();
    for mut c in pending.drain(..) {
        if now - c.woke_ms > wa::STALE_MS || fresh.iter().any(|f| f.chat == c.chat) {
            let lines = keep_warm::read_pings(&c.dir);
            wa::count_pings(&mut c, &lines, now);
            c.verdict = Some(wa::Verdict::NotSent);
            wa::append(&cfg, &c);
        } else {
            keep.push(c);
        }
    }
    if !fresh.is_empty() {
        crate::wake::log(
            "warm-audit",
            &format!(
                "woke after {} min: {} chats were warm at sleep",
                (now - slept) / 60_000,
                fresh.len()
            ),
        );
    }
    keep.extend(fresh);
    wa::save_pending(&cfg, &keep);
}

/// His message is going out in `chat`: what the chip's status says now.
/// Called before keep-warm hears of the send.
pub fn sent(app: &AppHandle, chat: &str) {
    let Some(cfg) = config() else {
        return;
    };
    let _g = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let mut pending = wa::load_pending(&cfg);
    let Some(c) = pending
        .iter_mut()
        .find(|c| c.chat == chat && c.sent_ms.is_none())
    else {
        return;
    };
    let now = now_ms();
    let warm = app
        .try_state::<crate::keep_warm::Holder>()
        .and_then(|h| h.0.status(chat, Some(&c.dir), &policy(), now).warm_until_ms)
        .is_some_and(|u| u > now);
    c.chip_warm = Some(warm);
    c.sent_ms = Some(now);
    wa::save_pending(&cfg, &pending);
}

/// The turn after his send ended: its first round's `read` of the
/// `context` it resumed. Judges, logs, and toasts a failure.
pub fn replied(app: &AppHandle, chat: &str, name: &str, read: u64, context: u64) {
    let Some(cfg) = config() else {
        return;
    };
    let done: Case = {
        let _g = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut pending = wa::load_pending(&cfg);
        let Some(at) = pending
            .iter()
            .position(|c| c.chat == chat && c.sent_ms.is_some())
        else {
            return;
        };
        let mut c = pending.remove(at);
        let lines = keep_warm::read_pings(&c.dir);
        let until = c.sent_ms.unwrap_or_else(now_ms);
        wa::count_pings(&mut c, &lines, until);
        c.read = Some(read);
        c.context = Some(context);
        wa::judge(&mut c);
        wa::append(&cfg, &c);
        wa::save_pending(&cfg, &pending);
        c
    };
    let summary = wa::summary(&wa::read_log(&cfg));
    crate::wake::log(
        "warm-audit",
        &format!(
            "chat {}: {:?}{} — {summary}",
            done.chat,
            done.verdict,
            done.why
                .as_deref()
                .map(|w| format!(" ({w})"))
                .unwrap_or_default()
        ),
    );
    if let Some(text) = wa::alert(&done, name) {
        let _ = app.emit("turn-notice", format!("{text} · {summary}"));
    }
}
