//! "Home went quiet" (nightshift item 1050, design A in
//! `notes/runner-design/1050-report-2026-11-30.md`): when the morning scan
//! has not run, or ended without a page, [`GRACE_MIN`] minutes after its
//! time, Home says so once — a feed row (`quiet`) and a push to every
//! subscribed phone — instead of staying silent.
//!
//! Measured 2026-11-30: on Nov 27 and Nov 29 the scan froze in a dark wake
//! and ended hours later with no page, and nothing told him. The check is
//! code only (no model), read from the scan job's own record on every tick
//! of the jobs' clock, on whichever host runs it — the Mac (the app or the
//! background runner) and the away server for its copy. A run the other
//! host took moves the job's next time past the due one and is not quiet;
//! a skipped run (the spend guard) writes its page and is not quiet.
//!
//! Once per due time: `home/quiet.json` keeps the due time last told.
//! Still to come (design A, parts 1–3): the away server's own 8:45 AM look
//! when the Mac is asleep needs it woken on time (blocker 2395).

use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::jobs::{Job, Outcome};

/// How long past the scan's time before Home is called quiet.
pub const GRACE_MIN: i64 = 45;
const FILE: &str = "quiet.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Told {
    due: Option<DateTime<Utc>>,
}

/// The scan's time that `now` is past, when one fell in the last day.
fn due_before(job: &Job, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let due = job.next_after(now - Duration::days(1));
    (due <= now).then_some(due)
}

/// Whether the scan job is quiet at `now`: its due time and why, in his
/// words. Pure.
pub fn quiet(job: &Job, now: DateTime<Utc>) -> Option<(DateTime<Utc>, String)> {
    if job.paused {
        return None;
    }
    let due = due_before(job, now)?;
    if now < due + Duration::minutes(GRACE_MIN) {
        return None;
    }
    let local = (due.timestamp().div_euclid(60) as i32 + crate::jobs::offset_at(&job.zone(), due))
        .rem_euclid(24 * 60) as u32;
    let at = crate::jobs::clock_words(local);
    let why = if let Some(r) = job.running.as_ref() {
        // A run that only started past the grace (the Mac woke late) is
        // under way: its page, or its 30-minute stop, is the news.
        if r.started > due + Duration::minutes(GRACE_MIN) {
            return None;
        }
        let mins = (now - r.started).num_minutes();
        format!("its {at} scan has been running {mins} minutes (the Mac may have slept mid-run)")
    } else if job.last.as_ref().is_some_and(|l| l.started >= due) {
        let last = job.last.as_ref()?;
        match last.outcome {
            Outcome::Done | Outcome::Skipped => return None,
            _ => format!("its {at} scan ended without a page: {}", last.summary),
        }
    } else if job.next_run <= due {
        format!("its {at} scan has not started (the Mac may be asleep)")
    } else {
        return None;
    };
    Some((due, why))
}

/// The feed and push line.
pub fn line(why: &str) -> String {
    let mut s = format!("Home went quiet — {why}");
    if s.chars().count() > 160 {
        s = s.chars().take(159).collect::<String>() + "…";
    }
    s
}

/// Whether `due` is new to tell, marking it told. A file that cannot be
/// written still tells (a repeat beats a silence).
pub fn first_time(config: &Path, due: DateTime<Utc>) -> bool {
    let path = super::dir_in(config).join(FILE);
    let told: Told = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if told.due == Some(due) {
        return false;
    }
    if let Ok(bytes) = serde_json::to_vec(&Told { due: Some(due) }) {
        let _ = std::fs::create_dir_all(super::dir_in(config));
        let _ = std::fs::write(&path, bytes);
    }
    true
}

/// Whether this home's away server keeps a copy of `job` (its project is
/// marked "available away"; read-only).
fn away_keeps(config: &Path, job: &Job) -> bool {
    let projects = crate::project::Registry::load_in(config).projects();
    crate::sync::lease::MacAway::load(config, &projects).is_some_and(|a| a.covers(job))
}

/// One look, from the jobs' clock: the scan job of `jobs` on `host`.
pub async fn look(jobs: &crate::jobs::Jobs, host: &dyn crate::remote::Host, now: DateTime<Utc>) {
    let Some(job) = jobs
        .list()
        .into_iter()
        .map(|v| v.job)
        .find(|j| j.id == super::SCAN_JOB_ID)
    else {
        return;
    };
    let Some((due, why)) = quiet(&job, now) else {
        return;
    };
    // The home the job store lives under (`<home>/remote/jobs`), as the
    // scan's own facts are read — a test's store names its own folder.
    let Some(config) = jobs.config_dir() else {
        return;
    };
    // In a dark wake the Mac has not asked the away server about the run
    // (its claim waits): when the server keeps a copy, the server runs it
    // and says so itself — "not started" here would be a false alarm.
    if job.running.is_none()
        && job.next_run <= due
        && crate::jobs::wake::mac_in_dark_wake()
        && away_keeps(&config, &job)
    {
        return;
    }
    if !first_time(&config, due) {
        return;
    }
    let line = line(&why);
    super::append(
        &config,
        &super::FeedRow {
            at: now,
            kind: "quiet".into(),
            label: Some(super::NAME.into()),
            chat: job.chat.clone(),
            project: job.project.clone(),
            line: line.clone(),
        },
    );
    if let Some(push) = host.push() {
        // The scan's kind: its own row is the one above, and the body is
        // the line (counts and times, never a page's text).
        push.notify(crate::push::Note {
            what: crate::push::What::Scan,
            chat: job.chat.clone(),
            label: Some(super::NAME.into()),
            project: job.project.clone(),
            at_the_mac: false,
            detail: Some(line),
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::{LastRun, RunMark};

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        // 2026-11-27, Pacific (UTC-8): 8:00 AM is 16:00Z.
        DateTime::parse_from_rfc3339(&format!("2026-11-27T{h:02}:{m:02}:00Z"))
            .unwrap()
            .with_timezone(&Utc)
    }

    fn scan() -> Job {
        let dir = std::env::temp_dir().join(format!("quiet-{}", uuid::Uuid::new_v4()));
        let jobs = crate::jobs::Jobs::open_in(dir, None);
        assert!(jobs.ensure_home_scan("home-p", at(10, 0)));
        let mut j = jobs.list().into_iter().next().unwrap().job;
        j.tz = Some("America/Los_Angeles".into());
        j
    }

    fn last(started: DateTime<Utc>, outcome: Outcome, summary: &str) -> LastRun {
        let mut l: LastRun = serde_json::from_value(serde_json::json!({
            "started": started, "ended": started, "outcome": "done", "summary": summary
        }))
        .unwrap();
        l.outcome = outcome;
        l
    }

    #[test]
    fn not_started_45_minutes_past_its_time_is_quiet_and_not_before() {
        let mut j = scan();
        j.next_run = at(16, 0);
        assert!(quiet(&j, at(16, 44)).is_none(), "inside the grace");
        let (due, why) = quiet(&j, at(16, 46)).unwrap();
        assert_eq!(due, at(16, 0));
        assert_eq!(
            why,
            "its 8:00 AM scan has not started (the Mac may be asleep)"
        );
        j.paused = true;
        assert!(
            quiet(&j, at(16, 46)).is_none(),
            "a paused scan is his choice"
        );
    }

    #[test]
    fn a_frozen_run_and_a_failed_run_are_quiet_a_page_or_a_skip_is_not() {
        let mut j = scan();
        j.next_run = at(16, 0) + Duration::days(1);
        // Nov 27: started 8:36 AM in a dark wake, still running at 9:30.
        j.running =
            Some(serde_json::from_value(serde_json::json!({ "started": at(16, 36) })).unwrap());
        let _: &RunMark = j.running.as_ref().unwrap();
        assert!(
            quiet(&j, at(17, 30))
                .unwrap()
                .1
                .contains("running 54 minutes")
        );
        j.running = None;
        j.last = Some(last(
            at(16, 36),
            Outcome::Failed,
            "the run ended with no reply — open its chat",
        ));
        assert!(
            quiet(&j, at(19, 55))
                .unwrap()
                .1
                .ends_with("the run ended with no reply — open its chat")
        );
        j.last = Some(last(at(16, 0), Outcome::Done, "a page"));
        assert!(quiet(&j, at(17, 0)).is_none());
        j.last = Some(last(
            at(16, 0),
            Outcome::Skipped,
            "skipped — the weekly window was at 91%",
        ));
        assert!(quiet(&j, at(17, 0)).is_none());
    }

    #[test]
    fn a_run_that_started_late_is_under_way_not_quiet() {
        let mut j = scan();
        j.next_run = at(16, 0) + Duration::days(1);
        // The Mac woke at 9:40 AM and started the 8:00 AM scan then.
        j.running =
            Some(serde_json::from_value(serde_json::json!({ "started": at(17, 40) })).unwrap());
        assert!(quiet(&j, at(17, 45)).is_none());
    }

    #[test]
    fn a_run_the_away_server_took_is_not_quiet() {
        let mut j = scan();
        // `ran_elsewhere` moved the next run on; the last run is yesterday's.
        j.next_run = at(16, 0) + Duration::days(1);
        j.last = Some(last(at(16, 0) - Duration::days(1), Outcome::Done, "a page"));
        assert!(quiet(&j, at(17, 0)).is_none());
    }

    #[test]
    fn each_due_time_is_told_once() {
        let dir = std::env::temp_dir().join(format!("quiet-told-{}", uuid::Uuid::new_v4()));
        assert!(first_time(&dir, at(16, 0)));
        assert!(!first_time(&dir, at(16, 0)));
        assert!(first_time(&dir, at(16, 0) + Duration::days(1)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
