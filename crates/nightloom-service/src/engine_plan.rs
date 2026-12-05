//! Item 1182: the ChatGPT and Gemini plans' readings, as Claude's are kept.
//!
//! Each reading the Mac takes ([`crate::codex::limits::read`],
//! [`crate::gemini::usage::read`]) passes through [`paced`], which
//!
//! 1. appends it to `<config>/<engine>-plan-readings.jsonl` (a line when a
//!    figure or reset changed, or ten minutes since — the same rule as
//!    Claude's log, [`crate::pace::worth_logging`]);
//! 2. attaches each window's pace — the same forecast as Claude's
//!    ([`crate::pace`]: his history by hour of the week, back-tested,
//!    "learning" until enough checks), each window by its own length
//!    ([`kind_for`]; a 30-day window is [`Kind::Month`]);
//! 3. keeps the reading in `<config>/<engine>-plan.json`, which `GET
//!    /api/usage` hands the phone ([`last`]).
//!
//! Account-wide figures, as Claude's are.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::codex::limits::CodexPlan;
use crate::pace::{Kind, Logged};

/// The engines with a plan read here: `codex` (ChatGPT) and `gemini`.
pub const ENGINES: [&str; 2] = ["codex", "gemini"];

/// One logged reading of one engine's plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub t: i64,
    pub w: Vec<Win>,
}

/// One window in a logged reading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Win {
    /// Its length in minutes, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub m: Option<i64>,
    /// Its label ("30 days", "week"), which tells two unknown lengths apart.
    pub l: String,
    pub p: f64,
    /// Its reset, unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<i64>,
}

fn log_name(engine: &str) -> String {
    format!("{engine}-plan-readings.jsonl")
}

fn last_name(engine: &str) -> String {
    format!("{engine}-plan.json")
}

/// The pace's window kind for a window of `minutes`: up to six hours the
/// 5-hour one, up to eight days the week, longer a month; unknown → week.
pub fn kind_for(minutes: Option<i64>) -> Kind {
    match minutes {
        Some(m) if m <= 6 * 60 => Kind::FiveHour,
        Some(m) if m > 8 * 1_440 => Kind::Month,
        _ => Kind::Week,
    }
}

fn line_of(plan: &CodexPlan) -> Line {
    Line {
        t: plan.sampled_at_ms,
        w: plan
            .windows
            .iter()
            .map(|w| Win {
                m: w.minutes,
                l: w.label.clone(),
                p: f64::from(w.used_percent),
                r: w.resets_at
                    .as_deref()
                    .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                    .map(|t| t.timestamp()),
            })
            .collect(),
    }
}

/// The log in `dir` for `engine`, oldest first.
pub fn read_log_in(dir: &Path, engine: &str) -> Vec<Line> {
    std::fs::read_to_string(dir.join(log_name(engine)))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// One window's history as Claude's log shape, in the slot its kind reads.
fn as_logged(log: &[Line], label: &str, minutes: Option<i64>, kind: Kind) -> Vec<Logged> {
    log.iter()
        .filter_map(|line| {
            let w = line.w.iter().find(|w| w.l == label && w.m == minutes)?;
            Some(if kind == Kind::FiveHour {
                Logged {
                    t: line.t,
                    fh: Some(w.p),
                    fr: w.r,
                    sd: None,
                    sr: None,
                }
            } else {
                Logged {
                    t: line.t,
                    fh: None,
                    fr: None,
                    sd: Some(w.p),
                    sr: w.r,
                }
            })
        })
        .collect()
}

/// Whether `line` adds anything after `last` (Claude's rule, per window).
fn worth(last: Option<&Line>, line: &Line) -> bool {
    let Some(l) = last else { return true };
    if line.t <= l.t {
        return false;
    }
    if line.t - l.t >= 10 * 60_000 || line.w.len() != l.w.len() {
        return true;
    }
    line.w
        .iter()
        .zip(&l.w)
        .any(|(a, b)| a.l != b.l || a.p != b.p || (a.r.is_some() && a.r != b.r))
}

/// Record `plan` in `dir`'s log for `engine`, attach each window's pace
/// from the log at `now`, and keep the result as the engine's last reading.
pub fn paced_in(dir: &Path, engine: &str, mut plan: CodexPlan, now: i64, tz: i64) -> CodexPlan {
    let mut log = read_log_in(dir, engine);
    let line = line_of(&plan);
    if worth(log.last(), &line) {
        use std::io::Write as _;
        let _ = std::fs::create_dir_all(dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(log_name(engine)))
            && let Ok(s) = serde_json::to_string(&line)
        {
            let _ = writeln!(f, "{s}");
        }
        log.push(line);
    }
    for w in &mut plan.windows {
        let kind = kind_for(w.minutes);
        let hist = as_logged(&log, &w.label, w.minutes, kind);
        w.pace = crate::pace::window_pace(&hist, kind, now, tz);
    }
    if let Ok(s) = serde_json::to_string(&plan) {
        let path = dir.join(last_name(engine));
        let tmp = dir.join(format!("{}.tmp", last_name(engine)));
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
    plan
}

/// [`paced_in`] in the config dir, now. Tests leave the real dir alone.
pub fn paced(engine: &str, plan: CodexPlan) -> CodexPlan {
    if cfg!(test) {
        return plan;
    }
    let Some(dir) = crate::project::config_dir() else {
        return plan;
    };
    let now = chrono::Utc::now().timestamp_millis();
    paced_in(&dir, engine, plan, now, crate::pace::local_offset_secs())
}

/// The engine's last reading in `dir`, as JSON, for the phone; `None` when
/// none was taken or its every window has reset since (never a stale
/// figure dressed as current).
pub fn last_in(dir: &Path, engine: &str, now_ms: i64) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(dir.join(last_name(engine))).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let windows = v.get("windows")?.as_array()?;
    let live = windows.iter().any(|w| {
        w.get("resets_at")
            .and_then(serde_json::Value::as_str)
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .is_none_or(|t| t.timestamp_millis() > now_ms)
    });
    (!windows.is_empty() && live).then_some(v)
}

/// Every engine's last reading (`{"codex": …, "gemini": …}`, absent ones
/// left out), for `GET /api/usage`.
pub fn last() -> serde_json::Value {
    let mut map = serde_json::Map::new();
    if let Some(dir) = crate::project::config_dir() {
        let now = chrono::Utc::now().timestamp_millis();
        for e in ENGINES {
            if let Some(v) = last_in(&dir, e, now) {
                map.insert(e.to_string(), v);
            }
        }
    }
    serde_json::Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::limits::PlanWindow;

    const H: i64 = 3_600_000;

    fn plan(t: i64, pct: u8, reset_s: i64) -> CodexPlan {
        CodexPlan {
            windows: vec![PlanWindow {
                label: "30 days".into(),
                minutes: Some(43_200),
                used_percent: pct,
                resets_at: crate::codex::limits::rfc3339(reset_s),
                pace: None,
            }],
            plan: Some("free".into()),
            limit_reached: false,
            sampled_at_ms: t,
        }
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("nl-engine-plan-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn windows_map_to_the_pace_kind_of_their_own_length() {
        assert_eq!(kind_for(Some(300)), Kind::FiveHour);
        assert_eq!(kind_for(Some(10_080)), Kind::Week);
        assert_eq!(kind_for(Some(1_440)), Kind::Week);
        assert_eq!(kind_for(Some(43_200)), Kind::Month);
        assert_eq!(kind_for(None), Kind::Week);
    }

    #[test]
    fn a_30_day_window_logs_paces_and_is_kept_for_the_phone() {
        let d = scratch("month");
        let t0 = 1_800_000_000_000_i64;
        let reset = t0 / 1000 + 20 * 24 * 3600;
        // Ten days of readings, 1 point every 6 hours: one log line each.
        let mut last = None;
        for i in 0..40 {
            let t = t0 + i * 6 * H;
            last = Some(paced_in(&d, "codex", plan(t, (i / 4) as u8, reset), t, 0));
        }
        let log = read_log_in(&d, "codex");
        assert_eq!(log.len(), 40);
        let p = last.unwrap();
        let pace = p.windows[0].pace.as_ref().expect("a pace");
        assert_eq!(pace.window, "month");
        assert_eq!(pace.pct, 9.0);
        assert!(pace.end_pct >= 9.0, "{}", pace.end_pct);
        // One window of ten days was never cut at seven (Week's length).
        assert_eq!(pace.readings, 40);
        // The phone's copy: there while the window is open, gone once it reset.
        let now = t0 + 39 * 6 * H;
        assert!(last_in(&d, "codex", now).is_some());
        assert!(last_in(&d, "codex", reset * 1000 + 1).is_none());
        assert!(last_in(&d, "gemini", now).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_unchanged_reading_within_ten_minutes_is_not_logged_again() {
        let d = scratch("dedup");
        let t0 = 1_800_000_000_000_i64;
        paced_in(&d, "gemini", plan(t0, 5, t0 / 1000 + 3600 * 24), t0, 0);
        paced_in(
            &d,
            "gemini",
            plan(t0 + 60_000, 5, t0 / 1000 + 3600 * 24),
            t0,
            0,
        );
        assert_eq!(read_log_in(&d, "gemini").len(), 1);
        paced_in(
            &d,
            "gemini",
            plan(t0 + 120_000, 6, t0 / 1000 + 3600 * 24),
            t0,
            0,
        );
        paced_in(
            &d,
            "gemini",
            plan(t0 + 13 * 60_000, 6, t0 / 1000 + 3600 * 24),
            t0,
            0,
        );
        assert_eq!(read_log_in(&d, "gemini").len(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }
}
