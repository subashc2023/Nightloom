//! What changed in the volatile prompt layers since the chat's held text,
//! told in the turn rather than in the system prompt (nightshift item 725).
//!
//! The project-notes index, the thread's Start here and the vault index are
//! built from files the chat itself writes: every size, the recency order
//! and the thread's open questions move with an edit. On the Claude Code
//! engine the desktop holds each layer's text (`prompt_hold`) so the cached
//! prefix stays byte-identical while the cache is warm — measured on
//! 2026-11-15 (chat 8e2f20a1, CLI session 53146e33), a changed block 2 made
//! the next turn read 12,781 of 73,956 tokens from cache instead of the
//! whole history. Holding keeps the prefix, but then the model reads an
//! index that is out of date. This module closes that gap: at each send it
//! rebuilds the volatile layers from disk, lays them against the held text
//! (or the last text a note already carried) and returns a short line diff
//! to ride after the message, where it costs only its own tokens.
//!
//! **Item 1076 (2026-12-02):** the two indexes no longer carry sizes or a
//! recency order, so an edit to a note leaves them byte-identical and only
//! adding, removing or retitling one moves them. Holding alone had not been
//! enough — 7 misses ($9.04) from 2026-11-19 to 2026-12-01 were block 2
//! changing anyway (a keep-warm ping after an install, a turn after it).
//! What recency told the model now rides here as [`recent_line`]: the notes
//! edited lately, newest first, after the cache breakpoint.

use std::collections::{BTreeMap, BTreeSet};

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use nightloom_core::SegmentKind;

use crate::prompt::{KnowledgeContext, ProjectContext};
use crate::thread::ThreadContext;

/// The layers whose text moves with the chat's own writes.
pub const VOLATILE: [SegmentKind; 3] = [
    SegmentKind::ProjectNotes,
    SegmentKind::Thread,
    SegmentKind::Knowledge,
];

/// Past this many characters of diff a layer's note is only a pointer.
const NOTE_CAP: usize = 1_500;

/// Where the volatile layers are read from: the same contexts the connect
/// assembled them from, `None` for a layer that is off or carries the
/// chat's own text (an edited layer does not follow the file).
#[derive(Debug, Clone, Default)]
pub struct LayerSources {
    pub project: Option<ProjectContext>,
    pub thread: Option<ThreadContext>,
    pub knowledge: Option<KnowledgeContext>,
}

impl LayerSources {
    /// Each volatile layer's text as the files have it now.
    pub fn fresh(&self) -> Vec<(SegmentKind, String)> {
        let mut out = Vec::new();
        if let Some(p) = &self.project {
            out.push((
                SegmentKind::ProjectNotes,
                crate::prompt::project_notes_segment(p).text,
            ));
        }
        if let Some(t) = &self.thread {
            out.push((SegmentKind::Thread, crate::thread::thread_segment(t).text));
        }
        if let Some(k) = &self.knowledge {
            out.push((
                SegmentKind::Knowledge,
                crate::prompt::knowledge_segment(k).text,
            ));
        }
        out
    }
}

/// How many recently edited notes the line names, per store.
pub const RECENT_COUNT: usize = 5;
/// How far back "recently edited" reaches.
pub const RECENT_DAYS: i64 = 7;

impl LayerSources {
    /// The recently edited notes of this chat's project and vault (item
    /// 1076), as [`recent_line`] tells them.
    pub fn recent(&self, now: DateTime<Utc>) -> Option<Recent> {
        recent_line(
            self.project.as_ref().map(|p| p.notes_dir.as_path()),
            self.knowledge.as_ref().map(|k| k.dir.as_path()),
            now,
        )
    }
}

/// The "recently edited" line for one turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    /// Names and edit times, not ages: equal when nothing was edited since
    /// the line last went out, however much time passed.
    pub key: String,
    /// The text that rides after the message.
    pub text: String,
}

fn age(now: DateTime<Utc>, then: DateTime<Utc>) -> String {
    let mins = (now - then).num_minutes().max(0);
    match mins {
        0 => "just now".into(),
        1..=59 => format!("{mins} min ago"),
        60..=1439 => format!("{} h ago", mins / 60),
        1440..=2879 => "yesterday".into(),
        _ => format!("{} days ago", mins / 1440),
    }
}

/// The notes edited in the last [`RECENT_DAYS`], newest first, at most
/// [`RECENT_COUNT`] from the project's notes and as many from the vault.
/// `None` when nothing was edited in that time. Stats only — no note is
/// opened (`project::recently_edited`).
pub fn recent_line(
    project: Option<&Path>,
    vault: Option<&Path>,
    now: DateTime<Utc>,
) -> Option<Recent> {
    let since = now - chrono::Duration::days(RECENT_DAYS);
    let mut key = String::new();
    let mut groups = Vec::new();
    let stores: [(Option<&Path>, &str); 2] = [(project, ""), (vault, crate::tools::VAULT_ALIAS)];
    for (dir, prefix) in stores {
        let Some(dir) = dir else { continue };
        let notes = crate::project::recently_edited(dir, RECENT_COUNT, since);
        if notes.is_empty() {
            continue;
        }
        let names: Vec<String> = notes
            .iter()
            .map(|n| {
                key.push_str(&format!(
                    "{prefix}{}@{}\n",
                    n.name,
                    n.modified.timestamp_millis()
                ));
                let path = if prefix.is_empty() {
                    n.name.clone()
                } else {
                    format!("{prefix}/{}", n.name)
                };
                format!("{path} ({})", age(now, n.modified))
            })
            .collect();
        let head = if prefix.is_empty() {
            "Project notes"
        } else {
            "Knowledge base"
        };
        groups.push(format!("{head}: {}", names.join(", ")));
    }
    if groups.is_empty() {
        return None;
    }
    Some(Recent {
        key,
        text: format!(
            "<recently-edited>\nNotes edited in the last {RECENT_DAYS} days, newest first \
             (the index in the system prompt lists notes by name only):\n{}\n</recently-edited>",
            groups.join("\n")
        ),
    })
}

/// [`recent_line`] for the provider engine, whose sidecar rides at the tail
/// of every request and is never logged: said on every turn there.
pub struct RecentNotes {
    pub project: Option<PathBuf>,
    pub vault: Option<PathBuf>,
}

impl crate::sidecar::SidecarPart for RecentNotes {
    fn render(&self, _ctx: &crate::sidecar::SidecarContext<'_>) -> Option<String> {
        recent_line(self.project.as_deref(), self.vault.as_deref(), Utc::now()).map(|r| r.text)
    }
}

fn label(kind: SegmentKind) -> (&'static str, &'static str) {
    match kind {
        SegmentKind::ProjectNotes => ("project notes index", "list the notes directory"),
        SegmentKind::Thread => ("thread layer (Start here)", "read thread.md's Start here"),
        _ => ("knowledge index", "list @kb"),
    }
}

/// Lines of `new` not in `old` (`+`) and of `old` not in `new` (`-`):
/// a re-order alone says nothing, a resized file is one line out and one in.
fn line_diff(old: &str, new: &str) -> Vec<String> {
    let old_set: BTreeSet<&str> = old.lines().collect();
    let new_set: BTreeSet<&str> = new.lines().collect();
    let mut out: Vec<String> = old
        .lines()
        .filter(|l| !l.trim().is_empty() && !new_set.contains(l))
        .map(|l| format!("- {}", l.trim_start()))
        .collect();
    out.extend(
        new.lines()
            .filter(|l| !l.trim().is_empty() && !old_set.contains(l))
            .map(|l| format!("+ {}", l.trim_start())),
    );
    out
}

/// The note for this turn, if a volatile layer moved since the chat last
/// heard. `held` is each layer's text in the system prompt; `noted` the
/// text a note already carried, updated here so the next turn tells only
/// what moved after it. `None` when nothing moved (or only the order did).
pub fn update_note(
    held: &BTreeMap<SegmentKind, String>,
    noted: &mut BTreeMap<SegmentKind, String>,
    fresh: &[(SegmentKind, String)],
) -> Option<String> {
    let mut parts = Vec::new();
    for (kind, now) in fresh {
        let Some(held_text) = held.get(kind) else {
            continue;
        };
        if now == held_text {
            noted.remove(kind);
            continue;
        }
        let base = noted.get(kind).unwrap_or(held_text);
        if now == base {
            continue;
        }
        let diff = line_diff(base, now);
        noted.insert(*kind, now.clone());
        if diff.is_empty() {
            continue;
        }
        let (name, how) = label(*kind);
        let body = diff.join("\n");
        if body.len() > NOTE_CAP {
            parts.push(format!(
                "[{name}] {} lines changed; {how} for the current text.",
                diff.len()
            ));
        } else {
            parts.push(format!("[{name}]\n{body}"));
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(format!(
        "<prompt-layer-update>\nThe system prompt keeps these layers as they were when this \
         conversation took them, so its cache holds; the files have changed since \
         (- was, + is now):\n\n{}\n</prompt-layer-update>",
        parts.join("\n\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt::{PromptConfig, assemble};
    use std::path::PathBuf;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nightloom-725-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn thread_md(open: &str, pad: usize) -> String {
        format!(
            "# Thread: t\n\n## Start here\nAs of 2026-11-15 — fixture.\n\n**Front of the queue.**\n{open}\n\n## Queue\n{}\n",
            "x".repeat(pad)
        )
    }

    /// The item-725 case: a turn writes thread.md (bigger, Q-29 answered).
    /// What the held prompt sends is byte-identical, and the change reaches
    /// the model in the turn's note — once.
    #[test]
    fn a_thread_edit_keeps_the_system_text_and_reaches_the_turn() {
        let ws = scratch();
        let notes = ws.join(".agents");
        let ctx = ThreadContext::new(&notes, "t").unwrap();
        std::fs::create_dir_all(&ctx.dir).unwrap();
        let file = ctx.dir.join("thread.md");
        std::fs::write(
            &file,
            thread_md("1. Q-29: his answers.\n2. Q-30: paragraphs.", 2_000),
        )
        .unwrap();
        let sources = LayerSources {
            project: Some(ProjectContext {
                name: "P".into(),
                notes_dir: notes.clone(),
            }),
            thread: Some(ctx.clone()),
            knowledge: None,
        };
        let config = PromptConfig {
            identity: false,
            environment: false,
            project_instructions: false,
            user_memory: false,
            project: sources.project.clone(),
            thread: sources.thread.clone(),
            cwd: ws.clone(),
            ..PromptConfig::default()
        };
        let first = assemble(&config);
        let held: BTreeMap<SegmentKind, String> = first
            .segments()
            .iter()
            .map(|s| (s.kind, s.text.clone()))
            .collect();
        let sent_first = first.render_flat().unwrap();

        std::fs::write(
            &file,
            thread_md("1. Q-30: paragraphs given in chat.", 3_200),
        )
        .unwrap();
        // A fresh assembly would differ: this is the bust the hold prevents.
        let fresh_prompt = assemble(&config);
        assert_ne!(fresh_prompt.render_flat().unwrap(), sent_first);
        // What goes out is the held text, rebuilt from it byte for byte.
        let mut resent = nightloom_core::SystemPrompt::new();
        for s in first.segments() {
            resent.push(s.clone());
        }
        assert_eq!(resent.render_flat().unwrap(), sent_first);

        let mut noted = BTreeMap::new();
        let note = update_note(&held, &mut noted, &sources.fresh()).expect("a note");
        assert!(note.contains("- 1. Q-29: his answers."), "{note}");
        assert!(
            note.contains("+ 1. Q-30: paragraphs given in chat."),
            "{note}"
        );
        // Item 1076: the notes index lists thread.md by name and title, no
        // size, so the edit leaves it as it was and the note says nothing
        // of it.
        assert!(!note.contains("[project notes index]"), "{note}");
        // Once per change.
        assert_eq!(update_note(&held, &mut noted, &sources.fresh()), None);
        // Put back as it was: nothing to say, and the record is cleared.
        std::fs::write(
            &file,
            thread_md("1. Q-29: his answers.\n2. Q-30: paragraphs.", 2_000),
        )
        .unwrap();
        let back = sources.fresh();
        let thread_back = back
            .iter()
            .find(|(k, _)| *k == SegmentKind::Thread)
            .unwrap();
        assert_eq!(&thread_back.1, held.get(&SegmentKind::Thread).unwrap());
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn a_reorder_alone_says_nothing_and_a_long_diff_is_a_pointer() {
        let held: BTreeMap<_, _> = [(SegmentKind::ProjectNotes, "a\nb\nc".to_string())].into();
        let mut noted = BTreeMap::new();
        let fresh = vec![(SegmentKind::ProjectNotes, "c\na\nb".to_string())];
        assert_eq!(update_note(&held, &mut noted, &fresh), None);
        let long: String = (0..400).map(|i| format!("line {i}\n")).collect();
        let fresh = vec![(SegmentKind::ProjectNotes, long)];
        let note = update_note(&held, &mut noted, &fresh).unwrap();
        assert!(
            note.contains("lines changed; list the notes directory"),
            "{note}"
        );
        // A layer the prompt does not hold is not reported.
        let fresh = vec![(SegmentKind::Knowledge, "z".to_string())];
        assert_eq!(update_note(&held, &mut BTreeMap::new(), &fresh), None);
    }

    /// The measure for item 1076: editing a note (its size, its edit time
    /// and its place in any recency order all move) leaves both cached
    /// indexes byte-identical; adding a note still changes them; and the
    /// edit reaches the turn as the recently-edited line instead.
    #[test]
    fn a_note_edit_leaves_the_cached_indexes_byte_identical() {
        let ws = std::env::temp_dir().join(format!("nightloom-1076-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        let notes = ws.join(".agents");
        let vault = ws.join("vault");
        std::fs::create_dir_all(notes.join("threads/poc")).unwrap();
        std::fs::create_dir_all(vault.join("rust")).unwrap();
        std::fs::write(notes.join("plan.md"), "# Plan\nshort").unwrap();
        std::fs::write(notes.join("threads/poc/thread.md"), "# Thread: PoC\nbody").unwrap();
        std::fs::write(vault.join("rust/async.md"), "# Async\nbody").unwrap();
        std::fs::write(vault.join("people.md"), "# People\n").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 86_400);
        for f in [
            notes.join("plan.md"),
            notes.join("threads/poc/thread.md"),
            vault.join("rust/async.md"),
            vault.join("people.md"),
        ] {
            std::fs::File::options()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let sources = LayerSources {
            project: Some(ProjectContext {
                name: "P".into(),
                notes_dir: notes.clone(),
            }),
            thread: None,
            knowledge: Some(KnowledgeContext { dir: vault.clone() }),
        };
        let before = sources.fresh();
        assert!(
            sources.recent(Utc::now()).is_none(),
            "nothing edited this week"
        );

        // The chat's own research note grows (the 2026-12-01 4:01 PM miss),
        // and a vault note is edited.
        std::fs::write(
            notes.join("threads/poc/thread.md"),
            format!("# Thread: PoC\nbody\n{}", "more findings\n".repeat(500)),
        )
        .unwrap();
        std::fs::write(
            vault.join("rust/async.md"),
            "# Async\nbody, revised at length",
        )
        .unwrap();
        let after = sources.fresh();
        assert_eq!(before, after, "an edit must not move a cached byte");

        let recent = sources
            .recent(Utc::now())
            .expect("the edit is told in the turn");
        assert!(
            recent
                .text
                .contains("Project notes: threads/poc/thread.md (just now)"),
            "{}",
            recent.text
        );
        assert!(
            recent.text.contains("@kb/rust/async.md (just now)"),
            "{}",
            recent.text
        );
        assert!(
            !recent.text.contains("plan.md"),
            "an old note is not recent: {}",
            recent.text
        );
        // The key holds edit times, not ages: the same an hour later.
        let later = sources
            .recent(Utc::now() + chrono::Duration::hours(1))
            .unwrap();
        assert_eq!(later.key, recent.key);
        assert!(later.text.contains("(1 h ago)"), "{}", later.text);

        // Adding a note is a real change to the index.
        std::fs::write(notes.join("new.md"), "# New\n").unwrap();
        let added = sources.fresh();
        assert_ne!(before, added);
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn ages_read_as_a_person_says_them() {
        let now = Utc::now();
        let m = |n: i64| now - chrono::Duration::minutes(n);
        assert_eq!(age(now, m(0)), "just now");
        assert_eq!(age(now, m(12)), "12 min ago");
        assert_eq!(age(now, m(150)), "2 h ago");
        assert_eq!(age(now, m(1500)), "yesterday");
        assert_eq!(age(now, m(3 * 1440 + 5)), "3 days ago");
        assert_eq!(age(now, now + chrono::Duration::minutes(3)), "just now");
    }
}
