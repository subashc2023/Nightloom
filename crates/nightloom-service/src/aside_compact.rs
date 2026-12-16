//! Item 1265g: a long pinned aside compacts like a main chat (his ask,
//! 2026-12-15: an aside never refuses work or hands off; item 1277).
//!
//! The rule is the chat's ([`crate::auto_compact::decide`]: past the
//! model's floor, keep-warm done, idle, once per answer, five minutes before
//! its cache goes cold, never once cold), the summary is the chat's
//! ([`crate::compact_ledger`]: the record by code, the ledger by Sonnet,
//! strict), but a pinned aside has no Nightloom log for the seed to live in.
//! Its thread lives in the window (its pin: `cli.session`), and its CLI
//! session file is the only transcript. So the seed waits on disk in the
//! thread's own folder (`<chat ask dir>/asides/<thread>/`, [`FILE`]) as a
//! [`Pending`], and the thread's next question uses it ([`on_send`]):
//!
//! - the pin still names the session the compaction read, and that session's
//!   newest finished reply is still the one summarised → a fresh saved
//!   session whose first message is the seed and his words
//!   ([`crate::hand_off::wire_with`], as a chat's first message after its
//!   compaction) — [`Use::Seed`];
//! - anything else (a question went in meanwhile, the phone moved the pin,
//!   the session is gone) → the seed is stale and dropped; nothing changes.
//!
//! Once the seeded question answers, the thread lives on the compaction
//! ([`Live`]): later questions carry the chat's reminder line
//! ([`crate::compact_ledger::reminder`]) while the pin is on the seeded
//! session. **Undo** ([`undo`]): before the next question it drops the
//! seed (the thread continues its full session, never written by a
//! compaction); after it, the next question resumes the session the
//! compaction left ([`Use::UndoTo`]).

use crate::auto_compact::Last;
use nightloom_core::CompactMark;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The thread's compaction file, in its own folder.
pub const FILE: &str = "aside-compact.json";

/// Said by the clock's toast.
pub const DONE: &str = "its next message starts from a summary";

/// A compaction written, its seed not yet sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    /// The thread's session the compaction read (and left untouched).
    pub from_session: String,
    /// That session's newest finished reply when it was read.
    pub leaf: String,
    /// The fresh session's first message, before his words.
    pub seed: String,
    /// `record.txt`, absolute.
    pub record: String,
    /// The record's last turn id.
    pub turn: String,
    pub at_ms: i64,
    pub trigger: String,
    /// Review fix: the phone's answers that continue this thread
    /// ([`away_answers`]) when it was read — the away server answers on its
    /// own copy, never this session file, so a new one there makes the seed
    /// stale even with the session's newest reply unchanged.
    #[serde(default)]
    pub away: usize,
    /// Its seeded question is running now.
    #[serde(default)]
    pub in_flight: bool,
    /// His Undo came while that question ran: once it answers, the
    /// compaction goes live already undone (the next question goes back).
    #[serde(default)]
    pub undo: bool,
}

/// Review fix: how many finished answers the away server gave in threads
/// that continue the Mac's thread `thread` (its `uid`, the aside key),
/// from the Mac's copy of the server's exchanges
/// ([`crate::aside_store::AWAY_FILE`]).
pub fn away_answers(doc: &crate::aside_store::AwayDoc, thread: &str) -> usize {
    doc.threads
        .iter()
        .filter(|t| t.continues.as_deref() == Some(thread))
        .flat_map(|t| t.turns.iter())
        .filter(|t| t.asking.is_none() && !t.answer.trim().is_empty())
        .count()
}

/// Review fix: the pin a late Undo resolves — the thread's request with the
/// session the compaction left as its own, through the same
/// [`crate::agent::aside_pin::resolve`] as any question, so a session the CLI
/// has since pruned is re-made where the thread branched (its exchanges as
/// text, a notice), never a failed question.
pub fn undo_request(
    req: &crate::agent::aside_pin::AsidePinRequest,
    from: &str,
) -> crate::agent::aside_pin::AsidePinRequest {
    let mut out = req.clone();
    out.session = Some(from.to_string());
    out
}

/// The compaction the thread lives on: its seed was sent and answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Live {
    pub from_session: String,
    /// The session the seed started (the thread's own from then on).
    pub session: String,
    pub record: String,
    pub turn: String,
    pub trigger: String,
    /// His Undo after the seed was sent: the next question goes back.
    #[serde(default)]
    pub undo: bool,
    /// Item 1297 (#7): the summary the seed carried and when it was made,
    /// for the thread's divider and Summary (as a chat's `hand_off` keeps its
    /// brief). Empty / 0 on a compaction that went live before 1297.
    #[serde(default)]
    pub seed: String,
    #[serde(default)]
    pub at_ms: i64,
}

/// The thread's file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadFile {
    /// The send time of the answer a compaction was last tried for (one
    /// try per answer; a failure or his Undo is not retried).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tried_reply_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<Live>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<Last>,
}

impl ThreadFile {
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let path = dir.join(FILE);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// The mark a merge extends: the live compaction while the thread's
    /// pin is on its seeded session; none otherwise (a first compaction,
    /// or the thread went back by Undo).
    pub fn live_mark(&self, session: &str) -> Option<CompactMark> {
        self.live
            .as_ref()
            .filter(|l| l.session == session && !l.undo)
            .map(|l| CompactMark {
                from_session: l.from_session.clone(),
                record: l.record.clone(),
                turn: l.turn.clone(),
                trigger: Some(l.trigger.clone()),
            })
    }
}

/// The thread's compaction folder: the chat's, with the thread named.
pub fn folder_dir(workspace: &Path, chat: &str, thread: &str) -> PathBuf {
    crate::compact_ledger::compact_dir(workspace, &format!("{chat}__aside-{thread}"))
}

/// What the thread's next question does with its compaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Use {
    /// Nothing: continue as resolved.
    None,
    /// Start a fresh saved session with the seed in front of his words.
    Seed(Pending),
    /// Continue the compacted session, the reminder line after his words.
    Remind(String),
    /// His Undo: resume the session the compaction left.
    UndoTo(String),
}

/// Decide the next question's use of the thread's compaction. `session` is
/// the session the pin resolved to continue (`None`: not a continuation —
/// a first question or a re-fork, which never takes a seed), `leaf` that
/// session's newest finished reply now, `away` the phone's answers in it
/// now ([`away_answers`]). A stale pending seed is dropped from `file`, a
/// used one marked running (the caller saves it when changed: the bool).
pub fn on_send(
    file: &mut ThreadFile,
    session: Option<&str>,
    leaf: Option<&str>,
    away: usize,
) -> (Use, bool) {
    let mut changed = false;
    if let Some(p) = file.pending.as_mut() {
        if !p.undo
            && session == Some(p.from_session.as_str())
            && leaf == Some(p.leaf.as_str())
            && away == p.away
        {
            p.in_flight = true;
            return (Use::Seed(p.clone()), true);
        }
        // The thread moved on (here or on the phone, or left that session),
        // or his Undo came while a seeded question failed: dropped.
        file.pending = None;
        changed = true;
    }
    if let (Some(l), Some(s)) = (&file.live, session)
        && l.session == s
    {
        if l.undo {
            return (Use::UndoTo(l.from_session.clone()), changed);
        }
        return (
            Use::Remind(crate::compact_ledger::reminder(&l.turn, &l.record)),
            changed,
        );
    }
    (Use::None, changed)
}

/// After the question: a seeded one that answered on `new_session` makes the
/// compaction live; an Undo that answered clears it. Returns whether `file`
/// changed.
pub fn after_send(file: &mut ThreadFile, used: &Use, new_session: Option<&str>, ok: bool) -> bool {
    match used {
        Use::Seed(p) => {
            // His Undo while it ran is on the file's copy, not `p`.
            let undo = file.pending.as_ref().is_some_and(|q| q.undo);
            let (true, Some(s)) = (ok, new_session) else {
                // Not reached: the seed waits for the next question.
                return match file.pending.as_mut() {
                    Some(q) if q.in_flight => {
                        q.in_flight = false;
                        true
                    }
                    _ => false,
                };
            };
            file.live = Some(Live {
                from_session: p.from_session.clone(),
                session: s.to_string(),
                record: p.record.clone(),
                turn: p.turn.clone(),
                trigger: p.trigger.clone(),
                undo,
                seed: p.seed.clone(),
                at_ms: p.at_ms,
            });
            file.pending = None;
            true
        }
        _ if !ok => false,
        Use::UndoTo(_) => {
            file.live = None;
            true
        }
        _ => false,
    }
}

/// What his Undo did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Undone {
    /// The seed was not sent yet: dropped; nothing changed for the model.
    Dropped,
    /// Its seeded question is running: that one started from the summary;
    /// the one after goes back to the full session.
    WhileRunning,
    /// The next question goes back to the full session.
    NextQuestion,
}

/// His Undo on the thread's newest compaction.
pub fn undo(file: &mut ThreadFile) -> Result<Undone, String> {
    if let Some(p) = file.pending.as_mut() {
        if p.in_flight {
            if p.undo {
                return Err("This aside's compaction is already undone".into());
            }
            p.undo = true;
            return Ok(Undone::WhileRunning);
        }
        file.pending = None;
        return Ok(Undone::Dropped);
    }
    match &mut file.live {
        Some(l) if !l.undo => {
            l.undo = true;
            Ok(Undone::NextQuestion)
        }
        _ => Err("This aside has no compaction to undo".into()),
    }
}

/// Item 1297 (#7): the thread's newest compaction as its window draws it —
/// the divider, the Summary under it, and whether Undo still applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    /// `pending`: written, its seed not yet sent; `live`: the thread lives
    /// on it (its seed answered).
    pub stage: &'static str,
    pub at_ms: i64,
    /// The summary the seed carries (the ledger and where the record is).
    pub seed: String,
    pub trigger: String,
    pub from_session: String,
    pub record: String,
    pub turn: String,
    /// His Undo took it back (the next question goes back to the full
    /// session); a pending seed his Undo dropped is no compaction at all.
    pub undone: bool,
    /// Its seeded question is running now.
    pub in_flight: bool,
}

/// The view of `file`'s newest compaction, or `None` (none, or a live one
/// from before 1297 that kept no time to place it by).
pub fn view(file: &ThreadFile) -> Option<View> {
    if let Some(p) = &file.pending {
        return Some(View {
            stage: "pending",
            at_ms: p.at_ms,
            seed: p.seed.clone(),
            trigger: p.trigger.clone(),
            from_session: p.from_session.clone(),
            record: p.record.clone(),
            turn: p.turn.clone(),
            undone: p.undo,
            in_flight: p.in_flight,
        });
    }
    let l = file.live.as_ref().filter(|l| l.at_ms > 0)?;
    Some(View {
        stage: "live",
        at_ms: l.at_ms,
        seed: l.seed.clone(),
        trigger: l.trigger.clone(),
        from_session: l.from_session.clone(),
        record: l.record.clone(),
        turn: l.turn.clone(),
        undone: l.undo,
        in_flight: false,
    })
}

/// The question's words with the compaction applied ([`Use::Seed`]: the
/// seed in front; [`Use::Remind`]: the reminder after).
pub fn wire(used: &Use, text: &str) -> String {
    match used {
        Use::Seed(p) => crate::hand_off::wire_with(&p.seed, text),
        Use::Remind(line) => format!("{text}\n\n{line}"),
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> Pending {
        Pending {
            from_session: "s-old".into(),
            leaf: "u-9".into(),
            seed: "SEED".into(),
            record: "/w/.nightloom/compact/c__aside-t/record.txt".into(),
            turn: "T0042".into(),
            at_ms: 1,
            trigger: "auto-cold".into(),
            away: 0,
            in_flight: false,
            undo: false,
        }
    }

    fn sent() -> Pending {
        Pending {
            in_flight: true,
            ..pending()
        }
    }

    #[test]
    fn undo_while_the_seeded_question_runs_goes_live_undone() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, changed) = on_send(&mut f, Some("s-old"), Some("u-9"), 0);
        assert!(changed && f.pending.as_ref().unwrap().in_flight);
        assert_eq!(undo(&mut f), Ok(Undone::WhileRunning));
        assert!(undo(&mut f).is_err(), "said once");
        // The running question answers on its new session.
        assert!(after_send(&mut f, &used, Some("s-new"), true));
        assert!(f.pending.is_none());
        assert!(f.live.as_ref().unwrap().undo, "his Undo is not lost");
        // The next question goes back to the full session.
        assert_eq!(
            on_send(&mut f, Some("s-new"), Some("u-x"), 0).0,
            Use::UndoTo("s-old".into())
        );
    }

    #[test]
    fn undo_while_a_seeded_question_fails_drops_the_seed() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, _) = on_send(&mut f, Some("s-old"), Some("u-9"), 0);
        assert_eq!(undo(&mut f), Ok(Undone::WhileRunning));
        assert!(after_send(&mut f, &used, None, false));
        assert!(f.live.is_none());
        assert_eq!(on_send(&mut f, Some("s-old"), Some("u-9"), 0).0, Use::None);
        assert!(f.pending.is_none());
    }

    #[test]
    fn a_failed_seeded_question_is_no_longer_running() {
        let mut f = ThreadFile {
            pending: Some(sent()),
            ..Default::default()
        };
        let used = Use::Seed(sent());
        assert!(after_send(&mut f, &used, Some("s-new"), false));
        assert!(!f.pending.as_ref().unwrap().in_flight);
        assert_eq!(undo(&mut f), Ok(Undone::Dropped));
    }

    #[test]
    fn a_phone_answer_since_the_compaction_drops_the_seed() {
        // The away server answers on its own copy: the Mac's session and
        // its newest reply are unchanged, only the phone's count moved.
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, changed) = on_send(&mut f, Some("s-old"), Some("u-9"), 1);
        assert_eq!(used, Use::None);
        assert!(changed && f.pending.is_none());
    }

    #[test]
    fn the_phones_answers_are_counted_for_the_thread_they_continue() {
        use crate::aside_store::{AwayDoc, AwayThread, AwayTurn};
        let turn = |answer: &str, asking: Option<&str>| AwayTurn {
            id: "x".into(),
            question: "q".into(),
            answer: answer.into(),
            asking: asking.map(str::to_string),
            ..Default::default()
        };
        let doc = AwayDoc {
            threads: vec![
                AwayThread {
                    key: "a1".into(),
                    continues: Some("mac-t".into()),
                    turns: vec![turn("yes", None), turn("", Some("boot")), turn("no", None)],
                    ..Default::default()
                },
                AwayThread {
                    key: "a2".into(),
                    continues: Some("other".into()),
                    turns: vec![turn("yes", None)],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(away_answers(&doc, "mac-t"), 2);
        assert_eq!(away_answers(&doc, "none"), 0);
    }

    #[test]
    fn a_late_undo_to_a_pruned_session_is_re_made_not_failed() {
        use crate::agent::aside_pin::{AsidePin, AsidePinRequest, REBASED, resolve};
        let req = AsidePinRequest {
            session: Some("s-new".into()),
            carry: Some("the thread as text".into()),
            ..Default::default()
        };
        let back = undo_request(&req, "s-old");
        assert_eq!(back.session.as_deref(), Some("s-old"));
        assert_eq!(back.carry, req.carry);
        // No session file anywhere (pruned): re-made, its exchanges as text.
        let r = resolve(&back, Some("chat-0"), None, Path::new("/w"));
        assert!(matches!(r.pin, AsidePin::Start { .. }), "{:?}", r.pin);
        assert!(r.use_carry);
        assert_eq!(r.notice.as_deref(), Some(REBASED));
    }

    #[test]
    fn a_pending_seed_starts_the_next_question_when_nothing_moved() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, changed) = on_send(&mut f, Some("s-old"), Some("u-9"), 0);
        assert_eq!(used, Use::Seed(sent()));
        assert!(changed, "marked running");
        let text = wire(&used, "his words");
        assert!(text.starts_with("SEED\n---\n\n") && text.ends_with("his words"));
        assert!(after_send(&mut f, &used, Some("s-new"), true));
        assert!(f.pending.is_none());
        let live = f.live.clone().unwrap();
        assert_eq!(
            (live.from_session.as_str(), live.session.as_str()),
            ("s-old", "s-new")
        );
        // Later questions on the seeded session carry the reminder.
        let (used, _) = on_send(&mut f, Some("s-new"), Some("u-x"), 0);
        let Use::Remind(line) = &used else {
            panic!("{used:?}")
        };
        assert!(line.contains("T0042") && line.contains("record.txt"));
        assert!(wire(&used, "next").starts_with("next\n\n"));
    }

    #[test]
    fn a_stale_seed_is_dropped_and_the_thread_continues_as_it_was() {
        // A question went in after the compaction read the session.
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, changed) = on_send(&mut f, Some("s-old"), Some("u-10"), 0);
        assert_eq!(used, Use::None);
        assert!(changed && f.pending.is_none());
        // The phone (or a re-fork) moved the pin to another session.
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        assert_eq!(
            on_send(&mut f, Some("s-phone"), Some("u-9"), 0).0,
            Use::None
        );
        // Not a continuation at all.
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        assert_eq!(on_send(&mut f, None, None, 0).0, Use::None);
    }

    #[test]
    fn a_failed_seeded_question_keeps_the_seed_for_the_next() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, _) = on_send(&mut f, Some("s-old"), Some("u-9"), 0);
        // Changed only by its running mark going off; the seed stays whole.
        assert!(after_send(&mut f, &used, Some("s-new"), false));
        assert_eq!(f.pending, Some(pending()));
    }

    #[test]
    fn undo_before_the_next_question_drops_the_seed_after_it_goes_back() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        assert_eq!(undo(&mut f), Ok(Undone::Dropped));
        assert_eq!(on_send(&mut f, Some("s-old"), Some("u-9"), 0).0, Use::None);
        assert!(undo(&mut f).is_err());

        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, _) = on_send(&mut f, Some("s-old"), Some("u-9"), 0);
        after_send(&mut f, &used, Some("s-new"), true);
        assert_eq!(undo(&mut f), Ok(Undone::NextQuestion));
        assert!(
            f.live_mark("s-new").is_none(),
            "an undone one is not merged"
        );
        let (used, _) = on_send(&mut f, Some("s-new"), Some("u-x"), 0);
        assert_eq!(used, Use::UndoTo("s-old".into()));
        assert_eq!(wire(&used, "w"), "w");
        assert!(after_send(&mut f, &used, Some("s-old"), true));
        assert!(f.live.is_none());
    }

    #[test]
    fn the_live_mark_is_the_seeded_sessions_only() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, _) = on_send(&mut f, Some("s-old"), Some("u-9"), 0);
        after_send(&mut f, &used, Some("s-new"), true);
        let m = f.live_mark("s-new").unwrap();
        assert_eq!(
            (m.from_session.as_str(), m.turn.as_str()),
            ("s-old", "T0042")
        );
        assert!(f.live_mark("s-other").is_none());
    }

    #[test]
    fn the_file_round_trips_and_a_missing_one_is_empty() {
        let dir = std::env::temp_dir().join(format!("nightloom-aside-cc-{}", uuid::Uuid::new_v4()));
        assert_eq!(ThreadFile::load(&dir), ThreadFile::default());
        let f = ThreadFile {
            tried_reply_ms: Some(5),
            pending: Some(pending()),
            ..Default::default()
        };
        f.save(&dir).unwrap();
        assert_eq!(ThreadFile::load(&dir), f);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_folder_is_the_chats_with_the_thread_named() {
        let d = folder_dir(Path::new("/w"), "chat-1", "t/2");
        assert_eq!(d, Path::new("/w/.nightloom/compact/chat-1__aside-t_2"));
    }

    /// Item 1297 (#7): the thread's window draws its compaction from the file —
    /// pending, then live with the same summary and time, then undone.
    #[test]
    fn the_view_follows_the_compaction_from_written_to_live_to_undone() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let v = view(&f).unwrap();
        assert_eq!(
            (v.stage, v.at_ms, v.seed.as_str(), v.undone),
            ("pending", 1, "SEED", false)
        );
        let (used, _) = on_send(&mut f, Some("s-old"), Some("u-9"), 0);
        assert!(view(&f).unwrap().in_flight);
        assert!(after_send(&mut f, &used, Some("s-new"), true));
        let v = view(&f).unwrap();
        assert_eq!(
            (v.stage, v.at_ms, v.seed.as_str(), v.undone),
            ("live", 1, "SEED", false)
        );
        assert_eq!(undo(&mut f), Ok(Undone::NextQuestion));
        assert!(view(&f).unwrap().undone);
        // A live compaction from before 1297 kept no time: nothing to place.
        f.live.as_mut().unwrap().at_ms = 0;
        assert!(view(&f).is_none());
        // A pending seed his Undo dropped is no compaction.
        let mut g = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        assert_eq!(undo(&mut g), Ok(Undone::Dropped));
        assert!(view(&g).is_none());
    }
}
