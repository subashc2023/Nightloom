//! The Away server's prompt hold (nightshift item 1261, step 1; his rule
//! 2026-12-14: a change to the prompt text reaches a chat only once its
//! cache would have died anyway, never by breaking a warm one).
//!
//! The Mac holds a chat's prompt layers in `prompt_hold` (desktop crate,
//! backlog 174); `serve` built the preamble fresh on every turn, so a
//! changed note went out on a warm Away chat's next turn. This is the same
//! rule, cut to what a windowless host needs, on the same file:
//! `<logs>/prompt-held/<chat id>.json`, the Mac's format — the Mac runner
//! (`serve` on the Mac's own home, item 781) and the desktop take turns on
//! one chat, so each must read the other's hold. Fields this host does not
//! use (the Mac's *Update at the next cold moment* marks, its notes) are
//! kept as they are.
//!
//! At each turn's spec, layer by layer (by [`SegmentKind`]; `Custom`, the
//! library prompt, is never held — as on the Mac):
//!
//! - the same text → goes out as it is;
//! - a changed layer, **warm** (the chat's newest cached reply is inside its
//!   lifetime, or a keep-warm ping or an aside held it — `tool_hold`'s
//!   rule, read from the files) → the held text goes out again;
//! - a changed layer, **cold** → the new text goes out and becomes the
//!   hold, and the CLI's own record of the prompt goes off for the chat
//!   (`--system-prompt-snapshot off`, blocker 320): with it on, a changed
//!   flag never reaches a resumed chat (measured, `174-report`). A layer
//!   he kept on the Mac (*Keep this version*) is never taken.
//!
//! A chat with a Claude Code session and no hold yet (begun before this, or
//! a Mac chat copied here — the sync's mirror carries no `prompt-held`
//! file, and a fork starts without one) keeps the CLI's own record while
//! warm, ~~and the fresh text becomes the hold, so the next change waits
//! for a cold moment like any other~~ (2026-12-14 review: that left the
//! record on for good when the text did not change again) and is marked
//! as on the CLI's record (`cli_record`), so its first cold moment takes
//! the fresh text whole and turns the record off; cold with no hold, it is
//! taken at once (the Mac's rule). Warm is the Mac's rule too: the newest
//! reply with a send time, lifetime and usage — a turn cancelled or failed
//! before its reply was logged is passed over for the one before it
//! (`prompt_hold::cached_reply`), plus pings and asides. A chat with no
//! session records whatever its first turn sends. A log the Mac owns (the
//! mirror) is read, never written.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use nightloom_core::{Segment, SegmentKind, Session, SessionEvent, SystemPrompt};
use serde::{Deserialize, Serialize};

/// One chat's hold as the Mac's `prompt_hold::Hold` stores it; what this
/// host does not read rides in `rest`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AwayHold {
    #[serde(default)]
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub kept: BTreeSet<SegmentKind>,
    #[serde(default)]
    pub snapshot_off: bool,
    /// The chat's CLI replays its own record of the prompt, whose text is
    /// not known here (a conversation that reached this host with no hold:
    /// the sync's mirror carries none, nor does a fork of it). `segments`
    /// is only what this host last put on the flag, which the record
    /// overrides; the first cold moment takes the fresh text whole and
    /// turns the record off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cli_record: bool,
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

/// `<logs>/prompt-held/<chat>.json` — the Mac's `prompt_hold::file_for`.
pub fn file_for(logs: &Path, chat: &str) -> PathBuf {
    logs.join(crate::chat_ops::PROMPT_HELD_DIR)
        .join(format!("{chat}.json"))
}

pub fn load(path: &Path) -> Option<AwayHold> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn save(path: &Path, hold: &AwayHold) -> Result<(), String> {
    let dir = path.parent().ok_or("a hold with no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy(),
        uuid::Uuid::new_v4().simple()
    ));
    let text = serde_json::to_string_pretty(hold).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// What goes out: the prompt for the flag, and whether the CLI's record of
/// the prompt is off for this chat.
#[derive(Debug, Clone)]
pub struct Held {
    pub prompt: SystemPrompt,
    pub snapshot_off: bool,
}

/// The newest reply that went to the cache (rewound ones count, item
/// 1088): its send, lifetime and context — the Mac's `cached_reply`.
fn cached_reply(session: &Session) -> Option<(i64, i64, u64)> {
    session.events().iter().rev().find_map(|e| match e {
        SessionEvent::AssistantMessage {
            sent_at: Some(sent),
            cache_ttl: Some(ttl),
            usage,
            ..
        } if usage.input_tokens + usage.output_tokens > 0 => Some((
            sent.timestamp_millis(),
            i64::try_from(ttl.duration().as_millis()).unwrap_or(i64::MAX),
            usage.input_tokens + usage.output_tokens,
        )),
        _ => None,
    })
}

fn rank(kind: SegmentKind) -> usize {
    SegmentKind::LAYERS
        .iter()
        .position(|k| *k == kind)
        .unwrap_or(SegmentKind::LAYERS.len())
}

fn group(segments: &[Segment], kind: SegmentKind) -> Vec<Segment> {
    segments
        .iter()
        .filter(|s| s.kind == kind)
        .cloned()
        .collect()
}

fn text_of(segments: &[Segment]) -> String {
    segments
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Lay `fresh` against the hold; `warm` says whether the chat's cache is.
pub fn resolve(
    fresh: &SystemPrompt,
    hold: Option<&AwayHold>,
    has_cli: bool,
    warm: bool,
) -> (Held, AwayHold) {
    let layers: Vec<Segment> = fresh
        .segments()
        .iter()
        .filter(|s| s.kind != SegmentKind::Custom)
        .cloned()
        .collect();
    let (Some(hold), true) = (hold, has_cli) else {
        // No conversation: nothing is cached; the first turn records this.
        // A conversation with no hold (a Mac chat continued here — the
        // mirror carries no `prompt-held` file, and the fork starts
        // without one — or one from before item 1261): what its CLI
        // recorded is unknown. Warm, the CLI's own record stays on, so no
        // text of ours reaches the cache ([`AwayHold::cli_record`]); cold,
        // the fresh text is taken and the record goes off — the Mac's rule
        // for a conversation with no hold.
        let next = AwayHold {
            segments: layers,
            snapshot_off: has_cli && !warm,
            cli_record: has_cli && warm,
            ..hold.cloned().unwrap_or_default()
        };
        return (
            Held {
                prompt: fresh.clone(),
                snapshot_off: next.snapshot_off,
            },
            next,
        );
    };
    if hold.cli_record {
        let next = if warm {
            hold.clone()
        } else {
            AwayHold {
                segments: layers,
                snapshot_off: true,
                cli_record: false,
                ..hold.clone()
            }
        };
        let mut prompt = SystemPrompt::new();
        for s in next.segments.iter().cloned() {
            prompt.push(s);
        }
        for s in fresh
            .segments()
            .iter()
            .filter(|s| s.kind == SegmentKind::Custom)
        {
            prompt.push(s.clone());
        }
        return (
            Held {
                prompt,
                snapshot_off: next.snapshot_off,
            },
            next,
        );
    }

    let mut kinds: Vec<SegmentKind> = Vec::new();
    for s in &layers {
        if !kinds.contains(&s.kind) {
            kinds.push(s.kind);
        }
    }
    for s in &hold.segments {
        if !kinds.contains(&s.kind) {
            let at = kinds
                .iter()
                .position(|k| rank(*k) > rank(s.kind))
                .unwrap_or(kinds.len());
            kinds.insert(at, s.kind);
        }
    }
    let mut next = AwayHold {
        segments: Vec::new(),
        ..hold.clone()
    };
    for kind in kinds {
        let new_group = group(&layers, kind);
        let held_group = group(&hold.segments, kind);
        if text_of(&new_group) == text_of(&held_group) {
            next.segments.extend(new_group);
        } else if !warm && !hold.kept.contains(&kind) {
            next.segments.extend(new_group);
            next.snapshot_off = true;
        } else {
            next.segments.extend(held_group);
        }
    }
    let mut prompt = SystemPrompt::new();
    for s in next.segments.iter().cloned() {
        prompt.push(s);
    }
    for s in fresh
        .segments()
        .iter()
        .filter(|s| s.kind == SegmentKind::Custom)
    {
        prompt.push(s.clone());
    }
    (
        Held {
            prompt,
            snapshot_off: next.snapshot_off,
        },
        next,
    )
}

/// `fresh` as `session` may be sent it now — see the module notes. A chat
/// with no log on disk gets it as it is; `writable` false (a log the Mac
/// owns) reads the hold and writes nothing.
pub fn hold(fresh: SystemPrompt, session: &Session, writable: bool, now_ms: i64) -> Held {
    let as_is = |prompt| Held {
        prompt,
        snapshot_off: false,
    };
    let Some(log) = session.log_path().filter(|p| p.is_file()) else {
        return as_is(fresh);
    };
    let Some(logs) = log.parent() else {
        return as_is(fresh);
    };
    let file = file_for(logs, &session.id);
    let held = load(&file);
    let has_cli = session
        .agent_session()
        .is_some_and(|(a, _)| a == crate::agent_turn::AGENT);
    let warm = crate::tool_hold::warm(
        cached_reply(session),
        &logs.join("ask").join(&session.id),
        now_ms,
    );
    let (out, next) = resolve(&fresh, held.as_ref(), has_cli, warm);
    if writable && let Err(e) = save(&file, &next) {
        eprintln!("prompt hold not saved at {}: {e}", file.display());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nightloom_core::{CacheTtl, ContentBlock, Usage};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nightloom-serve-hold-{}-{name}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A chat with a Claude Code session whose one reply was sent `ago_ms`
    /// before `now` under a 1-hour cache.
    fn chat(dir: &Path, now: i64, ago_ms: i64) -> Session {
        let mut s = Session::with_log(dir).unwrap();
        s.record_user("hi");
        s.record_agent_session(crate::agent_turn::AGENT, "cli-1");
        s.record_assistant_timed(
            "m",
            vec![ContentBlock::Text {
                text: "hello".into(),
            }],
            Some("end_turn".into()),
            Usage {
                input_tokens: 1000,
                output_tokens: 10,
                cache_read_tokens: Some(900),
                ..Usage::default()
            },
            None,
            chrono::DateTime::from_timestamp_millis(now - ago_ms).unwrap(),
            Some(CacheTtl::OneHour),
        );
        s
    }

    fn prompt(note: &str) -> SystemPrompt {
        let mut p = SystemPrompt::new();
        p.push(Segment::new(
            SegmentKind::ProjectInstructions,
            "AGENTS.md",
            "the project",
        ));
        p.push(Segment::new(SegmentKind::EngineNote, "engine-note", note));
        p
    }

    fn note_of(p: &SystemPrompt) -> String {
        text_of(&group(p.segments(), SegmentKind::EngineNote))
    }

    /// Warm: the held note goes out, byte for byte, and the CLI's record
    /// is left as it was. Cold: the new note goes out, becomes the hold,
    /// and the record goes off so it reaches the resumed chat.
    #[test]
    fn a_warm_away_chat_keeps_its_prompt_until_cold() {
        let dir = scratch("warm");
        let now = 1_800_000_000_000;
        let s = chat(&dir, now, 10 * 60_000);
        let first = hold(prompt("old note"), &s, true, now - 60_000);
        assert_eq!(note_of(&first.prompt), "old note");
        assert!(
            !first.snapshot_off,
            "a chat with no hold keeps the CLI's record"
        );

        let warm = hold(prompt("new note"), &s, true, now);
        assert_eq!(note_of(&warm.prompt), "old note");
        assert_eq!(
            warm.prompt.render_flat(),
            first.prompt.render_flat(),
            "the flag is byte-identical while warm"
        );
        assert!(!warm.snapshot_off);

        let cold = hold(prompt("new note"), &s, true, now + 2 * 3_600_000);
        assert_eq!(note_of(&cold.prompt), "new note");
        assert!(cold.snapshot_off);
        let file = file_for(&dir, &s.id);
        let kept = load(&file).unwrap();
        assert_eq!(
            text_of(&group(&kept.segments, SegmentKind::EngineNote)),
            "new note"
        );
        assert!(kept.snapshot_off);

        // Taken: the next warm turn sends the new note, the record still off.
        let after = hold(prompt("new note"), &s, true, now + 2 * 3_600_000 + 1);
        assert_eq!(note_of(&after.prompt), "new note");
        assert!(after.snapshot_off);
    }

    /// Item 1261 review: a chat that reaches this host with no hold (a
    /// Mac chat continued here) keeps the CLI's own record while warm, even
    /// when the fresh text never changes, and takes the fresh text with
    /// the record off at its first cold moment — never stuck on the record.
    #[test]
    fn a_chat_with_no_hold_keeps_the_clis_record_while_warm_then_takes_at_cold() {
        let dir = scratch("cli-record");
        let now = 1_800_000_000_000;
        let s = chat(&dir, now, 10 * 60_000);
        let first = hold(prompt("note"), &s, true, now);
        assert!(!first.snapshot_off, "warm: the CLI's record stays on");
        assert!(load(&file_for(&dir, &s.id)).unwrap().cli_record);
        let warm = hold(prompt("newer note"), &s, true, now + 1);
        assert!(!warm.snapshot_off);
        assert_eq!(note_of(&warm.prompt), "note");
        // Cold, with the same text as the hold: still taken, record off.
        let cold = hold(prompt("note"), &s, true, now + 2 * 3_600_000);
        assert!(cold.snapshot_off);
        assert_eq!(note_of(&cold.prompt), "note");
        let kept = load(&file_for(&dir, &s.id)).unwrap();
        assert!(!kept.cli_record && kept.snapshot_off);
    }

    /// No hold and cold: nothing to protect, the fresh text is taken at
    /// once with the record off (the Mac's rule).
    #[test]
    fn a_cold_chat_with_no_hold_takes_the_fresh_text_at_once() {
        let dir = scratch("cold-first");
        let now = 1_800_000_000_000;
        let s = chat(&dir, now, 3 * 3_600_000);
        let out = hold(prompt("note"), &s, true, now);
        assert!(out.snapshot_off);
        assert!(!load(&file_for(&dir, &s.id)).unwrap().cli_record);
    }

    /// A keep-warm ping that hit holds the cache past the reply's lifetime.
    #[test]
    fn a_hit_ping_keeps_the_away_chat_warm() {
        let dir = scratch("ping");
        let now = 1_800_000_000_000;
        let s = chat(&dir, now, 70 * 60_000);
        hold(prompt("old note"), &s, true, now - 65 * 60_000);
        let ask = dir.join("ask").join(&s.id);
        std::fs::create_dir_all(&ask).unwrap();
        std::fs::write(
            ask.join(crate::keep_warm::PINGS_FILE),
            format!(
                "{}\n",
                serde_json::json!({"sent_ms": now - 5 * 60_000, "cache_read": 1000,
                    "cache_write": 0, "input": 0, "output": 1, "context": 1010, "hit": true})
            ),
        )
        .unwrap();
        let warm = hold(prompt("new note"), &s, true, now);
        assert_eq!(note_of(&warm.prompt), "old note");
    }

    /// The Mac's file: its marks and notes survive a turn here, and a
    /// layer he kept on the Mac is never taken at a cold moment.
    #[test]
    fn the_macs_hold_is_read_and_its_fields_kept() {
        let dir = scratch("mac");
        let now = 1_800_000_000_000;
        let s = chat(&dir, now, 3 * 3_600_000);
        let file = file_for(&dir, &s.id);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let segs = prompt("old note");
        std::fs::write(
            &file,
            serde_json::to_string(&serde_json::json!({
                "segments": segs.segments(),
                "kept": ["project_instructions"],
                "scheduled": [],
                "snapshot_off": true,
                "rules_noted": "the rules",
            }))
            .unwrap(),
        )
        .unwrap();
        let mut fresh = SystemPrompt::new();
        fresh.push(Segment::new(
            SegmentKind::ProjectInstructions,
            "AGENTS.md",
            "a new project text",
        ));
        fresh.push(Segment::new(
            SegmentKind::EngineNote,
            "engine-note",
            "new note",
        ));
        let out = hold(fresh, &s, true, now);
        assert_eq!(note_of(&out.prompt), "new note", "cold: taken");
        assert!(
            out.prompt.render_flat().unwrap().contains("the project"),
            "kept on the Mac: never taken"
        );
        assert!(out.snapshot_off);
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(raw["rules_noted"], "the rules");
        assert_eq!(raw["kept"], serde_json::json!(["project_instructions"]));
    }

    /// A log the Mac owns is read, never written; a chat with no log gets
    /// the fresh prompt.
    #[test]
    fn a_mirrored_log_is_never_written_and_no_log_holds_nothing() {
        let dir = scratch("mirror");
        let now = 1_800_000_000_000;
        let s = chat(&dir, now, 60_000);
        let out = hold(prompt("note"), &s, false, now);
        assert_eq!(note_of(&out.prompt), "note");
        assert!(!file_for(&dir, &s.id).exists());

        let out = hold(prompt("note"), &Session::new(), true, now);
        assert_eq!(note_of(&out.prompt), "note");
        assert!(!out.snapshot_off);
    }
}
