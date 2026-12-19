//! Item 1312 (from 1287): an aside asked on the away server continues itself
//! as the Mac's do (`resumes.svelte.ts` `noteAsideTurnEnd`). An exchange that
//! ends on the plan's usage limit leaves an entry timed for the reset (the
//! pause's continue message, `serve::resume_message`); one whose answer ends
//! with a `<continue-later>` line leaves an `asked` entry for its time
//! (`chatResume.ts` `continueMessage`); any other end — an answer, an error,
//! his stop — ends a waiting entry, as does a question he sends into the
//! thread before its time. At its time the entry's message goes into that
//! thread by the server's own aside send.
//!
//! The rules here are the Mac's, word for word where words go out
//! (`chatResume.ts`, `schedule.ts`): pure, so the suite pins them. The
//! entries are kept in `<state>/aside-resumes.json` (written by the server
//! only), so a restart or a redeploy re-arms them; a private chat's entry is
//! memory only (blocker 217's rule for its threads).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The soonest an asked continuation goes (`CONTINUE_MIN_MS`): a thread cannot spin itself.
pub const CONTINUE_MIN_SECS: i64 = 5 * 60;
/// With no reset time known, "reset" means this long from now (`WINDOW_MS`).
pub const WINDOW_SECS: i64 = 5 * 3600;
/// An asked "reset" goes this long after the reset (`schedule.ts` `RESET_MARGIN_MS`).
pub const RESET_MARGIN_SECS: i64 = 60;
/// A limit continuation that went under two minutes ago and met the limit
/// again waits this long (`chatResume.ts` `RETRY_AFTER_MS`): never a loop.
pub const RETRY_AFTER_SECS: i64 = 15 * 60;
/// The tag (`chatResume.ts` `CONTINUE_TAG`).
pub const CONTINUE_TAG: &str = "continue-later";

/// A thread's waiting continuation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AsideResume {
    /// The chat the aside belongs to (its session id).
    pub chat: String,
    /// The thread's key in the server's thread file (`AwayThread::key`).
    pub key: String,
    /// `limit` or `asked`.
    pub why: String,
    /// When it goes, Unix seconds; `None`: only a press sends it.
    pub at: Option<i64>,
    /// What goes into the thread at its time.
    pub text: String,
    /// The limit's pause, for the phone's card (limit entries only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<PauseCard>,
    /// When the entry was made, Unix ms: an exchange he asked in the thread
    /// on the Mac after this (his own message, wherever sent) ends it.
    #[serde(default)]
    pub made_ms: i64,
    /// Item 1363: an `asked` entry's `at` as the answer wrote it (`+50m`,
    /// `reset`): a later answer repeating it keeps this entry's time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<String>,
}

/// The limit pause as the phone's aside card reads it (`asidePhone.ts`
/// `PhoneAsideLimit`, Unix seconds), less `resume_at`, which is the entry's.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PauseCard {
    pub resets_at: Option<i64>,
    pub window: Option<String>,
    pub text: String,
    pub paused_at: Option<i64>,
    #[serde(default)]
    pub subagents: Vec<String>,
    #[serde(default)]
    pub agents: Vec<serde_json::Value>,
}

impl AsideResume {
    /// The phone's `limit` field for this entry (`PhoneAsideLimit`).
    pub fn phone_limit(&self) -> Option<serde_json::Value> {
        let p = self.limit.as_ref()?;
        Some(serde_json::json!({
            "chat": self.chat,
            "resets_at": p.resets_at,
            "window": p.window,
            "text": p.text,
            "resume_at": self.at,
            "paused_at": p.paused_at,
            "subagents": p.subagents,
            "agents": p.agents,
        }))
    }
}

/// What a reply asked (`chatResume.ts` `ContinueAsk`).
#[derive(Debug, Clone, PartialEq)]
pub struct ContinueAsk {
    /// `reset`, `weekly`, `+90m`, `+2h`, or `HH:MM`.
    pub at: String,
    /// What to do next; may be blank.
    pub text: String,
}

static ASK: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r#"^ {0,3}<continue-later(?:\s+at\s*=\s*"([^"]*)")?\s*>([\s\S]*?)</continue-later>"#,
    )
    .expect("the continue-later pattern")
});
static START: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^ {0,3}<continue-later[\s>]").expect("the start pattern"));
static FENCE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^ {0,3}(```|~~~)").expect("the fence pattern"));
static REL: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^\+(\d+(?:\.\d+)?)\s*(m|min|h)$").expect("the rel pattern")
});
static HHMM: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^(\d{1,2}):(\d{2})$").expect("the time pattern"));

/// The last `<continue-later>` of the reply that starts a line outside a
/// fenced code block (`extractContinue`): a reply that only shows the tag as
/// an example asks nothing.
pub fn extract_continue(reply: &str) -> Option<ContinueAsk> {
    if !reply.contains("<continue-later") {
        return None;
    }
    let lines: Vec<&str> = reply.split('\n').collect();
    let mut fence: Option<&str> = None;
    let mut last = None;
    for (i, line) in lines.iter().enumerate() {
        if let Some(m) = FENCE.captures(line) {
            let mark = m.get(1).map_or("", |g| g.as_str());
            match fence {
                None => fence = Some(if mark.starts_with('`') { "```" } else { "~~~" }),
                Some(open) if mark == open => fence = None,
                Some(_) => {}
            }
            continue;
        }
        if fence.is_some() || !START.is_match(line) {
            continue;
        }
        let rest = lines[i..].join("\n");
        if let Some(c) = ASK.captures(&rest) {
            let at = c
                .get(1)
                .map_or("reset", |g| g.as_str())
                .trim()
                .to_lowercase();
            last = Some(ContinueAsk {
                at: if at.is_empty() { "reset".into() } else { at },
                text: c.get(2).map_or("", |g| g.as_str()).trim().to_string(),
            });
        }
    }
    last
}

/// The plan's reset times, Unix seconds, when known.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Resets {
    pub five_hour: Option<i64>,
    pub seven_day: Option<i64>,
}

impl Resets {
    /// From the plan reading's RFC 3339 times.
    pub fn of(plan: &crate::plan_usage::PlanUsage) -> Self {
        let secs = |s: &Option<String>| {
            s.as_deref()
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .map(|t| t.timestamp())
        };
        Self {
            five_hour: secs(&plan.five_hour_resets_at),
            seven_day: secs(&plan.seven_day_resets_at),
        }
    }
}

/// `+50m`, `+50 min`, `+50min` alike; blank is `reset` (`chatResume.ts` `askKey`).
fn ask_key(at: &str) -> String {
    let a: String = at.trim().to_lowercase().split_whitespace().collect();
    let a = if a.is_empty() { "reset".to_string() } else { a };
    a.strip_suffix("min").map_or(a.clone(), |s| format!("{s}m"))
}

/// Item 1363 (`chatResume.ts` `keepAskedTime`, his words: "it definitely
/// restarts to fifty minutes every single time"): when an answer asks at
/// `fresh` while `prev` still waits, the time it goes — `prev`'s when the
/// answer repeats its ask, so the timer counts to the moment first set; the
/// new one when it asks another. An entry from before the field (no `ask`)
/// counts as repeated unless the new time is sooner.
pub fn keep_asked_time(prev: Option<&AsideResume>, ask_at: &str, fresh: i64, now: i64) -> i64 {
    let Some(p) = prev.filter(|p| p.why == "asked") else {
        return fresh;
    };
    let Some(was) = p.at.filter(|t| *t > now) else {
        return fresh;
    };
    let repeated = match &p.ask {
        Some(a) => ask_key(a) == ask_key(ask_at),
        None => fresh >= was,
    };
    if repeated { was } else { fresh }
}

/// The next `HH:MM` on `zone`'s clock after `now` (`schedule.ts` `atTime`):
/// today, or tomorrow when it has passed or is this very minute.
pub fn at_time(hhmm: &str, now: i64, zone: &jiff::tz::TimeZone) -> Option<i64> {
    let c = HHMM.captures(hhmm.trim())?;
    let h: i8 = c[1].parse().ok()?;
    let m: i8 = c[2].parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    let today = jiff::Timestamp::from_second(now)
        .ok()?
        .to_zoned(zone.clone())
        .date();
    let at = |d: jiff::civil::Date| {
        d.at(h, m, 0, 0)
            .to_zoned(zone.clone())
            .ok()
            .map(|z| z.timestamp().as_second())
    };
    let t = at(today)?;
    if t > now {
        return Some(t);
    }
    at(today.tomorrow().ok()?)
}

/// When the ask goes (`continueTime`): the named time, never sooner than
/// [`CONTINUE_MIN_SECS`]. A reset is the plan reading's plus the margin;
/// unknown, the longest it could be. An `at` that cannot be read is `reset`.
pub fn continue_time(at: &str, resets: Resets, now: i64, zone: &jiff::tz::TimeZone) -> i64 {
    let floor = now + CONTINUE_MIN_SECS;
    if let Some(c) = REL.captures(at) {
        let n: f64 = c[1].parse().unwrap_or(0.0);
        let unit = if &c[2] == "h" { 3600.0 } else { 60.0 };
        return floor.max(now + (n * unit) as i64);
    }
    if HHMM.is_match(at)
        && let Some(t) = at_time(at, now, zone)
    {
        return floor.max(t);
    }
    let reset = if at == "weekly" {
        resets.seven_day
    } else {
        resets.five_hour
    }
    .filter(|r| *r > now);
    floor.max(reset.map_or(now + WINDOW_SECS, |r| r + RESET_MARGIN_SECS))
}

/// What the thread is sent at its time (`continueMessage`, word for word).
pub fn continue_message(text: &str) -> String {
    let what = if text.is_empty() {
        String::new()
    } else {
        format!(" You said what to do next: {text}")
    };
    format!(
        "[Nightloom, not from Swaraag: you asked to be continued at this time, and it has come — the usage window you were \
         waiting on has reset if that was the reason.{what} Continue the work from where you stopped: take up only what \
         your state files name as left (a helper that reported done needs nothing); continue a helper with SendMessage \
         only if it is still warm and under 300k, otherwise launch a fresh one that starts from its state file. If you stop again \
         with work left, end your reply with another <{CONTINUE_TAG}> line.]"
    )
}

/// When a limit continuation goes (`limitResumeTime`): the reset plus the
/// margin; a reset already past goes shortly, or after [`RETRY_AFTER_SECS`]
/// when the last one went under two minutes ago (it met the limit again).
/// `None` when the CLI gave no reset time: only a press sends it.
pub fn limit_resume_time(resets_at: Option<i64>, now: i64, last_went: Option<i64>) -> Option<i64> {
    let at = resets_at? + crate::serve::RESUME_MARGIN_SECS;
    if at > now {
        return Some(at);
    }
    let looping = last_went.is_some_and(|w| now - w < 120);
    Some(
        now + if looping {
            RETRY_AFTER_SECS
        } else {
            crate::serve::RESUME_MARGIN_SECS
        },
    )
}

/// The zone his `HH:MM` is read on: the Mac's zone the image was built with
/// (`/etc/nightloom/fly-warm.env`'s `TZ`, `deploy/Dockerfile`), else `TZ`,
/// else this host's.
pub fn his_zone() -> jiff::tz::TimeZone {
    let from_env_file = std::fs::read_to_string("/etc/nightloom/fly-warm.env")
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("TZ=").map(|v| v.trim().to_string()))
        });
    from_env_file
        .or_else(|| std::env::var("TZ").ok())
        .and_then(|name| jiff::tz::TimeZone::get(name.trim_start_matches(':')).ok())
        .unwrap_or_else(jiff::tz::TimeZone::system)
}

/// Item 1312 review: a waiting entry holds the away server up (its idle
/// exit) only when it goes within this; a longer wait stays on disk and goes
/// at the server's next start — no machine kept up for hours.
pub const KEEP_UP_SECS: i64 = 30 * 60;

/// Whether an entry going at `at` keeps the server up at `now`.
pub fn keeps_up(at: Option<i64>, now: i64) -> bool {
    at.is_some_and(|t| t <= now + KEEP_UP_SECS)
}

/// Item 1312 review (his own message always cancels, wherever sent): did he
/// ask in the thread on the Mac after the entry was made? A turn the Mac's
/// doc holds (no server id) that ended after `made_ms`.
pub fn mac_asked_since(thread: &crate::aside_store::ViewThread, made_ms: i64) -> bool {
    thread
        .turns
        .iter()
        .any(|t| t.away_id.is_none() && t.at_ms.is_some_and(|at| at > made_ms))
}

/// `<state>/aside-resumes.json`.
pub fn path_in(state: &Path) -> PathBuf {
    state.join("aside-resumes.json")
}

/// The kept entries; a missing or unreadable file is none.
pub fn load(path: &Path) -> Vec<AsideResume> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Keep `entries` (temp file, then rename).
pub fn save(path: &Path, entries: &[AsideResume]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // A name of its own per write: two writers never share a temp file.
    let tmp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(entries)?)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    #[test]
    fn the_tag_is_read_where_the_mac_reads_it() {
        let r = "Done for now.\n\n<continue-later at=\"+80m\">pick up the eval at run 4</continue-later>\n";
        assert_eq!(
            extract_continue(r),
            Some(ContinueAsk {
                at: "+80m".into(),
                text: "pick up the eval at run 4".into()
            })
        );
        // No `at`: the reset.
        let r = "x\n<continue-later>next</continue-later>";
        assert_eq!(extract_continue(r).unwrap().at, "reset");
        // In a fence, or not at a line's start: an example, nothing asked.
        assert_eq!(
            extract_continue("```\n<continue-later at=\"reset\">x</continue-later>\n```"),
            None
        );
        assert_eq!(
            extract_continue("say `<continue-later>x</continue-later>` to ask"),
            None
        );
        // The last one wins; a multi-line note is kept whole.
        let r = "<continue-later at=\"+10m\">a</continue-later>\n\n<continue-later at=\"weekly\">b\nc</continue-later>";
        assert_eq!(
            extract_continue(r),
            Some(ContinueAsk {
                at: "weekly".into(),
                text: "b\nc".into()
            })
        );
    }

    #[test]
    fn its_time_follows_the_macs_rule() {
        let utc = jiff::tz::TimeZone::UTC;
        let none = Resets::default();
        assert_eq!(continue_time("+80m", none, NOW, &utc), NOW + 80 * 60);
        assert_eq!(continue_time("+2h", none, NOW, &utc), NOW + 7200);
        // Never sooner than five minutes.
        assert_eq!(
            continue_time("+1m", none, NOW, &utc),
            NOW + CONTINUE_MIN_SECS
        );
        // The reset plus its margin; unknown, the longest a window runs.
        let r = Resets {
            five_hour: Some(NOW + 3600),
            seven_day: Some(NOW + 86_400),
        };
        assert_eq!(continue_time("reset", r, NOW, &utc), NOW + 3600 + 60);
        assert_eq!(continue_time("weekly", r, NOW, &utc), NOW + 86_400 + 60);
        assert_eq!(continue_time("reset", none, NOW, &utc), NOW + WINDOW_SECS);
        assert_eq!(continue_time("soonish", none, NOW, &utc), NOW + WINDOW_SECS);
        // HH:MM on his clock: today, else tomorrow.
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-16T09:00:00Z")
            .unwrap()
            .timestamp();
        let at = continue_time("10:30", none, now, &utc);
        assert_eq!(at - now, 90 * 60);
        let at = continue_time("08:00", none, now, &utc);
        assert_eq!(at - now, 23 * 3600);
    }

    #[test]
    fn a_limit_continuation_never_loops() {
        assert_eq!(limit_resume_time(None, NOW, None), None);
        assert_eq!(
            limit_resume_time(Some(NOW + 100), NOW, None),
            Some(NOW + 130)
        );
        // Inside the margin it is still the reset plus 30 s.
        assert_eq!(limit_resume_time(Some(NOW - 5), NOW, None), Some(NOW + 25));
        assert_eq!(limit_resume_time(Some(NOW - 60), NOW, None), Some(NOW + 30));
        assert_eq!(
            limit_resume_time(Some(NOW - 60), NOW, Some(NOW - 60)),
            Some(NOW + RETRY_AFTER_SECS)
        );
    }

    #[test]
    fn only_a_wait_under_half_an_hour_keeps_the_server_up() {
        assert!(keeps_up(Some(NOW + 60), NOW));
        assert!(keeps_up(Some(NOW + KEEP_UP_SECS), NOW));
        assert!(!keeps_up(Some(NOW + KEEP_UP_SECS + 1), NOW));
        assert!(!keeps_up(None, NOW));
    }

    #[test]
    fn his_message_on_the_mac_after_the_entry_ends_it() {
        let turn = |away: bool, at: Option<i64>| crate::aside_store::ViewTurn {
            question: "q".into(),
            answer: "a".into(),
            error: None,
            cancelled: false,
            asking: false,
            away_id: away.then(|| "x".to_string()),
            at_ms: at,
            listed: true,
            segs: None,
            cut_off: None,
        };
        let thread = |turns| crate::aside_store::ViewThread {
            number: 1,
            mac_uid: Some("u".into()),
            away_key: Some("k".into()),
            quote: None,
            name: None,
            turns,
            parent: None,
            mac_cli: None,
        };
        let made = 1_000;
        // Before the entry, or the server's own exchange after it: still waits.
        assert!(!mac_asked_since(
            &thread(vec![turn(false, Some(900)), turn(true, Some(2_000))]),
            made
        ));
        // His exchange on the Mac after it: ends it.
        assert!(mac_asked_since(
            &thread(vec![turn(false, Some(1_500))]),
            made
        ));
    }

    /// Item 1363: a 50-minute ask, and the same ask again 10 minutes later,
    /// still goes at the first time (~40 min left), never back to 50; a
    /// different time moves it; an ask after its time is fresh.
    #[test]
    fn a_repeated_ask_keeps_its_first_time() {
        let t0 = 1_800_000_000;
        let first = AsideResume {
            chat: "c".into(),
            key: "k".into(),
            why: "asked".into(),
            at: Some(t0 + 50 * 60),
            text: "go".into(),
            limit: None,
            made_ms: 0,
            ask: Some("+50m".into()),
        };
        let later = t0 + 10 * 60;
        let fresh = later + 50 * 60;
        let at = keep_asked_time(Some(&first), "+50 min", fresh, later);
        assert_eq!(at - later, 40 * 60);
        // Another time: the answer's.
        assert_eq!(
            keep_asked_time(Some(&first), "+20m", later + 20 * 60, later),
            later + 20 * 60
        );
        // Nothing waiting, or its time has passed: fresh.
        assert_eq!(keep_asked_time(None, "+50m", fresh, later), fresh);
        assert_eq!(
            keep_asked_time(Some(&first), "+50m", t0 + 3_700, t0 + 3_100),
            t0 + 3_700
        );
        // A limit entry is not an ask.
        let limit = AsideResume {
            why: "limit".into(),
            ..first.clone()
        };
        assert_eq!(keep_asked_time(Some(&limit), "+50m", fresh, later), fresh);
        // From before the field: a later time is a repeat.
        let old = AsideResume { ask: None, ..first };
        assert_eq!(
            keep_asked_time(Some(&old), "+50m", fresh, later),
            t0 + 50 * 60
        );
    }

    #[test]
    fn the_message_is_the_macs_word_for_word() {
        let m = continue_message("run 4");
        assert!(
            m.starts_with("[Nightloom, not from Swaraag: you asked to be continued at this time")
        );
        assert!(m.contains(" You said what to do next: run 4 Continue the work"));
        assert!(m.ends_with("end your reply with another <continue-later> line.]"));
        assert!(!continue_message("").contains("You said"));
    }

    #[test]
    fn entries_survive_a_restart() {
        let dir =
            std::env::temp_dir().join(format!("nl-aside-resume-{}", uuid::Uuid::new_v4().simple()));
        let p = path_in(&dir);
        assert!(load(&p).is_empty());
        let e = AsideResume {
            chat: "c".into(),
            key: "k".into(),
            why: "limit".into(),
            at: Some(NOW),
            text: "go".into(),
            limit: Some(PauseCard {
                resets_at: Some(NOW - 30),
                text: "limit".into(),
                ..PauseCard::default()
            }),
            made_ms: 0,
            ask: None,
        };
        save(&p, std::slice::from_ref(&e)).unwrap();
        assert_eq!(load(&p), vec![e.clone()]);
        let phone = e.phone_limit().unwrap();
        assert_eq!(phone["resume_at"], NOW);
        assert_eq!(phone["resets_at"], NOW - 30);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
