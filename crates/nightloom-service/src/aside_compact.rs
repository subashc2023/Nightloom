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
/// session's newest finished reply now. A stale pending seed is dropped
/// from `file` (the caller saves it when changed: the returned bool).
pub fn on_send(file: &mut ThreadFile, session: Option<&str>, leaf: Option<&str>) -> (Use, bool) {
    let mut changed = false;
    if let Some(p) = file.pending.clone() {
        if session == Some(p.from_session.as_str()) && leaf == Some(p.leaf.as_str()) {
            return (Use::Seed(p), false);
        }
        // The thread moved on (or left that session): the seed is stale.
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
    if !ok {
        return false;
    }
    match used {
        Use::Seed(p) => {
            let Some(s) = new_session else {
                return false;
            };
            file.live = Some(Live {
                from_session: p.from_session.clone(),
                session: s.to_string(),
                record: p.record.clone(),
                turn: p.turn.clone(),
                trigger: p.trigger.clone(),
                undo: false,
            });
            file.pending = None;
            true
        }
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
    /// The next question goes back to the full session.
    NextQuestion,
}

/// His Undo on the thread's newest compaction.
pub fn undo(file: &mut ThreadFile) -> Result<Undone, String> {
    if file.pending.take().is_some() {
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
        }
    }

    #[test]
    fn a_pending_seed_starts_the_next_question_when_nothing_moved() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, changed) = on_send(&mut f, Some("s-old"), Some("u-9"));
        assert_eq!(used, Use::Seed(pending()));
        assert!(!changed);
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
        let (used, _) = on_send(&mut f, Some("s-new"), Some("u-x"));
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
        let (used, changed) = on_send(&mut f, Some("s-old"), Some("u-10"));
        assert_eq!(used, Use::None);
        assert!(changed && f.pending.is_none());
        // The phone (or a re-fork) moved the pin to another session.
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        assert_eq!(on_send(&mut f, Some("s-phone"), Some("u-9")).0, Use::None);
        // Not a continuation at all.
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        assert_eq!(on_send(&mut f, None, None).0, Use::None);
    }

    #[test]
    fn a_failed_seeded_question_keeps_the_seed_for_the_next() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, _) = on_send(&mut f, Some("s-old"), Some("u-9"));
        assert!(!after_send(&mut f, &used, Some("s-new"), false));
        assert_eq!(f.pending, Some(pending()));
    }

    #[test]
    fn undo_before_the_next_question_drops_the_seed_after_it_goes_back() {
        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        assert_eq!(undo(&mut f), Ok(Undone::Dropped));
        assert_eq!(on_send(&mut f, Some("s-old"), Some("u-9")).0, Use::None);
        assert!(undo(&mut f).is_err());

        let mut f = ThreadFile {
            pending: Some(pending()),
            ..Default::default()
        };
        let (used, _) = on_send(&mut f, Some("s-old"), Some("u-9"));
        after_send(&mut f, &used, Some("s-new"), true);
        assert_eq!(undo(&mut f), Ok(Undone::NextQuestion));
        assert!(
            f.live_mark("s-new").is_none(),
            "an undone one is not merged"
        );
        let (used, _) = on_send(&mut f, Some("s-new"), Some("u-x"));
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
        let (used, _) = on_send(&mut f, Some("s-old"), Some("u-9"));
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
}
