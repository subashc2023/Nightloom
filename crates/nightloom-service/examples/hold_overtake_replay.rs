//! Item 1276: replay the daily scoreboard on his files, one board a day at
//! 3:50 PM from a start date, chaining each board's lead history into the
//! next, and print each challenger's lead, 95% bootstrap CI over days,
//! whether the lead has grown, and whether the alert would fire.
//!
//! `cargo run -p nightloom-service --example hold_overtake_replay -- 2026-11-30 2026-12-14`
//!
//! Read-only: writes nothing; no model calls; reads ids, timestamps and
//! usage numbers only.

use chrono::{Local, NaiveDate, TimeZone};
use nightloom_service::hold_policy::{gaps, sim};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let d = |i: usize| NaiveDate::parse_from_str(&args[i], "%Y-%m-%d").expect("date");
    let (from, to) = (d(0), d(1));
    let home = std::env::var("HOME").expect("HOME");
    let config = nightloom_service::project::config_dir().expect("config dir");
    let claude = std::path::PathBuf::from(&home).join(".claude/projects");
    let active = "sleep-cut-8h";
    let mut prev: Option<sim::Scoreboard> = None;
    let mut day = from;
    while day <= to {
        let at = Local
            .from_local_datetime(&day.and_hms_opt(15, 50, 0).unwrap())
            .single()
            .expect("time");
        let now_ms = at.timestamp_millis();
        let rows = gaps::extract(&config, &claude, gaps::SINCE_S, now_ms / 1000);
        let b = sim::scoreboard(&rows, now_ms, active, None, prev.as_ref());
        let a = b.table.iter().find(|l| l.id == active).unwrap();
        println!(
            "== {day} 3:50 PM: {} moments; alert: {}",
            rows.len(),
            b.overtake.as_ref().map_or("none".to_string(), |o| format!(
                "{} lead {:+.2} CI {:+.2} to {:+.2}",
                o.challenger, o.lead, o.ci_lo, o.ci_hi
            ))
        );
        for ch in ["daypart", "sleep-cut"] {
            let l = b.table.iter().find(|l| l.id == ch).unwrap();
            let diff: Vec<f64> = l
                .days
                .iter()
                .map(|x| {
                    x.half
                        - a.days
                            .iter()
                            .find(|y| y.day == x.day)
                            .map_or(0.0, |y| y.half)
                })
                .collect();
            let ci = sim::bootstrap_ci(&diff).map_or("n/a".to_string(), |(lo, hi)| {
                format!("{lo:+.2} to {hi:+.2}")
            });
            let hist: Vec<String> = b
                .leads
                .iter()
                .filter(|p| p.challenger == ch)
                .map(|p| format!("{:+.2}", p.lead))
                .collect();
            println!(
                "   {ch}: lead {:+.2} over {} days, CI {ci}; last boards [{}]",
                l.window.half - a.window.half,
                diff.len(),
                hist.join(", ")
            );
        }
        prev = Some(b);
        day = day.succ_opt().unwrap();
    }
}
