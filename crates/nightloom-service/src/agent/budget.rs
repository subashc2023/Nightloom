//! The cap a message works under, declared by the model (nightshift item
//! 538, 2026-11-10; the design is `539-report-2026-11-10.md` §4, his answer
//! to blocker 1784: "that's perfect").
//!
//! The main model calls Nightloom's `set_budget` tool when his message
//! states a cap ("use up to 50%") or the task is big enough to need one.
//! The cap goes into the turn's ledger ([`TurnBudget::cap`], and
//! `stop_at` with it) with one of two modes:
//!
//! - **finish within the cap** (mode A): trim the work to fit. Helpers are
//!   told their share, launches that would not fit are refused, and near
//!   the cap the main agent tells its helpers to finish with what they have.
//! - **work to the cap, then continue after the reset** (mode B, the
//!   default — blocker 1785): the same work, spread over windows. Helpers
//!   are **never shown a usage figure**; no launch is refused; near the cap
//!   Nightloom wakes the main agent, which sends its helpers the wrap-up,
//!   saves state and ends with a `<continue-later at="reset">` line.
//!
//! **Nightloom holds the cap and wakes the agent.** Every hook call of
//! every process in the turn brings a reading; [`due_wakes`] says which
//! thresholds it newly crosses — each fires once per turn. A wake found on
//! the main thread's own call rides that call as `additionalContext`; one
//! found on a helper's call waits in the ledger ([`TurnBudget::wakes_pending`])
//! for the turn's drive loop, which writes it to the main thread's stdin
//! when it sits idle with helpers running (the case 539 found missing), or
//! for the main thread's next call, whichever comes first.
//!
//! Past the cap (or his *Wrap up*, or any stop line) a helper's calls are
//! no longer refused at once: its next [`WRAP_CALLS`] calls run with the
//! wrap-up beside them, so it can make its files coherent and write a
//! state file, and only then are refused (539 pieces 4 and 5 — the refusal
//! was what lost work).
//!
//! The "up to N%" pattern in his message ([`cap_from_message`]) is only a
//! backstop for a model that does not call the tool: it is written at the
//! turn's start with source `message`, and the model's call replaces it.
//! His own correction from the window ([`correct`], the cap chip) is
//! source `user` and holds for the rest of the message.

use super::brief::{self, TurnBudget, WindowReading};
use nightloom_core::ToolDef;
use nightloom_core::tool::{CancellationToken, Effect, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The tool's name on Nightloom's MCP server (`mcp__nightloom__set_budget`).
pub const TOOL_NAME: &str = "set_budget";

/// How far below the cap the main agent is woken, in window points (539
/// piece 2: seven Fable helpers spent ~25 points in 90 s, and a reading
/// can be two minutes old).
pub const WAKE_MARGIN: u8 = 5;

/// Mode B: the main agent is also woken each time the message has spent
/// this many more points while its helpers run, so it can pace.
pub const PACE_STEP: u8 = 10;

/// With no cap at all: the wake when helpers run this close to the plan's
/// own stop, so they can save before it cuts them off (539 piece 6).
pub const HARD_WAKE_PCT: u8 = 96;

/// A weekly cap's near-wake, in weekly points below it (935): a weekly
/// point is several 5-hour points, so the 5-hour margin would wake hours
/// early.
pub const WEEK_WAKE_MARGIN: u8 = 2;

/// Mode B under a weekly cap (936): the main agent is woken each time the
/// message has spent this many more weekly points while helpers run.
pub const WEEK_PACE_STEP: u8 = 2;

/// With no weekly cap (936): the wake when helpers run this close to the
/// plan's weekly stop, so they save before it cuts them off.
pub const WEEK_HARD_WAKE_PCT: u8 = 98;

/// How many calls of a process run with the wrap-up beside them before its
/// calls are refused (539 piece 4, "~10").
pub const WRAP_CALLS: u8 = 10;

/// What a helper is told to do at a wrap-up — never a usage figure.
pub const WRAP_UP_HELPER: &str = "Stop starting new work. Finish or undo the edit you are in so \
     every file is coherent; write what you found, what is done and exactly what is left to a \
     state file (notes/<task>-state.md, or beside your report); then report, naming that file.";

/// How the work goes on after a wrap-up (item 693, his question "does this
/// only happen if it is truly unfinished?"): only what a state file names
/// as left, and a helper still warm is continued rather than re-launched —
/// a fresh one pays its start again, a warm one's context is cached.
pub const RESUME_RULE: &str = "When the work goes on (after the reset, or sooner if Swaraag raises \
     the cap), take up only what a state file names as left; a helper that reported done needs \
     nothing. For each piece left, continue the helper that did it with SendMessage if the list of \
     this chat's earlier subagents shows it warm and under 300k; otherwise launch a fresh one that \
     starts from its state file.";

/// The chat's earlier subagents beside a wake (item 693), so the choice to
/// continue a helper or launch a fresh one is made with each one's cache
/// state in hand, not one launch later.
pub fn with_earlier(wake: Option<String>, earlier: Option<String>) -> Option<String> {
    match (wake, earlier) {
        (Some(w), Some(e)) => Some(format!("{w}\n{e}")),
        (w, _) => w,
    }
}

/// What a helper is told in mode A, where the work is trimmed to fit.
pub const FINISH_NOW_HELPER: &str = "Finish now with what you have: make every file coherent, \
     skip what is left, and report what works and what you skipped.";

/// The two ways a cap is worked under (blocker 1785).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetMode {
    /// Mode A: trim the work to fit the cap.
    FinishWithin,
    /// Mode B: do it all; save state at the cap and carry on after the reset.
    WorkToCapThenContinue,
}

impl BudgetMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "finish_within" => Some(Self::FinishWithin),
            "work_to_cap_then_continue" => Some(Self::WorkToCapThenContinue),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::FinishWithin => "finish_within",
            Self::WorkToCapThenContinue => "work_to_cap_then_continue",
        }
    }

    /// The mode in words, for the model and the usage line.
    pub fn words(self) -> &'static str {
        match self {
            Self::FinishWithin => "finish within the cap",
            Self::WorkToCapThenContinue => "work to the cap, then continue after the reset",
        }
    }
}

/// The cap in force for this message, as the ledger holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cap {
    /// Percent of the plan's five-hour window: the turn's `stop_at`.
    pub percent: u8,
    pub mode: BudgetMode,
    /// Who set it: `model` (the `set_budget` tool), `message` (the pattern
    /// in his words, the backstop), `user` (his correction in the window).
    pub source: String,
    /// The model's one-line reason, or his words the pattern matched.
    #[serde(default)]
    pub reason: String,
    pub set_at_ms: i64,
    /// Which window `percent` is of (935): the 5-hour window (the turn's
    /// `stop_at` with it) or the week (the chat's own stop line stays).
    #[serde(default)]
    pub window: CapWindow,
}

impl CapWindow {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FiveHour => "five_hour",
            Self::Weekly => "weekly",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "five_hour" | "5h" | "five-hour" => Some(Self::FiveHour),
            "weekly" | "week" => Some(Self::Weekly),
            _ => None,
        }
    }

    /// The window in words, for the model: "the 5-hour window", "the week".
    pub fn words(self) -> &'static str {
        match self {
            Self::FiveHour => "the 5-hour window",
            Self::Weekly => "the week",
        }
    }

    /// The `<continue-later at>` value for its reset.
    fn reset_at(self) -> &'static str {
        match self {
            Self::FiveHour => "reset",
            Self::Weekly => "weekly",
        }
    }
}

/// One launch's expected cost, held against the cap until the reading
/// catches up (537's fix 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reservation {
    pub points: u8,
    /// The window when it launched; `None` when no reading was on hand.
    #[serde(default)]
    pub at_pct: Option<u8>,
    /// When it was taken (wall clock, ms): the drive loop keeps a fresh one
    /// while the helper's `task_started` is still on its way (review
    /// 2026-11-10), so a burst of launches each sees the ones before it.
    #[serde(default)]
    pub at_ms: i64,
}

/// How long a reservation is kept with no helper seen running: the gap
/// between the hook passing a launch and the CLI reporting it started.
pub const RESERVE_GRACE_MS: i64 = 20_000;

/// Which threshold a wake is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeKind {
    /// The helpers running are expected to carry the window to the cap's
    /// margin, though the reading is not there yet: launch no more.
    Reserved,
    /// The reading is within [`WAKE_MARGIN`] of the cap: wrap up.
    Near,
    /// The reading is at the cap.
    AtCap,
    /// Mode B: another [`PACE_STEP`] points spent while helpers run.
    Pace,
    /// No cap: [`HARD_WAKE_PCT`] with helpers running.
    Hard,
    /// He raised the cap on the chip after a wrap-up had been asked for
    /// (item 693): the work goes on in this window.
    Raised,
}

impl WakeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reserved => "reserved",
            Self::Near => "near",
            Self::AtCap => "at_cap",
            Self::Pace => "pace",
            Self::Hard => "hard",
            Self::Raised => "raised",
        }
    }

    /// Whether the wake only means something while helpers run.
    fn needs_helpers(self) -> bool {
        matches!(self, Self::Pace | Self::Hard)
    }

    fn rank(self) -> u8 {
        match self {
            Self::Pace => 0,
            Self::Reserved => 1,
            Self::Near => 2,
            Self::Hard => 3,
            Self::AtCap => 4,
            // The newest word on the cap: it outranks the wrap-up it undoes.
            Self::Raised => 5,
        }
    }
}

/// One wake, with the figures it was found at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wake {
    pub kind: WakeKind,
    /// The five-hour reading it fired at.
    pub pct: u8,
    #[serde(default)]
    pub cap: Option<u8>,
    #[serde(default)]
    pub mode: Option<BudgetMode>,
    /// Points still reserved for running helpers at that moment.
    #[serde(default)]
    pub reserved: u8,
    /// Points this message had spent.
    #[serde(default)]
    pub spent: u8,
    /// The cap before his raise (`Raised` only).
    #[serde(default)]
    pub from: Option<u8>,
    pub at_ms: i64,
    /// The window `pct` and `cap` are of (935): a weekly wake's are the week's.
    #[serde(default)]
    pub window: CapWindow,
}

// ---- the reservation (537 fix 1; refusals in mode A only) -------------------

/// What one helper is expected to cost, in window points, by the model it
/// runs on (537's starting figures: Fable 6, Opus 3).
pub fn points_for(alias: Option<&str>) -> u8 {
    match alias.map(str::to_ascii_lowercase).as_deref() {
        Some(m) if m.contains("fable") => 6,
        Some(m) if m.contains("sonnet") => 2,
        Some(m) if m.contains("haiku") => 1,
        _ => 3,
    }
}

/// The points still held for running helpers at reading `pct`: every
/// launch's estimate, less what the window has risen since the first of
/// them (`reserved = max(0, Σ estimates − (reading − start))`).
pub fn outstanding(b: &TurnBudget, pct: u8) -> u8 {
    let total: u32 = b.reserved.iter().map(|r| r.points as u32).sum();
    let Some(first) = b.reserved.iter().filter_map(|r| r.at_pct).min() else {
        return total.min(100) as u8;
    };
    total
        .saturating_sub(pct.saturating_sub(first) as u32)
        .min(100) as u8
}

/// The refusal of a launch that does not fit under a mode-A cap.
pub fn reservation_reason(pct: u8, held: u8, points: u8, cap: u8) -> String {
    format!(
        "Nightloom refuses this launch: the 5-hour window is at {pct}%, the helpers already \
         running are expected to use about {held} more points and this one about {points}, \
         which reaches this message's cap of {cap}% (finish within the cap). Launch fewer: \
         wait for the running ones and measure, or do this piece yourself. If the work must \
         all be done, call set_budget with mode work_to_cap_then_continue instead."
    )
}

/// Take a launch's reservation, pure: under a mode-A cap a launch whose
/// expected cost would reach the cap is refused and nothing is held; in
/// mode B, or with no cap, it is always held (the reservation then only
/// moves the wake earlier). No reading: held, nothing to judge by.
pub fn claim_reservation(
    b: &mut TurnBudget,
    reading: Option<WindowReading>,
    points: u8,
) -> Result<(), String> {
    let pct = reading.map(|r| r.five_hour_pct);
    if let (Some(cap), Some(pct)) = (&b.cap, pct)
        && cap.mode == BudgetMode::FinishWithin
        && cap.window == CapWindow::FiveHour
    {
        let held = outstanding(b, pct);
        if pct as u32 + held as u32 + points as u32 >= cap.percent as u32 {
            return Err(reservation_reason(pct, held, points, cap.percent));
        }
    }
    b.reserved.push(Reservation {
        points,
        at_pct: pct,
        at_ms: chrono::Utc::now().timestamp_millis(),
    });
    Ok(())
}

/// Give back a reservation whose launch was refused further on (the
/// turn's or the day's count).
pub fn release_reservation(b: &mut TurnBudget, points: u8) {
    if let Some(i) = b.reserved.iter().rposition(|r| r.points == points) {
        b.reserved.remove(i);
    }
}

// ---- the wakes ---------------------------------------------------------------

fn fire(b: &mut TurnBudget, key: &str) -> bool {
    if b.wakes_fired.iter().any(|k| k == key) {
        return false;
    }
    b.wakes_fired.push(key.to_string());
    true
}

/// The thresholds this reading newly crosses, pure: each is recorded in
/// the ledger as fired, so it is returned once per turn (and again only
/// after the cap itself is changed, [`set_cap`]). With a cap: `Reserved`,
/// `Near` (cap − [`WAKE_MARGIN`]), `AtCap`, and in mode B one `Pace` per
/// [`PACE_STEP`] points this message has spent. With none: `Hard` at
/// [`HARD_WAKE_PCT`]. A higher threshold marks the lower ones fired too.
pub fn due_wakes(b: &mut TurnBudget, reading: Option<WindowReading>, now_ms: i64) -> Vec<Wake> {
    let Some(r) = reading else {
        return Vec::new();
    };
    let pct = r.five_hour_pct;
    let spent = b.start_pct.map_or(0, |s| pct.saturating_sub(s));
    let held = outstanding(b, pct);
    // A weekly cap (935) is judged on the week ([`due_week_wakes`]); for
    // the 5-hour window the message then has no cap.
    let cap = b.cap.clone().filter(|c| c.window == CapWindow::FiveHour);
    let wake = |kind: WakeKind| Wake {
        kind,
        pct,
        cap: cap.as_ref().map(|c| c.percent),
        mode: cap.as_ref().map(|c| c.mode),
        reserved: held,
        spent,
        from: None,
        at_ms: now_ms,
        window: CapWindow::FiveHour,
    };
    let mut out = Vec::new();
    let Some(c) = &cap else {
        if pct >= HARD_WAKE_PCT && fire(b, "hard") {
            out.push(wake(WakeKind::Hard));
        }
        return out;
    };
    let near = c.percent.saturating_sub(WAKE_MARGIN);
    if pct >= c.percent {
        let new = fire(b, "cap");
        fire(b, "near");
        fire(b, "reserved");
        if new {
            out.push(wake(WakeKind::AtCap));
        }
    } else if pct >= near {
        let new = fire(b, "near");
        fire(b, "reserved");
        if new {
            out.push(wake(WakeKind::Near));
        }
    } else if held > 0 && pct as u32 + held as u32 >= near as u32 && fire(b, "reserved") {
        out.push(wake(WakeKind::Reserved));
    }
    if c.mode == BudgetMode::WorkToCapThenContinue && pct < near {
        let step = spent / PACE_STEP;
        if step >= 1 {
            let mut new = false;
            for n in 1..=step {
                new |= fire(b, &format!("pace-{n}"));
            }
            if new {
                out.push(wake(WakeKind::Pace));
            }
        }
    }
    out
}

/// The weekly thresholds this weekly figure newly crosses, pure (935,
/// 936): with a weekly cap, `Near` (cap − [`WEEK_WAKE_MARGIN`]), `AtCap`,
/// and in mode B one `Pace` per [`WEEK_PACE_STEP`] weekly points this
/// message has spent; with none, `Hard` at [`WEEK_HARD_WAKE_PCT`]. Each
/// once per turn, keyed apart from the 5-hour ones. The ledger records
/// the week's start and latest figure.
pub fn due_week_wakes(b: &mut TurnBudget, week: Option<u8>, now_ms: i64) -> Vec<Wake> {
    let Some(w) = week else {
        return Vec::new();
    };
    if b.start_week.is_none() {
        b.start_week = Some(w);
    }
    b.latest_week = Some(w);
    let spent = b.start_week.map_or(0, |s| w.saturating_sub(s));
    let cap = b.cap.clone().filter(|c| c.window == CapWindow::Weekly);
    let wake = |kind: WakeKind| Wake {
        kind,
        pct: w,
        cap: cap.as_ref().map(|c| c.percent),
        mode: cap.as_ref().map(|c| c.mode),
        reserved: 0,
        spent,
        from: None,
        at_ms: now_ms,
        window: CapWindow::Weekly,
    };
    let mut out = Vec::new();
    let Some(c) = &cap else {
        if w >= WEEK_HARD_WAKE_PCT && fire(b, "week-hard") {
            out.push(wake(WakeKind::Hard));
        }
        return out;
    };
    let near = c.percent.saturating_sub(WEEK_WAKE_MARGIN);
    if w >= c.percent {
        let new = fire(b, "week-cap");
        fire(b, "week-near");
        if new {
            out.push(wake(WakeKind::AtCap));
        }
    } else if w >= near && fire(b, "week-near") {
        out.push(wake(WakeKind::Near));
    }
    if c.mode == BudgetMode::WorkToCapThenContinue && w < near {
        let step = spent / WEEK_PACE_STEP;
        let mut new = false;
        for n in 1..=step {
            new |= fire(b, &format!("week-pace-{n}"));
        }
        if new {
            out.push(wake(WakeKind::Pace));
        }
    }
    out
}

fn helper_list(helpers: Option<&[(String, String)]>) -> String {
    match helpers {
        Some(h) if !h.is_empty() => format!(
            "Helpers running: {}.",
            h.iter()
                .map(|(id, what)| format!("`{id}` (\"{what}\")"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Some(_) => "No helper is running.".to_string(),
        None => "Your helpers still running are the ones to tell.".to_string(),
    }
}

/// The line the main agent reads for the wakes on hand — the strongest of
/// them, in Nightloom's words and saying so. `helpers` are the running
/// ones by agent id and description when the writer knows them (the drive
/// loop does; the hook does not).
pub fn wake_text(wakes: &[Wake], helpers: Option<&[(String, String)]>) -> Option<String> {
    let w = wakes.iter().max_by_key(|w| (w.kind.rank(), w.at_ms))?;
    let list = helper_list(helpers);
    let cap = w.cap.unwrap_or(100);
    let mode = w.mode.unwrap_or(BudgetMode::WorkToCapThenContinue);
    let win = w.window.words();
    let at = w.window.reset_at();
    let wrap = |lead: &str| match mode {
        BudgetMode::WorkToCapThenContinue => format!(
            "{lead} Start nothing new. {list} Send each one this with SendMessage, with no \
             usage figure in it: \"{WRAP_UP_HELPER}\" When they have reported, save your own \
             state to a file and end your reply with a line of its own, <continue-later \
             at=\"{at}\">…</continue-later>, naming the state files to continue from; \
             Nightloom sends it to you after the reset. {RESUME_RULE}"
        ),
        BudgetMode::FinishWithin => format!(
            "{lead} Start nothing new. {list} Send each one this with SendMessage: \
             \"{FINISH_NOW_HELPER}\" Then write up the result from what you have and say \
             what was skipped."
        ),
    };
    let body = match w.kind {
        WakeKind::Reserved => format!(
            "usage is at {}% of the 5-hour window and the helpers running are expected to use \
             about {} more points, which reaches this message's cap of {cap}% ({}). {list} \
             Launch no more helpers in this window; Nightloom wakes you again near the cap.",
            w.pct,
            w.reserved,
            mode.words()
        ),
        WakeKind::Near => wrap(&format!(
            "usage is at {}% of {win}; this message's cap is {cap}% of {win} ({}).",
            w.pct,
            mode.words()
        )),
        WakeKind::AtCap => format!(
            "{} Nightloom is giving each helper the same wrap-up itself now, and refuses a \
             helper's calls after about {WRAP_CALLS} more.",
            wrap(&format!(
                "usage has reached this message's cap: {}% of {win} (cap {cap}%, {}).",
                w.pct,
                mode.words()
            ))
        ),
        WakeKind::Pace => format!(
            "usage is at {}% of {win}; this message has spent {} points of it and its \
             cap is {cap}% ({}). {list} Nothing to do yet unless you want to re-plan; do not \
             pass usage figures to helpers. Nightloom wakes you again near the cap.",
            w.pct,
            w.spent,
            mode.words()
        ),
        WakeKind::Raised => format!(
            "Swaraag raised this message's cap from {}% to {cap}% of {win} ({}); \
             usage is at {}%. Stop wrapping up: the work goes on in this window. {RESUME_RULE} \
             Nightloom wakes you again near the new cap.",
            w.from.unwrap_or(0),
            mode.words(),
            w.pct
        ),
        WakeKind::Hard => format!(
            "usage is at {}% of {win}, and the plan stops everything at 100% of it. \
             {list} Send each one this with SendMessage now, so it saves before the limit \
             cuts it off: \"{WRAP_UP_HELPER}\" Then save your own state; a turn the limit \
             cuts off is resumed by Nightloom after the reset{}.",
            w.pct,
            match w.window {
                CapWindow::FiveHour => "",
                CapWindow::Weekly =>
                    " (the weekly one: end with <continue-later at=\"weekly\"> if you stop first)",
            }
        ),
    };
    Some(format!("[Nightloom, not from Swaraag: {body}]"))
}

/// The hook's half, pure: the wakes for this call. The newly due ones are
/// found and recorded; on the main thread's own call (`main`) every wake
/// waiting — new or left by a helper's call — is taken to ride this call,
/// less the kinds that only matter to an idle main thread; on a helper's
/// call the new ones are left in the ledger for the drive loop.
pub fn wakes_for_call(
    b: &mut TurnBudget,
    reading: Option<WindowReading>,
    week: Option<u8>,
    main: bool,
    now_ms: i64,
) -> Vec<Wake> {
    let new = due_wakes(b, reading, now_ms);
    b.wakes_pending.extend(new);
    let new = due_week_wakes(b, week, now_ms);
    b.wakes_pending.extend(new);
    if !main {
        return Vec::new();
    }
    let helpers = !b.reserved.is_empty();
    std::mem::take(&mut b.wakes_pending)
        .into_iter()
        .filter(|w| match w.kind {
            WakeKind::Pace => false,
            WakeKind::Hard => helpers,
            _ => true,
        })
        .collect()
}

/// The drive loop's half: look at the ledger under its lock. With no
/// helper running the reservations are dropped. The reading on hand is
/// judged like a hook's (so a stretch with no hook call still wakes). When
/// the main thread can take a line now (`deliver`), the waiting wakes are
/// taken and returned — less the helper-only kinds when none runs.
pub fn take_wakes(
    dir: &Path,
    now_ms: i64,
    running: bool,
    deliver: bool,
    week: Option<u8>,
) -> Vec<Wake> {
    if dir.as_os_str().is_empty() {
        return Vec::new();
    }
    let reading = brief::reading_on_hand(dir, now_ms);
    brief::with_ledger(dir, |b| {
        // With no helper running the holds go — but not one just taken,
        // whose helper the CLI has not reported started yet (review
        // 2026-11-10: a 2 s look between two launches of one burst dropped
        // the first's hold, so the second was judged without it).
        if !running {
            b.reserved
                .retain(|r| now_ms.saturating_sub(r.at_ms) < RESERVE_GRACE_MS);
        }
        if let Some(r) = reading
            && b.latest_at_ms.is_none_or(|t| r.sampled_at_ms >= t)
        {
            let new = due_wakes(b, Some(r), now_ms);
            b.wakes_pending.extend(new);
        }
        // The week on hand (935, 936), judged the same way.
        let new = due_week_wakes(b, week, now_ms);
        b.wakes_pending.extend(new);
        if !deliver {
            return Vec::new();
        }
        std::mem::take(&mut b.wakes_pending)
            .into_iter()
            .filter(|w| running || !w.kind.needs_helpers())
            .collect()
    })
    .unwrap_or_default()
}

/// Wakes the drive loop took and could not write after all: back in the
/// ledger for the next look.
pub fn put_back(dir: &Path, wakes: Vec<Wake>) {
    if wakes.is_empty() {
        return;
    }
    brief::with_ledger(dir, |b| {
        let mut all = wakes;
        all.append(&mut b.wakes_pending);
        b.wakes_pending = all;
    });
}

// ---- the usage line to an idle main thread (item 938) -------------------------

/// The usage line for a main thread that sits idle while its helpers run
/// (938): the hook shows the line only on a call, so a main thread waiting
/// on helpers saw no figure until one reported. The drive loop writes this
/// to its stdin, as it writes a wake, once per band crossed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdleUsage {
    /// Nightloom's line, in its own words and saying so.
    pub text: String,
    /// The five-hour reading it shows, and the cap when one is set.
    pub pct: Option<u8>,
    pub cap: Option<u8>,
    /// The main thread's key, and the bands to record once it is written.
    who: String,
    band: Option<u8>,
    week_band: Option<u8>,
}

/// Pure: the bands an idle main thread is due a line for — `Some` when
/// this message's 5-hour spend has crossed into a higher
/// [`brief::USAGE_BAND`] than the main thread was last shown, or the
/// weekly figure into a higher [`brief::week_band`]. The bands returned
/// are the ones to record: (5-hour, weekly).
pub fn idle_usage_due(
    b: &TurnBudget,
    pct: Option<u8>,
    week: Option<u8>,
) -> Option<(Option<u8>, Option<u8>)> {
    let who = b.main_who.clone().unwrap_or_default();
    let last = b.usage_shown.get(&who).copied().unwrap_or(0);
    let band = pct
        .zip(b.start_pct)
        .map(|(p, s)| p.saturating_sub(s) / brief::USAGE_BAND);
    let five = band.is_some_and(|n| n > last);
    let wband = week.map(brief::week_band);
    let weekly = wband.zip(b.week_shown).is_some_and(|(n, s)| n > s);
    (five || weekly).then_some((band.map(|n| n.max(last)), wband))
}

/// The drive loop's look for the line (938), under the ledger's lock:
/// nothing unless helpers run and the main thread can take a line now
/// (`deliver`). `week` is the weekly figure on hand
/// ([`brief::week_on_hand`]); a first one is taken as the baseline, not
/// shown. Nothing is recorded as shown here — [`record_idle_usage`] does
/// that once the line is written.
pub fn take_usage_line(
    dir: &Path,
    now_ms: i64,
    running: bool,
    deliver: bool,
    week: Option<u8>,
    helpers: Option<&[(String, String)]>,
) -> Option<IdleUsage> {
    if dir.as_os_str().is_empty() || !running || !deliver {
        return None;
    }
    let reading = brief::reading_on_hand(dir, now_ms);
    brief::with_ledger(dir, |b| {
        if b.week_shown.is_none() {
            b.week_shown = week.map(brief::week_band);
        }
        // The fresher of the look's reading and the ledger's latest.
        let r = match reading {
            Some(r) if b.latest_at_ms.is_none_or(|t| r.sampled_at_ms >= t) => Some(r),
            _ => b.latest_pct.map(|p| WindowReading {
                five_hour_pct: p,
                resets_at: b.resets_at,
                sampled_at_ms: b.latest_at_ms.unwrap_or(0),
            }),
        };
        let pct = r.map(|r| r.five_hour_pct);
        let (band, week_band) = idle_usage_due(b, pct, week)?;
        let mut shown = b.clone();
        shown.latest_pct = pct.or(b.latest_pct);
        // With its reading's age (955).
        let line =
            brief::usage_line_aged(brief::usage_line(Some(&shown), r, week, None), r, now_ms)?;
        let text = format!(
            "[Nightloom, not from Swaraag: {line}. Sent while you wait on your helpers. {} If \
             Swaraag's message named a usage line (a percent of the 5-hour window unless he \
             said the week) and this has reached it or is within a few points, start nothing \
             new and have each helper save its state and report now; otherwise nothing to do — \
             keep waiting, and pass no usage figure to a helper.]",
            helper_list(helpers)
        );
        Some(IdleUsage {
            text,
            pct,
            cap: b.cap.as_ref().map(|c| c.percent),
            who: b.main_who.clone().unwrap_or_default(),
            band,
            week_band,
        })
    })
    .flatten()
}

/// The line was written (938): its bands count as the main thread's
/// showing, so neither the next look nor its next call repeats it.
pub fn record_idle_usage(dir: &Path, u: &IdleUsage) {
    brief::with_ledger(dir, |b| {
        if let Some(n) = u.band {
            let have = b.usage_shown.get(&u.who).copied().unwrap_or(0);
            b.usage_shown.insert(u.who.clone(), n.max(have));
        }
        if let Some(n) = u.week_band {
            b.week_shown = Some(n.max(b.week_shown.unwrap_or(0)));
        }
    });
}

// ---- the wrap-up's grace (539 pieces 4 and 5) --------------------------------

/// Whether helpers are kept from every usage figure under this ledger:
/// mode B (539's table: "Nothing. … they work as if unlimited").
pub fn hides_usage(b: &TurnBudget) -> bool {
    b.cap
        .as_ref()
        .is_some_and(|c| c.mode == BudgetMode::WorkToCapThenContinue)
}

/// How many more calls of `who` run under a wrap-up before they are refused.
pub fn wrap_left(b: &TurnBudget, who: &str) -> u8 {
    WRAP_CALLS.saturating_sub(b.wrap_calls.get(who).copied().unwrap_or(0))
}

/// What a helper reads beside a call that runs under a wrap-up. No usage
/// figure, in any mode: "the chat you report to is wrapping up".
pub fn helper_wrap_note(left: u8, pressed: bool) -> String {
    let why = if pressed {
        " (Swaraag pressed Wrap up)"
    } else {
        ""
    };
    format!(
        "[Nightloom, not from Swaraag: the chat you report to is wrapping up{why}. \
         {WRAP_UP_HELPER} About {left} more of your tool calls will run; after that they are \
         refused.]"
    )
}

/// The refusal once a helper's grace is used up, with no usage figure.
pub fn helper_wrapped_reason() -> String {
    "Not run: the chat you report to has wrapped up, and your calls for saving your work are \
     used. Stop now and report what you have, naming the state file if you wrote one."
        .into()
}

/// The refusal of a helper's own launch where its reason would carry a
/// usage figure (mode B).
pub fn helper_launch_reason() -> String {
    "Not run: the chat you report to is starting no new subagents now. Do this piece yourself, \
     or report it as left."
        .into()
}

/// What the chat's own thread reads beside a call that runs past its
/// declared cap: the same grace, so it can save state rather than be cut.
/// `pct` is the cap's window's reading: the week's under a weekly cap (958).
pub fn main_at_cap_note(b: &TurnBudget, pct: u8, left: u8) -> String {
    let (cap, mode, window) = b.cap.as_ref().map_or(
        (
            b.stop_at,
            BudgetMode::WorkToCapThenContinue,
            CapWindow::FiveHour,
        ),
        |c| (c.percent, c.mode, c.window),
    );
    let (win, at) = match window {
        CapWindow::FiveHour => ("the 5-hour window", "reset"),
        CapWindow::Weekly => ("the week", "weekly"),
    };
    let then = match mode {
        BudgetMode::WorkToCapThenContinue => format!(
            "save your state to a file and end your reply with a <continue-later at=\"{at}\"> \
             line naming it"
        ),
        BudgetMode::FinishWithin => {
            "write up the result from what you have and say what was skipped".to_string()
        }
    };
    format!(
        "[Nightloom, not from Swaraag: usage is at {pct}% of {win}, past this message's cap \
         of {cap}% ({}). Start nothing new and launch no helpers; {then}. About {left} more of \
         your tool calls will run before Nightloom stops them at the cap.]",
        mode.words()
    )
}

/// The line a mode-A helper's task opens with: its share (539's table).
pub fn share_line(points: u8) -> String {
    format!(
        "Budget: about {points} points of the plan's 5-hour usage window for this task. \
         Deliver a working result inside it; skip what does not fit and say what you skipped."
    )
}

/// `brief` without its `<pacing>` section: what a mode-B helper is
/// briefed with, so nothing in front of its task speaks of a budget.
pub fn without_pacing(brief: &str) -> String {
    let (Some(a), Some(z)) = (brief.find("<pacing>"), brief.find("</pacing>")) else {
        return brief.to_string();
    };
    if z < a {
        return brief.to_string();
    }
    let head = brief[..a].trim_end_matches([' ', '\n']);
    let tail = brief[z + "</pacing>".len()..].trim_start_matches([' ', '\n']);
    match (head.is_empty(), tail.is_empty()) {
        (true, _) => tail.to_string(),
        (_, true) => head.to_string(),
        _ => format!("{head}\n\n{tail}"),
    }
}

// ---- setting the cap ---------------------------------------------------------

/// Put a cap into the ledger, pure: the turn's stop line becomes the cap,
/// the per-message share stops binding (his cap for this message is this
/// message's budget), and the cap's thresholds and any wrap-up grace start
/// over, since they were for the old cap.
pub fn set_cap(
    b: &mut TurnBudget,
    percent: u8,
    mode: BudgetMode,
    source: &str,
    reason: &str,
    now_ms: i64,
) {
    let five = StatedCap {
        percent,
        mode,
        window: CapWindow::FiveHour,
    };
    set_stated(
        b,
        five,
        source,
        reason,
        now_ms,
        &brief::SubagentLimits::default(),
    );
}

/// [`set_cap`] in either window (935). A 5-hour cap is the turn's stop
/// line; a weekly one leaves the chat's own stop line and per-message
/// share (`limits`) in force for the 5-hour window — the same lines a
/// message with no cap has.
pub fn set_stated(
    b: &mut TurnBudget,
    cap: StatedCap,
    source: &str,
    reason: &str,
    now_ms: i64,
    limits: &brief::SubagentLimits,
) {
    let StatedCap {
        percent,
        mode,
        window,
    } = cap;
    let percent = percent.clamp(1, 100);
    let was_five = b
        .cap
        .as_ref()
        .is_some_and(|c| c.window == CapWindow::FiveHour);
    let moved = b
        .cap
        .as_ref()
        .is_none_or(|c| c.percent != percent || c.window != window);
    // His raise after a wrap-up was asked for (item 693): the main agent
    // is told the work goes on, or it keeps wrapping up under the new cap.
    let raised_from = b
        .cap
        .as_ref()
        .filter(|c| source == "user" && percent > c.percent && c.window == window)
        .filter(|_| {
            b.wakes_fired
                .iter()
                .any(|k| matches!(k.as_str(), "cap" | "near" | "week-cap" | "week-near"))
        })
        .map(|c| (c.percent, c.mode));
    b.cap = Some(Cap {
        percent,
        mode,
        source: source.to_string(),
        reason: reason.trim().chars().take(300).collect(),
        set_at_ms: now_ms,
        window,
    });
    match window {
        CapWindow::FiveHour => {
            b.stop_at = percent;
            b.budget_pct = 0;
        }
        // From a 5-hour cap to a weekly one: the chat's own lines again.
        CapWindow::Weekly if was_five => {
            let l = limits.effective();
            b.stop_at = l.stop_at;
            b.budget_pct = l.budget_pct;
        }
        CapWindow::Weekly => {}
    }
    if moved {
        b.wakes_fired.retain(|k| {
            !matches!(
                k.as_str(),
                "cap" | "near" | "reserved" | "hard" | "week-cap" | "week-near" | "week-hard"
            )
        });
        b.wakes_pending.retain(|w| matches!(w.kind, WakeKind::Pace));
        if let Some((from, _)) = raised_from {
            b.wakes_pending.push(Wake {
                kind: WakeKind::Raised,
                pct: match window {
                    CapWindow::FiveHour => b.latest_pct.unwrap_or(0),
                    CapWindow::Weekly => b.latest_week.unwrap_or(0),
                },
                cap: Some(percent),
                mode: Some(mode),
                reserved: 0,
                spent: 0,
                from: Some(from),
                at_ms: now_ms,
                window,
            });
        }
        b.wrap_calls.clear();
        b.stopped = None;
    }
}

/// Take the cap out of the ledger: the stop line and the per-message
/// share go back to the chat's own limits.
fn clear_cap(b: &mut TurnBudget, limits: &brief::SubagentLimits) {
    let l = limits.effective();
    b.cap = None;
    b.stop_at = l.stop_at;
    b.budget_pct = l.budget_pct;
    b.wakes_fired.retain(|k| {
        !matches!(
            k.as_str(),
            "cap" | "near" | "reserved" | "week-cap" | "week-near"
        )
    });
    b.wakes_pending.clear();
    b.wrap_calls.clear();
    b.stopped = None;
}

/// The model's `set_budget` call: the cap into the turn's ledger, and what
/// was set, in words it can act on. A cap he corrected in the window this
/// message is kept, and the reply says so. An error when no turn's ledger
/// is there to hold it.
pub fn declare(
    dir: &Path,
    percent: u8,
    mode: BudgetMode,
    reason: &str,
    now_ms: i64,
) -> Result<String, String> {
    let five = StatedCap {
        percent,
        mode,
        window: CapWindow::FiveHour,
    };
    declare_stated(dir, five, reason, now_ms)
}

/// [`declare`] in either window (935).
pub fn declare_stated(
    dir: &Path,
    cap: StatedCap,
    reason: &str,
    now_ms: i64,
) -> Result<String, String> {
    let limits = brief::read_limits(dir);
    brief::with_ledger(dir, |b| {
        if b.cap_locked {
            return match &b.cap {
                Some(c) => format!(
                    "Kept as Swaraag set it in the window for this message: cap {}% of {}, \
                     mode {} ({}). Your call changed nothing.",
                    c.percent,
                    c.window.words(),
                    c.mode.as_str(),
                    c.mode.words()
                ),
                None => "Kept as Swaraag set it in the window for this message: no cap. Your \
                         call changed nothing."
                    .to_string(),
            };
        }
        set_stated(b, cap, "model", reason, now_ms, &limits);
        set_words(b)
    })
    .ok_or_else(|| {
        "no message of this chat is running under a budget ledger, so there is nothing to \
         hold a cap; carry on without one"
            .to_string()
    })
}

/// What a `set_budget` call returns: the cap as it now stands and what
/// Nightloom will do with it.
fn set_words(b: &TurnBudget) -> String {
    let Some(c) = &b.cap else {
        return "No cap is set.".into();
    };
    let latest = match c.window {
        CapWindow::FiveHour => b.latest_pct,
        CapWindow::Weekly => b.latest_week,
    };
    let now = match latest {
        Some(p) => format!(" Usage now: {p}% of {}.", c.window.words()),
        None => String::new(),
    };
    let near = c.percent.saturating_sub(match c.window {
        CapWindow::FiveHour => WAKE_MARGIN,
        CapWindow::Weekly => WEEK_WAKE_MARGIN,
    });
    let rest = match c.mode {
        BudgetMode::WorkToCapThenContinue => format!(
            "Nightloom wakes you at about {near}% (earlier if your running helpers are expected \
             to reach it, and at each {PACE_STEP} points spent while they run). Plan the whole \
             job, not a trimmed one. Helpers are shown no usage figure: put none in their \
             briefs or messages. At the wake, send each helper the wrap-up it gives you, save \
             state, and end with a <continue-later at=\"reset\"> line; no launch is refused \
             for the cap."
        ),
        BudgetMode::FinishWithin => format!(
            "Nightloom wakes you at about {near}%. Size the work to fit: a launch whose \
             expected cost (Fable about 6 points, Opus about 3) would reach the cap is \
             refused, and each helper is told its share. At the wake, have helpers finish \
             with what they have and write up the result."
        ),
    };
    let past = match latest {
        Some(p) if p >= c.percent => " Usage is already at or past this cap: wrap up now.",
        _ => "",
    };
    let weekly = match c.window {
        CapWindow::FiveHour => "",
        CapWindow::Weekly => {
            " The 5-hour window keeps the chat's own stop line; the plan still stops \
             everything at 100% of it, and Nightloom wakes you near that too. At this cap, \
             end with <continue-later at=\"weekly\">."
        }
    };
    format!(
        "Set: cap {}% of {}, mode {} ({}).{now}{past} {rest}{weekly} The cap chip above \
         the message box shows this; Swaraag can correct it there. Call set_budget again to \
         change it.",
        c.percent,
        c.window.words(),
        c.mode.as_str(),
        c.mode.words()
    )
}

/// His correction from the window (the cap chip): a new cap, a new mode,
/// or — `percent` `None` with a cap in force and no `mode` — no cap at
/// all. Holds for the rest of the message against the model's own calls.
/// Returns the ledger as it now stands; an error when there is none, or
/// when a mode is given with no cap to apply it to.
pub fn correct(
    dir: &Path,
    percent: Option<u8>,
    mode: Option<BudgetMode>,
    now_ms: i64,
) -> Result<TurnBudget, String> {
    let limits = brief::read_limits(dir);
    brief::with_ledger(dir, |b| {
        match (percent, mode, b.cap.clone()) {
            (Some(p), m, have) => {
                let mode = m
                    .or(have.as_ref().map(|c| c.mode))
                    .unwrap_or(BudgetMode::WorkToCapThenContinue);
                // His correction keeps the cap's window (935).
                let window = have.as_ref().map(|c| c.window).unwrap_or_default();
                let reason = have.map(|c| c.reason).unwrap_or_default();
                let cap = StatedCap {
                    percent: p,
                    mode,
                    window,
                };
                set_stated(b, cap, "user", &reason, now_ms, &limits);
            }
            (None, Some(m), Some(have)) => {
                let cap = StatedCap {
                    percent: have.percent,
                    mode: m,
                    window: have.window,
                };
                set_stated(b, cap, "user", &have.reason, now_ms, &limits);
            }
            (None, Some(_), None) => {
                return Err("there is no cap on this message to change the mode of".to_string());
            }
            (None, None, _) => clear_cap(b, &limits),
        }
        b.cap_locked = true;
        Ok(b.clone())
    })
    .ok_or_else(|| "no budget ledger for this chat".to_string())?
}

// ---- the backstop: a cap stated in his message (539 piece 1) -----------------

/// Which of the plan's windows a cap is a percent of (item 937). His rule:
/// a usage percent is the 5-hour window unless he says the week (memory
/// `usage-percent-means-5h`, 2026-11-18). The ledger holds either (935).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapWindow {
    #[default]
    FiveHour,
    Weekly,
}

/// A cap his message states: the percent, the mode its words pick, and
/// the window it is a percent of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatedCap {
    pub percent: u8,
    pub mode: BudgetMode,
    pub window: CapWindow,
}

/// A cap his message states, and the mode its words pick (blocker 1785's
/// default): "use up to 50%", "stop at 50%", "no more than 50%" → work to
/// the cap, then continue; "within 50%", "finish in 50%", or a message
/// that says "urgent" or "just get it working" → finish within the cap.
/// Lines inside a code fence and quoted lines (`>`) are not his ask. Only
/// a backstop: the model's `set_budget` call replaces it.
///
/// Item 937 widened it to the way he talks: "if it's getting to like 98%
/// then call the subagents back", "once weekly hits 98", "stop around 80",
/// "wrap up all work by 95%", "don't go past 90 of the 5 hour". A firm
/// lead-in ("up to", "stop at", "wrap up by", "don't go past", …) takes a
/// percent as before; a loose one ("getting to", "hits", "past", "under",
/// "around", …) only when his sentence also speaks of usage or of stopping;
/// a figure with no `%` only then too, from 25 up, and not when a noun or a
/// clock follows it ("stop at 3 files", "until 10:30"). The window is the
/// one his words name nearest the figure ("5h", "weekly", …); with none in
/// its sentence, the week when another sentence states a weekly figure
/// ("Weekly usage is at 92%. … if it's getting to like 98% …"); else the
/// 5-hour window.
pub fn cap_from_message(text: &str) -> Option<StatedCap> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(concat!(
            r"(?i)\b(?:(?P<firm>",
            r"up to|stop once (?:it|usage|you|we) (?:hits?|reach(?:es)?|is at|gets to)",
            r"|stop(?:ping)?(?: (?:work|working|everything|all work|all|things|there))? (?:at|around|near|by|once (?:it |usage |you |we |the (?:5h|5-hour|week|weekly|window) |(?:5h|weekly|the week) )?(?:hits?|reach(?:es)?|is at|gets to))",
            r"|wrap(?:ping)?(?: (?:it|things|everything))? up(?: (?:all(?: the)? work|everything|the work|work|things))? (?:at|by|around|near|before|once (?:it |usage |you |we |weekly |the week )?(?:hits?|reach(?:es)?|is at|gets to))",
            r"|wrap (?:at|by)|(?:pause|halt|quit) (?:at|around|by)",
            r"|cap(?:ped)?(?: it)? (?:at|of)|within|finish in|no more than|at most|until|till|max(?:imum)?(?: of)?",
            r"|(?:don['’]?t|do not|never) (?:go|get|let it go|let (?:it|usage) (?:go|get)) (?:past|over|above|beyond)",
            r"|keep (?:it |usage |us |things )?(?:under|below)|stay (?:under|below)",
            r")|(?P<loose>",
            r"getting to|gets? to|hits?|hitting|reach(?:es|ing)?|past|go(?:es|ing)? (?:past|over|above|beyond)",
            r"|exceed(?:s|ing)?|over|above|beyond|under|below|around|near",
            r"))\s+(?:(?:like|about|around|roughly|approximately|approx|maybe|say|just|~)\s*)*",
            r"(?P<n>\d{1,3})\b(?:\s*(?:-|–|to|or)\s*\d{1,3}\b)?",
            r"(?P<unit>\s*(?:%|percent\b|pct\b))?",
        ))
        .expect("the cap pattern compiles")
    });
    let typed = typed_part(text);
    let mut fenced = false;
    let mut own = String::new();
    for line in typed.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced || t.starts_with('>') {
            continue;
        }
        own.push_str(line);
        own.push('\n');
    }
    let c = re
        .captures_iter(&own)
        .find(|c| stated_here(&own, c).is_some())?;
    let percent = stated_here(&own, &c)?;
    let whole = c.get(0)?;
    let firm = c.name("firm").map(|m| m.as_str().to_ascii_lowercase());
    let lower = own.to_ascii_lowercase();
    let urgent = lower.contains("urgent") || lower.contains("just get it working");
    let mode = if urgent || matches!(firm.as_deref(), Some("within" | "finish in")) {
        BudgetMode::FinishWithin
    } else {
        BudgetMode::WorkToCapThenContinue
    };
    let window = window_of(&own, whole.start(), whole.end());
    Some(StatedCap {
        percent,
        mode,
        window,
    })
}

/// Item 1301 (his words: "where the fuck did it get this cap from tf"):
/// only what he typed can state a cap. The text a turn carries holds much
/// that is not his: the compaction seed before his first message after a
/// compact (the ledger quoted "at most 10% false alarms" from a research
/// plan and the chip read "CAP 10% week"), Nightloom's wire blocks after it
/// (`<nightloom-aside-changes>`, `<nightloom-notes-changed>`,
/// `<recently-edited>`, `<prompt-layer-update>`, relay and hand-back
/// notes), the compact reminder, and passages he pasted or quoted
/// (`<pasted_content>`, “curly-quoted” text, long "straight-quoted" text).
fn typed_part(text: &str) -> String {
    static BLOCKS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let blocks = BLOCKS.get_or_init(|| {
        regex::Regex::new(concat!(
            r"(?s)<(task-notification|system-reminder|prompt-layer-update|tools-used-before-summary|recently-edited|pasted_content|pasted-content|nightloom-[a-z-]+|engine-note|relay-note|hand-?off[a-z-]*)\b[^>]*>.*?</(?:task-notification|system-reminder|prompt-layer-update|tools-used-before-summary|recently-edited|pasted_content|pasted-content|nightloom-[a-z-]+|engine-note|relay-note|hand-?off[a-z-]*)>",
            r"|(?s)“[^”]*”",
        ))
        .expect("the carried-block pattern compiles")
    });
    let his = crate::compact_ledger::uncarried(text);
    without_long_quotes(&blocks.replace_all(&his, " "))
}

/// Long "straight-quoted" text (59 characters or more, not opening on a
/// line break) is a passage he quoted, not his ask. Quotes pair in order —
/// first with second, third with fourth — so the text *between* two short
/// quotes (`use "opus" here and stop at 50% … for "x"`) is never taken for
/// a quotation (full review 2026-12-16, S5). An unpaired last quote stays.
fn without_long_quotes(text: &str) -> String {
    // A `"` right after a digit (`27"`, an inch mark) never opens a quote, so
    // a stray one cannot shift the pairing; it may still close one.
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut open: Option<usize> = None;
    for (i, _) in text.match_indices('"') {
        match open {
            Some(o) => {
                pairs.push((o, i));
                open = None;
            }
            None if text[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_digit()) => {}
            None => open = Some(i),
        }
    }
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (open, close) in pairs {
        let inner = &text[open + 1..close];
        if !inner.starts_with('\n') && inner.chars().count() >= 59 {
            out.push_str(&text[from..open]);
            out.push(' ');
            from = close + 1;
        }
    }
    out.push_str(&text[from..]);
    out
}

/// The sentence around `[start, end)`: from the last stop before it to the
/// first after it (`.` only before a space or the end, so "approx." and
/// "1.5" do not split one).
fn sentence_of(text: &str, start: usize, end: usize) -> (usize, usize) {
    let is_stop = |i: usize, ch: char| match ch {
        '!' | '?' | ';' | '\n' => true,
        '.' => text[i + 1..].chars().next().is_none_or(char::is_whitespace),
        _ => false,
    };
    let from = text[..start]
        .char_indices()
        .rev()
        .find(|&(i, ch)| is_stop(i, ch))
        .map_or(0, |(i, ch)| i + ch.len_utf8());
    let to = text[end..]
        .char_indices()
        .find(|&(i, ch)| is_stop(end + i, ch))
        .map_or(text.len(), |(i, _)| end + i);
    (from, to)
}

/// Whether a sentence speaks of the plan's usage or of stopping work: the
/// cue a loose lead-in or a bare figure needs.
fn has_cue(sentence: &str) -> bool {
    static CUE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    CUE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)\b(?:usage|used|limit|limits|5\s*-?\s*h(?:(?:ou)?rs?)?|five[- ]hours?|weekly|week|window|plan|quota|budget|tokens?|stop|stopping|wrap|wrapping|pause|halt|quit|cut (?:it |them )?off|call\b.{0,30}\bback|save|cap|subagents?|helpers?|agents?)\b",
        )
        .expect("the cue pattern compiles")
    })
    .is_match(sentence)
}

/// The percent one match of the pattern states, when it is a cap on the
/// plan's usage; `None` when it is a percent of something else.
fn stated_here(own: &str, c: &regex::Captures) -> Option<u8> {
    let whole = c.get(0)?;
    let n: u8 = c
        .name("n")?
        .as_str()
        .parse()
        .ok()
        .filter(|p| (1..=100).contains(p))?;
    let bare = c.name("unit").is_none();
    let loose = c.name("loose").is_some();
    let (from, to) = sentence_of(own, whole.start(), whole.end());
    let sentence = &own[from..to];
    if (bare || loose) && !has_cue(sentence) {
        return None;
    }
    let after = &own[whole.end()..];
    if bare {
        // A bare figure: from 10 up, and nothing after it that makes it a
        // count or a clock ("stop at 3 files", "until 10:30", "at 5 pm").
        // From 25 up: below that a bare figure is as likely an hour.
        let clock =
            after.starts_with([':', '.']) && after[1..].starts_with(|c: char| c.is_ascii_digit());
        if n < 25 || clock {
            return None;
        }
        let first = after
            .trim_start()
            .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-' && ch != '\'')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        const MAY_FOLLOW: &[&str] = &[
            "", "of", "on", "in", "for", "then", "and", "or", "so", "but", "if", "when", "before",
            "please", "pls", "plz", "ok", "okay", "i", "you", "we", "weekly", "week", "5h",
            "5-hour", "5-hr", "5", "five", "usage", "used", "at", "is", "it", "that", "though",
            "tho", "max", "lol", "bro", "ish", "call", "stop", "wrap", "save", "pause", "tell",
            "have", "send", "start", "just", "let",
        ];
        if !MAY_FOLLOW.contains(&first.as_str()) {
            return None;
        }
    }
    if !firm_names_usage(c, sentence) {
        return None;
    }
    about_usage(after, loose).then_some(n)
}

/// Item 1301: a generic lead-in ("up to", "at most", "within", "no more
/// than", "until", "max", "finish in") is a cap on the plan only when its
/// sentence is about usage or the budget (a window word, or using, spending,
/// stopping, wrapping or finishing) — "at most 10% false alarms" is not. The
/// lead-ins that already speak of stopping or of usage need nothing more.
fn firm_names_usage(c: &regex::Captures, sentence: &str) -> bool {
    let Some(firm) = c.name("firm").map(|m| m.as_str().to_ascii_lowercase()) else {
        return true;
    };
    const GENERIC: &[&str] = &[
        "up to",
        "within",
        "finish in",
        "no more than",
        "at most",
        "until",
        "till",
        "max",
        "maximum",
        "maximum of",
        "max of",
    ];
    if !GENERIC.contains(&firm.as_str()) {
        return true;
    }
    static CUE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    CUE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)\b(?:5\s*-?\s*h(?:(?:ou)?rs?)?|five[- ]hours?|weekly|week|usage|limits?|budget|plan|quota|window|use|using|spend|burn|stop|wrap|pause|halt|quit|finish|done|urgent|it all|working|subagents?|helpers?)\b",
        )
        .expect("the usage cue compiles")
    })
    .is_match(sentence)
}

/// A percent of something other than the plan's usage is not a cap
/// ("within 2% of the baseline", "up to 30% faster", "at most 5% error";
/// review 2026-11-10): "of …" must name the usage, and a measure word
/// right after the figure rules it out. After a loose lead-in (`strict`)
/// "of the window" is not enough — "under 40% of the window" is as likely
/// a pane's size.
fn about_usage(after: &str, strict: bool) -> bool {
    let after = after.trim_start().to_ascii_lowercase();
    let first = after
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-')
        .find(|w| !w.is_empty())
        .unwrap_or("");
    const MEASURES: &[&str] = &[
        "faster",
        "slower",
        "more",
        "less",
        "fewer",
        "off",
        "error",
        "errors",
        "accuracy",
        "better",
        "worse",
        "bigger",
        "smaller",
        "larger",
        "longer",
        "shorter",
        "cheaper",
        "zoom",
        "opacity",
        "width",
        "height",
        "coverage",
        "loss",
        "increase",
        "decrease",
        "growth",
        "margin",
        "discount",
        "chance",
        "probability",
    ];
    if MEASURES.contains(&first) {
        return false;
    }
    if first != "of" {
        return true;
    }
    // The words "of" governs: up to the clause's end, a few words long.
    let rest: String = after
        .chars()
        .take_while(|ch| !matches!(ch, '.' | ';' | ',' | '!' | '?' | '\n' | '%'))
        .take(32)
        .collect();
    [
        "5h",
        "5-h",
        "5 h",
        "five",
        "hour",
        "limit",
        "usage",
        "window",
        "plan",
        "budget",
        "quota",
        "token",
        "week",
        "my max",
        "the max",
        "max plan",
        "allowance",
        "session",
    ]
    .iter()
    .filter(|w| !(strict && matches!(**w, "window" | "session")))
    .any(|w| rest.contains(w))
}

/// The window a cap at `[start, end)` is a percent of (937): the window
/// word nearest it in its sentence; with none there, the week when another
/// sentence states a weekly figure; else the 5-hour window (his default).
fn window_of(own: &str, start: usize, end: usize) -> CapWindow {
    static WEEK: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static FIVE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static FIGURE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let week = WEEK.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(?:weekly|weeks?|wk|7[- ]?days?|seven[- ]days?|7d)\b")
            .expect("the week pattern compiles")
    });
    let five = FIVE.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(?:5\s*-?\s*h(?:(?:ou)?rs?)?|five[- ]hours?|session)\b")
            .expect("the five-hour pattern compiles")
    });
    let figure = FIGURE.get_or_init(|| {
        regex::Regex::new(r"\d{1,3}\s*(?:%|percent)").expect("the figure pattern compiles")
    });
    let (from, to) = sentence_of(own, start, end);
    let sentence = &own[from..to];
    let distance = |m: regex::Match| {
        let (s, e) = (from + m.start(), from + m.end());
        if e <= start {
            start - e
        } else {
            s.saturating_sub(end)
        }
    };
    let near_week = week.find_iter(sentence).map(distance).min();
    let near_five = five.find_iter(sentence).map(distance).min();
    match (near_week, near_five) {
        (Some(w), Some(f)) if w < f => return CapWindow::Weekly,
        (Some(_), None) => return CapWindow::Weekly,
        (_, Some(_)) => return CapWindow::FiveHour,
        (None, None) => {}
    }
    // No window in its own sentence: another sentence's weekly figure.
    let mut at = 0;
    while at < own.len() {
        let (f, t) = sentence_of(own, at, at);
        let s = &own[f..t];
        if (f, t) != (from, to) && week.is_match(s) && figure.is_match(s) && !five.is_match(s) {
            return CapWindow::Weekly;
        }
        at = t + 1;
    }
    CapWindow::FiveHour
}

/// At a turn's start: the cap his message states, into the fresh ledger
/// with source `message`, in the window his words name (937, 935).
/// Nothing when the message states none.
pub fn declare_from_message(dir: &Path, text: &str, now_ms: i64) {
    if dir.as_os_str().is_empty() {
        return;
    }
    let Some(cap) = cap_from_message(text) else {
        return;
    };
    // A weekly cap is held as one (935), never as a 5-hour cap of the
    // same figure.
    let limits = brief::read_limits(dir);
    brief::with_ledger(dir, |b| {
        if b.cap.is_none() {
            set_stated(b, cap, "message", "stated in the message", now_ms, &limits);
        }
    });
}

// ---- the MCP tool ------------------------------------------------------------

/// `set_budget`, served to a chat whose turn has a ledger (`--budget-dir`).
pub struct SetBudget {
    dir: PathBuf,
}

impl SetBudget {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }
}

#[async_trait::async_trait]
impl Tool for SetBudget {
    fn effect(&self) -> Effect {
        Effect::Session
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: TOOL_NAME.into(),
            description: "Declare the usage cap this message works under, as a percent of the \
                 plan's 5-hour window (the default) or of the week (window weekly, only when \
                 the user's cap names the week: \"98% weekly\"), and how to work under it. Call it when the user's \
                 message states a cap (\"use up to 50%\") or the task is big enough to need \
                 one, before launching helpers. Mode work_to_cap_then_continue (the default \
                 for any cap the user states): do the whole job; near the cap Nightloom wakes \
                 you, you have helpers save state, and the work continues after the reset. \
                 Mode finish_within (only when the user says within, urgent, or just get it \
                 working): trim the work to fit. Nightloom holds the cap, shows it above the \
                 message box for the user to correct, and wakes you near it. Call again to \
                 change it. The main chat only, never a subagent."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "cap_percent": {
                        "type": "number",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "The cap, as a percent of the window named by `window`: the plan's 5-hour usage window by default (the figure the usage line calls 5-hour), or the week (the usage line's week figure)."
                    },
                    "window": {
                        "type": "string",
                        "enum": ["five_hour", "weekly"],
                        "description": "Which window cap_percent is of. five_hour unless the user said the week."
                    },
                    "mode": {
                        "type": "string",
                        "enum": ["finish_within", "work_to_cap_then_continue"]
                    },
                    "reason": {
                        "type": "string",
                        "description": "One line: the user's words that state the cap, or why the task needs one."
                    }
                },
                "required": ["cap_percent", "mode", "reason"]
            }),
        }
    }

    async fn call(&self, input: Value, _cancel: &CancellationToken) -> Result<String, String> {
        let percent = input
            .get("cap_percent")
            .and_then(Value::as_f64)
            .filter(|p| (1.0..=100.0).contains(p))
            .ok_or_else(|| "cap_percent must be a number from 1 to 100".to_string())?
            .round() as u8;
        let mode = input
            .get("mode")
            .and_then(Value::as_str)
            .and_then(BudgetMode::parse)
            .ok_or_else(|| {
                "mode must be \"finish_within\" or \"work_to_cap_then_continue\"".to_string()
            })?;
        let window = match input.get("window").and_then(Value::as_str) {
            None => CapWindow::FiveHour,
            Some(w) => CapWindow::parse(w)
                .ok_or_else(|| "window must be \"five_hour\" or \"weekly\"".to_string())?,
        };
        let reason = input.get("reason").and_then(Value::as_str).unwrap_or("");
        let now_ms = chrono::Utc::now().timestamp_millis();
        let cap = StatedCap {
            percent,
            mode,
            window,
        };
        declare_stated(&self.dir, cap, reason, now_ms)
    }
}

/// `mcp_config` with Nightloom's own server told the chat's directory:
/// `--budget-dir <dir>` replacing whatever it named before, so its
/// `set_budget` writes this chat's ledger and no other. `None` when the
/// config has no such server or is not an MCP config.
pub fn with_budget_dir(mcp_config: &str, dir: &Path) -> Option<String> {
    let mut cfg: Value = serde_json::from_str(mcp_config).ok()?;
    let server = cfg
        .get_mut("mcpServers")?
        .get_mut(crate::mcp_server::SERVER_NAME)?;
    let args = server.get_mut("args").and_then(Value::as_array_mut)?;
    // Never a dream's server or the note editor's: neither has a turn's ledger.
    if !args.iter().any(|a| a == "--mcp-serve")
        || args.iter().any(|a| a == "--dream" || a == "--rename-note")
    {
        return None;
    }
    let mut kept = Vec::with_capacity(args.len() + 2);
    let mut it = args.drain(..);
    while let Some(a) = it.next() {
        if a == "--budget-dir" {
            it.next();
            continue;
        }
        kept.push(a);
    }
    drop(it);
    kept.push(Value::String("--budget-dir".into()));
    kept.push(Value::String(dir.to_string_lossy().into_owned()));
    *args = kept;
    Some(cfg.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::ask::HookReply;
    use crate::agent::brief::{
        self, SubagentLimits, TurnPhase, begin_turn, read_turn_budget, write_usage,
    };

    fn no_idle() -> Option<i64> {
        None
    }

    /// The hook's decision against a Mac nobody is at and no activity
    /// record, so a call past the line is refused rather than held for his
    /// answer, and nothing of this machine's is read or written.
    fn decide_with(dir: &Path, call: &str, gauge: Option<WindowReading>) -> HookReply {
        let senses = brief::Senses {
            idle_ms: &no_idle,
            activity: None,
        };
        brief::decide_holding(dir, call, gauge, None, 50, 10, &senses)
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nightloom-538-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A reading "now", from the chat's own wire file, so `decide_with`
    /// judges by it whatever this machine's gauge says.
    fn at(dir: &Path, pct: u8) -> Option<WindowReading> {
        let now = chrono::Utc::now().timestamp_millis();
        write_usage(dir, pct, None, now);
        Some(WindowReading {
            five_hour_pct: pct,
            resets_at: None,
            sampled_at_ms: now,
        })
    }

    fn reading(pct: u8, at_ms: i64) -> Option<WindowReading> {
        Some(WindowReading {
            five_hour_pct: pct,
            resets_at: None,
            sampled_at_ms: at_ms,
        })
    }

    /// Every limit off, as he runs (537): only a declared cap binds.
    fn limits_off() -> SubagentLimits {
        let mut l = SubagentLimits::default();
        l.off.per_turn = true;
        l.off.per_day = true;
        l.off.slow = true;
        l.off.stop_at = true;
        l.off.budget_pct = true;
        l
    }

    fn start(dir: &Path, pct: u8) {
        let l = limits_off();
        brief::write_limits(dir, &l).unwrap();
        at(dir, pct);
        begin_turn(dir, &l, TurnPhase::Turn);
        // Pin the start whatever this machine's gauge had on hand.
        brief::with_ledger(dir, |b| {
            b.start_pct = Some(pct);
            b.latest_pct = Some(pct);
        });
    }

    fn ledger(start: u8, cap: Option<(u8, BudgetMode)>) -> TurnBudget {
        let mut b = TurnBudget {
            stop_at: brief::NEVER_PCT,
            start_pct: Some(start),
            latest_pct: Some(start),
            ..Default::default()
        };
        if let Some((p, m)) = cap {
            set_cap(&mut b, p, m, "model", "test", 1);
        }
        b
    }

    const B: BudgetMode = BudgetMode::WorkToCapThenContinue;
    const A: BudgetMode = BudgetMode::FinishWithin;

    /// Task 1: the tool writes the cap and mode into the turn's ledger
    /// (`stop_at` with it), returns what was set, and can be called again.
    #[tokio::test]
    async fn set_budget_writes_the_ledger_and_can_be_called_again() {
        let dir = temp("tool");
        start(&dir, 26);
        let tool = SetBudget::new(&dir);
        let cancel = CancellationToken::new();
        let said = tool
            .call(
                json!({"cap_percent": 50, "mode": "work_to_cap_then_continue", "reason": "he said up to 50%"}),
                &cancel,
            )
            .await
            .unwrap();
        assert!(
            said.contains("cap 50%") && said.contains("work_to_cap_then_continue"),
            "{said}"
        );
        let b = read_turn_budget(&dir).unwrap();
        let cap = b.cap.clone().unwrap();
        assert_eq!((b.stop_at, cap.percent, cap.mode), (50, 50, B));
        assert_eq!(
            (cap.source.as_str(), cap.reason.as_str()),
            ("model", "he said up to 50%")
        );
        // Again, to change it: the ledger follows.
        let said = tool
            .call(
                json!({"cap_percent": 40.0, "mode": "finish_within", "reason": "urgent"}),
                &cancel,
            )
            .await
            .unwrap();
        assert!(
            said.contains("cap 40%") && said.contains("finish_within"),
            "{said}"
        );
        let b = read_turn_budget(&dir).unwrap();
        assert_eq!((b.stop_at, b.cap.unwrap().mode), (40, A));
        // Bad input is an error the model reads, and changes nothing.
        for bad in [
            json!({"cap_percent": 0, "mode": "finish_within", "reason": ""}),
            json!({"cap_percent": 50, "mode": "sometimes", "reason": ""}),
            json!({"mode": "finish_within"}),
        ] {
            assert!(tool.call(bad, &cancel).await.is_err());
        }
        assert_eq!(read_turn_budget(&dir).unwrap().stop_at, 40);
        // No ledger at all: an error, not a silent success.
        let none = temp("tool-none");
        assert!(
            SetBudget::new(&none)
                .call(
                    json!({"cap_percent": 50, "mode": "finish_within", "reason": ""}),
                    &cancel
                )
                .await
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&none);
    }

    /// The server serves the tool only when it was told the chat's
    /// directory, and the config is rewritten to name it — once, however
    /// many chats the connection has pointed at.
    #[test]
    fn the_servers_arguments_name_the_chats_directory() {
        let cfg = json!({"mcpServers": {
            "nightloom": {"command": "/x", "args": ["--mcp-serve", "--root", "/w"]},
            "playwright": {"command": "/p", "args": []},
        }})
        .to_string();
        let once = with_budget_dir(&cfg, Path::new("/ask/c1")).unwrap();
        let twice = with_budget_dir(&once, Path::new("/ask/c2")).unwrap();
        let v: Value = serde_json::from_str(&twice).unwrap();
        assert_eq!(
            v["mcpServers"]["nightloom"]["args"],
            json!(["--mcp-serve", "--root", "/w", "--budget-dir", "/ask/c2"])
        );
        assert_eq!(v["mcpServers"]["playwright"]["args"], json!([]));
        let parsed =
            crate::mcp_server::parse_args(&["--budget-dir".to_string(), "/ask/c2".to_string()])
                .unwrap();
        assert_eq!(parsed.budget_dir.as_deref(), Some(Path::new("/ask/c2")));
        // A dream's server has no turn's ledger: left alone.
        let dream =
            json!({"mcpServers": {"nightloom": {"args": ["--mcp-serve", "--dream", "{}"]}}})
                .to_string();
        assert!(with_budget_dir(&dream, Path::new("/ask/c1")).is_none());
    }

    /// Item 1301: only his typed words can state a cap — not the carried
    /// compaction ledger (which quoted "at most 10% false alarms"), not
    /// Nightloom's wire blocks after his message, not what he pasted.
    #[test]
    fn a_carried_block_never_sets_a_cap() {
        use crate::compact_ledger::{HIS_HEAD, RULE_HEADER};
        let ledger = format!(
            "{RULE_HEADER}## 3. Topics\n- Threshold-freeze rule: at most 10% false alarms on \"n\" rows, then maximize catches.\n- stop at 50% of the week\n{HIS_HEAD}- ok\n\n---\n\n"
        );
        let his = "Okay, labeling is done. Go through what changed since we last talked.";
        let blocks = "\n\n<nightloom-aside-changes>\n- aside \"q\": `plan.md` (+1 −1)\n  + use up to 60% of the 5h\n</nightloom-aside-changes>\n\n<nightloom-notes-changed>\nstop at 70% weekly\n</nightloom-notes-changed>\n\n<recently-edited>x: up to 80% of the week</recently-edited>";
        assert!(cap_from_message(&format!("{ledger}{his}{blocks}")).is_none());
        assert!(cap_from_message(&format!("{his}{blocks}")).is_none());
        // His own words after the same carried text still count.
        let c = cap_from_message(&format!("{ledger}stop at 85% of the week{blocks}")).unwrap();
        assert_eq!((c.percent, c.window), (85, CapWindow::Weekly));
        // Pasted and quoted passages are not his ask.
        assert!(cap_from_message("he wrote “use up to 60% of the 5h” and I disagree").is_none());
        assert!(
            cap_from_message("<pasted_content>stop at 60% of the week</pasted_content> thoughts?")
                .is_none()
        );
        // A long straight-quoted passage is still not his ask…
        assert!(cap_from_message(
            "he wrote \"please stop at 60% of the week and then write the notes up for me\" — thoughts?"
        )
        .is_none());
        // …but his cap between two short quotes is never taken for one
        // (full review 2026-12-16, S5).
        let c = cap_from_message(
            "use \"opus\" here and stop at 50% of the week, then wrap up and leave notes for \"x\"",
        )
        .unwrap();
        assert_eq!((c.percent, c.window), (50, CapWindow::Weekly));
        // A stray inch mark (27") must not shift the pairing and drop his cap.
        let c = cap_from_message(
            "my 27\" monitor is fine; stop at 50% of the week and then wrap up with notes for \"x\"",
        )
        .unwrap();
        assert_eq!((c.percent, c.window), (50, CapWindow::Weekly));
    }

    /// Task 2: the pattern in his message is only a backstop — written at
    /// the turn's start, replaced by the model's call; and his correction
    /// in the window holds against the model's later calls.
    #[test]
    fn the_message_pattern_is_a_backstop_the_models_call_replaces() {
        for (text, want) in [
            (
                "use up to 50% of the 5h limit and mainly spin up subagents",
                Some((50, B)),
            ),
            ("stop at 60% please", Some((60, B))),
            ("do it all, no more than 70 percent", Some((70, B))),
            ("get this done within 40%", Some((40, A))),
            ("finish in 30% — it's a small thing", Some((30, A))),
            ("urgent: up to 45%, just get it working", Some((45, A))),
            ("make the build 50% faster", None),
            ("```\nuse up to 50%\n```\nwhat does this mean?", None),
            ("> use up to 50%\nthat was yesterday's ask", None),
            ("up to 250% zoom", None),
            // Review 2026-11-10: a percent of something else is no cap.
            ("keep the error within 2% of the baseline", None),
            ("it should load up to 30% faster", None),
            ("at most 5% error on the eval", None),
            ("up to 30% of the users see it", None),
            (
                "up to 30% of the users; use up to 60% of the window",
                Some((60, B)),
            ),
            ("you can use up to 40% of my 5-hour limit", Some((40, B))),
            // Item 1301: his exact sentence in a carried ledger, and a
            // generic lead-in with no word about usage or the budget.
            (
                "- Threshold-freeze rule: at most 10% false alarms on \"n\" rows, then maximize catches.",
                None,
            ),
            ("at most 10% false alarms", None),
            ("keep it within 5% noise", None),
        ] {
            assert_eq!(
                cap_from_message(text).map(|c| (c.percent, c.mode)),
                want,
                "{text}"
            );
        }
        let dir = temp("backstop");
        start(&dir, 26);
        declare_from_message(&dir, "use up to 50% of the 5h limit", 5);
        let b = read_turn_budget(&dir).unwrap();
        assert_eq!(
            b.cap.as_ref().map(|c| (c.percent, c.source.as_str())),
            Some((50, "message"))
        );
        assert_eq!(b.stop_at, 50);
        // The model's own call replaces it.
        declare(&dir, 55, A, "he said within", 6).unwrap();
        let b = read_turn_budget(&dir).unwrap();
        assert_eq!(
            b.cap
                .as_ref()
                .map(|c| (c.percent, c.mode, c.source.as_str())),
            Some((55, A, "model"))
        );
        // A message with no cap leaves a ledger with none.
        start(&dir, 26);
        declare_from_message(&dir, "fix the tab-drag bug", 7);
        let b = read_turn_budget(&dir).unwrap();
        assert!(b.cap.is_none());
        assert_eq!(b.stop_at, brief::NEVER_PCT);
        // His correction (the chip): the mode flips, and the model's later
        // call changes nothing; no cap at all puts the chat's own line back.
        declare(&dir, 50, B, "x", 8).unwrap();
        let b = correct(&dir, None, Some(A), 9).unwrap();
        assert_eq!(
            b.cap
                .as_ref()
                .map(|c| (c.percent, c.mode, c.source.as_str())),
            Some((50, A, "user"))
        );
        let said = declare(&dir, 90, B, "more", 10).unwrap();
        assert!(said.contains("Kept as Swaraag set it"), "{said}");
        assert_eq!(read_turn_budget(&dir).unwrap().stop_at, 50);
        let b = correct(&dir, Some(65), None, 11).unwrap();
        assert_eq!((b.stop_at, b.cap.as_ref().unwrap().mode), (65, A));
        let b = correct(&dir, None, None, 12).unwrap();
        assert!(b.cap.is_none() && b.cap_locked);
        assert_eq!(b.stop_at, brief::NEVER_PCT);
        assert!(
            correct(&dir, None, Some(A), 13).is_err(),
            "a mode with no cap"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Task 3: each threshold wakes once. Cap 50 in mode B from 26%: the
    /// 10-point pace mark, then cap − 5, then the cap; the same reading
    /// again brings nothing; a new cap arms its thresholds afresh.
    #[test]
    fn a_wake_fires_once_per_threshold() {
        let mut b = ledger(26, Some((50, B)));
        let kinds = |b: &mut TurnBudget, pct: u8| -> Vec<WakeKind> {
            due_wakes(b, reading(pct, 1), 1)
                .into_iter()
                .map(|w| w.kind)
                .collect()
        };
        assert!(kinds(&mut b, 30).is_empty());
        assert_eq!(kinds(&mut b, 36), [WakeKind::Pace]);
        assert!(kinds(&mut b, 37).is_empty(), "the same pace mark");
        assert!(kinds(&mut b, 44).is_empty());
        assert_eq!(kinds(&mut b, 45), [WakeKind::Near]);
        assert!(kinds(&mut b, 46).is_empty());
        assert!(kinds(&mut b, 49).is_empty());
        assert_eq!(kinds(&mut b, 50), [WakeKind::AtCap]);
        assert!(kinds(&mut b, 55).is_empty());
        // A reading that jumps straight past the cap wakes for the cap alone.
        let mut b = ledger(26, Some((50, B)));
        assert_eq!(kinds(&mut b, 52), [WakeKind::AtCap]);
        assert!(
            kinds(&mut b, 47).is_empty(),
            "the lower thresholds went with it"
        );
        // Raised, the cap's thresholds are armed again.
        set_cap(&mut b, 70, B, "model", "more", 2);
        assert_eq!(
            kinds(&mut b, 60),
            [WakeKind::Pace],
            "one wake for the marks passed"
        );
        assert!(kinds(&mut b, 61).is_empty());
        assert_eq!(kinds(&mut b, 66), [WakeKind::Near]);
        // Mode A has no pace wakes; no cap has only the 96% one, once.
        let mut a = ledger(26, Some((50, A)));
        assert!(kinds(&mut a, 40).is_empty());
        assert_eq!(kinds(&mut a, 45), [WakeKind::Near]);
        let mut none = ledger(26, None);
        assert!(kinds(&mut none, 95).is_empty());
        assert_eq!(kinds(&mut none, 96), [WakeKind::Hard]);
        assert!(kinds(&mut none, 99).is_empty());
        assert!(
            due_wakes(&mut none, None, 1).is_empty(),
            "no reading, no wake"
        );
    }

    /// The reservation (537's fix 1), replaying that night's turn: seven
    /// Fable launches at once from 26% under a 50% cap. Mode A lets three
    /// through; mode B refuses none and wakes the main agent at the fourth,
    /// when the helpers' expected cost reaches the cap's margin.
    #[test]
    fn the_reservation_refuses_in_mode_a_and_only_wakes_in_mode_b() {
        let fable = points_for(Some("fable"));
        assert_eq!(
            (fable, points_for(Some("opus")), points_for(None)),
            (6, 3, 3)
        );
        let mut a = ledger(26, Some((50, A)));
        let let_through = (0..7)
            .filter(|_| claim_reservation(&mut a, reading(26, 1), fable).is_ok())
            .count();
        assert_eq!(let_through, 3);
        let no = claim_reservation(&mut a, reading(26, 1), fable).unwrap_err();
        assert!(
            no.contains("cap of 50%") && no.contains("Launch fewer"),
            "{no}"
        );
        // As the reading catches up, the hold is released: at 44% the three
        // helpers' 18 points are spent, and nothing is held.
        assert_eq!(
            (
                outstanding(&a, 26),
                outstanding(&a, 35),
                outstanding(&a, 44)
            ),
            (18, 9, 0)
        );
        let mut b = ledger(26, Some((50, B)));
        let mut woke = Vec::new();
        for n in 1..=7 {
            assert!(
                claim_reservation(&mut b, reading(26, 1), fable).is_ok(),
                "launch {n}"
            );
            for w in due_wakes(&mut b, reading(26, 1), 1) {
                woke.push((n, w.kind, w.reserved));
            }
        }
        assert_eq!(woke, [(4, WakeKind::Reserved, 24)]);
        // With no cap nothing is refused and nothing wakes.
        let mut none = ledger(26, None);
        for _ in 0..7 {
            assert!(claim_reservation(&mut none, reading(26, 1), fable).is_ok());
        }
        assert!(due_wakes(&mut none, reading(26, 1), 1).is_empty());
        // A launch refused further on gives its hold back.
        release_reservation(&mut none, fable);
        assert_eq!(none.reserved.len(), 6);
    }

    /// The wake's words: Nightloom's, saying so; the helpers by id; the
    /// wrap-up to pass on; and in mode B the continue-later line.
    #[test]
    fn the_wake_line_names_the_helpers_and_what_to_send_them() {
        let mut b = ledger(26, Some((50, B)));
        let wakes = due_wakes(&mut b, reading(46, 1), 1);
        let helpers = vec![("a8bb".to_string(), "survey the hook".to_string())];
        let text = wake_text(&wakes, Some(&helpers)).unwrap();
        assert!(
            text.starts_with("[Nightloom, not from Swaraag: usage is at 46%"),
            "{text}"
        );
        for part in [
            "cap is 50%",
            "`a8bb` (\"survey the hook\")",
            "SendMessage",
            WRAP_UP_HELPER,
            "<continue-later at=\"reset\">",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        let mut a = ledger(26, Some((50, A)));
        let text = wake_text(&due_wakes(&mut a, reading(46, 1), 1), None).unwrap();
        assert!(
            text.contains(FINISH_NOW_HELPER) && !text.contains("continue-later"),
            "{text}"
        );
        assert!(wake_text(&[], None).is_none());
    }

    /// Item 693: the mode-B wake says to take up only what is left and to
    /// continue a warm helper rather than re-launch it.
    #[test]
    fn the_wake_says_continue_warm_helpers_and_relaunch_only_what_is_left() {
        let mut b = ledger(26, Some((50, B)));
        let text = wake_text(&due_wakes(&mut b, reading(46, 1), 1), None).unwrap();
        assert!(text.contains(RESUME_RULE), "{text}");
        assert!(!text.contains("re-launch what is unfinished"), "{text}");
        assert_eq!(
            with_earlier(Some("w".into()), Some("e".into())).as_deref(),
            Some("w\ne")
        );
        assert_eq!(with_earlier(Some("w".into()), None).as_deref(), Some("w"));
        assert_eq!(with_earlier(None, Some("e".into())), None);
    }

    /// Item 693: his raise on the chip after a wrap-up was asked for wakes
    /// the main agent to go on; a raise before one, a lowering, or the
    /// model's own call does not.
    #[test]
    fn his_raise_after_a_wrap_up_wakes_the_main_agent_to_go_on() {
        let mut b = ledger(26, Some((50, B)));
        due_wakes(&mut b, reading(46, 1), 1);
        b.latest_pct = Some(47);
        set_cap(&mut b, 75, B, "user", "", 2);
        let raised: Vec<_> = b
            .wakes_pending
            .iter()
            .filter(|w| w.kind == WakeKind::Raised)
            .collect();
        assert_eq!(raised.len(), 1);
        assert_eq!(
            (raised[0].from, raised[0].cap, raised[0].pct),
            (Some(50), Some(75), 47)
        );
        let text = wake_text(&b.wakes_pending, None).unwrap();
        assert!(
            text.contains("raised this message's cap from 50% to 75%"),
            "{text}"
        );
        assert!(
            text.contains("Stop wrapping up") && text.contains(RESUME_RULE),
            "{text}"
        );
        // Outranks a wrap-up still waiting beside it.
        let mut both = b.wakes_pending.clone();
        both.push(Wake {
            kind: WakeKind::AtCap,
            pct: 50,
            cap: Some(50),
            mode: Some(B),
            reserved: 0,
            spent: 0,
            from: None,
            at_ms: 3,
            window: CapWindow::FiveHour,
        });
        assert!(wake_text(&both, None).unwrap().contains("Stop wrapping up"));

        // No wrap-up asked for yet: nothing to undo.
        let mut early = ledger(26, Some((50, B)));
        set_cap(&mut early, 75, B, "user", "", 2);
        assert!(
            early
                .wakes_pending
                .iter()
                .all(|w| w.kind != WakeKind::Raised)
        );
        // A lowering, or the model's own call, is no raise of his.
        for (pct, source) in [(40, "user"), (75, "model")] {
            let mut c = ledger(26, Some((50, B)));
            due_wakes(&mut c, reading(46, 1), 1);
            set_cap(&mut c, pct, B, source, "", 2);
            assert!(
                c.wakes_pending.iter().all(|w| w.kind != WakeKind::Raised),
                "{pct} {source}"
            );
        }
    }

    const HELPER_READ: &str =
        r#"{"tool_name":"Read","tool_input":{"file_path":"/x"},"agent_id":"h1","tool_use_id":"t"}"#;
    const MAIN_READ: &str =
        r#"{"tool_name":"Read","tool_input":{"file_path":"/x"},"tool_use_id":"m"}"#;

    /// Whether text the hook hands a helper carries a usage figure.
    fn has_figure(text: &str) -> bool {
        let lower = text.to_ascii_lowercase();
        text.contains('%')
            || [
                "5-hour",
                "five-hour",
                "window",
                "budget",
                "week",
                "cap ",
                "points",
            ]
            .iter()
            .any(|w| lower.contains(w))
    }

    /// Task 3, mode B: nothing the hook hands a helper carries a usage
    /// figure — not on an ordinary call, not near the cap, not at it, not
    /// in the refusal after its grace, not on its own launch — while the
    /// main thread's line names the cap. In mode A the helper sees the line.
    #[test]
    fn a_mode_b_helpers_hook_output_has_no_usage_figure() {
        let dir = temp("hide");
        brief::write(&dir, "<nightloom-subagent-brief>\nlead\n\n<pacing>\nEach message has a usage budget.\n</pacing>\n</nightloom-subagent-brief>").unwrap();
        start(&dir, 26);
        declare(&dir, 50, B, "up to 50%", 1).unwrap();
        let spawn = r#"{"tool_name":"Agent","tool_input":{"prompt":"Estimated context: 100k\ngo","model":"opus"},"agent_id":"h1","agent_type":"general-purpose","tool_use_id":"s"}"#;
        let mut seen = Vec::new();
        for pct in [26u8, 31, 36, 46, 50, 51] {
            let r = at(&dir, pct);
            for call in [HELPER_READ, spawn] {
                let reply = decide_with(&dir, call, r);
                seen.push(serde_json::to_string(&reply).unwrap());
            }
        }
        // Through the grace and past it.
        let r = at(&dir, 52);
        for _ in 0..(WRAP_CALLS + 2) {
            seen.push(serde_json::to_string(&decide_with(&dir, HELPER_READ, r)).unwrap());
        }
        for out in &seen {
            // The helper's own launch carries the brief and its task; the
            // brief's pacing section is what must be gone.
            assert!(!out.contains("<pacing>"), "{out}");
            let said = out.replace("Estimated context: 100k", "");
            assert!(!has_figure(&said), "{out}");
        }
        assert!(
            seen.iter().any(|o| o.contains("wrapping up")),
            "the wrap-up reached it"
        );
        assert!(
            seen.last().unwrap().contains("deny"),
            "{}",
            seen.last().unwrap()
        );
        // The main thread, on the same ledger, is told the cap.
        let main = decide_with(&dir, MAIN_READ, at(&dir, 40));
        let line = main.additional_context().unwrap_or_default().to_string();
        assert!(
            line.contains("cap 50%") && line.contains("from your set_budget call"),
            "{line}"
        );
        // Mode A: the helper sees the usage line, and its launch its share.
        let dir_a = temp("show");
        brief::write(
            &dir_a,
            "<nightloom-subagent-brief>\nlead\n</nightloom-subagent-brief>",
        )
        .unwrap();
        start(&dir_a, 26);
        declare(&dir_a, 50, A, "within 50%", 1).unwrap();
        let reply = decide_with(&dir_a, HELPER_READ, at(&dir_a, 27));
        assert!(
            reply
                .additional_context()
                .is_some_and(|c| c.contains("5-hour 27%")),
            "{reply:?}"
        );
        let launch = r#"{"tool_name":"Agent","tool_input":{"prompt":"Estimated context: 100k\ngo","model":"opus"},"tool_use_id":"s"}"#;
        let out = serde_json::to_string(&decide_with(&dir_a, launch, at(&dir_a, 27))).unwrap();
        assert!(out.contains("Budget: about 3 points"), "{out}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir_a);
    }

    /// Task 3, pieces 4 and 5: past the cap a helper's calls are allowed
    /// with the wrap-up beside them — WRAP_CALLS of them — and then
    /// refused; a second helper has its own count; the main thread gets
    /// the same grace and then is stopped at the cap as before.
    #[test]
    fn the_wrap_up_allows_then_denies() {
        let dir = temp("grace");
        start(&dir, 26);
        declare(&dir, 50, B, "up to 50%", 1).unwrap();
        let r = at(&dir, 51);
        for n in 0..WRAP_CALLS {
            let reply = decide_with(&dir, HELPER_READ, r);
            assert_ne!(reply.decision(), "deny", "call {n}");
            let note = reply.additional_context().unwrap_or_default();
            assert!(
                note.contains("wrapping up") && note.contains(WRAP_UP_HELPER),
                "call {n}: {note}"
            );
            assert!(
                note.contains(&format!("About {} more", WRAP_CALLS - n)),
                "call {n}: {note}"
            );
        }
        let reply = decide_with(&dir, HELPER_READ, r);
        assert_eq!(reply.decision(), "deny");
        assert_eq!(reply.reason(), Some(helper_wrapped_reason().as_str()));
        // Another helper starts its own count.
        let other = HELPER_READ.replace("h1", "h2");
        assert_ne!(decide_with(&dir, &other, r).decision(), "deny");
        // A helper under the grace starts no helper of its own.
        let spawn = r#"{"tool_name":"Agent","tool_input":{"prompt":"Estimated context: 100k\ngo"},"agent_id":"h2","tool_use_id":"s"}"#;
        assert_eq!(decide_with(&dir, spawn, r).decision(), "deny");
        // The main thread: the same grace, told to save state, then stopped.
        for n in 0..WRAP_CALLS {
            let reply = decide_with(&dir, MAIN_READ, r);
            assert_ne!(reply.decision(), "deny", "main call {n}");
            let note = reply.additional_context().unwrap_or_default();
            assert!(
                note.contains("past this message's cap of 50%") && note.contains("continue-later"),
                "{note}"
            );
        }
        let reply = decide_with(&dir, MAIN_READ, r);
        assert_eq!(reply.decision(), "deny");
        // His Wrap up button: a helper's calls run with it beside them too.
        let dir2 = temp("grace-wrap");
        start(&dir2, 26);
        brief::write_answer(&dir2, "wrap", None, chrono::Utc::now().timestamp_millis()).unwrap();
        let r = at(&dir2, 30);
        for _ in 0..WRAP_CALLS {
            let reply = decide_with(&dir2, HELPER_READ, r);
            assert_ne!(reply.decision(), "deny");
            assert!(
                reply
                    .additional_context()
                    .is_some_and(|c| c.contains("Swaraag pressed Wrap up"))
            );
        }
        assert_eq!(decide_with(&dir2, HELPER_READ, r).decision(), "deny");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    /// Item 958: past a weekly cap a helper gets the same wrap-up grace a
    /// 5-hour cap gives it and is then refused; the main thread gets the
    /// grace in the week's words and is then refused; under the cap, and
    /// with the 5-hour window low, nothing is held back.
    #[test]
    fn a_weekly_cap_gets_the_wrap_up_grace_then_refusals() {
        let week_decide = |dir: &Path, call: &str, gauge, week| {
            let senses = brief::Senses {
                idle_ms: &no_idle,
                activity: None,
            };
            brief::decide_holding(dir, call, gauge, Some(week), 50, 10, &senses)
        };
        let dir = temp("week-grace");
        start(&dir, 20);
        let weekly = StatedCap {
            percent: 98,
            mode: B,
            window: CapWindow::Weekly,
        };
        declare_stated(&dir, weekly, "once weekly hits 98", 1).unwrap();
        let r = at(&dir, 40);
        // Under the weekly cap: helpers and the main thread run plainly.
        assert_ne!(week_decide(&dir, HELPER_READ, r, 97).decision(), "deny");
        let main = week_decide(&dir, MAIN_READ, r, 97);
        assert_ne!(main.decision(), "deny");
        assert!(
            !main
                .additional_context()
                .unwrap_or_default()
                .contains("past this message's cap")
        );
        // At the cap: the helper's grace, with no usage figure, then refused.
        for n in 0..WRAP_CALLS {
            let reply = week_decide(&dir, HELPER_READ, r, 98);
            assert_ne!(reply.decision(), "deny", "call {n}");
            let note = reply.additional_context().unwrap_or_default();
            assert!(
                note.contains("wrapping up") && note.contains(WRAP_UP_HELPER),
                "call {n}: {note}"
            );
        }
        let reply = week_decide(&dir, HELPER_READ, r, 98);
        assert_eq!(reply.decision(), "deny");
        assert_eq!(reply.reason(), Some(helper_wrapped_reason().as_str()));
        // The main thread: the grace in the week's words, then refused.
        for n in 0..WRAP_CALLS {
            let reply = week_decide(&dir, MAIN_READ, r, 98);
            assert_ne!(reply.decision(), "deny", "main call {n}");
            let note = reply.additional_context().unwrap_or_default();
            assert!(
                note.contains("98% of the week, past this message's cap of 98%")
                    && note.contains("<continue-later at=\"weekly\">"),
                "{note}"
            );
        }
        let reply = week_decide(&dir, MAIN_READ, r, 98);
        assert_eq!(reply.decision(), "deny");
        assert!(
            reply
                .reason()
                .is_some_and(|r| r.contains("weekly usage is at 98%")),
            "{:?}",
            reply.reason()
        );
        // A 5-hour cap reads the 5-hour window, never the week.
        let dir2 = temp("week-grace-5h");
        start(&dir2, 20);
        declare(&dir2, 50, B, "up to 50%", 1).unwrap();
        let r2 = at(&dir2, 40);
        assert_ne!(week_decide(&dir2, MAIN_READ, r2, 99).decision(), "deny");
        assert!(
            !week_decide(&dir2, HELPER_READ, r2, 99)
                .additional_context()
                .unwrap_or_default()
                .contains("wrapping up")
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    /// Item 939's test: weekly cap 98, a helper's call reading 98 — that
    /// helper's next [`WRAP_CALLS`] calls carry the wrap-up, then it is
    /// refused; the main thread gets the weekly `AtCap` wake, once (by the
    /// drive loop's look while it sits idle on its helpers).
    #[test]
    fn a_helper_reading_the_weekly_cap_wraps_up_and_wakes_the_main_thread() {
        let senses = brief::Senses {
            idle_ms: &no_idle,
            activity: None,
        };
        let dir = temp("939-week-cap");
        start(&dir, 20);
        let weekly = StatedCap {
            percent: 98,
            mode: B,
            window: CapWindow::Weekly,
        };
        declare_stated(&dir, weekly, "once weekly hits 98", 1).unwrap();
        let r = at(&dir, 40);
        for n in 0..WRAP_CALLS {
            let reply = brief::decide_holding(&dir, HELPER_READ, r, Some(98), 50, 10, &senses);
            assert_ne!(reply.decision(), "deny", "call {n}");
            let note = reply.additional_context().unwrap_or_default();
            assert!(note.contains(WRAP_UP_HELPER), "call {n}: {note}");
            assert!(!note.contains("98%"), "no usage figure to a helper: {note}");
        }
        let reply = brief::decide_holding(&dir, HELPER_READ, r, Some(98), 50, 10, &senses);
        assert_eq!(reply.decision(), "deny");
        assert_eq!(reply.reason(), Some(helper_wrapped_reason().as_str()));
        // The helper's reading left the weekly AtCap wake for the main thread.
        let pending = read_turn_budget(&dir).unwrap().wakes_pending;
        let at_cap = |ws: &[Wake]| {
            ws.iter()
                .filter(|w| w.kind == WakeKind::AtCap)
                .map(|w| (w.pct, w.window))
                .collect::<Vec<_>>()
        };
        assert_eq!(at_cap(&pending), [(98, CapWindow::Weekly)], "{pending:?}");
        let now = chrono::Utc::now().timestamp_millis();
        let took = take_wakes(&dir, now, true, true, Some(98));
        assert_eq!(at_cap(&took), [(98, CapWindow::Weekly)], "{took:?}");
        assert!(wake_text(&took, None).unwrap().contains(r#"at="weekly""#));
        assert!(at_cap(&take_wakes(&dir, now, true, true, Some(98))).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A wake found on a helper's call waits in the ledger; the drive
    /// loop's look takes it when the main thread can be written to, once;
    /// otherwise the main thread's own next call carries it.
    #[test]
    fn a_helpers_wake_waits_for_the_main_thread() {
        let dir = temp("pending");
        start(&dir, 26);
        declare(&dir, 50, B, "up to 50%", 1).unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        // A helper's call at 46%: nothing said to the helper, a wake waiting.
        let reply = decide_with(&dir, HELPER_READ, at(&dir, 46));
        assert!(reply.additional_context().is_none(), "{reply:?}");
        let b = read_turn_budget(&dir).unwrap();
        assert_eq!(
            b.wakes_pending.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [WakeKind::Near]
        );
        // The main thread busy: the look leaves it.
        assert!(take_wakes(&dir, now, true, false, None).is_empty());
        // Idle with helpers: taken, once.
        let took = take_wakes(&dir, now, true, true, None);
        assert_eq!(
            took.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [WakeKind::Near]
        );
        assert!(take_wakes(&dir, now, true, true, None).is_empty());
        // Not written after all: back, and the main thread's next call has it.
        put_back(&dir, took);
        let reply = decide_with(&dir, MAIN_READ, at(&dir, 46));
        let line = reply.additional_context().unwrap_or_default();
        assert!(
            line.starts_with("[Nightloom, not from Swaraag: usage is at 46%"),
            "{line}"
        );
        assert!(read_turn_budget(&dir).unwrap().wakes_pending.is_empty());
        let again = decide_with(&dir, MAIN_READ, at(&dir, 47));
        assert!(
            !again
                .additional_context()
                .unwrap_or_default()
                .contains("Nightloom, not from")
        );
        // No cap, helpers running, 96%: the look's own reading wakes.
        let dir2 = temp("hard");
        start(&dir2, 60);
        brief::with_ledger(&dir2, |b| {
            claim_reservation(b, reading(60, 1), 3).unwrap();
        });
        at(&dir2, 96);
        let now = chrono::Utc::now().timestamp_millis();
        let took = take_wakes(&dir2, now, true, true, None);
        assert_eq!(
            took.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [WakeKind::Hard]
        );
        // …and with none running it is not a wake at all, and the holds go.
        let dir3 = temp("hard-none");
        start(&dir3, 60);
        brief::with_ledger(&dir3, |b| {
            claim_reservation(b, reading(60, 1), 3).unwrap();
        });
        at(&dir3, 96);
        assert!(take_wakes(&dir3, now, false, true, None).is_empty());
        // A hold just taken outlives the look (its helper may not be
        // reported started yet); past the grace it goes.
        assert_eq!(read_turn_budget(&dir3).unwrap().reserved.len(), 1);
        let later = chrono::Utc::now().timestamp_millis() + RESERVE_GRACE_MS + 1;
        assert!(take_wakes(&dir3, later, false, true, None).is_empty());
        assert!(read_turn_budget(&dir3).unwrap().reserved.is_empty());
        for d in [dir, dir2, dir3] {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// Item 938: a main thread idle on its helpers is sent the usage line
    /// when this message's 5-hour spend or the week crosses into a higher
    /// band — one line each, none repeated (by the look or by the main
    /// thread's own next call), none while it is busy or no helper runs.
    #[test]
    fn an_idle_main_thread_gets_the_usage_line_once_per_band() {
        let dir = temp("idle-usage");
        start(&dir, 40);
        // His message's line was shown at 40%, the week at 92%.
        brief::with_ledger(&dir, |b| {
            b.main_who = Some(String::new());
            b.usage_shown.insert(String::new(), 0);
            b.week_shown = Some(brief::week_band(92));
        });
        let now = chrono::Utc::now().timestamp_millis();
        at(&dir, 42);
        assert!(take_usage_line(&dir, now, true, true, Some(92), None).is_none());
        // The 5-hour spend crosses a band: one line, recorded once written.
        at(&dir, 46);
        let u = take_usage_line(&dir, now, true, true, Some(92), None).unwrap();
        assert!(
            u.text
                .starts_with("[Nightloom, not from Swaraag: Usage (<1 min ago): this message 6%")
                && u.text.contains("5-hour 46%")
                && u.text.contains("week 92%"),
            "{}",
            u.text
        );
        assert_eq!((u.pct, u.cap), (Some(46), None));
        assert!(take_usage_line(&dir, now, true, true, Some(92), None).is_some());
        record_idle_usage(&dir, &u);
        assert!(take_usage_line(&dir, now, true, true, Some(92), None).is_none());
        // The week crosses a band (one point wide past 90): busy, or no
        // helper running, nothing; idle with helpers, one line.
        assert!(take_usage_line(&dir, now, true, false, Some(93), None).is_none());
        assert!(take_usage_line(&dir, now, false, true, Some(93), None).is_none());
        let w = take_usage_line(&dir, now, true, true, Some(93), None).unwrap();
        assert!(w.text.contains("week 93%"), "{}", w.text);
        record_idle_usage(&dir, &w);
        assert!(take_usage_line(&dir, now, true, true, Some(93), None).is_none());
        // The main thread's own call shows the next crossing (the week to
        // 94); the look then does not repeat it.
        let senses = brief::Senses {
            idle_ms: &no_idle,
            activity: None,
        };
        let reply = brief::decide_holding(&dir, MAIN_READ, at(&dir, 47), Some(94), 50, 10, &senses);
        let line = reply.additional_context().unwrap_or_default();
        assert!(line.contains("week 94%"), "{line}");
        assert!(take_usage_line(&dir, now, true, true, Some(94), None).is_none());
        // And a band the look showed is not shown again by the main
        // thread's next call.
        at(&dir, 51);
        let u = take_usage_line(&dir, now, true, true, Some(94), None).unwrap();
        record_idle_usage(&dir, &u);
        let reply = brief::decide_holding(&dir, MAIN_READ, at(&dir, 52), Some(94), 50, 10, &senses);
        assert!(
            !reply
                .additional_context()
                .unwrap_or_default()
                .contains("Usage:"),
            "{reply:?}"
        );
        // The bands: 5 points of the week below 90, one point from 90.
        assert_eq!(
            [85, 89, 90, 91, 97, 100].map(brief::week_band),
            [17, 17, 18, 19, 25, 28]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 935: set_budget takes a weekly cap. The ledger holds it (the
    /// 5-hour stop line stays the chat's own), a reading at weekly 97 with
    /// the 5-hour window at 40 fires the weekly near-wake, and the 5-hour
    /// figure alone never judges a weekly cap.
    #[tokio::test]
    async fn set_budget_holds_a_weekly_cap_and_the_week_wakes_near_it() {
        let dir = temp("weekly-cap");
        start(&dir, 40);
        let own_stop = read_turn_budget(&dir).unwrap().stop_at;
        let tool = SetBudget::new(&dir);
        let cancel = CancellationToken::new();
        let said = tool
            .call(
                json!({"cap_percent": 98, "window": "weekly", "mode": "work_to_cap_then_continue", "reason": "if it's getting to like 98%"}),
                &cancel,
            )
            .await
            .unwrap();
        assert!(said.starts_with("Set: cap 98% of the week"), "{said}");
        let b = read_turn_budget(&dir).unwrap();
        let cap = b.cap.clone().unwrap();
        assert_eq!(
            (cap.percent, cap.mode, cap.window, b.stop_at),
            (98, B, CapWindow::Weekly, own_stop)
        );
        // A bad window is refused; none given is the 5-hour window.
        assert!(
            tool.call(
                json!({"cap_percent": 98, "window": "monthly", "mode": "finish_within", "reason": ""}),
                &cancel,
            )
            .await
            .is_err()
        );
        // The 5-hour window near 98 judges nothing for a weekly cap.
        let mut five = b.clone();
        assert!(due_wakes(&mut five, reading(95, 1), 1).is_empty());
        // Weekly 95: under the near line (96), nothing; 97: the near-wake,
        // once, in the week's words.
        let senses = brief::Senses {
            idle_ms: &no_idle,
            activity: None,
        };
        let quiet = brief::decide_holding(&dir, MAIN_READ, at(&dir, 40), Some(95), 50, 10, &senses);
        assert!(
            !quiet
                .additional_context()
                .unwrap_or_default()
                .contains("Nightloom, not from"),
            "{quiet:?}"
        );
        let reply = brief::decide_holding(&dir, MAIN_READ, at(&dir, 40), Some(97), 50, 10, &senses);
        let line = reply.additional_context().unwrap_or_default();
        assert!(
            line.contains("usage is at 97% of the week; this message's cap is 98% of the week")
                && line.contains(r#"at="weekly""#),
            "{line}"
        );
        // The usage line names the weekly cap beside the week's figure.
        assert!(line.contains("week 97% (cap 98%"), "{line}");
        let again = brief::decide_holding(&dir, MAIN_READ, at(&dir, 41), Some(97), 50, 10, &senses);
        assert!(
            !again
                .additional_context()
                .unwrap_or_default()
                .contains("Nightloom, not from"),
            "{again:?}"
        );
        let b = read_turn_budget(&dir).unwrap();
        assert!(b.wakes_fired.iter().any(|k| k == "week-near"));
        assert_eq!((b.start_week, b.latest_week), (Some(95), Some(97)));
        // His correction on the chip keeps the window.
        let b = correct(&dir, Some(99), None, 9).unwrap();
        assert_eq!(
            b.cap.map(|c| (c.percent, c.window)),
            Some((99, CapWindow::Weekly))
        );
        // And none at all.
        let b = correct(&dir, None, None, 10).unwrap();
        assert!(b.cap.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 936: a weekly cap's near, at-cap and pace wakes fire once each
    /// per turn from weekly readings; with no weekly cap, the hard wake at
    /// [`WEEK_HARD_WAKE_PCT`] reaches an idle main thread through
    /// `take_wakes`, only while helpers run.
    #[test]
    fn the_week_wakes_fire_once_each_and_the_hard_one_reaches_an_idle_main_thread() {
        let weekly = |percent| StatedCap {
            percent,
            mode: B,
            window: CapWindow::Weekly,
        };
        let mut b = ledger(40, None);
        set_stated(
            &mut b,
            weekly(98),
            "model",
            "t",
            1,
            &SubagentLimits::default(),
        );
        let kinds = |b: &mut TurnBudget, w: u8| {
            due_week_wakes(b, Some(w), 2)
                .into_iter()
                .map(|w| (w.kind, w.pct, w.window))
                .collect::<Vec<_>>()
        };
        use CapWindow::Weekly as W;
        assert!(kinds(&mut b, 90).is_empty());
        assert_eq!(kinds(&mut b, 92), [(WakeKind::Pace, 92, W)]);
        assert!(kinds(&mut b, 93).is_empty());
        assert_eq!(kinds(&mut b, 94), [(WakeKind::Pace, 94, W)]);
        assert_eq!(kinds(&mut b, 96), [(WakeKind::Near, 96, W)]);
        assert!(kinds(&mut b, 97).is_empty());
        assert_eq!(kinds(&mut b, 98), [(WakeKind::AtCap, 98, W)]);
        assert!(kinds(&mut b, 99).is_empty());
        // The words are the week's.
        let mut c = ledger(40, None);
        set_stated(
            &mut c,
            weekly(98),
            "model",
            "t",
            1,
            &SubagentLimits::default(),
        );
        c.start_week = Some(90);
        let text = wake_text(&due_week_wakes(&mut c, Some(98), 2), None).unwrap();
        assert!(
            text.contains("98% of the week (cap 98%") && text.contains(r#"at="weekly""#),
            "{text}"
        );
        // No weekly cap (a 5-hour one, or none): the hard wake at 98, once.
        let mut h = ledger(40, Some((50, B)));
        assert!(due_week_wakes(&mut h, Some(97), 2).is_empty());
        let hard = due_week_wakes(&mut h, Some(98), 2);
        assert_eq!(
            hard.iter().map(|w| (w.kind, w.window)).collect::<Vec<_>>(),
            [(WakeKind::Hard, W)]
        );
        assert!(due_week_wakes(&mut h, Some(99), 2).is_empty());
        assert!(
            wake_text(&hard, None)
                .unwrap()
                .contains("98% of the week, and the plan stops everything at 100% of it")
        );
        // Through the drive loop's look: idle with helpers, it is taken once;
        // with none running it is not a wake at all.
        let dir = temp("week-hard");
        start(&dir, 40);
        let now = chrono::Utc::now().timestamp_millis();
        at(&dir, 41);
        assert!(take_wakes(&dir, now, true, true, Some(97)).is_empty());
        let took = take_wakes(&dir, now, true, true, Some(98));
        assert_eq!(
            took.iter()
                .map(|w| (w.kind, w.pct, w.window))
                .collect::<Vec<_>>(),
            [(WakeKind::Hard, 98, W)]
        );
        assert!(take_wakes(&dir, now, true, true, Some(98)).is_empty());
        let dir2 = temp("week-hard-none");
        start(&dir2, 40);
        at(&dir2, 41);
        assert!(take_wakes(&dir2, now, false, true, Some(98)).is_empty());
        for d in [dir, dir2] {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// A subagent may not set the budget: the brief hook refuses its call.
    #[test]
    fn a_subagents_set_budget_call_is_refused() {
        let dir = temp("sub-set");
        start(&dir, 26);
        let call = r#"{"tool_name":"mcp__nightloom__set_budget","tool_input":{},"agent_id":"h1","tool_use_id":"t"}"#;
        let reply = decide_with(&dir, call, at(&dir, 27));
        assert_eq!(reply.decision(), "deny");
        let main = call.replace(r#""agent_id":"h1","#, "");
        assert_ne!(decide_with(&dir, &main, at(&dir, 27)).decision(), "deny");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 937: the way he states a cap — the table of phrasings in
    /// `937-938-report-2026-11-25.md`, each with the cap it reads as. The
    /// 5-hour window unless his words name the week.
    #[test]
    fn his_natural_phrasings_are_read_with_their_window() {
        use CapWindow::{FiveHour as H, Weekly as W};
        let his = "Weekly usage is at 92% so in general try to be watchful, it expires in like \
                   12 hours so it's not that big of a deal. i'd say if it's getting to like 98% \
                   then call the subagents back, and save their states so that you can continue \
                   after the reset";
        for (text, want) in [
            // His exact message (2026-11-24): a weekly cap of 98, mode B.
            (his, Some((98, B, W))),
            (
                "i'd say if it's getting to like 98% then call the subagents back, and save their states",
                Some((98, B, H)),
            ),
            (
                "once weekly hits 98, call the helpers back",
                Some((98, B, W)),
            ),
            ("around 98% weekly, stop", Some((98, B, W))),
            ("stop around 80", Some((80, B, H))),
            ("wrap up by 95% weekly", Some((95, B, W))),
            ("try to wrap up all work by 95%", Some((95, B, H))),
            ("don't go past 90 of the 5 hour", Some((90, B, H))),
            (
                "please stop at 80% 5h usage for this session",
                Some((80, B, H)),
            ),
            ("stop work at 85% actually 5h", Some((85, B, H))),
            ("yes wrap up at 98-99% weekly", Some((98, B, W))),
            ("in the next window stop at 75%", Some((75, B, H))),
            ("launch while the 5h window is under 80%", Some((80, B, H))),
            ("stop once it hits 90%", Some((90, B, H))),
            ("keep usage under 70%", Some((70, B, H))),
            ("if usage gets to 85 call everyone back", Some((85, B, H))),
            ("cap it at 60% of the week", Some((60, B, W))),
            ("don't let it go over 95% weekly", Some((95, B, W))),
            ("don’t go past 88% this week", Some((88, B, W))),
            ("max 80% of my 5-hour limit", Some((80, B, H))),
            ("weekly is at 92%, stop at 80% of the 5h", Some((80, B, H))),
            ("stop at 80% 5h, weekly's at 92%", Some((80, B, H))),
            ("within 40% weekly, it's urgent", Some((40, A, W))),
            (
                "if it's getting to like 98% weekly then call the subagents back",
                Some((98, B, W)),
            ),
            ("stop around 80 of the week", Some((80, B, W))),
            ("the week is fine. stop at 85%", Some((85, B, H))),
            ("use up to 50% of the 5h", Some((50, B, H))),
            // Not a cap.
            ("it's past 85% already lol", None),
            ("lets say 85%", None),
            ("Weekly usage is at 92%", None),
            ("stop at 3 files", None),
            ("stop at 90 lines", None),
            ("work until 11 then stop", None),
            ("stop at 5 pm", None),
            ("get it to reach 30% faster, then stop", None),
            ("over 50% of the tests fail, stop and fix them", None),
            ("the bar should be under 50% opacity", None),
            ("keep the panel under 40% of the window, then stop", None),
            ("make the build 50% faster", None),
        ] {
            assert_eq!(
                cap_from_message(text).map(|c| (c.percent, c.mode, c.window)),
                want,
                "{text}"
            );
        }
        // A weekly cap is held as a weekly one (935), never as a 5-hour
        // cap of 98; a 5-hour one is still the stop line.
        let dir = temp("weekly-backstop");
        start(&dir, 40);
        let own_stop = read_turn_budget(&dir).unwrap().stop_at;
        declare_from_message(&dir, his, 5);
        let b = read_turn_budget(&dir).unwrap();
        assert_eq!(
            b.cap
                .as_ref()
                .map(|c| (c.percent, c.mode, c.window, c.source.as_str())),
            Some((98, B, W, "message"))
        );
        assert_eq!(b.stop_at, own_stop);
        start(&dir, 40);
        declare_from_message(&dir, "don't go past 90 of the 5 hour", 6);
        assert_eq!(
            read_turn_budget(&dir)
                .unwrap()
                .cap
                .map(|c| (c.percent, c.mode)),
            Some((90, B))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_brief_loses_only_its_pacing_section() {
        assert_eq!(without_pacing("a\n\n<pacing>\nx\n</pacing>\n\nb"), "a\n\nb");
        assert_eq!(without_pacing("a\n\n<pacing>\nx\n</pacing>"), "a");
        assert_eq!(without_pacing("no such section"), "no such section");
    }
}
