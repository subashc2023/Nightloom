//! The rolling summary (nightshift item 1271r; the test is 1247's fair run,
//! arm R, `notes/runner-design/1247-bias-audit-2026-12-15.md` §Verdict: it
//! passes the recall gate at 150k and 200k where today's one-shot summary
//! fails at 150k by a hair).
//!
//! **What arm R did, and so what this does.** No new prompt: the crate's
//! own compaction ([`plan_with`] then [`Plan::finish_with`], strict) run
//! again and again into one folder — a first ledger once the chat passes
//! [`START_AT`], then a merge of the new turns every [`EVERY`] of his
//! sends — and at the cut one last merge of the turns since the last fold.
//! Here that folder is a shadow, `<workspace>/.nightloom/rolling/<chat>/`
//! ([`dir`]), which the chat never lives on and is never told to search;
//! it is deleted when found outdated and after every real compaction
//! ([`clear`]). Folds run in the background (the shell's clock); nothing
//! here sends a request.
//!
//! **At a compaction** ([`apply`]): when the shadow is current (its newest
//! fold read the chat at most [`EVERY`] sends ago) and still matches the
//! chat (same CLI session, the real folder as it was when the shadow was
//! seeded, every folded turn still in the session file), the compaction's
//! request becomes the merge of the unfolded tail into the shadow's ledger
//! — arm R's last fold — instead of a ledger of the whole span. The real
//! folder is then written exactly as any compaction writes it (its own
//! record, his messages, working set, last exchange, seed). Otherwise the
//! compaction is today's one-shot, unchanged.
//!
//! **Stale shadows** reseed: the next fold copies the real folder as the
//! chat lives on it (record, ids and his messages up to its live
//! compaction, its ledger, its next turn id) into the shadow, so the turn
//! ids the shadow writes are the ones the real record will use.

use super::{CompactError, Folder, Plan, State, first_lines, plan_with};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt::Display;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::TimeZone;

/// The context, in tokens, from which a chat keeps a rolling summary
/// (arm R: the first ledger at his first send at or past 50k).
pub const START_AT: u64 = 50_000;

/// His sends between folds (arm R: a fold every 3rd send). A compaction
/// uses the summary only when its newest fold is at most this many sends
/// old.
pub const EVERY: u64 = 3;

/// The shadows' folder, beside the compaction folders
/// (`<workspace>/.nightloom/rolling/<chat id>/`) — never inside the folder
/// a compacted chat is told to search (review 2026-12-16, must-fix 1: a
/// stale shadow there held turn ids of another branch of his history).
pub const DIR: &str = "rolling";

/// The shadow's own notes.
const META: &str = "rolling.json";

/// Every shadow's files are read and written under this, so a compaction
/// reads a fold's result whole or not at all. Held only for file work,
/// never across a request.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|p| p.into_inner())
}

/// The shadow folder of the chat whose compaction folder is `real`
/// (`<workspace>/.nightloom/compact/<chat>/` → `<workspace>/.nightloom/rolling/<chat>/`).
pub fn dir(real: &Path) -> PathBuf {
    match (real.parent().and_then(Path::parent), real.file_name()) {
        (Some(root), Some(name)) => root.join(DIR).join(name),
        _ => real.with_extension(DIR),
    }
}

/// Delete the chat's shadow (after every real compaction, and whenever it
/// is found outdated): nothing of it outlives the chat it matched.
pub fn clear(real: &Path) {
    let _g = lock();
    clear_locked(real);
}

fn clear_locked(real: &Path) {
    let d = dir(real);
    if d.exists() {
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// [`finish_fold`]'s error when another fold or a reseed moved the shadow
/// first (benign: no retry wait).
pub const MOVED: &str = "the rolling summary moved while this fold ran";

/// The real folder as the shadow was seeded from it; any change (a
/// compaction, an Undo, a rewind that lifted one, his edit of the ledger)
/// makes the shadow stale.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub compactions: usize,
    pub next_turn: u32,
    pub k: usize,
    pub ids: Option<usize>,
    pub his: Option<usize>,
    /// A hash of the ledger the chat lives on (`None`: none).
    pub ledger: Option<u64>,
}

/// What the shadow remembers (`rolling.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    /// The CLI session the shadow folds.
    pub session: String,
    pub base: Mark,
    /// Lines of `record-ids.txt` copied from the real folder at the seed;
    /// the lines after them are the turns the folds took in.
    pub seeded_ids: usize,
    /// His sends (the chat log's messages) when the newest fold read the
    /// chat; `None` before the first fold.
    pub his_at_fold: Option<u64>,
    /// His sends when a fold last failed (the next try waits [`EVERY`]).
    pub tried_his: Option<u64>,
    pub folds: u32,
}

/// What [`apply`] did to a compaction's plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rolled {
    /// The folds the summary was built from.
    pub folds: u32,
    /// The unfolded tail's turns (0 with `empty_tail`).
    pub tail_turns: u32,
    /// The summary already covers every turn: no request is needed, the
    /// shadow's ledger is the ledger.
    pub empty_tail: bool,
}

fn hash(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn mark(real: &Folder) -> Mark {
    let state = real.state();
    let base = real.base();
    Mark {
        compactions: state.compactions.len(),
        next_turn: state.next_turn,
        k: base.k,
        ids: base.ids,
        his: base.his,
        ledger: base.ledger.as_deref().map(hash),
    }
}

/// The shadow's notes, if any.
pub fn load(real: &Path) -> Option<Meta> {
    std::fs::read_to_string(dir(real).join(META))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn save(real: &Path, meta: &Meta) -> Result<(), CompactError> {
    let json = serde_json::to_string_pretty(meta).map_err(|e| CompactError::Io(e.to_string()))?;
    std::fs::write(dir(real).join(META), json)
        .map_err(|e| CompactError::Io(format!("the rolling summary's notes: {e}")))
}

/// The CLI uuids in a session file's text.
fn uuids(jsonl: &str) -> HashSet<String> {
    jsonl
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|o| o.get("uuid").and_then(|u| u.as_str()).map(str::to_string))
        .collect()
}

/// The shadow's notes when it still matches the chat: the same session,
/// the real folder unchanged since the seed, and every turn the folds took
/// in still in the session file (a rewind that cut one makes it stale).
fn fresh(real: &Folder, session: &str, jsonl: &str) -> Option<Meta> {
    let meta = load(&real.dir).filter(|m| m.session == session && m.base == mark(real))?;
    let ids = std::fs::read_to_string(Folder::new(dir(&real.dir)).ids()).unwrap_or_default();
    let folded: Vec<&str> = ids.lines().skip(meta.seeded_ids).collect();
    if !folded.is_empty() {
        let have = uuids(jsonl);
        if folded.iter().any(|u| !have.contains(*u)) {
            return None;
        }
    }
    Some(meta)
}

/// Start the shadow over from the real folder as the chat lives on it.
fn reseed(real: &Folder, session: &str) -> Result<Meta, CompactError> {
    let io = |e: std::io::Error| CompactError::Io(format!("the rolling summary's folder: {e}"));
    let d = dir(&real.dir);
    if d.exists() {
        std::fs::remove_dir_all(&d).map_err(io)?;
    }
    std::fs::create_dir_all(&d).map_err(io)?;
    // Re-review B: ignored by git before any of his history is copied in.
    if let Some(root) = d.parent() {
        let ignore = root.join(".gitignore");
        if !ignore.exists() {
            std::fs::write(&ignore, "*\n").map_err(io)?;
        }
    }
    let shadow = Folder::new(&d);
    let base = real.base();
    let state = real.state();
    if let Ok(text) = std::fs::read_to_string(real.record()) {
        std::fs::write(shadow.record(), text).map_err(io)?;
    }
    let cut = |text: String, n: Option<usize>| -> (String, usize) {
        let lines = first_lines(&text, n);
        let count = lines.len();
        if lines.is_empty() {
            (String::new(), 0)
        } else {
            (format!("{}\n", lines.join("\n")), count)
        }
    };
    let (ids, seeded_ids) = cut(
        std::fs::read_to_string(real.ids()).unwrap_or_default(),
        base.ids,
    );
    std::fs::write(shadow.ids(), ids).map_err(io)?;
    let (his, _) = cut(
        std::fs::read_to_string(real.his()).unwrap_or_default(),
        base.his,
    );
    std::fs::write(shadow.his(), his).map_err(io)?;
    if let Some(ledger) = &base.ledger {
        std::fs::write(shadow.ledger(), ledger).map_err(io)?;
    }
    let seeded = State {
        next_turn: state.next_turn,
        compactions: state.compactions[..base.k.min(state.compactions.len())].to_vec(),
    };
    let json =
        serde_json::to_string_pretty(&seeded).map_err(|e| CompactError::Io(e.to_string()))?;
    std::fs::write(shadow.state_path(), json).map_err(io)?;
    let meta = Meta {
        session: session.to_string(),
        base: mark(real),
        seeded_ids,
        ..Meta::default()
    };
    save(&real.dir, &meta)?;
    Ok(meta)
}

/// Whether a fold is due: the chat at or past [`START_AT`], and [`EVERY`]
/// of his sends since the newest fold or failed try (the first fold at
/// once).
pub fn due(meta: Option<&Meta>, context: u64, his_now: u64) -> bool {
    if context < START_AT {
        return false;
    }
    let last = meta.and_then(|m| m.his_at_fold.max(m.tried_his));
    last.is_none_or(|l| his_now.saturating_sub(l) >= EVERY)
}

/// One fold prepared: the shadow's plan (its request is the first ledger
/// or the merge, exactly as a compaction's), nothing written yet.
pub struct Fold {
    pub plan: Plan,
    meta: Meta,
    his_now: u64,
    real: PathBuf,
    at: (usize, u32),
}

/// Prepare a fold of the chat on CLI session `session` whose real folder
/// is `real`, if one is due (`None`: not due, or nothing new). A stale
/// shadow is reseeded first.
#[allow(clippy::too_many_arguments)]
pub fn plan_fold<Tz: TimeZone>(
    real: &Folder,
    session: &str,
    jsonl: &str,
    helpers: &[String],
    context: u64,
    his_now: u64,
    tz: &Tz,
) -> Result<Option<Fold>, CompactError>
where
    Tz::Offset: Display,
{
    if context < START_AT {
        return Ok(None);
    }
    let _g = lock();
    let meta = match fresh(real, session, jsonl) {
        Some(m) => m,
        None => reseed(real, session)?,
    };
    if !due(Some(&meta), context, his_now) {
        return Ok(None);
    }
    let plan = match plan_with(Folder::new(dir(&real.dir)), jsonl, helpers, tz) {
        Ok(p) => p,
        Err(CompactError::NothingNew) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(Some(Fold {
        at: (plan.state.compactions.len(), plan.state.next_turn),
        plan,
        meta,
        his_now,
        real: real.dir.clone(),
    }))
}

/// Write a fold once its reply is in (strict: all five sections). Writes
/// nothing if the shadow moved meanwhile (another fold, a reseed).
pub fn finish_fold(fold: Fold, reply: &str, chat_id: &str) -> Result<(), CompactError> {
    let _g = lock();
    let shadow = Folder::new(dir(&fold.real));
    let state = shadow.state();
    if load(&fold.real).as_ref() != Some(&fold.meta)
        || (state.compactions.len(), state.next_turn) != fold.at
    {
        return Err(CompactError::Io(MOVED.into()));
    }
    let Fold {
        plan,
        mut meta,
        his_now,
        real,
        ..
    } = fold;
    // Review 2026-12-16 (2): a write that fails (disk full, permissions)
    // waits [`EVERY`] sends like a failed request, not every reply.
    let session = meta.session.clone();
    let written = plan
        .finish_with(reply, &meta.session, chat_id, true)
        .and_then(|_| {
            meta.his_at_fold = Some(his_now);
            meta.folds += 1;
            save(&real, &meta)
        });
    if written.is_err() {
        note_failed_locked(&real, &session, his_now);
    }
    written
}

/// A fold's request failed: the next try waits [`EVERY`] sends.
pub fn note_failed(real: &Path, session: &str, his_now: u64) {
    let _g = lock();
    note_failed_locked(real, session, his_now);
}

fn note_failed_locked(real: &Path, session: &str, his_now: u64) {
    if let Some(mut meta) = load(real).filter(|m| m.session == session) {
        meta.tried_his = Some(his_now);
        let _ = save(real, &meta);
    }
}

/// Switch a compaction's `plan` (made on the real folder by [`plan_with`])
/// to the rolling summary when it is current: its request becomes the
/// merge of the unfolded tail into the shadow's ledger (or none, when the
/// shadow covers every turn). `None`: left as it was, today's one-shot.
pub fn apply<Tz: TimeZone>(
    plan: &mut Plan,
    session: &str,
    jsonl: &str,
    helpers: &[String],
    his_now: u64,
    tz: &Tz,
) -> Option<Rolled>
where
    Tz::Offset: Display,
{
    let _g = lock();
    let Some(meta) = fresh(&plan.folder, session, jsonl) else {
        // Outdated (or none): it can never be used, so it is not kept.
        clear_locked(&plan.folder.dir);
        return None;
    };
    let at = meta.his_at_fold?;
    if his_now.saturating_sub(at) > EVERY {
        return None;
    }
    let shadow = Folder::new(dir(&plan.folder.dir));
    let ledger = shadow.current_ledger()?;
    let shadow_next = shadow.state().next_turn;
    let rolled = match plan_with(shadow, jsonl, helpers, tz) {
        // The shadow numbers its turns as the real record will: the tail
        // ends where the real span ends.
        Ok(tail) if tail.span.next_turn == plan.span.next_turn => {
            plan.request = tail.request;
            Rolled {
                folds: meta.folds,
                tail_turns: tail.span.next_turn - tail.span.first_turn,
                empty_tail: false,
            }
        }
        Err(CompactError::NothingNew) if shadow_next == plan.span.next_turn => {
            plan.request = String::new();
            Rolled {
                folds: meta.folds,
                tail_turns: 0,
                empty_tail: true,
            }
        }
        _ => return None,
    };
    plan.old_ledger = Some(ledger);
    plan.rolling = Some(rolled.clone());
    Some(rolled)
}

#[cfg(test)]
mod tests {
    use super::super::{LEDGER_PROMPT, MERGE_PROMPT, plan};
    use super::*;
    use chrono::FixedOffset;

    fn pst() -> FixedOffset {
        FixedOffset::west_opt(8 * 3600).unwrap()
    }

    fn scratch() -> PathBuf {
        let tmp = std::env::temp_dir().join(format!("nightloom-rolling-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        tmp
    }

    /// A CLI session of `n` exchanges: his message `ask i`, the reply `done i`.
    fn session(n: u32) -> String {
        (1..=n)
            .flat_map(|i| {
                [
                    serde_json::json!({"type":"user","uuid":format!("u{i}"),
                        "timestamp":format!("2026-12-15T20:{i:02}:00Z"),
                        "message":{"role":"user","content":format!("ask {i}")}})
                    .to_string(),
                    serde_json::json!({"type":"assistant","uuid":format!("a{i}"),
                        "timestamp":format!("2026-12-15T20:{i:02}:30Z"),
                        "message":{"role":"assistant","content":[{"type":"text","text":format!("done {i}")}]}})
                    .to_string(),
                ]
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A strict reply (all five sections) naming `what`.
    fn reply(what: &str) -> String {
        format!(
            "## 1. Now\n{what} is current.\n\n## 2. His standing instructions from this chat\nnone\n\n## 3. Topics\n- **{what}: a topic**\n  - State now: noted (T0001)\n\n## 4. Things said once\n- none\n\n## 5. Open questions\n- none\n"
        )
    }

    /// Fold the chat as it stands after `n` exchanges (his sends = `n`).
    fn fold_at(real: &Path, n: u32, what: &str) -> bool {
        match plan_fold(
            &Folder::new(real),
            "s-1",
            &session(n),
            &[],
            60_000,
            n as u64,
            &pst(),
        )
        .unwrap()
        {
            Some(f) => {
                finish_fold(f, &reply(what), "chat-1").unwrap();
                true
            }
            None => false,
        }
    }

    #[test]
    fn folds_start_at_50k_and_come_every_third_send() {
        assert!(!due(None, START_AT - 1, 1), "under 50k: no summary");
        assert!(due(None, START_AT, 1), "the first at once");
        let m = Meta {
            his_at_fold: Some(4),
            ..Meta::default()
        };
        assert!(!due(Some(&m), 90_000, 6));
        assert!(due(Some(&m), 90_000, 7), "three sends after the fold");
        let failed = Meta {
            his_at_fold: Some(4),
            tried_his: Some(7),
            ..Meta::default()
        };
        assert!(!due(Some(&failed), 90_000, 8), "a failed try waits too");
        assert!(due(Some(&failed), 90_000, 10));
    }

    /// Arm R end to end: a first ledger, a fold three sends later, and the
    /// compaction merges only the unfolded tail into the summary.
    #[test]
    fn a_current_summary_makes_the_compaction_a_merge_of_the_tail() {
        let tmp = scratch();
        let real = tmp.join("compact/c");
        assert!(fold_at(&real, 1, "first"));
        assert!(!fold_at(&real, 3, "early"), "two sends: not due");
        assert!(fold_at(&real, 4, "second"));
        let shadow = Folder::new(dir(&real));
        assert_eq!(shadow.state().compactions.len(), 2);
        assert_eq!(shadow.state().compactions[1].mode, "merge");

        let jsonl = session(6);
        let mut p = plan(Folder::new(&real), &jsonl, &pst()).unwrap();
        assert!(p.request.starts_with(LEDGER_PROMPT.trim_end_matches('\n')));
        let rolled = apply(&mut p, "s-1", &jsonl, &[], 6, &pst()).expect("current");
        assert_eq!(
            rolled,
            Rolled {
                folds: 2,
                tail_turns: 4,
                empty_tail: false
            }
        );
        assert!(p.request.starts_with(MERGE_PROMPT), "the tail is merged");
        assert!(p.request.contains("- **second: a topic**"));
        assert!(
            p.request.contains("T0009 HIM [") && p.request.contains("T0012 AGENT ["),
            "the tail's turns, numbered as the real record numbers them: {}",
            p.request
        );
        assert!(
            !p.request.contains("T0008 AGENT ["),
            "folded turns are not sent again"
        );
        assert_eq!(p.span.first_turn, 1, "the real record gets every turn");
        let done = p
            .finish_with(&reply("tail"), "s-1", "chat-1", true)
            .unwrap();
        assert_eq!(done.turn, "T0012");
        let ledger = std::fs::read_to_string(real.join("ledger.md")).unwrap();
        assert!(ledger.contains("- **first: a topic**"), "{ledger}");
        assert!(ledger.contains("- **second: a topic**"));
        assert!(ledger.contains("- **tail: a topic**"));
        assert!(ledger.contains("tail is current."), "Now is the tail's");
        let state = Folder::new(&real).state();
        assert_eq!(state.compactions.len(), 1);
        assert_eq!(state.compactions[0].mode, "rolling");
        assert_eq!(state.next_turn, 13);
        let record = std::fs::read_to_string(real.join("record.txt")).unwrap();
        assert!(record.starts_with("T0001 HIM ["), "{record}");
        let _ = std::fs::remove_dir_all(tmp);
    }

    /// A chat folded at sends 1 and 4 on session s-1, in a fresh folder.
    fn folded() -> (PathBuf, PathBuf) {
        let tmp = scratch();
        let real = tmp.join("compact/c");
        assert!(fold_at(&real, 1, "first"));
        assert!(fold_at(&real, 4, "second"));
        (tmp, real)
    }

    /// `apply` on the real folder as `folder` reads it: (used, plan untouched).
    fn try_apply(folder: Folder, jsonl: &str, sid: &str, his: u64) -> (bool, bool) {
        let mut p = plan(folder, jsonl, &pst()).unwrap();
        let (before, ledger) = (p.request.clone(), p.old_ledger.clone());
        let r = apply(&mut p, sid, jsonl, &[], his, &pst());
        let untouched = p.request == before && p.old_ledger == ledger && p.rolling.is_none();
        (r.is_some(), untouched)
    }

    #[test]
    fn an_old_stale_or_rewound_summary_leaves_the_one_shot() {
        let (tmp, real) = folded();
        assert_eq!(
            try_apply(Folder::new(&real), &session(7), "s-1", 7),
            (true, false),
            "3 sends old: current"
        );
        assert_eq!(
            try_apply(Folder::new(&real), &session(8), "s-1", 8),
            (false, true),
            "4 sends old"
        );
        assert!(
            dir(&real).exists(),
            "old but not outdated: kept for the next fold"
        );
        let _ = std::fs::remove_dir_all(tmp);

        let (tmp, real) = folded();
        assert_eq!(
            try_apply(Folder::new(&real), &session(6), "s-2", 6),
            (false, true),
            "another session"
        );
        assert!(!dir(&real).exists(), "an outdated summary is deleted");
        let _ = std::fs::remove_dir_all(tmp);

        // A rewind cut exchange 3, which the second fold took in.
        let (tmp, real) = folded();
        let rewound: String = session(6)
            .lines()
            .filter(|l| !l.contains("\"u3\"") && !l.contains("\"a3\""))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            try_apply(Folder::new(&real), &rewound, "s-1", 6),
            (false, true),
            "rewound"
        );
        let _ = std::fs::remove_dir_all(tmp);
    }

    /// Review 2026-12-16: his edit of the ledger, an Undo, and a fold that
    /// ends after a real compaction each make the summary outdated.
    #[test]
    fn an_edit_an_undo_or_a_later_compaction_outdates_the_summary() {
        // A chat compacted once (one-shot, s-1), folded on s-2.
        let setup = || {
            let tmp = scratch();
            let real = tmp.join("compact/c");
            plan(Folder::new(&real), &session(2), &pst())
                .unwrap()
                .finish_with(&reply("compacted"), "s-1", "chat-1", true)
                .unwrap();
            let more: String = session(5).lines().skip(4).collect::<Vec<_>>().join("\n");
            let f = plan_fold(&Folder::new(&real), "s-2", &more, &[], 60_000, 5, &pst())
                .unwrap()
                .unwrap();
            finish_fold(f, &reply("later"), "chat-1").unwrap();
            (tmp, real, more)
        };
        let (tmp, real, more) = setup();
        assert_eq!(
            try_apply(Folder::new(&real), &more, "s-2", 5),
            (true, false),
            "current"
        );
        let _ = std::fs::remove_dir_all(tmp);

        let (tmp, real, more) = setup();
        let ledger = std::fs::read_to_string(real.join("ledger.md")).unwrap();
        std::fs::write(real.join("ledger.md"), format!("{ledger}- his own line\n")).unwrap();
        assert_eq!(
            try_apply(Folder::new(&real), &more, "s-2", 5),
            (false, true),
            "his edit"
        );
        let _ = std::fs::remove_dir_all(tmp);

        // Undo: the chat lives on no compaction (the log's live mark is gone).
        let (tmp, real, more) = setup();
        assert_eq!(
            try_apply(Folder::live(&real, None), &more, "s-2", 5),
            (false, true),
            "undone"
        );
        let _ = std::fs::remove_dir_all(tmp);

        // A fold planned before a real compaction, finished after it.
        let (tmp, real, _more) = setup();
        let more6: String = session(8).lines().skip(4).collect::<Vec<_>>().join("\n");
        let late = plan_fold(&Folder::new(&real), "s-2", &more6, &[], 60_000, 8, &pst())
            .unwrap()
            .unwrap();
        let mut p = plan(Folder::new(&real), &more6, &pst()).unwrap();
        apply(&mut p, "s-2", &more6, &[], 8, &pst());
        p.finish_with(&reply("real"), "s-2", "chat-1", true)
            .unwrap();
        clear(&real); // as every real compaction does (`write_compaction`)
        let _ = finish_fold(late, &reply("late"), "chat-1");
        let more9: String = session(9).lines().skip(16).collect::<Vec<_>>().join("\n");
        assert_eq!(
            try_apply(Folder::new(&real), &more9, "s-3", 9),
            (false, true),
            "after a compaction"
        );
        let _ = std::fs::remove_dir_all(tmp);
    }

    /// Review 2026-12-16: back to the original session (an unrewind) with
    /// nothing done meanwhile, the summary is still current; a compaction
    /// tried on the other branch deletes it rather than keep it around.
    #[test]
    fn an_unrewind_finds_the_summary_and_another_branch_deletes_it() {
        let (tmp, real) = folded();
        assert_eq!(
            try_apply(Folder::new(&real), &session(5), "s-1", 5),
            (true, false)
        );
        assert_eq!(
            try_apply(Folder::new(&real), &session(2), "s-9", 2),
            (false, true)
        );
        assert_eq!(
            try_apply(Folder::new(&real), &session(5), "s-1", 5),
            (false, true)
        );
        let _ = std::fs::remove_dir_all(tmp);
    }

    /// Review 2026-12-16, must-fix 1: the summary never lives in the folder
    /// the compacted chat searches, and an outdated one (branch A, rewound
    /// away) leaves nothing of branch A anywhere after branch B compacts.
    #[test]
    fn an_outdated_summary_cannot_reach_the_compacted_chat() {
        let (tmp, real) = folded();
        assert!(!dir(&real).starts_with(&real), "{:?}", dir(&real));
        assert_eq!(
            std::fs::read_to_string(tmp.join("rolling/.gitignore")).unwrap(),
            "*\n",
            "ignored by git from the first copy"
        );
        assert_eq!(dir(&real), tmp.join("rolling/c"));
        // He rewinds to before exchange 3 (a new session) and goes on with
        // other words; the compaction is one-shot and the old copy is gone.
        let b: String = session(2)
            .lines()
            .map(str::to_string)
            .chain((3..=5).flat_map(|i| {
                [
                    serde_json::json!({"type":"user","uuid":format!("b{i}"),
                        "message":{"role":"user","content":format!("branch b {i}")}})
                    .to_string(),
                    serde_json::json!({"type":"assistant","uuid":format!("c{i}"),
                        "message":{"role":"assistant","content":[{"type":"text","text":"ok"}]}})
                    .to_string(),
                ]
            }))
            .collect::<Vec<_>>()
            .join("\n");
        let mut p = plan(Folder::new(&real), &b, &pst()).unwrap();
        assert!(apply(&mut p, "s-2", &b, &[], 5, &pst()).is_none());
        p.finish_with(&reply("b"), "s-2", "chat-1", true).unwrap();
        clear(&real);
        let mut seen = Vec::new();
        for root in [&real, &tmp] {
            for e in walk(root) {
                let t = std::fs::read_to_string(&e).unwrap_or_default();
                if t.contains("ask 3") || t.contains("ask 4") || t.contains("second: a topic") {
                    seen.push(e);
                }
            }
        }
        assert!(seen.is_empty(), "branch A survives in {seen:?}");
        let _ = std::fs::remove_dir_all(tmp);
    }

    fn walk(root: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn a_summary_covering_every_turn_needs_no_request() {
        let tmp = scratch();
        let real = tmp.join("compact/c");
        assert!(fold_at(&real, 4, "all"));
        let jsonl = session(4);
        let mut p = plan(Folder::new(&real), &jsonl, &pst()).unwrap();
        let r = apply(&mut p, "s-1", &jsonl, &[], 4, &pst()).unwrap();
        assert!(r.empty_tail && p.request.is_empty());
        let done = p.finish_with("", "s-1", "chat-1", true).unwrap();
        assert_eq!(done.turn, "T0008");
        let ledger = std::fs::read_to_string(real.join("ledger.md")).unwrap();
        assert_eq!(ledger.trim_end(), reply("all").trim_end());
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn a_fold_after_a_compaction_starts_from_the_real_ledger() {
        let tmp = scratch();
        let real = tmp.join("compact/c");
        // A one-shot compaction of 2 exchanges; the chat goes on in s-2.
        plan(Folder::new(&real), &session(2), &pst())
            .unwrap()
            .finish_with(&reply("compacted"), "s-1", "chat-1", true)
            .unwrap();
        let more: String = session(4).lines().skip(4).collect::<Vec<_>>().join("\n");
        let f = plan_fold(&Folder::new(&real), "s-2", &more, &[], 60_000, 4, &pst())
            .unwrap()
            .unwrap();
        assert!(f.plan.request.starts_with(MERGE_PROMPT));
        assert!(f.plan.request.contains("- **compacted: a topic**"));
        assert!(f.plan.request.contains("T0005 HIM ["), "turn ids go on");
        finish_fold(f, &reply("later"), "chat-1").unwrap();
        let mut p = plan(Folder::new(&real), &more, &pst()).unwrap();
        let r = apply(&mut p, "s-2", &more, &[], 4, &pst()).unwrap();
        assert!(r.empty_tail);
        p.finish_with("", "s-2", "chat-1", true).unwrap();
        let ledger = std::fs::read_to_string(real.join("ledger.md")).unwrap();
        assert!(ledger.contains("- **compacted: a topic**"));
        assert!(ledger.contains("- **later: a topic**"));
        assert_eq!(Folder::new(&real).state().compactions.len(), 2);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn a_fold_the_shadow_moved_under_writes_nothing() {
        let tmp = scratch();
        let real = tmp.join("compact/c");
        let a = plan_fold(
            &Folder::new(&real),
            "s-1",
            &session(1),
            &[],
            60_000,
            1,
            &pst(),
        )
        .unwrap()
        .unwrap();
        // Re-review B: the copy of his record is git-ignored before any
        // fold has finished.
        assert!(dir(&real).join("record.txt").exists() || tmp.join("rolling").is_dir());
        assert_eq!(
            std::fs::read_to_string(tmp.join("rolling/.gitignore"))
                .ok()
                .as_deref(),
            Some("*\n")
        );
        let b = plan_fold(
            &Folder::new(&real),
            "s-1",
            &session(2),
            &[],
            60_000,
            2,
            &pst(),
        )
        .unwrap()
        .unwrap();
        finish_fold(a, &reply("a"), "chat-1").unwrap();
        assert!(finish_fold(b, &reply("b"), "chat-1").is_err());
        let shadow = Folder::new(dir(&real));
        assert_eq!(shadow.state().compactions.len(), 1);
        assert_eq!(load(&real).unwrap().his_at_fold, Some(1));
        // A failed fold waits three sends.
        note_failed(&real, "s-1", 4);
        assert!(!fold_at(&real, 5, "x"));
        assert!(fold_at(&real, 7, "y"));
        let _ = std::fs::remove_dir_all(tmp);
    }
}
