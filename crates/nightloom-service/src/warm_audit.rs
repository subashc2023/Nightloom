//! Did the chats that were warm when this Mac slept stay warm? (nightshift
//! item 1270, his ask 2026-12-14: test keep-warm over time, not only at
//! the one moment he noticed.)
//!
//! The desktop shell (`apps/desktop/src-tauri/src/warm_audit.rs`) keeps a
//! snapshot of the chats whose cache is warm, and at a wake turns each into
//! a [`Case`]: when the Mac slept and woke, and until when keep-warm had
//! promised the cache (`promised_until_ms`, its warm-until at the sleep).
//! His first send in that chat after the wake fills in what the chip said
//! as it went out ([`Case::chip_warm`]), the away server's and the Mac's
//! pings over the gap (from the chat's `keep-warm.jsonl`, which the wake's
//! heartbeat has pulled the server's lines into), and the send's own first
//! round read — the truth. [`judge`] gives the verdict; the line goes to
//! `<config>/logs/warm-audit.jsonl` and [`summary`] reads the last lid
//! closes back.
//!
//! Read-only on his data: it reads keep-warm's status, the ping lines and
//! the turn's usage figures, never a message. It writes only its own two
//! files.

use crate::keep_warm::PingLine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The finished cases, one JSON line each, in `<config>/logs/`.
pub const FILE: &str = "warm-audit.jsonl";
/// The cases still waiting on his first send, in `<config>/`.
pub const PENDING_FILE: &str = "warm-audit-pending.json";
/// A sleep shorter than this is not a lid close worth a case.
pub const MIN_SLEEP_MS: i64 = 5 * 60_000;
/// A case with no send this long after its wake is closed unsent.
pub const STALE_MS: i64 = 24 * 3_600_000;
/// How many lid closes [`summary`] reads back.
pub const SUMMARY_WAKES: usize = 7;

/// What happened to one chat over one sleep.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// His send read the cache, and the chip said warm.
    StayedWarm,
    /// His send read the cache, but the chip said cold (a display bug).
    ShownCold,
    /// His send missed the cache.
    WentCold,
    /// No send within [`STALE_MS`]: the pings are recorded, no verdict.
    NotSent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Case {
    pub chat: String,
    /// The chat's keep-warm folder (`…/ask/<chat>`), for its ping lines.
    pub dir: PathBuf,
    pub slept_ms: i64,
    pub woke_ms: i64,
    /// Keep-warm's warm-until at the sleep: the last ping the rule allows
    /// plus the hour.
    pub promised_until_ms: i64,
    /// The promise reached past the wake: the cache should have been warm
    /// when he came back. Only these can raise an alert.
    pub expected: bool,
    /// What keep-warm's status (the chip's source) said as his first send
    /// went out: warm-until still ahead.
    #[serde(default)]
    pub chip_warm: Option<bool>,
    #[serde(default)]
    pub sent_ms: Option<i64>,
    /// Pings over the gap (sleep to send), by the away server and by Mac.
    #[serde(default)]
    pub away_pings: u32,
    #[serde(default)]
    pub away_hits: u32,
    #[serde(default)]
    pub mac_pings: u32,
    #[serde(default)]
    pub mac_hits: u32,
    /// His send's first round: what it read, and the context it resumed.
    #[serde(default)]
    pub read: Option<u64>,
    #[serde(default)]
    pub context: Option<u64>,
    #[serde(default)]
    pub verdict: Option<Verdict>,
    /// Why, in words, for a cold one.
    #[serde(default)]
    pub why: Option<String>,
}

/// One chat warm at a moment: keep-warm's promise for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Warm {
    pub chat: String,
    pub dir: PathBuf,
    pub warm_until_ms: i64,
}

/// The wake: a case for each chat that was warm at the sleep. `None` for
/// a sleep too short to count.
pub fn on_wake(warm_at_sleep: &[Warm], slept_ms: i64, woke_ms: i64) -> Vec<Case> {
    if woke_ms - slept_ms < MIN_SLEEP_MS {
        return Vec::new();
    }
    warm_at_sleep
        .iter()
        .filter(|w| w.warm_until_ms > slept_ms)
        .map(|w| Case {
            chat: w.chat.clone(),
            dir: w.dir.clone(),
            slept_ms,
            woke_ms,
            promised_until_ms: w.warm_until_ms,
            expected: w.warm_until_ms > woke_ms,
            chip_warm: None,
            sent_ms: None,
            away_pings: 0,
            away_hits: 0,
            mac_pings: 0,
            mac_hits: 0,
            read: None,
            context: None,
            verdict: None,
            why: None,
        })
        .collect()
}

/// Count the pings in `lines` sent over the case's gap (sleep to `until`).
pub fn count_pings(case: &mut Case, lines: &[PingLine], until: i64) {
    let (mut ap, mut ah, mut mp, mut mh) = (0, 0, 0, 0);
    for l in lines
        .iter()
        .filter(|l| l.sent_ms >= case.slept_ms && l.sent_ms <= until)
    {
        if l.by_fly() {
            ap += 1;
            ah += u32::from(l.hit);
        } else {
            mp += 1;
            mh += u32::from(l.hit);
        }
    }
    (
        case.away_pings,
        case.away_hits,
        case.mac_pings,
        case.mac_hits,
    ) = (ap, ah, mp, mh);
}

/// The verdict for a case whose send is known. A read of at least half
/// the context resumed is a hit (a ping's rule, `keep_warm::Registry::done`).
pub fn judge(case: &mut Case) {
    let (Some(read), Some(context)) = (case.read, case.context) else {
        return;
    };
    let hit = read.saturating_mul(2) >= context;
    if hit {
        case.verdict = Some(if case.chip_warm == Some(false) {
            Verdict::ShownCold
        } else {
            Verdict::StayedWarm
        });
        case.why = (case.verdict == Some(Verdict::ShownCold)).then(|| {
            "the chip said cold, but the send read the cache (the chip did not learn of the pings)"
                .to_string()
        });
        return;
    }
    case.verdict = Some(Verdict::WentCold);
    case.why = Some(
        if !case.expected {
            "keep-warm's run ended before the wake (its cap or his sleep), as designed"
        } else if case.away_pings + case.mac_pings == 0 {
            "nothing pinged it over the gap (Away never pinged)"
        } else if case.away_hits + case.mac_hits < case.away_pings + case.mac_pings {
            "the pings over the gap missed (their prefix did not match)"
        } else {
            "the pings hit, but his send missed (its prefix changed since)"
        }
        .to_string(),
    );
}

/// The toast for a finished case, only when a chat that should have stayed
/// warm did not, or was warm and shown cold. `name` is the chat's title.
pub fn alert(case: &Case, name: &str) -> Option<String> {
    match case.verdict {
        Some(Verdict::ShownCold) => Some(format!(
            "Keep-warm check: “{name}” was warm after the lid close but showed cold"
        )),
        Some(Verdict::WentCold) if case.expected => Some(format!(
            "Keep-warm check: “{name}” went cold over the lid close — {}",
            case.why.as_deref().unwrap_or("why unknown")
        )),
        _ => None,
    }
}

/// The last [`SUMMARY_WAKES`] lid closes, in one line.
pub fn summary(cases: &[Case]) -> String {
    let mut wakes: Vec<i64> = cases.iter().map(|c| c.woke_ms).collect();
    wakes.sort_unstable();
    wakes.dedup();
    let keep: Vec<i64> = wakes.iter().rev().take(SUMMARY_WAKES).copied().collect();
    let recent: Vec<&Case> = cases.iter().filter(|c| keep.contains(&c.woke_ms)).collect();
    let n = recent.len();
    let count = |v: Verdict| {
        recent
            .iter()
            .filter(|c| c.verdict == Some(v.clone()))
            .count()
    };
    let stayed = count(Verdict::StayedWarm);
    let shown = count(Verdict::ShownCold);
    let cold: Vec<&&Case> = recent
        .iter()
        .filter(|c| c.verdict == Some(Verdict::WentCold))
        .collect();
    let unsent = count(Verdict::NotSent);
    let mut whys: Vec<(String, usize)> = Vec::new();
    for c in &cold {
        let w = c.why.clone().unwrap_or_default();
        match whys.iter_mut().find(|(x, _)| *x == w) {
            Some((_, k)) => *k += 1,
            None => whys.push((w, 1)),
        }
    }
    let why = if whys.is_empty() {
        String::new()
    } else {
        format!(
            " ({})",
            whys.iter()
                .map(|(w, k)| format!("{k}× {w}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    };
    format!(
        "last {} lid closes: {n} chats warm at sleep, {stayed} stayed warm, {shown} wrongly shown cold, {} really went cold{why}, {unsent} not sent to since",
        keep.len(),
        cold.len()
    )
}

// ---------- files ----------

pub fn log_path(config: &Path) -> PathBuf {
    config.join("logs").join(FILE)
}

pub fn load_pending(config: &Path) -> Vec<Case> {
    std::fs::read_to_string(config.join(PENDING_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_pending(config: &Path, cases: &[Case]) {
    if let Ok(s) = serde_json::to_string(cases) {
        let path = config.join(PENDING_FILE);
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn append(config: &Path, case: &Case) {
    use std::io::Write as _;
    let path = log_path(config);
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let (Ok(line), Ok(mut f)) = (
        serde_json::to_string(case),
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path),
    ) {
        let _ = writeln!(f, "{line}");
    }
}

pub fn read_log(config: &Path) -> Vec<Case> {
    std::fs::read_to_string(log_path(config))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;
    const HOUR: i64 = 60 * MIN;

    fn warm(chat: &str, until: i64) -> Warm {
        Warm {
            chat: chat.into(),
            dir: PathBuf::from("/x"),
            warm_until_ms: until,
        }
    }

    fn ping(at: i64, hit: bool, fly: bool) -> PingLine {
        serde_json::from_value(serde_json::json!({
            "sent_ms": at, "cache_read": if hit {100} else {1}, "cache_write": 0,
            "input": 4, "output": 4, "context": 100, "hit": hit,
            "by": if fly { Some(crate::fly_warm::BY_FLY) } else { None },
        }))
        .unwrap()
    }

    #[test]
    fn a_wake_opens_a_case_per_warm_chat_and_marks_which_should_survive() {
        let cases = on_wake(
            &[warm("a", 8 * HOUR), warm("b", HOUR / 2), warm("gone", -1)],
            0,
            2 * HOUR,
        );
        assert_eq!(
            cases.len(),
            2,
            "a chat already cold at the sleep is no case"
        );
        assert!(cases[0].expected);
        assert!(!cases[1].expected, "its promise ended before the wake");
        assert!(
            on_wake(&[warm("a", 8 * HOUR)], 0, MIN).is_empty(),
            "too short"
        );
    }

    #[test]
    fn the_verdicts() {
        let base = || {
            let mut c = on_wake(&[warm("a", 8 * HOUR)], 0, 2 * HOUR).remove(0);
            c.context = Some(100_000);
            c
        };
        // Warm and shown warm.
        let mut c = base();
        c.chip_warm = Some(true);
        c.read = Some(99_000);
        judge(&mut c);
        assert_eq!(c.verdict, Some(Verdict::StayedWarm));
        assert_eq!(alert(&c, "x"), None);
        // Warm, shown cold: the display bug.
        let mut c = base();
        c.chip_warm = Some(false);
        c.read = Some(99_000);
        judge(&mut c);
        assert_eq!(c.verdict, Some(Verdict::ShownCold));
        assert!(alert(&c, "x").unwrap().contains("showed cold"));
        // Cold, nothing pinged.
        let mut c = base();
        c.read = Some(11_000);
        count_pings(&mut c, &[], 2 * HOUR);
        judge(&mut c);
        assert_eq!(c.verdict, Some(Verdict::WentCold));
        assert!(c.why.as_deref().unwrap().contains("Away never pinged"));
        assert!(alert(&c, "x").is_some());
        // Cold, the away pings missed.
        let mut c = base();
        c.read = Some(0);
        count_pings(
            &mut c,
            &[
                ping(HOUR, true, true),
                ping(2 * HOUR - MIN, false, true),
                ping(5 * HOUR, true, true),
            ],
            2 * HOUR,
        );
        assert_eq!(
            (c.away_pings, c.away_hits, c.mac_pings),
            (2, 1, 0),
            "the gap only"
        );
        judge(&mut c);
        assert!(c.why.as_deref().unwrap().contains("missed"));
        // Cold as designed: no alert.
        let mut c = on_wake(&[warm("b", HOUR)], 0, 2 * HOUR).remove(0);
        c.read = Some(0);
        c.context = Some(100_000);
        judge(&mut c);
        assert_eq!(c.verdict, Some(Verdict::WentCold));
        assert_eq!(alert(&c, "x"), None);
    }

    #[test]
    fn the_summary_reads_the_last_seven_lid_closes() {
        let mut all = Vec::new();
        for wake in 0..9 {
            let mut c = on_wake(
                &[warm("a", 100 * HOUR)],
                wake * 10 * HOUR,
                wake * 10 * HOUR + HOUR,
            )
            .remove(0);
            c.context = Some(100);
            c.read = Some(if wake == 8 { 0 } else { 100 });
            c.chip_warm = Some(wake != 7);
            judge(&mut c);
            all.push(c);
        }
        let s = summary(&all);
        assert_eq!(
            s,
            "last 7 lid closes: 7 chats warm at sleep, 5 stayed warm, 1 wrongly shown cold, 1 really went cold (1× nothing pinged it over the gap (Away never pinged)), 0 not sent to since"
        );
    }

    #[test]
    fn the_files_round_trip() {
        let dir = std::env::temp_dir().join(format!("nl-warm-audit-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = on_wake(&[warm("a", 8 * HOUR)], 0, HOUR).remove(0);
        save_pending(&dir, std::slice::from_ref(&c));
        assert_eq!(load_pending(&dir), vec![c.clone()]);
        append(&dir, &c);
        append(&dir, &c);
        assert_eq!(read_log(&dir).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
