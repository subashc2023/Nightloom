//! Pinned asides (nightshift items 1265 + 1266, his decision 2026-12-14,
//! blocker 2629): each aside thread is its own Claude Code session, forked
//! from the main chat **where it branched**, its exchanges real turns in
//! order with their own cache. Main-chat updates since the branch go in only
//! when he adds them to the message he sends (the window builds that text,
//! labelled, at the add point).
//!
//! Before: every aside question was a fresh, unsaved fork of the chat's
//! *newest* point, the thread's earlier exchanges pasted after it as quoted
//! text — so the model read main's later turns before the aside's own talk,
//! and the thread was re-written at the write price every question (~$3.55
//! over his 70 aside requests against ~$0.09 read; the 1265-1266 report).
//!
//! The shapes, all on the chat's own aside spec ([`super::AgentSpec::aside`]),
//! so the system prompt, the tools and the permission mode stay the chat's
//! and the cached prefix with them:
//!
//! | pin | command | when |
//! |---|---|---|
//! | [`AsidePin::Legacy`] | `--resume <chat> --fork-session --no-session-persistence` | Codex/Gemini paths, a caller that sends no pin |
//! | [`AsidePin::Start`] | `--resume <from> --fork-session [--resume-session-at <uuid>]`, saved | the thread's first question; a re-fork when its own session is gone |
//! | [`AsidePin::Continue`] | `--resume <its own session>`, saved, no fork | every follow-up |
//!
//! A first question with the chat untouched since is the old fork minus
//! `--no-session-persistence`, which the model is never shown — so it reads
//! the chat's cache as before (pinned by `a_pinned_start_sends_the_chats_prefix`).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use super::cli_session::{self, CliSession};

/// How one aside request is run against the CLI's sessions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AsidePin {
    /// The unsaved fork of the chat's newest point (before 1265).
    #[default]
    Legacy,
    /// Fork `from` (a session id; `None` is the chat's own) at `at` (a
    /// message uuid; `None` is its newest), and keep the fork saved: the
    /// thread's own session from now on.
    Start {
        from: Option<String>,
        at: Option<String>,
    },
    /// Resume the thread's own saved session, unforked.
    Continue { session: String },
    /// Item 1265g: a fresh saved session — the thread's first question
    /// after its compaction, the seed in front of his words
    /// ([`crate::aside_compact`]).
    Fresh,
}

/// What the window (or the phone's server) sends with a pinned question.
/// All absent is a new thread forked from the chat where it stands.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsidePinRequest {
    /// The thread's own saved session, from its last answer.
    #[serde(default)]
    pub session: Option<String>,
    /// The session it branched from — the chat's, or (item 1220, an aside
    /// of an aside) its parent aside's own — and the message it branched at.
    #[serde(default)]
    pub base_session: Option<String>,
    #[serde(default)]
    pub base_at: Option<String>,
    /// The same question with the thread's earlier exchanges carried as
    /// text (the pre-1265 framing): sent instead of the bare question when
    /// the thread's own session cannot be resumed and it is re-forked.
    #[serde(default)]
    pub carry: Option<String>,
    /// How many main-chat replies he added to this message (the composer's
    /// "add main chat updates", off by default); 0 or absent: none.
    #[serde(default)]
    pub updates: Option<u32>,
    /// For the cost record (his ask, 2026-12-14): the main chat's newest
    /// context now, and its context where the thread branched — what the
    /// pre-1265 fork would have read, and the stem this thread reads.
    #[serde(default)]
    pub main_tokens: Option<u64>,
    #[serde(default)]
    pub base_tokens: Option<u64>,
    /// Item 1272: the thread's questions stopped (or failed) before any
    /// reply text — the CLI may have been stopped before it wrote them to
    /// the thread's session. Any the session lacks go before the new words
    /// ([`unheard_in`], [`with_unheard`]).
    #[serde(default)]
    pub unheard: Vec<String>,
}

/// What a pinned request tells the window back: the thread's session (to
/// keep), where it branched, its mode, and a notice when it lost its place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinOut {
    pub session: Option<String>,
    pub base_session: Option<String>,
    pub base_at: Option<String>,
    pub mode: String,
    pub notice: Option<String>,
    /// A new thread asked while a main-chat turn was running: it branched
    /// at the chat's last finished reply, the running turn left out.
    #[serde(default)]
    pub mid_turn: bool,
}

/// The record's mode names (`aside-requests.jsonl`'s `mode`).
pub const MODE_LEGACY: &str = "legacy";
pub const MODE_PINNED: &str = "pinned";
pub const MODE_PINNED_UPDATES: &str = "pinned_updates";
pub const MODE_REFORK: &str = "refork";
/// Item 1265g: the thread's first question after its compaction.
pub const MODE_SEEDED: &str = "seeded";

impl ResolvedPin {
    /// The mode this request is recorded under.
    pub fn mode(&self, req: &AsidePinRequest) -> &'static str {
        if self.notice.is_some() {
            MODE_REFORK
        } else if req.updates.unwrap_or(0) > 0 {
            MODE_PINNED_UPDATES
        } else {
            MODE_PINNED
        }
    }
}

/// What the pre-1265 fork would have paid for the same question (his ask,
/// 2026-12-14: "actual numbers on … one version versus the other"), from
/// this pinned request's own figures. The old fork read the main chat's
/// newest context (`main_tokens`, taken warm) and re-wrote the thread —
/// this request's first-round prompt past the stem it branched from
/// (`first_read + first_write - base_tokens`); each later round read the
/// longer main prefix again. Everything else (fresh input, output) is the
/// same in both, so it is carried over from `cost_usd`. An estimate:
/// `None` without a cost, or before the rates are known.
#[allow(clippy::too_many_arguments)]
pub fn legacy_estimate(
    cost_usd: Option<f64>,
    rates: Option<&crate::usage::CacheRates>,
    first_read: u64,
    first_write: u64,
    rounds: u32,
    main_tokens: u64,
    base_tokens: u64,
) -> Option<f64> {
    let cost = cost_usd?;
    let r = rates?;
    let per = |n: u64, rate: f64| n as f64 * rate / 1_000_000.0;
    let carry = (first_read + first_write).saturating_sub(base_tokens);
    let pinned_first = per(first_read, r.read) + per(first_write, r.write_1h);
    let legacy_first = per(main_tokens, r.read) + per(carry, r.write_1h);
    let later =
        per(main_tokens.saturating_sub(base_tokens), r.read) * f64::from(rounds.saturating_sub(1));
    Some((cost - pinned_first + legacy_first + later).max(0.0))
}

/// The pin resolved against what is on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPin {
    pub pin: AsidePin,
    /// Send [`AsidePinRequest::carry`] instead of the bare question.
    pub use_carry: bool,
    /// The session the thread branches from, and where — kept on the thread
    /// for a later re-fork. `None` when the base is the chat's tip and the
    /// tip could not be read (the fork still runs).
    pub base_session: Option<String>,
    pub base_at: Option<String>,
    /// Said under the answer when the thread lost its place.
    pub notice: Option<String>,
    /// Branched at the last finished reply, a turn running past it.
    pub mid_turn: bool,
}

/// Said when the thread's own session file is gone (the CLI prunes old
/// transcripts) and it was re-made where it branched.
pub const REFORKED: &str = "This aside's saved session was not found, so it was re-made from where it branched off the main chat; its earlier exchanges went along as text this once.";
/// Said when even the branch point is gone: it now starts from the chat as it stands.
pub const REBASED: &str = "This aside's saved session and the point where it branched were both gone, so it now starts from the main chat as it stands — the main chat's later turns are in its context from here on.";

/// Whether the CLI keeps a file for session `id` (under `projects`, the
/// folder for `cwd` first).
pub fn session_exists(projects: &Path, cwd: &Path, id: &str) -> bool {
    cli_session::find(projects, cwd, id).is_ok()
}

/// Where a thread started now branches in session `id`: the newest
/// **finished** reply's uuid, and whether a turn is running past it. Read
/// from the session file alone — never from the chat's turn state (his
/// rule 2026-12-14: a pinned aside's send path depends only on its own
/// thread): the newest turn is finished when its last reply node ended the
/// turn (`stop_reason` `end_turn` / `stop_sequence`); otherwise it is still
/// running (or was stopped) and the turn before it is the branch point.
/// `None` when no turn has finished.
pub fn finished_leaf(projects: &Path, cwd: &Path, id: &str) -> Option<(String, bool)> {
    let path = cli_session::find(projects, cwd, id).ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    finished_leaf_in(&text)
}

/// [`finished_leaf`] over a session file's text.
pub fn finished_leaf_in(text: &str) -> Option<(String, bool)> {
    let session = CliSession::parse(text).ok()?;
    let newest = session.turn_leaf_uuid(0).ok()?;
    if ends_turn(text, &newest) {
        return Some((newest, false));
    }
    session.turn_leaf_uuid(1).ok().map(|u| (u, true))
}

/// Whether the node `uuid` is a reply that ended its turn.
fn ends_turn(text: &str, uuid: &str) -> bool {
    text.lines()
        .rev()
        .filter(|l| l.contains(uuid))
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find(|v| v.get("uuid").and_then(|u| u.as_str()) == Some(uuid))
        .and_then(|v| {
            v.pointer("/message/stop_reason")
                .and_then(|r| r.as_str())
                .map(|r| r == "end_turn" || r == "stop_sequence")
        })
        .unwrap_or(false)
}

/// Item 1272 (his report, 8:40 PM Dec 14): of `asked`, the questions no
/// user message in session file `text` holds — trimmed, matched as a
/// substring of a user message's text (the CLI may wrap his words). In
/// order. A line that is not JSON is skipped.
pub fn unheard_in(text: &str, asked: &[String]) -> Vec<String> {
    let said: Vec<String> = text
        .lines()
        .filter(|l| l.contains("\"user\""))
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v.get("type").and_then(|t| t.as_str()) == Some("user"))
        .filter_map(|v| {
            let content = v.pointer("/message/content")?;
            Some(match content {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Array(blocks) => blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(|t| t.as_str()) == Some("text"))
                    .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => return None,
            })
        })
        .collect();
    asked
        .iter()
        .map(|q| q.trim())
        .filter(|q| !q.is_empty() && !said.iter().any(|s| s.contains(q)))
        .map(str::to_string)
        .collect()
}

/// [`unheard_in`] over session `id`'s file; every one when the file cannot
/// be read (never drop his words on a doubt).
pub fn unheard(projects: &Path, cwd: &Path, id: &str, asked: &[String]) -> Vec<String> {
    let text = cli_session::find(projects, cwd, id)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok());
    match text {
        Some(text) => unheard_in(&text, asked),
        None => asked
            .iter()
            .map(|q| q.trim())
            .filter(|q| !q.is_empty())
            .map(str::to_string)
            .collect(),
    }
}

/// Item 1272: the new words with the stopped questions the session lacks
/// in front, said as such. `text` alone when none.
pub fn with_unheard(missing: &[String], text: &str) -> String {
    if missing.is_empty() {
        return text.to_string();
    }
    let lead = if missing.len() == 1 {
        "Before my new message: this earlier message of mine in this side conversation was stopped before you read it. Read it first:"
    } else {
        "Before my new message: these earlier messages of mine in this side conversation were stopped before you read them. Read them first, in order:"
    };
    format!(
        "{lead}\n\n{}\n\nMy new message:\n\n{text}",
        missing.join("\n\n---\n\n")
    )
}

/// Said when a new aside is asked before the chat's first reply finished:
/// there is no settled point to branch from (the one wait left, in words).
pub const NO_FINISHED_TURN: &str = "This chat's first reply has not finished yet, so there is no settled point for an aside to branch from. Ask again once it has answered.";

/// Resolve a request: continue the thread's own session while its file is
/// there; else re-fork where it branched; else from the chat's tip.
/// `chat_session` is the chat's current CLI session (the spec's `resume`).
pub fn resolve(
    req: &AsidePinRequest,
    chat_session: Option<&str>,
    projects: Option<&Path>,
    cwd: &Path,
) -> ResolvedPin {
    let exists = |id: &str| projects.is_some_and(|p| session_exists(p, cwd, id));
    let own = req.session.as_deref().filter(|s| !s.trim().is_empty());
    if let Some(session) = own
        && exists(session)
    {
        return ResolvedPin {
            pin: AsidePin::Continue {
                session: session.to_string(),
            },
            use_carry: false,
            base_session: req.base_session.clone(),
            base_at: req.base_at.clone(),
            notice: None,
            mid_turn: false,
        };
    }
    let lost = own.is_some();
    let carry = req.carry.as_deref().is_some_and(|c| !c.trim().is_empty());
    if let Some(base) = req.base_session.as_deref().filter(|s| !s.trim().is_empty())
        && exists(base)
    {
        // A new thread (no session yet) branching from a parent aside: its
        // tip now. A lost thread: where it branched.
        let finished = match &req.base_at {
            Some(_) => None,
            None => projects.and_then(|p| finished_leaf(p, cwd, base)),
        };
        let mid_turn = finished.as_ref().is_some_and(|(_, m)| *m);
        let at = req.base_at.clone().or(finished.map(|(u, _)| u));
        return ResolvedPin {
            pin: AsidePin::Start {
                from: Some(base.to_string()),
                // A stored branch point always; a parent's tip only when a
                // turn runs past its last finished reply.
                at: if lost || req.base_at.is_some() || mid_turn {
                    at.clone()
                } else {
                    None
                },
            },
            use_carry: lost && carry,
            base_session: Some(base.to_string()),
            base_at: at,
            notice: lost.then(|| REFORKED.to_string()),
            mid_turn,
        };
    }
    // From the chat as it stands: its tip is the branch point.
    // Branched at the chat's newest finished reply: with no turn running,
    // the plain fork of its tip (byte for byte the old aside, so it reads
    // the chat's cache); with one running, cut before it.
    let finished = chat_session.and_then(|c| projects.and_then(|p| finished_leaf(p, cwd, c)));
    let mid_turn = finished.as_ref().is_some_and(|(_, m)| *m);
    let base_at = finished.map(|(u, _)| u);
    let rebased = lost || req.base_session.is_some();
    ResolvedPin {
        pin: AsidePin::Start {
            from: None,
            at: if mid_turn { base_at.clone() } else { None },
        },
        use_carry: rebased && carry,
        base_session: chat_session.map(str::to_string),
        base_at,
        notice: rebased.then(|| REBASED.to_string()),
        mid_turn,
    }
}

impl super::AgentSpec {
    /// Point an aside's spec ([`Self::aside`]) at its pin. Nothing the model
    /// is shown changes: only `--resume`, `--fork-session`,
    /// `--resume-session-at` and `--no-session-persistence`.
    pub fn pin_aside(&mut self, pin: &AsidePin) {
        match pin {
            AsidePin::Legacy => {}
            AsidePin::Start { from, at } => {
                if let Some(from) = from {
                    self.resume = Some(from.clone());
                }
                self.fork_session = true;
                self.resume_at = at.clone();
                self.no_session_persistence = false;
            }
            AsidePin::Continue { session } => {
                self.resume = Some(session.clone());
                self.fork_session = false;
                self.resume_at = None;
                self.no_session_persistence = false;
            }
            AsidePin::Fresh => {
                self.resume = None;
                self.fork_session = false;
                self.resume_at = None;
                self.no_session_persistence = false;
            }
        }
    }
}

/// Item 1265 follow-up (keep-warm for a pinned aside): the spec the
/// thread's next follow-up sends — the chat's aside spec on the thread's
/// model and effort, resuming the thread's own session unforked. Unseated:
/// a seat changes hooks and the browser argument only, never what the model
/// is shown ([`super::AgentSpec::seat_aside`]), so a keep-warm ping built
/// from it ([`super::AgentSpec::keep_warm_ping`]) sends the thread's prefix.
pub fn followup_spec(
    chat: &super::AgentSpec,
    model: Option<&str>,
    effort: Option<&str>,
    session: &str,
) -> Option<super::AgentSpec> {
    let pin = AsidePin::Continue {
        session: session.to_string(),
    };
    let mut spec = pinned_spec(chat, model, effort, &pin)?;
    spec.pin_aside(&pin);
    Some(spec)
}

/// Whether a pinned aside's request needs the chat's own saved session:
/// only one that forks the chat at its tip ([`AsidePin::Start`] with no
/// parent) or the legacy fork. A thread's own session, a parent aside's
/// branch and a fresh session name their own (item 1304 follow-up: a chat
/// compacted in place has none until its next reply, and its threads'
/// follow-ups were refused).
pub fn needs_chat_session(pin: &AsidePin) -> bool {
    matches!(pin, AsidePin::Legacy | AsidePin::Start { from: None, .. })
}

/// The chat's aside spec on `model` / `effort` for `pin`, before
/// [`super::AgentSpec::pin_aside`]: `None` only when the pin forks the
/// chat's session and the chat has none.
pub fn pinned_spec(
    chat: &super::AgentSpec,
    model: Option<&str>,
    effort: Option<&str>,
    pin: &AsidePin,
) -> Option<super::AgentSpec> {
    match chat.aside_with(model, effort) {
        Some(spec) => Some(spec),
        None if !needs_chat_session(pin) => Some(chat.fresh_aside_with(model, effort)),
        None => None,
    }
}

/// Item 1265 follow-up (review): the spec a pinned aside's request was
/// actually sent on — the chat's aside spec on its model and effort,
/// seated (when the window gave a seat), then pinned. Its prefix print is
/// the baseline the thread's keep-warm pings are gated on (item 1093).
pub fn sent_spec(
    chat: &super::AgentSpec,
    model: Option<&str>,
    effort: Option<&str>,
    seat: Option<&super::AsideSeat>,
    pin: &AsidePin,
) -> Option<super::AgentSpec> {
    let mut spec = pinned_spec(chat, model, effort, pin)?;
    if let Some(seat) = seat {
        spec.seat_aside(seat);
    }
    spec.pin_aside(pin);
    Some(spec)
}

/// Where a deleted aside's session goes: `<chat's sessions folder>/trash/aside-sessions/`.
pub fn trash_dir(log_dir: &Path) -> PathBuf {
    log_dir.join("trash").join("aside-sessions")
}

/// Move the thread's saved session to Nightloom's trash (practices §7:
/// never hard-deleted). `Ok(None)` when there was no file to move.
pub fn trash_session(
    projects: &Path,
    cwd: &Path,
    id: &str,
    trash: &Path,
) -> Result<Option<PathBuf>, String> {
    let Ok(file) = cli_session::find(projects, cwd, id) else {
        return Ok(None);
    };
    std::fs::create_dir_all(trash).map_err(|e| e.to_string())?;
    let mut dest = trash.join(format!("{id}.jsonl"));
    if dest.exists() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        dest = trash.join(format!("{id}.{stamp}.jsonl"));
    }
    std::fs::rename(&file, &dest).map_err(|e| e.to_string())?;
    Ok(Some(dest))
}

/// Item 1304: a new thread asked of a chat compacted (or handed off) in
/// place with no reply since has no chat session to fork — the chat's next
/// turn starts fresh with the brief. Its first question does the same: a
/// fresh saved session (`Fresh`), the brief going on the wire before it.
/// `true` when it applied; a thread with its own session or a parent
/// aside's branch is left as it was.
pub fn seed_from_chat_brief(pin: &mut AsidePin) -> bool {
    match pin {
        AsidePin::Start { from: None, .. } => {
            *pin = AsidePin::Fresh;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests_1304 {
    use super::*;

    /// Item 1304: only a new thread from the chat's tip is seeded.
    #[test]
    fn a_new_thread_on_a_compacted_chat_starts_fresh_and_others_are_kept() {
        let mut start = AsidePin::Start {
            from: None,
            at: None,
        };
        assert!(seed_from_chat_brief(&mut start));
        assert!(matches!(start, AsidePin::Fresh));
        let mut own = AsidePin::Continue {
            session: "thread".into(),
        };
        assert!(!seed_from_chat_brief(&mut own));
        assert!(matches!(own, AsidePin::Continue { .. }));
        let mut parent = AsidePin::Start {
            from: Some("parent".into()),
            at: None,
        };
        assert!(!seed_from_chat_brief(&mut parent));
        assert!(matches!(parent, AsidePin::Start { from: Some(_), .. }));
    }
}

#[cfg(test)]
mod tests {
    use super::super::AgentSpec;
    use super::*;

    fn chat() -> AgentSpec {
        let mut s = AgentSpec::new("/work");
        s.model = Some("opus".into());
        s.resume = Some("chat-1".into());
        s
    }

    fn without(args: &[String], drop: &[&str]) -> Vec<String> {
        args.iter()
            .filter(|a| !drop.contains(&a.as_str()))
            .cloned()
            .collect()
    }

    /// The first question of a thread, main untouched since: the very bytes
    /// the old fork sent, but for the flag that keeps it saved — so the
    /// prefix (system prompt, tools, mode, the chat's history) is the chat's
    /// and its cache is read.
    #[test]
    fn a_pinned_start_sends_the_chats_prefix() {
        let legacy = chat().aside().unwrap();
        let mut start = chat().aside().unwrap();
        start.pin_aside(&AsidePin::Start {
            from: None,
            at: None,
        });
        let a = legacy.args("why?");
        let b = start.args("why?");
        assert!(a.iter().any(|x| x == "--no-session-persistence"));
        assert!(!b.iter().any(|x| x == "--no-session-persistence"));
        assert_eq!(without(&a, &["--no-session-persistence"]), b);
        // The prefix print (what the cache-miss check hashes) is the same.
        let pa = crate::cache_miss::print_of(&crate::cache_miss::parts_of(&legacy));
        let pb = crate::cache_miss::print_of(&crate::cache_miss::parts_of(&start));
        assert_eq!(pa, pb);
        assert_eq!(legacy.env_set(), start.env_set());
    }

    /// Item 1265 follow-up: a keep-warm ping of a pinned thread forks the
    /// thread's own session (so it leaves no file and no turn behind) and
    /// sends the same cached prefix its next follow-up sends — on every
    /// permission mode and on another model, the thread's own.
    #[test]
    fn a_pinned_threads_ping_sends_its_follow_ups_prefix() {
        for mode in [
            None,
            Some("auto"),
            Some("plan"),
            Some("bypassPermissions"),
            Some("dontAsk"),
        ] {
            for model in [None, Some("haiku"), Some("sonnet")] {
                let mut c = chat();
                c.permission_mode = mode.map(String::from);
                let follow = followup_spec(&c, model, None, "aside-9").unwrap();
                let ping = follow.keep_warm_ping().unwrap();
                let args = ping.args("ok");
                let at = args.iter().position(|a| a == "--resume").unwrap();
                assert_eq!(args[at + 1], "aside-9", "{mode:?} {model:?}");
                assert!(args.iter().any(|a| a == "--fork-session"));
                assert!(args.iter().any(|a| a == "--no-session-persistence"));
                assert!(!args.iter().any(|a| a == "--resume-session-at"));
                let pf = crate::cache_miss::print_of(&crate::cache_miss::parts_of(&follow));
                let pp = crate::cache_miss::print_of(&crate::cache_miss::parts_of(&ping));
                assert!(
                    crate::cache_miss::changed(&pf, &pp, Some(&crate::cache_miss::CACHE_PARTS))
                        .is_empty(),
                    "{mode:?} {model:?}"
                );
            }
        }
    }

    /// A follow-up resumes the thread's own session: no fork, no later
    /// chat turns, everything else the chat's.
    #[test]
    fn a_follow_up_resumes_its_own_session_unforked() {
        let mut s = chat().aside().unwrap();
        s.pin_aside(&AsidePin::Continue {
            session: "aside-7".into(),
        });
        let args = s.args("and then?");
        let at = args.iter().position(|a| a == "--resume").unwrap();
        assert_eq!(args[at + 1], "aside-7");
        assert!(!args.iter().any(|a| a == "--fork-session"));
        assert!(!args.iter().any(|a| a == "--no-session-persistence"));
        assert!(!args.iter().any(|a| a == "--resume-session-at"));
    }

    /// Item 1265g: the first question after a compaction is a fresh saved
    /// session — nothing resumed, nothing forked, kept for the next.
    #[test]
    fn a_seeded_question_starts_a_fresh_saved_session() {
        let mut s = chat().aside().unwrap();
        s.pin_aside(&AsidePin::Fresh);
        let args = s.args("SEED\n---\n\nwords");
        assert!(!args.iter().any(|a| a == "--resume"), "{args:?}");
        assert!(!args.iter().any(|a| a == "--fork-session"));
        assert!(!args.iter().any(|a| a == "--no-session-persistence"));
        assert!(!args.iter().any(|a| a == "--resume-session-at"));
    }

    /// A re-fork names where it branched, after `--fork-session`.
    #[test]
    fn a_refork_cuts_the_base_where_it_branched() {
        let mut s = chat().aside().unwrap();
        s.pin_aside(&AsidePin::Start {
            from: Some("chat-0".into()),
            at: Some("u-10".into()),
        });
        let args = s.args("q");
        let at = args.iter().position(|a| a == "--resume").unwrap();
        assert_eq!(
            &args[at..at + 5],
            [
                "--resume",
                "chat-0",
                "--fork-session",
                "--resume-session-at",
                "u-10"
            ]
        );
    }

    /// A scratch folder, removed when dropped.
    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("nightloom-pin-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn session_file(projects: &Path, cwd: &Path, id: &str, body: &str) {
        let dir = projects.join(cli_session::project_folder(cwd));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{id}.jsonl")), body).unwrap();
    }

    fn line(uuid: &str, parent: Option<&str>, kind: &str, text: &str) -> String {
        let content = if kind == "user" {
            serde_json::json!(text)
        } else {
            serde_json::json!([{"type": "text", "text": text}])
        };
        let mut message = serde_json::json!({"role": kind, "content": content});
        if kind == "assistant" {
            message["stop_reason"] = serde_json::json!("end_turn");
        }
        serde_json::json!({
            "type": kind, "uuid": uuid, "parentUuid": parent,
            "sessionId": "s", "version": "2.1.330", "message": message,
        })
        .to_string()
    }

    /// Main 1–10 then the aside's turns, never main 11–15 unless added: a
    /// thread with its own session continues it; a new thread branches at
    /// the chat's newest reply and records it.
    #[test]
    fn chronology_follow_ups_stay_on_the_threads_own_session() {
        let tmp = Tmp::new();
        let projects = tmp.path();
        let cwd = Path::new("/work");
        let mut main = Vec::new();
        let mut parent: Option<String> = None;
        for i in 1..=10 {
            let u = format!("m{i}");
            let r = format!("r{i}");
            main.push(line(&u, parent.as_deref(), "user", &format!("main {i}")));
            main.push(line(&r, Some(&u), "assistant", &format!("reply {i}")));
            parent = Some(r);
        }
        session_file(projects, cwd, "chat-1", &(main.join("\n") + "\n"));
        // A new thread: branches at main's reply 10.
        let first = resolve(
            &AsidePinRequest::default(),
            Some("chat-1"),
            Some(projects),
            cwd,
        );
        assert_eq!(
            first.pin,
            AsidePin::Start {
                from: None,
                at: None
            }
        );
        assert_eq!(first.base_at.as_deref(), Some("r10"));
        assert_eq!(first.base_session.as_deref(), Some("chat-1"));
        assert!(first.notice.is_none() && !first.use_carry);
        // Main moves on to 15 (a new session id after, say, an edit); the
        // thread's own session holds main 1–10 and its exchange.
        session_file(projects, cwd, "aside-1", "{}\n");
        let req = AsidePinRequest {
            session: Some("aside-1".into()),
            base_session: Some("chat-1".into()),
            base_at: Some("r10".into()),
            carry: Some("earlier exchanges … then the question".into()),
            ..Default::default()
        };
        let next = resolve(&req, Some("chat-2"), Some(projects), cwd);
        assert_eq!(
            next.pin,
            AsidePin::Continue {
                session: "aside-1".into()
            }
        );
        assert!(!next.use_carry);
        // Its session pruned: re-forked at r10, never main's tip, the
        // thread carried once, and he is told.
        std::fs::remove_file(
            projects
                .join(cli_session::project_folder(cwd))
                .join("aside-1.jsonl"),
        )
        .unwrap();
        let lost = resolve(&req, Some("chat-2"), Some(projects), cwd);
        assert_eq!(
            lost.pin,
            AsidePin::Start {
                from: Some("chat-1".into()),
                at: Some("r10".into())
            }
        );
        assert!(lost.use_carry);
        assert_eq!(lost.notice.as_deref(), Some(REFORKED));
    }

    /// A new aside asked while main's turn 3 runs branches at reply 2 —
    /// read from the session file alone, never the chat's turn state — and
    /// says so (`mid_turn`).
    #[test]
    fn a_new_aside_mid_turn_branches_at_the_last_finished_reply() {
        let tmp = Tmp::new();
        let cwd = Path::new("/work");
        let mut main = vec![
            line("m1", None, "user", "main 1"),
            line("r1", Some("m1"), "assistant", "reply 1"),
            line("m2", Some("r1"), "user", "main 2"),
            line("r2", Some("m2"), "assistant", "reply 2"),
        ];
        // Turn 3 in flight: a tool call, no end of turn yet.
        main.push(line("m3", Some("r2"), "user", "main 3"));
        let mut running: serde_json::Value =
            serde_json::from_str(&line("t3", Some("m3"), "assistant", "reading…")).unwrap();
        running["message"]["stop_reason"] = serde_json::json!("tool_use");
        main.push(running.to_string());
        session_file(tmp.path(), cwd, "chat-1", &main.join("\n"));
        let r = resolve(
            &AsidePinRequest::default(),
            Some("chat-1"),
            Some(tmp.path()),
            cwd,
        );
        assert!(r.mid_turn);
        assert_eq!(r.base_at.as_deref(), Some("r2"));
        assert_eq!(
            r.pin,
            AsidePin::Start {
                from: None,
                at: Some("r2".into())
            }
        );
        // Finished: the plain tip fork, no cut.
        main.pop();
        main.push(line("r3", Some("m3"), "assistant", "reply 3"));
        session_file(tmp.path(), cwd, "chat-1", &main.join("\n"));
        let r = resolve(
            &AsidePinRequest::default(),
            Some("chat-1"),
            Some(tmp.path()),
            cwd,
        );
        assert!(!r.mid_turn);
        assert_eq!(r.base_at.as_deref(), Some("r3"));
        assert_eq!(
            r.pin,
            AsidePin::Start {
                from: None,
                at: None
            }
        );
    }

    /// An aside of an aside (item 1220) forks its parent's session at the
    /// parent's newest answer.
    #[test]
    fn a_branch_of_an_aside_forks_the_parents_session() {
        let tmp = Tmp::new();
        let cwd = Path::new("/work");
        let body = [
            line("q1", None, "user", "aside q"),
            line("a1", Some("q1"), "assistant", "aside a"),
        ]
        .join("\n");
        session_file(tmp.path(), cwd, "aside-p", &body);
        let req = AsidePinRequest {
            base_session: Some("aside-p".into()),
            ..Default::default()
        };
        let r = resolve(&req, Some("chat-1"), Some(tmp.path()), cwd);
        assert_eq!(
            r.pin,
            AsidePin::Start {
                from: Some("aside-p".into()),
                at: None
            }
        );
        assert_eq!(r.base_at.as_deref(), Some("a1"));
        assert!(r.notice.is_none());
    }

    /// The counterfactual: a thread of 26k on a 133k stem, main now at
    /// 149k — the old fork read 149k and wrote the 26k again; the pinned
    /// one read stem and thread (case A of the 1265-1266 report).
    #[test]
    fn the_legacy_estimate_rewrites_the_thread_and_reads_mains_tip() {
        let rates = crate::usage::CacheRates {
            model: "claude-opus-5-5".into(),
            read: 0.20,
            write_1h: 8.0,
            write_5m: 5.0,
            source: "rates",
            pings: 0,
            ratio_from: None,
        };
        // Pinned: read 159k (stem + thread), wrote 1k (the question).
        let pinned_first = 159_000.0 * 0.20 / 1e6 + 1_000.0 * 8.0 / 1e6;
        let cost = pinned_first + 0.10; // + output
        let est = legacy_estimate(
            Some(cost),
            Some(&rates),
            159_000,
            1_000,
            1,
            149_000,
            133_000,
        )
        .unwrap();
        // Legacy: read 149k, wrote 27k (thread + question).
        let want = 149_000.0 * 0.20 / 1e6 + 27_000.0 * 8.0 / 1e6 + 0.10;
        assert!((est - want).abs() < 1e-9, "{est} vs {want}");
        assert!(est > cost);
        assert_eq!(legacy_estimate(None, Some(&rates), 1, 1, 1, 1, 1), None);
    }

    #[test]
    fn deleting_a_thread_moves_its_session_to_the_trash() {
        let tmp = Tmp::new();
        let projects = tmp.path().join("projects");
        let cwd = Path::new("/work");
        session_file(&projects, cwd, "aside-9", "{}\n");
        let trash = trash_dir(&tmp.path().join("sessions"));
        let moved = trash_session(&projects, cwd, "aside-9", &trash)
            .unwrap()
            .unwrap();
        assert!(moved.is_file());
        assert!(!session_exists(&projects, cwd, "aside-9"));
        assert_eq!(
            trash_session(&projects, cwd, "aside-9", &trash).unwrap(),
            None
        );
    }

    /// Item 1272: a stopped question the session never got is found
    /// missing; one it holds (alone or wrapped) is not.
    #[test]
    fn unheard_finds_a_stopped_question_the_session_lacks() {
        let session = [
            r#"{"type":"user","uuid":"u1","message":{"role":"user","content":"first question"}}"#,
            r#"{"type":"assistant","uuid":"a1","message":{"role":"assistant","content":[{"type":"text","text":"second question"}]}}"#,
            r#"{"type":"user","uuid":"u2","message":{"role":"user","content":[{"type":"text","text":"Before: the long one\n\nMy new message:\n\nx"}]}}"#,
            "not json",
        ]
        .join("\n");
        let asked = vec![
            "first question".to_string(),
            "  the long one ".to_string(),
            "second question".to_string(),
            "   ".to_string(),
        ];
        // The assistant's words never count as his message.
        assert_eq!(
            unheard_in(&session, &asked),
            vec!["second question".to_string()]
        );
        assert!(unheard_in(&session, &[]).is_empty());
    }

    /// Item 1272: a session file that cannot be read loses none of them.
    #[test]
    fn unheard_keeps_every_question_when_the_session_is_gone() {
        let dir = Tmp::new();
        let cwd = Path::new("/work");
        let asked = vec!["a".to_string(), " ".to_string(), "b".to_string()];
        assert_eq!(
            unheard(dir.path(), cwd, "no-such-session", &asked),
            vec!["a".to_string(), "b".to_string()]
        );
        // With the file: only what it lacks.
        let held = r#"{"type":"user","uuid":"u1","message":{"role":"user","content":"a"}}"#;
        session_file(dir.path(), cwd, "aside-9", held);
        assert_eq!(
            unheard(dir.path(), cwd, "aside-9", &asked),
            vec!["b".to_string()]
        );
    }

    /// Item 1272: the missing questions go first, in order, said as such.
    #[test]
    fn with_unheard_puts_the_missing_questions_first() {
        assert_eq!(with_unheard(&[], "new"), "new");
        let one = with_unheard(&["q1".to_string()], "new");
        assert!(one.contains("this earlier message of mine"));
        assert!(one.find("q1").unwrap() < one.find("My new message:").unwrap());
        assert!(one.ends_with("My new message:\n\nnew"));
        let two = with_unheard(&["q1".to_string(), "q2".to_string()], "new");
        assert!(two.contains("in order"));
        assert!(two.find("q1").unwrap() < two.find("q2").unwrap());
    }
}
