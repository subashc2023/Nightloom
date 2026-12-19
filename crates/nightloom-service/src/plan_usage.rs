//! The plan's own figures — how much of the subscription's five-hour and
//! seven-day windows is used — read from files Nightloom does not own
//! (nightshift backlog 073, 2026-09-16).
//!
//! ~~Nothing on the wire says this.~~ On CLI 2.1.263 the `rate_limit_event`
//! an OAuth run of `claude -p` emits *does* carry both windows' share used
//! (`unifiedWindows`; measured the same night, `docs/service-agent.md`), and
//! the desktop prefers that figure when a turn brings one. This module is
//! the reading for the moments the wire has nothing: before a chat's first
//! turn, and on a build that sends only the window's name, status and reset
//! time (the 2.1.237 line `translate.rs` was written against). The
//! percentages are server-computed and account-wide — they count the Claude
//! app and interactive Claude Code, not just this chat — and two local files
//! carry them, each written by something else:
//!
//! ```text
//! ~/Library/Application Support/Claude/plan-usage-history.json
//!     the Claude desktop app's own sample, ~every 15 min while it runs:
//!     {"samples": [{"t": <unix ms>, "u": {"fh": <5h %>, "sd": <7d %>}}, …]}
//! ~/.claude.json  →  cachedUsageUtilization
//!     the CLI's cache, refreshed only when the user runs /usage by hand:
//!     {"fetchedAtMs": …, "utilization": {"five_hour": {"utilization", "resets_at"},
//!                                        "seven_day": {…}, "limits": […]}}
//! ```
//!
//! **Neither is dependably fresher, so both are read and the more recent
//! sample wins.** This is `bin/usagectl.py`'s rule in the nightshift repo
//! (its `read()`), reproduced rather than re-derived: that script observed
//! (2026-09-07) the desktop file 46–61 minutes stale across a session while
//! the CLI cache, refreshed by an interactive `/usage`, was current — and the
//! reverse the rest of the time. A reading older than [`STALE_AFTER`] is
//! flagged `stale`, and the chip says so rather than showing an old number
//! as a current one: a frozen file and an idle account look identical.
//!
//! Percentages only. The denominator is never estimated here; the number
//! Anthropic reports is the number shown.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Past this age a sample says nothing about the present. `usagectl.py`'s
/// `STALE_AFTER_SECONDS`, the desktop app's cadence plus a margin.
pub const STALE_AFTER: std::time::Duration = std::time::Duration::from_secs(20 * 60);

/// The Claude desktop app's sample file, under the user's home.
pub const DESKTOP_SAMPLE: &str = "Library/Application Support/Claude/plan-usage-history.json";
/// The CLI's config-and-cache file, under the user's home.
pub const CLI_CACHE: &str = ".claude.json";

/// What the top bar shows. Every field optional but `stale` and `source`:
/// a machine with neither file reads as `source: "none"`, not as an error.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlanUsage {
    /// Percent of the five-hour window used, as the server reports it.
    pub five_hour: Option<u8>,
    /// Percent of the seven-day window used.
    pub seven_day: Option<u8>,
    /// When the winning sample was taken, unix milliseconds.
    pub sampled_at_ms: Option<i64>,
    /// How old that sample was when read.
    pub age_seconds: Option<f64>,
    /// Older than [`STALE_AFTER`], or no sample at all.
    pub stale: bool,
    /// When the five-hour window rolls over, RFC 3339, from the CLI cache
    /// (the desktop sample carries no reset time).
    pub five_hour_resets_at: Option<String>,
    pub seven_day_resets_at: Option<String>,
    /// `desktop`, `cli-cache`, `cli-usage` (print-mode `/usage`, backlog
    /// 166) or `none`.
    pub source: String,
}

/// One source's reading, before the recency race.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    five_hour: Option<u8>,
    seven_day: Option<u8>,
    sampled_at_ms: i64,
    five_hour_resets_at: Option<String>,
    seven_day_resets_at: Option<String>,
    source: &'static str,
}

fn pct(v: &Value) -> Option<u8> {
    v.as_u64()
        .or_else(|| v.as_f64().map(|f| f.round() as u64))
        .map(|n| n.min(100) as u8)
}

/// The newest sample of the desktop app's history, or `None` for a missing,
/// malformed or empty file — and for a sample with no five-hour figure,
/// which is what the app writes before it has one.
fn desktop(path: &Path) -> Option<Sample> {
    let text = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let last = v.get("samples")?.as_array()?.last()?;
    let t = last.get("t")?.as_i64()?;
    let u = last.get("u")?;
    let five_hour = pct(u.get("fh")?)?;
    Some(Sample {
        five_hour: Some(five_hour),
        seven_day: u.get("sd").and_then(pct),
        sampled_at_ms: t,
        five_hour_resets_at: None,
        seven_day_resets_at: None,
        source: "desktop",
    })
}

/// The CLI's cached reading, or `None` when the file has none. A record
/// with a null five-hour figure still counts if it has a fetch time — the
/// reset times outlive the percentages (usagectl's `_cli_resets_at`).
fn cli_cache(path: &Path) -> Option<Sample> {
    let text = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let cached = v.get("cachedUsageUtilization")?;
    let fetched = cached.get("fetchedAtMs")?.as_i64()?;
    let util = cached.get("utilization")?;
    let block = |name: &str| -> (Option<u8>, Option<String>) {
        let b = util.get(name);
        (
            b.and_then(|b| b.get("utilization")).and_then(pct),
            b.and_then(|b| b.get("resets_at"))
                .and_then(Value::as_str)
                .map(str::to_string),
        )
    };
    let (five_hour, five_hour_resets_at) = block("five_hour");
    let (seven_day, seven_day_resets_at) = block("seven_day");
    Some(Sample {
        five_hour,
        seven_day,
        sampled_at_ms: fetched,
        five_hour_resets_at,
        seven_day_resets_at,
        source: "cli-cache",
    })
}

/// Both sources against a clock, the more recent one with a percentage
/// winning; the CLI cache's reset times are borrowed whichever wins, since
/// the desktop sample never carries them. Pure over its paths so a test can
/// drive it from fixtures.
pub fn read_from(desktop_path: &Path, cli_path: &Path, now_ms: i64) -> PlanUsage {
    let d = desktop(desktop_path);
    let c = cli_cache(cli_path);
    let resets = c
        .as_ref()
        .map(|c| (c.five_hour_resets_at.clone(), c.seven_day_resets_at.clone()));
    let with_pct = |s: &Option<Sample>| s.as_ref().filter(|s| s.five_hour.is_some()).cloned();
    let winner = match (with_pct(&d), with_pct(&c)) {
        (Some(d), Some(c)) => Some(if c.sampled_at_ms > d.sampled_at_ms {
            c
        } else {
            d
        }),
        (Some(d), None) => Some(d),
        (None, Some(c)) => Some(c),
        (None, None) => None,
    };
    let Some(w) = winner else {
        return PlanUsage {
            five_hour_resets_at: resets.as_ref().and_then(|r| r.0.clone()),
            seven_day_resets_at: resets.and_then(|r| r.1),
            stale: true,
            source: "none".into(),
            ..PlanUsage::default()
        };
    };
    let age_ms = (now_ms - w.sampled_at_ms).max(0);
    PlanUsage {
        five_hour: w.five_hour,
        seven_day: w.seven_day,
        sampled_at_ms: Some(w.sampled_at_ms),
        age_seconds: Some(age_ms as f64 / 1000.0),
        stale: age_ms as u128 > STALE_AFTER.as_millis(),
        five_hour_resets_at: w
            .five_hour_resets_at
            .or_else(|| resets.as_ref().and_then(|r| r.0.clone())),
        seven_day_resets_at: w.seven_day_resets_at.or_else(|| resets.and_then(|r| r.1)),
        source: w.source.into(),
    }
}

/// The third source (nightshift backlog 166, blocker 264, 2026-09-18):
/// the CLI's own `/usage` command in print mode. `claude -p "/usage"` runs
/// the command locally — no model call (`num_turns: 0`, every counter
/// zero; measured on 2.1.263 three times), one GET of the plan's figure —
/// and prints the exact percentages as text. It also rewrites the CLI
/// cache, but only when the last write is five minutes old or more, so
/// the text is the reading and the file is the fallback. The trailing
/// flags are a cap: a future CLI that stops handling `/usage` locally
/// costs one ~30-token Haiku turn, not a full one.
pub const USAGE_ARGS: [&str; 10] = [
    "-p",
    "/usage",
    "--max-turns",
    "1",
    "--tools",
    "",
    "--model",
    "haiku",
    "--system-prompt",
    "Reply with one word.",
];

/// Refreshes are collapsed to one per [`REFRESH_MIN_GAP`] across the
/// process: the hook runs once per subagent call and a fan-out is many.
pub const REFRESH_MIN_GAP: std::time::Duration = std::time::Duration::from_secs(60);
static LAST_REFRESH: std::sync::Mutex<Option<(std::time::Instant, Option<Sample>)>> =
    std::sync::Mutex::new(None);

/// `Current session: 26% used · resets Sep 18 at 5am (…)` and
/// `Current week (all models): 58% used · …` → a sample stamped `now`.
/// The reset times in the text are not machine-shaped; `read_from` fills
/// them from the CLI cache, which the same run rewrites.
pub fn parse_usage_text(text: &str, now_ms: i64) -> Option<Sample> {
    fn pct_after(line: &str) -> Option<u8> {
        let (_, rest) = line.split_once(':')?;
        let n: String = rest
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        n.parse().ok()
    }
    let mut five = None;
    let mut week = None;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with("Current session") {
            five = pct_after(l);
        } else if l.starts_with("Current week (all models)") {
            week = pct_after(l);
        }
    }
    Some(Sample {
        five_hour: Some(five?),
        seven_day: week,
        sampled_at_ms: now_ms,
        five_hour_resets_at: None,
        seven_day_resets_at: None,
        source: "cli-usage",
    })
}

/// Run the CLI's print-mode `/usage` from a scratch directory (so it scans
/// no project and trips on no `.mcp.json`) and parse its text. `None` when
/// the binary is missing, exits non-zero, prints no figure, or runs past
/// 90 s. Blocking; ~12 s warm, up to two minutes cold.
/// Item 1360: the 1-minute load at which `/usage` is not spawned — 3x the
/// cores, the page's calm threshold (`apps/desktop/src/lib/loadCalm.ts`).
/// Each run is a whole Claude Code process (~190 MB, ~70 % of a core for
/// seconds); on an overloaded Mac it only adds to the load, and the reading
/// on hand (which carries its age) stands in until the load settles.
pub const SKIP_LOAD_PER_CORE: f64 = 3.0;

/// Whether `/usage` may be spawned at this load (`None`: unreadable → yes).
pub fn spawn_allowed(load_1m: Option<f64>, cores: usize) -> bool {
    match load_1m {
        Some(l) if l.is_finite() => l < SKIP_LOAD_PER_CORE * cores.max(1) as f64,
        _ => true,
    }
}

#[cfg(unix)]
fn load_1m() -> Option<f64> {
    let mut avg = [0f64; 3];
    // SAFETY: `getloadavg` writes at most `nelem` doubles into the buffer.
    let n = unsafe { libc::getloadavg(avg.as_mut_ptr(), 3) };
    (n >= 1).then_some(avg[0])
}

#[cfg(not(unix))]
fn load_1m() -> Option<f64> {
    None
}

fn run_usage_command(now_ms: i64) -> Option<Sample> {
    use std::process::{Command, Stdio};
    let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
    if !spawn_allowed(load_1m(), cores) {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("nightloom-usage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let mut cmd = Command::new("claude");
    // His claude.ai connectors stay unloaded here too (backlog 235): the
    // command needs none, and loading them is network on every refresh.
    if let Some((k, v)) = crate::agent::connectors::env(false) {
        cmd.env(k, v);
    }
    let mut child = cmd
        .args(USAGE_ARGS)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut out, &mut s).ok();
        s
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if start.elapsed() < std::time::Duration::from_secs(90) => {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let text = reader.join().ok()?;
    let _ = std::fs::remove_dir_all(&dir);
    if !status?.success() {
        return None;
    }
    parse_usage_text(&text, now_ms)
}

/// The live reading, refreshed through the CLI when the files' newest
/// sample is older than `max_age` — at most once a minute process-wide.
/// The files are re-read after the run (it rewrites the CLI cache with
/// the reset times); if the run's figure is newer than what they hold,
/// the run's figure wins with source `cli-usage`.
pub fn read_fresh(max_age: std::time::Duration) -> PlanUsage {
    read_fresh_after(max_age, None)
}

/// Whether the files' reading can stand: young enough, and — when
/// `after_ms` is given (a reply's end, item 323 review) — sampled at or
/// after that moment, so it can close the reply's usage line.
pub fn fresh_enough(
    first: &PlanUsage,
    max_age: std::time::Duration,
    after_ms: Option<i64>,
) -> bool {
    let young = first
        .age_seconds
        .map(|a| a <= max_age.as_secs_f64())
        .unwrap_or(false);
    let late_enough = match after_ms {
        None => true,
        Some(t) => first.sampled_at_ms.is_some_and(|s| s >= t),
    };
    young && late_enough
}

/// [`read_fresh`], with `after_ms`: the files' reading counts as fresh only
/// when it was sampled at or after that moment, so the reading taken at a
/// reply's end runs `/usage` rather than return a sample from before the
/// reply ended (his answer on blocker 1270, 2026-10-08). The process-wide
/// once-a-minute gap still holds: within it, the last run's sample is used.
pub fn read_fresh_after(max_age: std::time::Duration, after_ms: Option<i64>) -> PlanUsage {
    let first = read_files();
    if fresh_enough(&first, max_age, after_ms) {
        return first;
    }
    let now_ms = chrono::Utc::now().timestamp_millis();
    let sample = {
        let mut last = LAST_REFRESH.lock().unwrap_or_else(|e| e.into_inner());
        match &*last {
            Some((at, s)) if at.elapsed() < REFRESH_MIN_GAP => s.clone(),
            _ => {
                let s = run_usage_command(now_ms);
                *last = Some((std::time::Instant::now(), s.clone()));
                // Item 956: the window's five-minute poll runs here; its
                // figure goes in the shared stamp too, so every other
                // process (the hook, Home, the phone) reads it on hand.
                if let Some(s) = &s {
                    let _ = std::fs::write(stamp_path(), format_stamp(s));
                }
                s
            }
        }
    };
    with_sample(sample, read_files(), chrono::Utc::now().timestamp_millis())
}

/// The run's figure over the files' when it is newer, with the reset
/// times the files hold (the run's text has none machine-shaped).
fn with_sample(sample: Option<Sample>, after: PlanUsage, now_ms: i64) -> PlanUsage {
    match sample {
        Some(s)
            if after
                .sampled_at_ms
                .map(|t| s.sampled_at_ms > t)
                .unwrap_or(true) =>
        {
            let age_ms = (now_ms - s.sampled_at_ms).max(0);
            PlanUsage {
                five_hour: s.five_hour,
                seven_day: s.seven_day.or(after.seven_day),
                sampled_at_ms: Some(s.sampled_at_ms),
                age_seconds: Some(age_ms as f64 / 1000.0),
                stale: age_ms as u128 > STALE_AFTER.as_millis(),
                five_hour_resets_at: after.five_hour_resets_at,
                seven_day_resets_at: after.seven_day_resets_at,
                source: "cli-usage".into(),
            }
        }
        _ => after,
    }
}

// ---- the cross-process throttle (nightshift backlog 165, pass 2) -----------

/// The last `/usage` run any process on this machine made: `<sampled-at
/// unix ms> <five-hour %> <seven-day % or ->`, in the temp directory.
/// The subagent hook is a fresh process per tool call, so
/// [`LAST_REFRESH`] (a static) could not collapse a burst of hooks to
/// one run; this file and [`REFRESH_LOCK`] do.
pub const REFRESH_STAMP: &str = "nightloom-usage-stamp.txt";
/// The lock a refreshing process holds; another that finds it held
/// reads the stamp instead of waiting.
pub const REFRESH_LOCK: &str = "nightloom-usage-refresh.lock";

fn stamp_path() -> PathBuf {
    std::env::temp_dir().join(REFRESH_STAMP)
}

/// `<at ms> <5h> <7d|->` → a sample, or none for a torn line.
pub fn parse_stamp(line: &str) -> Option<Sample> {
    let mut it = line.split_whitespace();
    let at: i64 = it.next()?.parse().ok()?;
    let five: u8 = it.next()?.parse().ok()?;
    let week = it.next().and_then(|w| w.parse::<u8>().ok());
    Some(Sample {
        five_hour: Some(five),
        seven_day: week,
        sampled_at_ms: at,
        five_hour_resets_at: None,
        seven_day_resets_at: None,
        source: "cli-usage",
    })
}

pub fn format_stamp(s: &Sample) -> String {
    format!(
        "{} {} {}\n",
        s.sampled_at_ms,
        s.five_hour.unwrap_or(0),
        s.seven_day
            .map(|w| w.to_string())
            .unwrap_or_else(|| "-".into())
    )
}

fn read_stamp(path: &Path) -> Option<Sample> {
    parse_stamp(&std::fs::read_to_string(path).ok()?)
}

/// [`read_fresh`] for a process that is one of many — the subagent hook
/// (backlog 165, pass 2). The files when their newest sample is within
/// `max_age`; else the stamp of the last run any process made, when
/// within [`REFRESH_MIN_GAP`]; else one run under the lock, stamped for
/// the others. A process that finds the lock held does not wait the ~12
/// s: it uses the stamp however old, else the files. So a burst of hooks
/// after a quiet minute costs one `/usage`, and none of them stalls.
pub fn read_fresh_shared(max_age: std::time::Duration) -> PlanUsage {
    fresh_shared(max_age, false)
}

/// [`read_fresh_shared`]; with `wait`, a process that finds another's run
/// under way waits for it (up to its 90 s) rather than taking the stamp
/// however old — a stop decision (item 955) must not stand on that.
fn fresh_shared(max_age: std::time::Duration, wait: bool) -> PlanUsage {
    // The newest on hand, the stamp included (954): a stamp younger than
    // `max_age` is as good as a fresh file and needs no run.
    let first = read_without_refresh();
    let fresh_enough = first
        .age_seconds
        .map(|a| a <= max_age.as_secs_f64())
        .unwrap_or(false);
    if fresh_enough {
        return first;
    }
    let first = read_files();
    let now_ms = chrono::Utc::now().timestamp_millis();
    let stamp = stamp_path();
    let gap_ms = REFRESH_MIN_GAP.as_millis() as i64;
    if let Some(s) = read_stamp(&stamp)
        && now_ms - s.sampled_at_ms <= gap_ms
    {
        return with_sample(Some(s), first, now_ms);
    }
    let Ok(lock) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(std::env::temp_dir().join(REFRESH_LOCK))
    else {
        return read_fresh(max_age);
    };
    if lock.try_lock().is_err() {
        if wait && lock.lock().is_ok() {
            // Its run is done: the stamp it wrote, and the files it rewrote.
            return with_sample(read_stamp(&stamp), read_files(), now_ms);
        }
        // Someone else is running it: what there is, now.
        return with_sample(read_stamp(&stamp), first, now_ms);
    }
    // Under the lock, the stamp may have just been written by the holder
    // before us.
    if let Some(s) = read_stamp(&stamp)
        && now_ms - s.sampled_at_ms <= gap_ms
    {
        return with_sample(Some(s), first, now_ms);
    }
    // A failed or timed-out run writes no stamp, so without this every
    // later hook — every tool call — would run `/usage` again and wait on
    // it (review of 44ab834). The lock file keeps the last attempt's time;
    // an attempt within the gap is not repeated.
    let attempt_path = std::env::temp_dir().join(REFRESH_LOCK);
    if std::fs::read_to_string(&attempt_path)
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .is_some_and(|t| now_ms - t <= gap_ms)
    {
        return with_sample(read_stamp(&stamp), first, now_ms);
    }
    let _ = std::fs::write(&attempt_path, now_ms.to_string());
    let sample = run_usage_command(now_ms);
    if let Some(s) = &sample {
        let _ = std::fs::write(&stamp, format_stamp(s));
    }
    drop(lock);
    with_sample(sample, read_files(), now_ms)
}

/// The best reading there is without running `/usage`: the files, or the
/// last refresh's stamp however old, whichever is newer (item 526). For a
/// hook that must not wait the ~12 s — the re-run of a call a card was up
/// for, whose resume would otherwise sit on it before the model continues.
pub fn read_without_refresh() -> PlanUsage {
    let now_ms = chrono::Utc::now().timestamp_millis();
    with_sample(read_stamp(&stamp_path()), read_files(), now_ms)
}

/// How often [`refresh_soon`] may start a run of its own.
pub const SOON_MIN_GAP: std::time::Duration = std::time::Duration::from_secs(180);
static LAST_SOON: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Whether a background refresh is due: none yet, or the last one at
/// least [`SOON_MIN_GAP`] ago.
fn soon_due(last: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    last.is_none_or(|at| now.duration_since(at) >= SOON_MIN_GAP)
}

/// A fresh reading asked for off to the side (item 722): the window calls
/// this as he starts a draft and as a turn ends, so the reading his next
/// message's hook shows is seconds old without that hook running
/// `/usage` itself — which held every message's first request for the
/// run's ~12 s. On its own thread, [`read_fresh_shared`]'s lock and
/// stamp as for any other process; at most one per [`SOON_MIN_GAP`] from
/// here, since a long draft asks every few seconds. `true` when a thread
/// was started.
pub fn refresh_soon() -> bool {
    let now = std::time::Instant::now();
    {
        let mut last = LAST_SOON.lock().unwrap_or_else(|e| e.into_inner());
        if !soon_due(*last, now) {
            return false;
        }
        *last = Some(now);
    }
    std::thread::Builder::new()
        .name("usage-refresh".into())
        .spawn(|| {
            let _ = read_fresh_shared(std::time::Duration::from_secs(120));
        })
        .is_ok()
}

fn home() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty()))
        .map(PathBuf::from)
}

// ---- the one reader (item 954) ---------------------------------------------

/// How old a reading the caller will act on (item 954). Every reader of
/// the plan's figure outside this module goes through [`current`] with one
/// of these, written at the call site, so what each place decides on — and
/// how stale it may be — is read in one line beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaxAge {
    /// What is on hand: the files or the last `/usage` run's stamp,
    /// whichever is newer; never a `/usage` run. For a display (which
    /// shows the reading's age) and for a call that must not wait ~12 s.
    OnHand,
    /// Refreshed through the shared `/usage` (at most once a minute across
    /// every process, [`read_fresh_shared`]) when the newest on hand is
    /// older than this. A process that finds another's run under way takes
    /// what there is rather than wait.
    Within(std::time::Duration),
    /// [`MaxAge::Within`], but a run under way elsewhere is waited for
    /// (item 955): for a stop decision whose reading on hand is too old to
    /// stand on.
    Wait(std::time::Duration),
}

/// The plan's reading — the only one any decision or display outside this
/// module calls (item 954). The newest of the CLI's cache, the Claude
/// app's sample and the last `/usage` run's stamp; refreshed first when
/// `max_age` asks and the newest is older. The reading carries its own
/// `sampled_at_ms`, `age_seconds` and `source`, so a caller can say how
/// old the figure it shows or acts on is. A chat's own wire reading
/// (`rate_limit_event`) is the hook's to weigh against this
/// (`agent::brief::freshest`): it is per chat, not process-wide.
pub fn current(max_age: MaxAge) -> PlanUsage {
    match max_age {
        MaxAge::OnHand => read_without_refresh(),
        MaxAge::Within(d) => fresh_shared(d, false),
        MaxAge::Wait(d) => fresh_shared(d, true),
    }
}

/// An RFC 3339 reset time as unix seconds, parsed once here (954) rather
/// than at every reader; `None` for a missing or malformed one.
fn unix_of(t: Option<&str>) -> Option<i64> {
    t.and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp())
}

impl PlanUsage {
    /// When the five-hour window rolls over, unix seconds.
    pub fn five_hour_resets_unix(&self) -> Option<i64> {
        unix_of(self.five_hour_resets_at.as_deref())
    }
    /// When the seven-day window rolls over, unix seconds.
    pub fn seven_day_resets_unix(&self) -> Option<i64> {
        unix_of(self.seven_day_resets_at.as_deref())
    }
}

/// The files alone. A machine with no home directory reads as `none`.
/// Private since item 954: callers outside take [`current`].
fn read_files() -> PlanUsage {
    let now_ms = chrono::Utc::now().timestamp_millis();
    match home() {
        Some(h) => read_from(&h.join(DESKTOP_SAMPLE), &h.join(CLI_CACHE), now_ms),
        None => read_from(Path::new("/nonexistent"), Path::new("/nonexistent"), now_ms),
    }
}

/// One per-model weekly limit (item 569): /usage's "Weekly Fable 51%".
/// The CLI cache lists them in `utilization.limits[]` as
/// `{"kind": "weekly_scoped", "percent", "resets_at", "scope": {"model":
/// {"display_name": "Fable"}}}` beside the session and all-models entries
/// (measured on CLI 2.1.322, 2026-11-10; `bin/usagectl.py` reads the same
/// entry). The desktop app's sample has no such figure, so this is the
/// cache's reading alone, with its own fetch time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScopedLimit {
    /// The limit's model, as the server names it ("Fable").
    pub name: String,
    pub percent: u8,
    pub resets_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScopedLimits {
    pub limits: Vec<ScopedLimit>,
    /// The cache's `fetchedAtMs`.
    pub sampled_at_ms: Option<i64>,
    /// Older than [`STALE_AFTER`] when read, or no reading.
    pub stale: bool,
}

/// The scoped weeklies of the CLI cache at `cli_path`; empty for a missing
/// file, a cache with none, or an entry without a percent or a name.
pub fn scoped_limits_from(cli_path: &Path, now_ms: i64) -> ScopedLimits {
    let parsed = std::fs::read_to_string(cli_path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let Some(cached) = parsed
        .as_ref()
        .and_then(|v| v.get("cachedUsageUtilization"))
    else {
        return ScopedLimits {
            stale: true,
            ..ScopedLimits::default()
        };
    };
    let fetched = cached.get("fetchedAtMs").and_then(Value::as_i64);
    let limits = cached
        .pointer("/utilization/limits")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|l| l.get("kind").and_then(Value::as_str) == Some("weekly_scoped"))
                .filter_map(|l| {
                    let scope = l.get("scope")?;
                    let name = scope
                        .pointer("/model/display_name")
                        .or_else(|| scope.pointer("/surface/display_name"))
                        .and_then(Value::as_str)?
                        .to_string();
                    Some(ScopedLimit {
                        name,
                        percent: pct(l.get("percent")?)?,
                        resets_at: l
                            .get("resets_at")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    ScopedLimits {
        limits,
        sampled_at_ms: fetched,
        stale: fetched.is_none_or(|f| (now_ms - f).max(0) as u128 > STALE_AFTER.as_millis()),
    }
}

/// The live scoped weeklies, from `~/.claude.json`.
pub fn scoped_limits() -> ScopedLimits {
    let now_ms = chrono::Utc::now().timestamp_millis();
    match home() {
        Some(h) => scoped_limits_from(&h.join(CLI_CACHE), now_ms),
        None => scoped_limits_from(Path::new("/nonexistent"), now_ms),
    }
}

#[cfg(test)]
mod scoped_tests {
    fn cache(dir: &str, body: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("nl-569-{dir}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(".claude.json");
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn usage_is_not_spawned_on_an_overloaded_mac() {
        // Item 1360: 4:48 PM on 2026-12-18 ran at load ~340 on 8 cores.
        assert!(!super::spawn_allowed(Some(340.0), 8));
        assert!(!super::spawn_allowed(Some(24.0), 8));
        assert!(super::spawn_allowed(Some(23.9), 8));
        assert!(super::spawn_allowed(None, 8));
        assert!(super::spawn_allowed(Some(f64::NAN), 8));
    }

    /// The shape measured in his cache at 5:09 PM 2026-11-10, trimmed.
    #[test]
    fn the_fable_weekly_is_read_from_the_scoped_limit() {
        let p = cache(
            "fable",
            r#"{"oauthAccount":{"x":1},"cachedUsageUtilization":{"fetchedAtMs":1000000,"utilization":{
              "five_hour":{"utilization":3},"limits":[
              {"kind":"session","percent":3,"scope":null},
              {"kind":"weekly_all","percent":74,"scope":null},
              {"kind":"weekly_scoped","percent":51,"resets_at":"2026-11-11T09:59:59.513705+00:00",
               "scope":{"model":{"id":null,"display_name":"Fable"},"surface":null}}]}}}"#,
        );
        let s = super::scoped_limits_from(&p, 1_000_000 + 60_000);
        assert_eq!(
            s.limits,
            vec![super::ScopedLimit {
                name: "Fable".into(),
                percent: 51,
                resets_at: Some("2026-11-11T09:59:59.513705+00:00".into()),
            }]
        );
        assert_eq!(s.sampled_at_ms, Some(1_000_000));
        assert!(!s.stale);
        // Past twenty minutes the same reading is flagged.
        assert!(super::scoped_limits_from(&p, 1_000_000 + 21 * 60_000).stale);
    }

    #[test]
    fn no_cache_or_no_scoped_entry_reads_as_none() {
        let s = super::scoped_limits_from(std::path::Path::new("/nonexistent/x"), 0);
        assert!(s.limits.is_empty() && s.stale);
        let p = cache(
            "none",
            r#"{"cachedUsageUtilization":{"fetchedAtMs":5,"utilization":{"limits":[
              {"kind":"weekly_scoped","scope":{"model":{"display_name":"Fable"}}},
              {"kind":"weekly_scoped","percent":9,"scope":null}]}}}"#,
        );
        assert!(super::scoped_limits_from(&p, 5).limits.is_empty());
    }
}

#[cfg(test)]
mod tests {

    /// Item 954: reset times are parsed once, on the reading, to the second.
    #[test]
    fn reset_times_parse_once_to_unix_seconds() {
        let u = super::PlanUsage {
            five_hour_resets_at: Some("2026-11-25T09:59:59.974583+00:00".into()),
            seven_day_resets_at: Some("not a time".into()),
            ..super::PlanUsage::default()
        };
        assert_eq!(u.five_hour_resets_unix(), Some(1_795_600_799));
        assert_eq!(u.seven_day_resets_unix(), None);
        assert_eq!(super::PlanUsage::default().five_hour_resets_unix(), None);
    }
    /// Item 722: the window's background refresh starts at most one run
    /// per [`super::SOON_MIN_GAP`], however often a draft asks.
    #[test]
    fn a_background_refresh_is_due_once_per_gap() {
        let now = std::time::Instant::now();
        assert!(super::soon_due(None, now));
        assert!(!super::soon_due(Some(now), now));
        assert!(!super::soon_due(
            Some(now),
            now + super::SOON_MIN_GAP - std::time::Duration::from_secs(1)
        ));
        assert!(super::soon_due(Some(now), now + super::SOON_MIN_GAP));
    }

    /// Item 323 review: a reading sampled before a reply ended is not fresh
    /// enough for that reply's end, however young; one after it is.
    #[test]
    fn a_reading_from_before_the_reply_ended_is_not_fresh_enough_for_its_end() {
        let max = std::time::Duration::from_secs(60);
        let u = super::PlanUsage {
            sampled_at_ms: Some(1_000),
            age_seconds: Some(5.0),
            ..Default::default()
        };
        assert!(super::fresh_enough(&u, max, None));
        assert!(super::fresh_enough(&u, max, Some(1_000)));
        assert!(!super::fresh_enough(&u, max, Some(1_001)));
        let old = super::PlanUsage {
            age_seconds: Some(61.0),
            ..u.clone()
        };
        assert!(!super::fresh_enough(&old, max, Some(500)));
        let unsampled = super::PlanUsage {
            sampled_at_ms: None,
            ..u
        };
        assert!(!super::fresh_enough(&unsampled, max, Some(1)));
    }

    /// The cross-process stamp (backlog 165, pass 2): a run's sample round
    /// trips through the one line every hook reads, a torn line is none,
    /// and the merged reading carries the stamp's real age — a two-minute
    /// stamp is not reported as taken now.
    #[test]
    fn the_refresh_stamp_round_trips_and_keeps_its_age() {
        let s = super::Sample {
            five_hour: Some(21),
            seven_day: Some(67),
            sampled_at_ms: 1_000_000,
            five_hour_resets_at: None,
            seven_day_resets_at: None,
            source: "cli-usage",
        };
        let line = super::format_stamp(&s);
        assert_eq!(line, "1000000 21 67\n");
        assert_eq!(super::parse_stamp(&line), Some(s.clone()));
        assert_eq!(
            super::parse_stamp("1000000 21 -").map(|s| s.seven_day),
            Some(None)
        );
        assert_eq!(super::parse_stamp("torn"), None);
        let files = super::PlanUsage {
            five_hour: Some(19),
            sampled_at_ms: Some(500_000),
            five_hour_resets_at: Some("2026-09-23T05:59:59Z".into()),
            ..super::PlanUsage::default()
        };
        let merged = super::with_sample(Some(s.clone()), files.clone(), 1_120_000);
        assert_eq!(
            (merged.five_hour, merged.source.as_str()),
            (Some(21), "cli-usage")
        );
        assert_eq!(merged.age_seconds, Some(120.0));
        assert_eq!(
            merged.five_hour_resets_at.as_deref(),
            Some("2026-09-23T05:59:59Z")
        );
        // A stamp older than the files yields to them.
        let newer = super::PlanUsage {
            sampled_at_ms: Some(2_000_000),
            ..files
        };
        assert_eq!(
            super::with_sample(Some(s), newer, 2_000_001).five_hour,
            Some(19)
        );
    }

    /// Runs the real CLI (zero tokens, ~12 s): `cargo test -- --ignored live_usage`.
    #[test]
    #[ignore]
    fn live_usage_command_reads_the_plan_for_zero_tokens() {
        let u = super::read_fresh(std::time::Duration::ZERO);
        // The run rewrites the CLI cache when it is 5+ minutes old, and
        // that file (with the reset times) then wins as the newer sample;
        // within the 5-minute gate the parsed text wins. Either is fresh.
        assert!(
            matches!(u.source.as_str(), "cli-usage" | "cli-cache"),
            "{u:?}"
        );
        assert!(u.age_seconds.unwrap_or(f64::MAX) < 60.0, "{u:?}");
        assert!(u.five_hour.is_some());
    }

    #[test]
    fn the_usage_commands_text_parses_to_both_windows() {
        let text = "You are currently using your subscription to power your Claude Code usage\n\nCurrent session: 26% used · resets Sep 18 at 5am (America/Los_Angeles)\nCurrent week (all models): 58% used · resets Sep 23 at 3am (America/Los_Angeles)\nCurrent week (Fable): 24% used · resets Sep 23 at 3am (America/Los_Angeles)\n";
        let s = super::parse_usage_text(text, 1_000).expect("parses");
        assert_eq!(s.five_hour, Some(26));
        assert_eq!(s.seven_day, Some(58));
        assert_eq!(s.sampled_at_ms, 1_000);
        assert_eq!(s.source, "cli-usage");
        assert!(super::parse_usage_text("Reply with one word.\nOK", 0).is_none());
        assert!(super::USAGE_ARGS.contains(&"--max-turns"));
    }

    use super::*;
    use std::fs;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "nightloom-plan-usage-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn desktop_file(d: &Path, t: i64, fh: u64, sd: u64) -> PathBuf {
        let p = d.join("plan-usage-history.json");
        fs::write(
            &p,
            format!(r#"{{"version":1,"samples":[{{"t":1,"u":{{"fh":1,"sd":1}}}},{{"t":{t},"org":"x","u":{{"fh":{fh},"sd":{sd}}}}}]}}"#),
        )
        .unwrap();
        p
    }

    fn cli_file(d: &Path, fetched: i64, fh: &str, sd: &str) -> PathBuf {
        let p = d.join(".claude.json");
        fs::write(
            &p,
            format!(
                r#"{{"other":1,"cachedUsageUtilization":{{"fetchedAtMs":{fetched},"utilization":{{"five_hour":{{"utilization":{fh},"resets_at":"2026-09-15T03:40:00+00:00"}},"seven_day":{{"utilization":{sd},"resets_at":"2026-09-16T10:00:00+00:00"}},"limits":[]}}}}}}"#
            ),
        )
        .unwrap();
        p
    }

    /// The desktop sample is newer: its figures win, the CLI's reset times
    /// come along, and a 22-minute-old sample is stale.
    #[test]
    fn newer_desktop_sample_wins_and_borrows_the_reset_times() {
        let d = dir("desktop-wins");
        let now = 1_789_544_000_000;
        let desk = desktop_file(&d, now - 22 * 60 * 1000, 42, 82);
        let cli = cli_file(&d, now - 30 * 60 * 60 * 1000, "52", "67");
        let u = read_from(&desk, &cli, now);
        assert_eq!(u.source, "desktop");
        assert_eq!(u.five_hour, Some(42));
        assert_eq!(u.seven_day, Some(82));
        assert!(u.stale, "22 minutes is past the 20-minute line");
        assert_eq!(u.age_seconds, Some(22.0 * 60.0));
        assert_eq!(
            u.five_hour_resets_at.as_deref(),
            Some("2026-09-15T03:40:00+00:00")
        );
        assert_eq!(
            u.seven_day_resets_at.as_deref(),
            Some("2026-09-16T10:00:00+00:00")
        );
    }

    /// The CLI cache is newer (a `/usage` just ran): it wins, and a
    /// five-minute-old reading is not stale.
    #[test]
    fn newer_cli_cache_wins() {
        let d = dir("cli-wins");
        let now = 1_789_544_000_000;
        let desk = desktop_file(&d, now - 40 * 60 * 1000, 42, 82);
        let cli = cli_file(&d, now - 5 * 60 * 1000, "52", "67");
        let u = read_from(&desk, &cli, now);
        assert_eq!(u.source, "cli-cache");
        assert_eq!(u.five_hour, Some(52));
        assert_eq!(u.seven_day, Some(67));
        assert!(!u.stale);
    }

    /// A CLI record with a null five-hour figure does not win on recency
    /// alone; its reset time is still borrowed.
    #[test]
    fn a_cli_record_without_a_percentage_yields_to_the_desktop_sample() {
        let d = dir("cli-null");
        let now = 1_789_544_000_000;
        let desk = desktop_file(&d, now - 60 * 1000, 42, 82);
        let cli = cli_file(&d, now, "null", "null");
        let u = read_from(&desk, &cli, now);
        assert_eq!(u.source, "desktop");
        assert_eq!(u.five_hour, Some(42));
        assert_eq!(
            u.five_hour_resets_at.as_deref(),
            Some("2026-09-15T03:40:00+00:00")
        );
    }

    /// Neither file: `none`, stale, no figures, no error.
    #[test]
    fn no_files_reads_as_none() {
        let d = dir("none");
        let u = read_from(&d.join("missing.json"), &d.join("missing2.json"), 0);
        assert_eq!(u.source, "none");
        assert!(u.stale);
        assert_eq!(u.five_hour, None);
        assert_eq!(u.age_seconds, None);
    }

    /// A malformed desktop file costs that source, not the reading.
    #[test]
    fn a_broken_desktop_file_falls_back_to_the_cache() {
        let d = dir("broken");
        let desk = d.join("plan-usage-history.json");
        fs::write(&desk, "{not json").unwrap();
        let now = 1_789_544_000_000;
        let cli = cli_file(&d, now - 60 * 1000, "12", "34");
        let u = read_from(&desk, &cli, now);
        assert_eq!(u.source, "cli-cache");
        assert_eq!(u.five_hour, Some(12));
    }
}
