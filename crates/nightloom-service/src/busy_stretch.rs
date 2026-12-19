//! The busy-stretch swap (nightshift item 1271; the rule is the 1271
//! report's "Active stretches and asides" §3, the recall gate 1247's fair
//! run): a chat he keeps talking in never goes idle long enough for
//! [`crate::auto_compact`]'s cold-moment rule, so it reads its whole
//! context on every request until the hand-off line.
//!
//! **The rule.** A main chat or a pinned aside whose context is at least
//! [`SWAP_AT`], and whose current stretch (no gap over [`GAP_MS`]) has had
//! at least [`SENDS`] sends since it crossed the model's floor (the same
//! floor auto-compact uses, his Settings → Tuning value), gets a one-shot
//! summary made in the background (the same strict ledger: all five
//! sections). Once it is ready, a card says so and offers "Continue from
//! summary" now; whether he clicks or not, **his next send swaps it in**
//! ([`at_send`], item 1355): the message goes out on the swapped chat,
//! exactly as after his Compact, and the window shows Undo for that turn.
//! A send never counts as declining; only "Not now" does, for the stretch.
//! (Until 2026-12-18 nothing happened if he did nothing and a send passed
//! the card over, one offer a stretch: a card at 271k he never saw was
//! dropped by his next send and the chat grew to 364k, item 1355.) ~~1247 found
//! the rolling summary no better than the one-shot one by a clear margin
//! (R − M CI crossing 0), so per 1271 §3 there is no shadow ledger: the
//! summary is made once, at the trigger.~~ (2026-12-16) Item 1271r: the
//! bias audit found today's one-shot summary fails the recall gate at 150k
//! where the rolling one passes, so the rolling summary is built
//! (`compact_ledger::rolling`); this card's summary uses it when current.
//!
//! **Never a surprise, never wasted twice.** Not while a turn or an aside
//! runs, not with a message queued, not with his auto-compact switch off,
//! not on a chat marked "never auto-compact", handed off, or on a model
//! with no floor. A send while the summary is being made cancels it (it
//! would no longer match the chat); the next idle tries again — each idle
//! while over [`SWAP_AT`], at most [`MAX_TRIES`] tries per [`RETRY_GROWTH`]
//! of the chat's growth (the cost guard). A summary that is ready but no
//! longer current at the send (the chat moved another way) is dropped and
//! the send goes on the full chat; the next idle makes a new one.
//!
//! This module is the rule, the card's figures and the telemetry rows; the
//! shell (the desktop's `busy_stretch.rs`) owns the clock, the summary and
//! the swap.

use crate::auto_compact::{Facts, too_small};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The context, in tokens, from which a busy stretch is offered the swap
/// (1271 §3: past 250k the swap pays back in ~4 sends in a main chat).
pub const SWAP_AT: u64 = 250_000;

/// Sends since the stretch crossed the floor before the offer (1271 §3:
/// five sends in is the best signal of more to come).
pub const SENDS: u32 = 5;

/// A gap between his sends longer than this ends a stretch.
pub const GAP_MS: i64 = 60 * 60_000;

/// Background summaries tried per [`RETRY_GROWTH`] of context (a send
/// cancels one being made).
pub const MAX_TRIES: u32 = 3;

/// Item 1355: once [`MAX_TRIES`] are spent, the chat must grow this much
/// past the first of them before more are tried.
pub const RETRY_GROWTH: u64 = 50_000;

/// The size the chat's cache shrinks to after a swap when no compaction is
/// logged yet (1241's estimate, `inferred`).
pub const SEED_TOKENS: u64 = 45_000;

/// Requests per send in an aside when none are measured (1271 §1: 104
/// rounds over 27 sends, `measured`, one aside).
pub const ASIDE_PACE: f64 = 3.85;

/// Requests per send in a main chat when none are measured (1271 §1, all
/// chats at 175k, `measured`).
pub const CHAT_PACE: f64 = 2.66;

/// The trigger the swap's compaction records.
pub const TRIGGER: &str = "busy-stretch";

/// One chat's (or pinned aside's) current stretch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stretch {
    /// His last send or the last reply, whichever is later (unix ms).
    pub last_ms: Option<i64>,
    /// Sends since the stretch crossed the floor.
    pub sends: u32,
    /// Requests those sends' replies made (the pace).
    pub requests: u32,
    /// Sends whose replies were counted into `requests`.
    pub measured: u32,
    /// The newest reply's context, and the floor of its model.
    pub context: u64,
    pub floor: Option<u64>,
    /// Background summaries started since [`Stretch::tries_from`].
    pub tries: u32,
    /// The context at the first of those tries.
    pub tries_from: u64,
    /// His "Not now" this stretch (a send is never a decline, item 1355).
    pub declined: bool,
}

impl Stretch {
    fn restart(&mut self) {
        self.sends = 0;
        self.requests = 0;
        self.measured = 0;
        self.tries = 0;
        self.tries_from = 0;
        self.declined = false;
    }

    /// A background summary starts now (item 1355: the tries count again
    /// once the chat has grown [`RETRY_GROWTH`] past the first of them).
    pub fn try_started(&mut self) {
        if self.tries == 0 || self.context >= self.tries_from + RETRY_GROWTH {
            self.tries = 0;
            self.tries_from = self.context;
        }
        self.tries += 1;
    }

    fn gap(&mut self, now: i64) {
        if self.last_ms.is_some_and(|l| now - l > GAP_MS) {
            self.restart();
        }
    }

    /// His message went out at `now`: one more send if the chat is over
    /// its floor (the context it goes in on is the newest reply's).
    pub fn sent(&mut self, now: i64) {
        self.gap(now);
        if too_small(self.context, self.floor) {
            self.restart();
        } else {
            self.sends += 1;
        }
        self.last_ms = Some(now);
    }

    /// A reply ended at `now` with `context`, on a model with `floor`;
    /// `requests` is how many requests its turn made, when known. Falling
    /// under the floor (a compaction, a rewind) starts a new stretch.
    pub fn replied(&mut self, now: i64, context: u64, floor: Option<u64>, requests: Option<u32>) {
        self.gap(now);
        self.context = context;
        self.floor = floor;
        self.last_ms = Some(now);
        if too_small(context, floor) {
            self.restart();
            return;
        }
        if let Some(r) = requests.filter(|r| *r > 0)
            && self.sends > self.measured
        {
            self.requests += r;
            self.measured += 1;
        }
    }

    /// Requests per send this stretch; `fallback` before any is measured.
    pub fn pace(&self, fallback: f64) -> f64 {
        if self.measured == 0 {
            fallback
        } else {
            f64::from(self.requests) / f64::from(self.measured)
        }
    }
}

/// Why no summary is made now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    Off,
    Never,
    HandedOff,
    NotClaudeCode,
    NotOrdinary,
    /// The model has no floor (Sonnet unless he set one).
    NoFloor,
    /// Under [`SWAP_AT`].
    Small,
    /// Fewer than [`SENDS`] sends past the floor this stretch.
    Early,
    /// His "Not now" this stretch.
    Declined,
    /// [`MAX_TRIES`] spent within [`RETRY_GROWTH`].
    TriedOut,
    Busy,
    Queued,
}

/// What the rule says at this moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Start the background summary.
    Prepare,
    No(Why),
}

/// The rule, whole: `f` is auto-compact's facts for the chat (its reply's
/// context, its floor, busy, queued, his switches); `s` the stretch.
pub fn decide(s: &Stretch, f: &Facts) -> Step {
    if !f.on {
        return Step::No(Why::Off);
    }
    if f.never {
        return Step::No(Why::Never);
    }
    if f.handed_off {
        return Step::No(Why::HandedOff);
    }
    if !f.claude_code {
        return Step::No(Why::NotClaudeCode);
    }
    if !f.ordinary {
        return Step::No(Why::NotOrdinary);
    }
    if f.floor.is_none() {
        return Step::No(Why::NoFloor);
    }
    let context = f.reply.map_or(0, |r| r.context);
    if context < SWAP_AT {
        return Step::No(Why::Small);
    }
    if s.sends < SENDS {
        return Step::No(Why::Early);
    }
    if s.declined {
        return Step::No(Why::Declined);
    }
    if s.tries >= MAX_TRIES && context < s.tries_from + RETRY_GROWTH {
        return Step::No(Why::TriedOut);
    }
    if f.queued {
        return Step::No(Why::Queued);
    }
    if f.busy {
        return Step::No(Why::Busy);
    }
    Step::Prepare
}

/// Where the chat's background summary stands as his message goes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Summary {
    None,
    /// Being made.
    Making,
    /// Made, and the chat has not moved since.
    Ready,
}

/// What his send does with it (item 1355).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtSend {
    /// Swap it in first; the message goes out on the swapped chat.
    Swap,
    /// Drop it (one being made would no longer match the chat); the next
    /// idle makes another.
    Cancel,
    Nothing,
}

/// Item 1355: the rule at his send. A ready summary is swapped in while
/// his auto-compact switch is on, the chat is over [`SWAP_AT`] and he has
/// not said "Not now" — a send is never a decline.
///
/// Item 1362: never while a turn runs in the chat (`busy`). The swap would
/// wait on the chat's lock for the whole turn — holding his send — and the
/// summary, made before that turn, would leave its replies out; it is
/// dropped instead, and the first idle after the turn makes a fresh one.
pub fn at_send(s: &Stretch, on: bool, summary: Summary, busy: bool) -> AtSend {
    match summary {
        Summary::None => AtSend::Nothing,
        Summary::Making => AtSend::Cancel,
        Summary::Ready if busy => AtSend::Cancel,
        Summary::Ready if on && !s.declined && s.context >= SWAP_AT => AtSend::Swap,
        Summary::Ready => AtSend::Cancel,
    }
}

/// The card's figures, in dollars and tokens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Figures {
    pub context: u64,
    pub sends: u32,
    /// The summary's measured cost (already spent when the card shows).
    pub ledger_usd: f64,
    /// The next send's write of the smaller cache.
    pub rewrite_usd: f64,
    /// The size it shrinks to.
    pub seed_tokens: u64,
    /// Requests per send at his pace.
    pub pace: f64,
    /// What each later send saves.
    pub save_per_send: f64,
    /// Sends until the rewrite is paid back (the summary is already spent).
    pub payback_sends: u32,
}

/// Price the swap. `read` and `write` are the model's cache-read and
/// 1-hour cache-write rates per million tokens; `seed` the median size a
/// compaction here shrinks to (None: [`SEED_TOKENS`]).
pub fn figures(
    context: u64,
    sends: u32,
    ledger_usd: f64,
    seed: Option<u64>,
    pace: f64,
    read: f64,
    write: f64,
) -> Figures {
    let seed_tokens = seed.filter(|s| *s > 0).unwrap_or(SEED_TOKENS);
    let rewrite_usd = seed_tokens as f64 * write / 1e6;
    let saved = context.saturating_sub(seed_tokens) as f64 * read / 1e6;
    let save_per_send = saved * pace;
    let payback_sends = if save_per_send > 0.0 {
        (rewrite_usd / save_per_send).ceil().max(1.0) as u32
    } else {
        0
    };
    Figures {
        context,
        sends,
        ledger_usd,
        rewrite_usd,
        seed_tokens,
        pace,
        save_per_send,
        payback_sends,
    }
}

/// A model's cache-read and 1-hour cache-write rates ($ per million
/// tokens): the write is twice the input rate (Anthropic's 1-hour price).
/// `None` for a model with no price row.
pub fn rates(model: Option<&str>) -> Option<(f64, f64)> {
    let p = nightloom_providers::pricing::price(
        nightloom_providers::ProviderKind::Anthropic,
        model.unwrap_or("claude-opus-5-5"),
    )?;
    Some((p.cache_read.unwrap_or(p.input / 10.0), p.input * 2.0))
}

/// One telemetry row: an offer, his answer, or a summary dropped before
/// it was shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub at: chrono::DateTime<chrono::Utc>,
    /// `offer`, `accept` (his click), `auto` (swapped in at his send, item
    /// 1355), `ignore` or `cancel` (a summary not shown).
    pub kind: String,
    pub chat: String,
    /// A pinned aside's thread, for its rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// For `ignore` / `cancel`: `not-now`, `sent`, `compacted`, `failed`, `quit`…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// `mac` or `phone`, for `accept` / `ignore` by his click.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figures: Option<Figures>,
    /// How long the summary took (ms), on `offer` and `cancel`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ledger_ms: Option<u64>,
    /// How long the card was up before his answer (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown_ms: Option<i64>,
}

/// `~/.nightloom/telemetry/busy-stretch.jsonl` (or under `NIGHTLOOM_HOME`).
pub fn default_file() -> Option<PathBuf> {
    crate::project::config_dir().map(|c| c.join("telemetry").join("busy-stretch.jsonl"))
}

/// Append `row` to `file`.
pub fn append(file: &Path, row: &Row) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = serde_json::to_string(row).map_err(std::io::Error::other)?;
    text.push('\n');
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(text.as_bytes())
}

/// [`append`] into [`default_file`], errors dropped; a test build writes
/// nothing.
pub fn record(row: &Row) {
    if cfg!(test) {
        return;
    }
    if let Some(f) = default_file() {
        let _ = append(&f, row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keep_warm::Reply;

    const FLOOR: Option<u64> = Some(175_000);
    const MIN: i64 = 60_000;

    fn facts(context: u64) -> Facts {
        Facts {
            on: true,
            never: false,
            handed_off: false,
            claude_code: true,
            ordinary: true,
            reply: Some(Reply {
                sent_ms: 0,
                context,
                one_hour: true,
            }),
            touched_ms: None,
            kept_warm: true,
            busy: false,
            queued: false,
            tried: false,
            floor: FLOOR,
        }
    }

    /// `n` sends a minute apart, each answered at `context` with 3 requests.
    fn talk(s: &mut Stretch, start: i64, n: u32, context: u64) -> i64 {
        let mut t = start;
        for _ in 0..n {
            s.sent(t);
            t += MIN;
            s.replied(t, context, FLOOR, Some(3));
        }
        t
    }

    #[test]
    fn five_sends_past_the_floor_over_250k_prepare_a_summary() {
        let mut s = Stretch::default();
        s.replied(0, 260_000, FLOOR, None);
        talk(&mut s, MIN, 4, 260_000);
        assert_eq!(decide(&s, &facts(260_000)), Step::No(Why::Early));
        talk(&mut s, 10 * MIN, 1, 262_000);
        assert_eq!(s.sends, 5);
        assert_eq!(decide(&s, &facts(262_000)), Step::Prepare);
        assert!((s.pace(CHAT_PACE) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn sends_under_the_floor_do_not_count_and_250k_is_needed() {
        let mut s = Stretch::default();
        s.replied(0, 120_000, FLOOR, None);
        // Two sends on a chat under the floor: no count.
        talk(&mut s, MIN, 1, 180_000);
        assert_eq!(s.sends, 0);
        // Five more over the floor but under 250k.
        talk(&mut s, 10 * MIN, 5, 200_000);
        assert_eq!(s.sends, 5);
        assert_eq!(decide(&s, &facts(200_000)), Step::No(Why::Small));
        assert_eq!(decide(&s, &facts(250_000)), Step::Prepare);
    }

    #[test]
    fn a_gap_over_an_hour_starts_a_new_stretch() {
        let mut s = Stretch::default();
        s.replied(0, 260_000, FLOOR, None);
        let t = talk(&mut s, MIN, 4, 260_000);
        // 61 minutes later: a new stretch, this send is its first.
        talk(&mut s, t + 61 * MIN, 1, 261_000);
        assert_eq!(s.sends, 1);
        assert_eq!(decide(&s, &facts(261_000)), Step::No(Why::Early));
    }

    #[test]
    fn a_compaction_falls_under_the_floor_and_restarts_the_stretch() {
        let mut s = Stretch::default();
        s.replied(0, 260_000, FLOOR, None);
        let t = talk(&mut s, MIN, 6, 260_000);
        s.declined = true;
        s.try_started();
        // The swap: the next reply reads the seed only.
        s.sent(t + MIN);
        s.replied(t + 2 * MIN, 48_000, FLOOR, Some(2));
        assert_eq!((s.sends, s.tries, s.declined), (0, 0, false));
    }

    /// Item 1355: the 3:27 PM card at 271k was dropped by his send 63 s
    /// later and the chat grew to 364k. A send swaps a ready summary in.
    #[test]
    fn a_send_over_250k_with_a_ready_summary_swaps_it_in() {
        let mut s = Stretch::default();
        s.replied(0, 271_000, FLOOR, None);
        talk(&mut s, MIN, 5, 271_000);
        assert_eq!(at_send(&s, true, Summary::Ready, false), AtSend::Swap);
        // Item 1362: a turn running in the chat — dropped, never waited on
        // (the turn would hold his send and leave the summary stale).
        assert_eq!(at_send(&s, true, Summary::Ready, true), AtSend::Cancel);
        // One being made no longer matches the chat: dropped, made again.
        assert_eq!(at_send(&s, true, Summary::Making, false), AtSend::Cancel);
        assert_eq!(at_send(&s, true, Summary::None, false), AtSend::Nothing);
        // His switch off, or his "Not now": no swap.
        assert_eq!(at_send(&s, false, Summary::Ready, false), AtSend::Cancel);
        s.declined = true;
        assert_eq!(at_send(&s, true, Summary::Ready, false), AtSend::Cancel);
        assert_eq!(decide(&s, &facts(271_000)), Step::No(Why::Declined));
    }

    /// Item 1355: no one-offer limit — a summary that was ready (or being
    /// made) when he sent is made again at the next idle, every idle while
    /// over 250k, three tries per 50k of growth.
    #[test]
    fn no_one_offer_limit_and_three_tries_per_50k() {
        let mut s = Stretch::default();
        s.replied(0, 271_000, FLOOR, None);
        let mut t = talk(&mut s, MIN, 5, 271_000);
        for _ in 0..MAX_TRIES {
            assert_eq!(decide(&s, &facts(s.context)), Step::Prepare);
            s.try_started();
            // His send cancels it (or one ready went stale): the next idle.
            let next = s.context + 10_000;
            t = talk(&mut s, t, 1, next);
        }
        assert_eq!(s.tries_from, 271_000);
        assert_eq!(decide(&s, &facts(s.context)), Step::No(Why::TriedOut));
        // 50k past the first try: three more.
        talk(&mut s, t, 1, 321_000);
        assert_eq!(decide(&s, &facts(321_000)), Step::Prepare);
        s.try_started();
        assert_eq!((s.tries, s.tries_from), (1, 321_000));
    }

    #[test]
    fn his_switches_and_a_busy_chat_hold_it() {
        let mut s = Stretch::default();
        s.replied(0, 260_000, FLOOR, None);
        talk(&mut s, MIN, 5, 260_000);
        type Set = fn(&mut Facts);
        let cases: [(Set, Why); 7] = [
            (|f| f.on = false, Why::Off),
            (|f| f.never = true, Why::Never),
            (|f| f.handed_off = true, Why::HandedOff),
            (|f| f.ordinary = false, Why::NotOrdinary),
            (|f| f.floor = None, Why::NoFloor),
            (|f| f.busy = true, Why::Busy),
            (|f| f.queued = true, Why::Queued),
        ];
        for (set, why) in cases {
            let mut f = facts(260_000);
            set(&mut f);
            assert_eq!(decide(&s, &f), Step::No(why));
        }
        // Kept warm is no hold: this rule is for a chat that is.
        assert_eq!(decide(&s, &facts(260_000)), Step::Prepare);
    }

    #[test]
    fn figures_match_the_1271_table() {
        // Opus 5.5 at 250k: read $0.20/M (inferred: input $4 / 20), write $8/M.
        let f = figures(250_000, 5, 0.5, None, 2.7, 0.2, 8.0);
        assert!((f.rewrite_usd - 0.36).abs() < 1e-9);
        // (250k − 45k) × $0.20/M × 2.7 = $0.1107 a send.
        assert!((f.save_per_send - 0.1107).abs() < 1e-6);
        assert_eq!(f.payback_sends, 4);
        // A measured seed size replaces the estimate.
        assert_eq!(
            figures(250_000, 5, 0.5, Some(30_000), 2.7, 0.2, 8.0).seed_tokens,
            30_000
        );
    }

    #[test]
    fn rows_append_one_line_each() {
        let dir = std::env::temp_dir().join(format!("busy-stretch-{}", std::process::id()));
        let file = dir.join("t").join("busy-stretch.jsonl");
        let row = Row {
            at: chrono::Utc::now(),
            kind: "offer".into(),
            chat: "c1".into(),
            thread: None,
            reason: None,
            surface: None,
            figures: Some(figures(260_000, 5, 0.4, None, 3.0, 0.2, 8.0)),
            ledger_ms: Some(51_000),
            shown_ms: None,
        };
        append(&file, &row).unwrap();
        append(
            &file,
            &Row {
                kind: "ignore".into(),
                reason: Some("sent".into()),
                ..row.clone()
            },
        )
        .unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let rows: Vec<Row> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], row);
        assert_eq!(rows[1].reason.as_deref(), Some("sent"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
