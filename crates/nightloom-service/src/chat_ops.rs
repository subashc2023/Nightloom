//! The chat's own edits — reword, remove, restore, rewind, fork, continue,
//! delete, kind — as functions of a log, shared by the desktop's commands
//! and the away server (nightshift item 246 wave 4, 4A; the pattern
//! [`crate::agent_turn`] set for the turn in item 268).
//!
//! Each function here is the body a desktop command ran, lifted as it was:
//! it takes the chat's [`Session`] (and the folder its logs live in, where
//! it makes a new chat), plus [`OnCli`] when the chat runs on the Claude
//! Code engine — the folder the CLI files its history under and, on the
//! desktop, the live agent to point at the copy an edit makes. What only
//! the window owns stays in the desktop's command: the chat and agent
//! locks, the held set, events to the window. `serve` calls the same
//! functions with no live agent: its next turn reads the CLI handle off the
//! log ([`crate::serve::ServeHost::spec_for`]), which is where
//! [`CliChange::adopt`] records it either way.
//!
//! The rule every edit keeps (from the desktop, unchanged): the CLI copy is
//! made *before* the log's marker, so a refusal leaves the log as it was.

use std::path::{Path, PathBuf};

use nightloom_core::{ChatKind, ChatMode, EditedAttachments, Session, SessionEvent};
use serde::{Deserialize, Serialize};

use crate::agent::ClaudeCodeAgent;
use crate::agent::cli_session::{self, Block, CliSession, Target};
use crate::agent_turn::AGENT;
use crate::store;

/// A chat on the Claude Code engine: the folder its CLI history is filed
/// under (the agent's working directory), and the live agent to point at
/// a copy, when there is one. The desktop passes its connected agent;
/// `serve` has none between turns and passes only the folder.
pub struct OnCli<'a> {
    pub workspace: PathBuf,
    pub agent: Option<&'a mut ClaudeCodeAgent>,
}

impl<'a> OnCli<'a> {
    /// The desktop's case: the connected agent and its own folder.
    pub fn of(agent: &'a mut ClaudeCodeAgent) -> Self {
        Self {
            workspace: agent.spec().workspace.clone(),
            agent: Some(agent),
        }
    }

    /// `serve`'s case: the folder alone; the next turn resumes what the
    /// log records.
    pub fn at(workspace: PathBuf) -> Self {
        Self {
            workspace,
            agent: None,
        }
    }
}

/// The folder and the agent apart, as the bodies below read them.
fn split(cli: Option<OnCli<'_>>) -> (Option<PathBuf>, Option<&mut ClaudeCodeAgent>) {
    match cli {
        Some(c) => (Some(c.workspace), c.agent),
        None => (None, None),
    }
}

/// The turn the caller meant (nightshift backlog 364, 2026-10-13): `index`
/// re-aimed by the send time of his message that opened its exchange, and
/// for a reply its place among that exchange's replies
/// ([`Session::aim_turn`]), when the caller sends one; bare, as before, when
/// it does not. A window whose list is out of step with the log names
/// another turn by its bare index — the hazard backlog 361 met for a fork.
pub fn aimed(
    session: &Session,
    index: usize,
    at: Option<chrono::DateTime<chrono::Utc>>,
    nth: Option<usize>,
) -> Result<usize, String> {
    match at {
        Some(at) => session.aim_turn(index, at, nth),
        None => Ok(index),
    }
}

/// "Edit and save" (nightshift backlog 062; `block` backlog 066): an `Edit`
/// marker on the log — on the turn, or on one text block of a reply — and,
/// on Claude Code, the CLI's history rewritten by copy first. The desktop's
/// `edit_message` with `mode: "save"`; `"send"` is a [`fork`].
/// `attachments` (2026-10-11, item 336): a user message's whole set from
/// here on, the edit box's chips; `None` leaves them as they are.
pub fn edit_saved(
    session: &mut Session,
    cli: Option<OnCli<'_>>,
    index: usize,
    text: String,
    block: Option<usize>,
    attachments: Option<EditedAttachments>,
) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("an edit cannot be empty; remove the turn instead".into());
    }
    if attachments.is_some() && block.is_some() {
        return Err("a reply's block has no attachments to edit".into());
    }
    if !session.is_editable(index) {
        return Err(
            "only user messages and assistant replies with text can be edited; a tool result can be removed instead".into(),
        );
    }
    let (workspace, agent) = split(cli);
    let change = match &workspace {
        Some(_) if is_stand_in_reply(session, index) => CliChange::Untouched,
        Some(cwd) => {
            let target = cli_target(session, index)?;
            let nth = match block {
                Some(b) => match cli_block(session, index, b)? {
                    Block::Text(nth) => Some(nth),
                    Block::ToolUse(_) => {
                        return Err(format!(
                            "block {b} of event {index} is a tool call, which cannot be reworded; it can be removed"
                        ));
                    }
                },
                None => None,
            };
            let new_text = text.clone();
            // Item 336: an edit that sets the attachments rebuilds the
            // turn's node whole — caption, images, documents — as it would
            // have been sent.
            // Item 340: a words-only Save on a user turn that carries
            // attachments rebuilds it with the set it carries now, since
            // `rewrite` keeps only the first text block and a text
            // attachment travels as a second one.
            let set = match (&attachments, block) {
                (Some(set), _) => Some(set.clone()),
                (None, None) => current_attachments(session, index),
                (None, Some(_)) => None,
            };
            edit_on_cli(session, cwd, move |cli| match (nth, set) {
                (_, Some(set)) => cli
                    .rewrite_user(&target, &new_text, &set.images, &set.documents)
                    .map(Some),
                (Some(nth), None) => cli.rewrite_block(&target, nth, &new_text).map(Some),
                (None, None) => cli.rewrite(&target, &new_text).map(Some),
            })?
        }
        None => CliChange::Untouched,
    };
    match (block, attachments) {
        (_, Some(set)) => session.edit_with_attachments(index, text, set)?,
        (Some(b), None) => session.edit_block(index, b, text)?,
        (None, None) => session.edit(index, text)?,
    }
    change.adopt(session, agent);
    Ok(())
}

/// The images and documents the user message at `index` carries now — the
/// latest live edit's set, else its own — or `None` for a reply or a turn
/// with none (2026-10-11, nightshift item 340).
fn current_attachments(session: &Session, index: usize) -> Option<EditedAttachments> {
    let set = match session.edit_attachments().get(index).copied().flatten() {
        Some(set) => set.clone(),
        None => match session.events().get(index) {
            Some(SessionEvent::UserMessage {
                images, documents, ..
            }) => EditedAttachments {
                images: images.clone(),
                documents: documents.clone(),
            },
            _ => return None,
        },
    };
    (!set.images.is_empty() || !set.documents.is_empty()).then_some(set)
}

/// Remove the turn at `index` from the context (backlog 062): the `Elide`
/// marker; on Claude Code the CLI's copy drops a text turn outright and
/// marks a turn with tool calls ([`CliSession::remove`]).
pub fn remove_message(
    session: &mut Session,
    cli: Option<OnCli<'_>>,
    index: usize,
) -> Result<(), String> {
    if !matches!(
        session.events().get(index),
        Some(SessionEvent::UserMessage { .. } | SessionEvent::AssistantMessage { .. })
    ) {
        return Err(format!(
            "event {index} is not a turn; the context panel removes tool results"
        ));
    }
    let (workspace, agent) = split(cli);
    let change = match &workspace {
        Some(_) if is_stand_in_reply(session, index) => CliChange::Untouched,
        Some(cwd) => {
            let target = cli_target(session, index)?;
            edit_on_cli(session, cwd, move |cli| cli.remove(&target).map(Some))?
        }
        None => CliChange::Untouched,
    };
    session.elide([index])?;
    change.adopt(session, agent);
    Ok(())
}

/// Put back the turn [`remove_message`] took out (backlog 064): the
/// `Unelide` marker; on Claude Code a third copy with the turn's nodes back
/// from the file it was removed from ([`restore_on_cli`]).
pub fn restore_message(
    session: &mut Session,
    cli: Option<OnCli<'_>>,
    index: usize,
) -> Result<(), String> {
    if !session.elide_flags().get(index).copied().unwrap_or(false) {
        return Err(format!("event {index} is not removed from the context"));
    }
    let (workspace, agent) = split(cli);
    let change = match &workspace {
        Some(cwd) => restore_on_cli(session, cwd, index, None)?,
        None => CliChange::Untouched,
    };
    session.unelide([index])?;
    change.adopt(session, agent);
    Ok(())
}

/// Remove one block of the reply at `index` (backlog 066): a text block, or
/// a call with its result. A subagent's steps are the window's; the CLI
/// never had them, so its history is left alone for those.
pub fn remove_block(
    session: &mut Session,
    cli: Option<OnCli<'_>>,
    index: usize,
    block: usize,
) -> Result<(), String> {
    let (workspace, agent) = split(cli);
    let change = match &workspace {
        Some(_) if is_narrative_block(session, index, block) => CliChange::Untouched,
        Some(_) if is_stand_in_reply(session, index) => CliChange::Untouched,
        Some(cwd) => {
            let target = cli_target(session, index)?;
            let which = cli_block(session, index, block)?;
            edit_on_cli(session, cwd, move |cli| {
                cli.remove_block(&target, &which).map(Some)
            })?
        }
        None => CliChange::Untouched,
    };
    session.elide_block(index, block)?;
    change.adopt(session, agent);
    Ok(())
}

/// Put back a block [`remove_block`] took out, on [`restore_message`]'s
/// terms.
pub fn restore_block(
    session: &mut Session,
    cli: Option<OnCli<'_>>,
    index: usize,
    block: usize,
) -> Result<(), String> {
    if !session
        .block_elisions()
        .get(index)
        .is_some_and(|gone| gone.contains(&block))
    {
        return Err(format!(
            "block {block} of event {index} is not removed from the context"
        ));
    }
    let (workspace, agent) = split(cli);
    let change = match &workspace {
        Some(cwd) => restore_on_cli(session, cwd, index, Some(block))?,
        None => CliChange::Untouched,
    };
    session.unelide_block(index, block)?;
    change.adopt(session, agent);
    Ok(())
}

/// The notice when a cut by text found neither the turn nor the one before
/// it in Claude Code's history and kept the copy whole (blocker 1434's
/// fallback; item 1264: it was silent, and the model read a rewound reply
/// as its own cut-off one). `action` is what he did: "Rewind", "Fork",
/// "Edit".
pub fn uncut_notice(action: &str) -> String {
    format!(
        "{action} could not find that message in Claude Code's own history, so its copy of the \
         conversation was not cut there: the model may still see the rewound reply and its tool \
         calls. If that matters, say so in your next message (for example \"ignore your \
         interrupted reply\"), or start a new chat."
    )
}

/// [`edit_on_cli_in`] with [`CliSession::truncate_by_text_noting`]: the
/// change, and whether the copy was kept whole for want of the turn.
fn cut_on_cli(
    session: &Session,
    projects: Option<&Path>,
    workspace: &Path,
    turns: &[String],
    before: Option<&str>,
) -> Result<(CliChange, bool), String> {
    let uncut = std::cell::Cell::new(false);
    let change = edit_on_cli_in(session, projects, workspace, |cli| {
        let (cut, whole) = cli.truncate_by_text_noting(turns, before)?;
        uncut.set(whole);
        Ok(cut)
    })?;
    Ok((change, uncut.get()))
}

/// Rewind to the turn at log index `to`: on Claude Code the CLI's file is
/// copied cut before that turn (found by its text, backlog 255) and the
/// copy resumed; the log gets its `Rewind` marker either way. Returns
/// [`uncut_notice`] when the copy could not be cut (item 1264), for the
/// caller to show — never silent.
pub fn rewind(
    session: &mut Session,
    cli: Option<OnCli<'_>>,
    to: usize,
) -> Result<Option<String>, String> {
    let (workspace, agent) = split(cli);
    let (turns, before) = turn_texts(session, to)?;
    let (change, uncut) = match &workspace {
        Some(cwd) => cut_on_cli(session, None, cwd, &turns, before.as_deref())?,
        None => (CliChange::Untouched, false),
    };
    session.rewind(to)?;
    change.adopt(session, agent);
    Ok(uncut.then(|| uncut_notice("Rewind")))
}

/// Lift the rewind recorded at `of` (backlog 064): the `Unrewind` marker;
/// on Claude Code the chat goes back to resuming the id in force before the
/// rewind, recorded afresh (the desktop's `unrewind` has the reasoning).
pub fn unrewind(session: &mut Session, cli: Option<OnCli<'_>>, of: usize) -> Result<(), String> {
    session.unrewind(of)?;
    if let Some(cli) = cli {
        let before = agent_session_before(session, of);
        let current = session
            .agent_session()
            .filter(|(agent, _)| *agent == AGENT)
            .map(|(_, id)| id.to_string());
        // Helpers launched since the rewind go back with the chat (item 710).
        if let (Some(b), Some(c), Some(cwd)) = (&before, &current, Some(cli.workspace.as_path()))
            && b != c
            && let Some(projects) = cli_session::projects_dir()
        {
            carry_subagents_by_id(&projects, cwd, c, b);
        }
        let change = match (before, current) {
            (Some(b), Some(c)) if b == c => CliChange::Untouched,
            (Some(b), _) => CliChange::Resume(b),
            (None, Some(_)) => CliChange::Fresh,
            (None, None) => CliChange::Untouched,
        };
        change.adopt(session, cli.agent);
    }
    Ok(())
}

/// Fork `parent` before the user turn at `upto` (backlog 062) into a new
/// log in `log_dir`; the parent is untouched. On Claude Code the CLI's file
/// is copied cut before that turn and the copy's id recorded on the fork;
/// otherwise the fork's first turn opens a CLI conversation of its own.
/// The CLI copy comes first, so a refusal makes no fork.
pub fn fork(
    parent: &Session,
    log_dir: &Path,
    cli: Option<OnCli<'_>>,
    upto: usize,
) -> Result<Session, String> {
    fork_in(parent, log_dir, cli, upto, None)
}

/// [`fork`], and [`uncut_notice`] (worded for `action`, "Fork" or "Edit")
/// when the copy could not be cut (item 1264) — what every window path
/// calls, so the fallback is never silent.
pub fn fork_noting(
    parent: &Session,
    log_dir: &Path,
    cli: Option<OnCli<'_>>,
    upto: usize,
    action: &str,
) -> Result<(Session, Option<String>), String> {
    fork_in_noting(parent, log_dir, cli, upto, None, action)
}

/// [`fork`] with the CLI's projects root as a parameter, for a test;
/// `None` is `~/.claude/projects`.
pub fn fork_in(
    parent: &Session,
    log_dir: &Path,
    cli: Option<OnCli<'_>>,
    upto: usize,
    projects: Option<&Path>,
) -> Result<Session, String> {
    fork_in_noting(parent, log_dir, cli, upto, projects, "Fork").map(|(fork, _)| fork)
}

/// [`fork_in`] and [`fork_noting`] in one.
pub fn fork_in_noting(
    parent: &Session,
    log_dir: &Path,
    cli: Option<OnCli<'_>>,
    upto: usize,
    projects: Option<&Path>,
    action: &str,
) -> Result<(Session, Option<String>), String> {
    let (workspace, mut agent) = split(cli);
    let (turns, before) = turn_texts(parent, upto)?;
    let (change, uncut) = match &workspace {
        Some(cwd) => cut_on_cli(parent, projects, cwd, &turns, before.as_deref())?,
        None => (CliChange::Untouched, false),
    };
    let mut fork = parent.fork_from(log_dir, upto).map_err(|e| e.to_string())?;
    keep_the_name(parent, &mut fork, turns.first().map(String::as_str));
    match change {
        // The fork carries no handle of the parent's, so anything but a
        // copy to resume means the fork's first turn opens a CLI
        // conversation of its own.
        CliChange::Untouched | CliChange::Fresh => {
            if let Some(agent) = agent.as_mut() {
                agent.set_resume(None);
            }
        }
        resume => {
            resume.adopt(&mut fork, agent);
            // Item 1088 (2026-12-02): the fork resumes a copy of the
            // parent's CLI conversation, whose cached prefix is the prompt
            // the parent *holds* — so the fork holds it too. With no hold
            // of its own its first connect took the fresh prompt whole: on
            // Nov 20 a practices edit the parent was holding on a warm cache
            // reached the fork at 10:27 PM and read 13,137 of 100,281.
            inherit_prompt_hold(log_dir, &parent.id, &fork.id);
        }
    }
    Ok((fork, uncut.then(|| uncut_notice(action))))
}

/// The folder under a chats folder holding each chat's prompt hold
/// (`<id>.json`, the desktop's `prompt_hold`, nightshift backlog 174).
pub const PROMPT_HELD_DIR: &str = "prompt-held";

/// Copy `parent`'s prompt hold to `child` in `log_dir`, unless the child
/// has one or the parent none. A failure is a log line: the child then
/// takes the fresh prompt at its first connect, as before.
pub fn inherit_prompt_hold(log_dir: &Path, parent: &str, child: &str) {
    let dir = log_dir.join(PROMPT_HELD_DIR);
    let (from, to) = (
        dir.join(format!("{parent}.json")),
        dir.join(format!("{child}.json")),
    );
    if !from.is_file() || to.exists() {
        return;
    }
    if let Err(e) = std::fs::copy(&from, &to) {
        eprintln!("prompt hold not copied to {}: {e}", to.display());
    }
}

/// A fork cut at the parent's first turn keeps the parent's name
/// (nightshift item 363, his workflow: "i sent a first chat jus to like
/// "name" the chat n then immediately clicked stop and then edited it to
/// add the files"). A chat with no title is named by its first message,
/// and the fork's first message is the edited one, so the name he gave by
/// sending was lost. The fork gets the parent's title, as the parent's
/// author wrote it, or else that first message's words as his own name
/// for it. A fork cut later keeps a first message of the parent's, and so
/// its name, and is left as it was.
fn keep_the_name(parent: &Session, fork: &mut Session, first: Option<&str>) {
    let has_turn = fork
        .live_events()
        .iter()
        .any(|(_, e)| matches!(e, SessionEvent::UserMessage { .. }));
    if has_turn || fork.title().is_some() {
        return;
    }
    match parent.title() {
        Some(title) => {
            let by = if parent.named_by_user() {
                nightloom_core::TitleBy::User
            } else {
                nightloom_core::TitleBy::Model
            };
            fork.record_title_by(title.to_string(), by);
        }
        None => {
            // A short one-line first message is the name he sent (363)
            // and stays his. Item 462: a longer one is a message, not a
            // name — written `by: user`, his whole first message became a
            // name nothing would ever replace — so its first line, cut to
            // a name's length, stands in as the model's, and the chat is
            // named after its first reply (`chat_name::carried_title`).
            if let Some(words) = first.map(str::trim).filter(|w| !w.is_empty()) {
                if crate::chat_name::is_name_like(words) {
                    fork.record_title_by(words.to_string(), nightloom_core::TitleBy::User);
                } else {
                    fork.record_title_by(
                        crate::chat_name::first_line_title(words),
                        nightloom_core::TitleBy::Model,
                    );
                }
            }
        }
    }
}

/// Continue `parent` in a fresh chat after a hand-off (backlog 086): empty,
/// in the same folder, linked by `forked_from` with `reason: "handoff"`,
/// with no CLI conversation to resume.
///
/// Item 1037: a parent in a research thread whose title is a series name
/// ("Stuart POC 3 (x)") hands its next chat the keyword and the next
/// number at once — "Stuart POC 4", written `by: model` so its first
/// naming fills in the description (`chat_series`). Any other parent's
/// next chat starts untitled, as before.
pub fn continue_from(
    parent: &Session,
    log_dir: &Path,
    agent: Option<&mut ClaudeCodeAgent>,
) -> Result<Session, String> {
    let mut next = parent.continued_from(log_dir).map_err(|e| e.to_string())?;
    if let Some(agent) = agent {
        agent.set_resume(None);
    }
    if let Some(title) = crate::chat_series::handoff_title(parent, &thread_titles(parent, log_dir))
    {
        next.record_title_by(title, nightloom_core::TitleBy::Model);
    }
    Ok(next)
}

/// The titles of the other chats in `parent`'s thread in `log_dir`, for the
/// next number of its series; empty when it is in no thread or the folder
/// cannot be listed (the next number is then the parent's + 1).
fn thread_titles(parent: &Session, log_dir: &Path) -> Vec<String> {
    let Some(thread) = parent.thread() else {
        return Vec::new();
    };
    crate::store::list(log_dir)
        .map(|all| {
            all.into_iter()
                .filter(|s| s.id != parent.id && s.thread.as_deref() == Some(thread))
                .filter_map(|s| s.title)
                .collect()
        })
        .unwrap_or_default()
}

/// Move the log at `path` (chat `full_id`) to `<log_dir>/trash/` — the
/// reversible delete (review round 1, 2026-09-13: no click may lose work
/// for good). The listing never descends into subdirectories, so the chat
/// leaves the list at once and stays on disk. A second deletion under one
/// id (a re-import) keeps both, the later stamped.
pub fn move_to_trash(log_dir: &Path, path: &Path, full_id: &str) -> Result<(), String> {
    let trash = log_dir.join("trash");
    std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .ok_or_else(|| "session log has no file name".to_string())?;
    let mut dest = trash.join(name);
    if dest.exists() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        dest = trash.join(format!("{full_id}.{stamp}.jsonl"));
    }
    std::fs::rename(path, &dest).map_err(|e| e.to_string())
}

/// Move chat `full_id` from the sessions folder `from_dir` to `to_dir` —
/// another project's, or the unfiled one (backlog 370, *Move to project*;
/// the app's form of `bin/refile-chats.py`, backlog 369). The id is kept,
/// so the chat's drafts, queued rows and tabs, all keyed by it, still name
/// it. Refused, with nothing moved, when `to_dir` already has a log of
/// that name. The log is touched after the move, so the capture pass
/// (cut off by mtime, `capture.json`'s `since`) reads it again with its
/// new project as the source. The folders' `.listing.json` / `.index.json`
/// caches re-validate against the files and rebuild themselves.
///
/// Never a copy and a delete unchecked: a same-volume move is one
/// `rename`; across volumes the bytes are copied, synced, read back and
/// compared before the original goes ([`copy_verified`]).
///
/// The chat's per-chat side files go with it, best-effort: `ask/<id>/`
/// (its turn budget and ask scratch) and `prompt-held/<id>.json`. Returns
/// the log's new path.
pub fn move_chat(from_dir: &Path, to_dir: &Path, full_id: &str) -> Result<PathBuf, String> {
    if !store::is_log_id(full_id) {
        return Err(format!("not a chat id: {full_id:?}"));
    }
    if from_dir == to_dir {
        return Err("the chat is already there".into());
    }
    let name = format!("{full_id}.jsonl");
    let src = from_dir.join(&name);
    if !src.is_file() {
        return Err(format!("no chat {full_id} in {}", from_dir.display()));
    }
    let dest = to_dir.join(&name);
    if dest.exists() {
        return Err(format!(
            "the other project already has a chat {full_id}; nothing was moved"
        ));
    }
    std::fs::create_dir_all(to_dir).map_err(|e| e.to_string())?;
    move_file(&src, &dest)?;
    // Touched, so capture reads it again under its new project.
    if let Ok(f) = std::fs::OpenOptions::new().append(true).open(&dest) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
    for (from, to) in [
        (
            from_dir.join("ask").join(full_id),
            to_dir.join("ask").join(full_id),
        ),
        (
            from_dir.join("prompt-held").join(format!("{full_id}.json")),
            to_dir.join("prompt-held").join(format!("{full_id}.json")),
        ),
    ] {
        if from.exists()
            && !to.exists()
            && let Some(parent) = to.parent()
            && std::fs::create_dir_all(parent).is_ok()
        {
            // A side file left behind costs a turn budget, never the chat.
            let _ = std::fs::rename(&from, &to);
        }
    }
    Ok(dest)
}

/// `rename`, or — across volumes, where a rename cannot go — a copy that
/// is verified before the original is removed.
fn move_file(src: &Path, dest: &Path) -> Result<(), String> {
    match std::fs::rename(src, dest) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            copy_verified(src, dest)?;
            std::fs::remove_file(src).map_err(|e| {
                format!("the chat was copied but its old file could not be removed: {e}")
            })
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Copy `src` to `dest` through a temporary file beside `dest`, synced to
/// disk and read back byte for byte before it takes `dest`'s name. On any
/// difference the copy is removed and `src` is untouched.
pub fn copy_verified(src: &Path, dest: &Path) -> Result<(), String> {
    use std::io::Write;
    let bytes = std::fs::read(src).map_err(|e| e.to_string())?;
    let tmp = dest.with_extension(format!("moving-{}", uuid::Uuid::new_v4()));
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not copy the chat: {e}"));
    }
    match std::fs::read(&tmp) {
        Ok(back) if back == bytes => {}
        _ => {
            let _ = std::fs::remove_file(&tmp);
            return Err("the chat's copy did not read back the same; nothing was moved".into());
        }
    }
    if dest.exists() {
        let _ = std::fs::remove_file(&tmp);
        return Err("a chat of that name appeared in the other project; nothing was moved".into());
    }
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Whether `<log_dir>/trash/` holds chat `id` (plain or stamped).
pub fn in_trash(log_dir: &Path, id: &str) -> bool {
    let trash = log_dir.join("trash");
    trash.join(format!("{id}.jsonl")).exists()
        || std::fs::read_dir(&trash).is_ok_and(|rd| {
            rd.filter_map(|e| e.ok()).any(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with(&format!("{id}.")) && n.ends_with(".jsonl"))
            })
        })
}

/// Put a deleted chat back from `<log_dir>/trash/` (backlog 064, the undo
/// of a delete). `id` is the full id the delete returned; a chat deleted
/// twice under one id comes back newest first. Refused, with nothing
/// moved, when a live log already has the name.
pub fn restore_from_trash(log_dir: &Path, id: &str) -> Result<String, String> {
    // The id becomes two file names below; a `../name` would move a live
    // log out of the store (review 2026-09-17 FC-e, backlog 134).
    if !store::is_log_id(id) {
        return Err(format!("not a chat id: {id:?}"));
    }
    let trash = log_dir.join("trash");
    let plain = trash.join(format!("{id}.jsonl"));
    let stamped = std::fs::read_dir(&trash)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&format!("{id}.")) && n.ends_with(".jsonl"))
                && *p != plain
        })
        .max();
    let source = match (plain.exists(), stamped) {
        (_, Some(newest)) => newest,
        (true, None) => plain,
        (false, None) => return Err(format!("no deleted chat {id} in the trash")),
    };
    let dest = log_dir.join(format!("{id}.jsonl"));
    if dest.exists() {
        return Err(format!(
            "a chat {id} already exists; the deleted one stays in the trash"
        ));
    }
    std::fs::rename(&source, &dest).map_err(|e| e.to_string())?;
    Ok(id.to_string())
}

/// The folder a switch to Claude Code names, checked (backlog 144): blank
/// is none, and one that is not a directory is refused.
pub fn kind_folder(workspace: Option<String>) -> Result<Option<PathBuf>, String> {
    let workspace = workspace
        .map(|w| w.trim().to_string())
        .filter(|w| !w.is_empty())
        .map(PathBuf::from);
    if let Some(dir) = &workspace
        && !dir.is_dir()
    {
        return Err(format!("{} is not a folder", dir.display()));
    }
    Ok(workspace)
}

/// Make the chat the other kind from the next turn on (backlog 144): a
/// `kind` event on the log, the latest live one winning.
pub fn set_kind(session: &mut Session, kind: ChatKind, workspace: Option<PathBuf>) {
    session.record_kind(kind, workspace);
}

// ---- the CLI's history, by copy (moved from the desktop's main.rs) ----

/// The Claude Code session id in force just before the marker at `at`:
/// the latest live `AgentSession` line recorded before it. `None` when
/// the chat had no CLI session then.
pub fn agent_session_before(session: &Session, at: usize) -> Option<String> {
    session
        .live_events()
        .into_iter()
        .rev()
        .filter(|(i, _)| *i < at)
        .find_map(|(_, e)| match e {
            SessionEvent::AgentSession { agent, id, .. } if agent == AGENT => Some(id.clone()),
            _ => None,
        })
}

/// What an edit did to Claude Code's history, for the log and the agent
/// to follow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliChange {
    /// No CLI session behind this chat; the marker is the whole edit.
    Untouched,
    /// A copy under this id; the next turn resumes it.
    Resume(String),
    /// The cut left the CLI no turn to resume; the next turn starts a
    /// conversation of its own, and the chat records it when it lands.
    Fresh,
}

impl CliChange {
    /// Record the new handle on `session` and point the agent at it.
    /// `Fresh` records nothing — an id is written after the turn that
    /// opened it, as `send_agent` does — and lets the agent go of the old.
    pub fn adopt(self, session: &mut Session, agent: Option<&mut ClaudeCodeAgent>) {
        match self {
            CliChange::Untouched => {}
            CliChange::Resume(id) => {
                session.record_agent_session(AGENT, &id);
                if let Some(agent) = agent {
                    agent.set_resume(Some(id));
                }
            }
            CliChange::Fresh => {
                if let Some(agent) = agent {
                    agent.set_resume(None);
                }
            }
        }
    }
}

/// How many live user turns follow event `index` — the "from the newest"
/// count [`Target`] addresses a CLI node by. For an assistant reply it is
/// counted from the user turn that produced it.
pub fn turns_after(session: &Session, index: usize) -> Result<usize, String> {
    let live = session.live_events();
    let turn = live
        .iter()
        .rposition(|(i, e)| *i <= index && matches!(e, SessionEvent::UserMessage { .. }))
        .ok_or_else(|| format!("event {index} is not part of a turn"))?;
    Ok(live[turn + 1..]
        .iter()
        .filter(|(_, e)| matches!(e, SessionEvent::UserMessage { .. }))
        .count())
}

/// What the log's live user turns read now (edits applied), from the turn
/// event `index` belongs to through the newest, and the turn just before
/// it — what [`CliSession::truncate_by_text`] finds the cut by (nightshift
/// backlog 255), in place of the count [`turns_after`] gives, which a turn
/// the CLI never recorded throws off by one.
pub fn turn_texts(
    session: &Session,
    index: usize,
) -> Result<(Vec<String>, Option<String>), String> {
    let edited = session.edit_texts();
    let users: Vec<(usize, String)> = session
        .live_events()
        .into_iter()
        .filter_map(|(i, e)| match e {
            SessionEvent::UserMessage { text, .. } => {
                Some((i, edited[i].unwrap_or(text).to_string()))
            }
            _ => None,
        })
        .collect();
    let turn = users
        .iter()
        .rposition(|(i, _)| *i <= index)
        .ok_or_else(|| format!("event {index} is not part of a turn"))?;
    Ok((
        users[turn..].iter().map(|(_, t)| t.clone()).collect(),
        turn.checked_sub(1).map(|b| users[b].1.clone()),
    ))
}

/// The CLI node that stands for event `index`, addressed from the newest
/// turn and by the text the log projects for it now — the check that
/// keeps an edit from landing on the wrong node when the two histories
/// have drifted (a chat that ran on the other engine first, a turn the
/// CLI never saw).
pub fn cli_target(session: &Session, index: usize) -> Result<Target, String> {
    let from_last = turns_after(session, index)?;
    let edited = session.edit_texts();
    match session.events().get(index) {
        Some(SessionEvent::UserMessage { text, .. }) => Ok(Target::User {
            from_last,
            text: edited[index].unwrap_or(text).to_string(),
        }),
        // The reply's text as its per-block markers leave it (backlog
        // 066): edits applied, removed blocks out, removed calls leaving
        // no mark — which is what the CLI's copy reads after the same
        // edits, so the two histories still agree on the reply.
        //
        // Without the subagents' narratives (nightshift item 252): the
        // recorder writes one `<subagent …>` text block per running child
        // into each round of the parent's reply, for the window; the CLI's
        // file never has them, so a reply with any never matched and every
        // edit of it refused.
        Some(SessionEvent::AssistantMessage { .. }) => Ok(Target::Assistant {
            from_last,
            text: cli_reply_text(session, index),
        }),
        Some(_) => Err(format!(
            "event {index} is not a user message or an assistant reply"
        )),
        None => Err(format!("no event at {index}")),
    }
}

/// What the CLI's copy of the reply at `index` reads: `Session::reply_text`
/// (edits applied, removed blocks out) less the subagents' narratives,
/// which are the window's and never the model's (item 252).
pub fn cli_reply_text(session: &Session, index: usize) -> String {
    let Some(SessionEvent::AssistantMessage { blocks, .. }) = session.events().get(index) else {
        return String::new();
    };
    let edits = session.block_edits();
    let gone = session.block_elisions();
    let mut out = String::new();
    for (n, b) in blocks.iter().enumerate() {
        if gone[index].contains(&n) || b.is_subagent_narrative() {
            continue;
        }
        if let nightloom_core::ContentBlock::Text { text } = b {
            out.push_str(edits[index].get(&n).copied().unwrap_or(text.as_str()));
        }
    }
    if let Some(text) = edits[index].get(&blocks.len()) {
        out.push_str(text);
    }
    out
}

/// Whether the reply at `index` is the stand-in Nightloom records for a
/// turn stopped or failed before any reply (nightshift item 361: "Stopped
/// before any reply arrived." or "No reply: …", `stop_reason` stopped or
/// "error: …", no usage). The CLI's history never had it, so an edit or
/// removal of it leaves that history alone (item 363) instead of refusing
/// to find it. Its own words are part of the test (wave 8b review,
/// 2026-10-13): a real reply cut off by an error before any usage has the
/// same stop reason and usage, and is in the CLI's history.
pub fn is_stand_in_reply(session: &Session, index: usize) -> bool {
    matches!(
        session.events().get(index),
        Some(SessionEvent::AssistantMessage { blocks, stop_reason, usage, .. })
            if nightloom_core::is_unanswered_stand_in(blocks, stop_reason.as_deref(), usage)
    )
}

/// Whether block `block` of the reply at `index` is a subagent's narrative
/// (item 252): the window's alone, so removing or restoring it changes
/// nothing in the CLI's file.
pub fn is_narrative_block(session: &Session, index: usize, block: usize) -> bool {
    matches!(
        session.events().get(index),
        Some(SessionEvent::AssistantMessage { blocks, .. })
            if blocks.get(block).is_some_and(|b| b.is_subagent_narrative())
    )
}

/// The CLI's address for block `block` of the reply at `index`
/// (nightshift backlog 066): a text block by its count among the reply's
/// text blocks, a call by its id — the two things both histories agree
/// on. Refuses anything else, as the core's `edit_block` / `elide_block`
/// would.
pub fn cli_block(session: &Session, index: usize, block: usize) -> Result<Block, String> {
    let Some(SessionEvent::AssistantMessage { blocks, .. }) = session.events().get(index) else {
        return Err(format!("event {index} is not a reply"));
    };
    match blocks.get(block) {
        // Counted among the text blocks the CLI's copy has (item 252): not
        // the subagents' narratives, which it never had, and not a text
        // block already removed, which its copy dropped when it was.
        Some(b) if b.is_subagent_narrative() => Err(format!(
            "block {block} of event {index} is a subagent's steps, which Claude Code's history does not hold"
        )),
        Some(nightloom_core::ContentBlock::Text { .. }) => {
            let gone = session.block_elisions();
            Ok(Block::Text(
                blocks[..block]
                    .iter()
                    .enumerate()
                    .filter(|(n, b)| {
                        matches!(b, nightloom_core::ContentBlock::Text { .. })
                            && !b.is_subagent_narrative()
                            && !gone[index].contains(n)
                    })
                    .count(),
            ))
        }
        Some(nightloom_core::ContentBlock::ToolUse { id, .. }) => Ok(Block::ToolUse(id.clone())),
        Some(_) => Err(format!(
            "block {block} of event {index} is not text or a tool call"
        )),
        None => Err(format!("event {index} has no block {block}")),
    }
}

/// Change Claude Code's history to match an edit to the log, by copy.
///
/// The log this session is a record of has a CLI session behind it
/// (`SessionEvent::AgentSession`); `change` is applied to a parse of that
/// file and the result written beside it under a fresh id, which comes
/// back as [`CliChange::Resume`] for the caller to record and resume. The
/// original file is never opened for writing. `Untouched` when there is
/// no CLI session to change — an ephemeral chat, whose turns the shell
/// replays itself, or a chat that has not yet run a turn on this engine
/// — so the marker alone is the edit, as on the other engine; `Fresh`
/// when `change` cut every turn the CLI had.
///
/// Refusals are the module's own sentences, shown as notices: a file
/// written by a CLI whose shape this build was not measured against, a
/// turn the CLI's history does not have, a file that is not where it
/// should be.
pub fn edit_on_cli(
    session: &Session,
    workspace: &Path,
    change: impl FnOnce(&CliSession) -> Result<Option<CliSession>, cli_session::CliSessionError>,
) -> Result<CliChange, String> {
    edit_on_cli_in(session, None, workspace, change)
}

/// [`edit_on_cli`] with the projects root as a parameter (`None`:
/// `~/.claude/projects`), so a test can run a whole edit (item 363).
pub fn edit_on_cli_in(
    session: &Session,
    projects: Option<&Path>,
    workspace: &Path,
    change: impl FnOnce(&CliSession) -> Result<Option<CliSession>, cli_session::CliSessionError>,
) -> Result<CliChange, String> {
    // An ephemeral chat has a CLI session id — the CLI reports one even
    // under `--no-session-persistence` — but no file behind it, and the
    // next turn replays the log anyway; the id alone was read as "a file
    // to edit" and rewind on one refused (his report, 2026-09-17).
    if session.mode() == ChatMode::Ephemeral {
        return Ok(CliChange::Untouched);
    }
    let Some(id) = session
        .agent_session()
        .filter(|(agent, _)| *agent == AGENT)
        .map(|(_, id)| id.to_string())
    else {
        return Ok(CliChange::Untouched);
    };
    let projects = match projects {
        Some(p) => p.to_path_buf(),
        None => cli_session::projects_dir()
            .ok_or_else(|| "no home directory, so no ~/.claude/projects to look in".to_string())?,
    };
    edit_cli_file(&projects, workspace, &id, change)
}

/// The pure half of [`edit_on_cli`]: the projects root is a parameter so a
/// test can point it at a directory of its own.
pub fn edit_cli_file(
    projects: &Path,
    workspace: &Path,
    id: &str,
    change: impl FnOnce(&CliSession) -> Result<Option<CliSession>, cli_session::CliSessionError>,
) -> Result<CliChange, String> {
    let path = cli_session::find(projects, workspace, id).map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let parsed = CliSession::parse(&text).map_err(|e| e.to_string())?;
    match change(&parsed).map_err(|e| e.to_string())? {
        Some(edited) => {
            let copy = cli_session::write_copy(&path, &edited).map_err(|e| e.to_string())?;
            // The copy keeps the chat's helpers (item 710).
            carry_subagents(&path, &copy);
            Ok(CliChange::Resume(copy))
        }
        None => Ok(CliChange::Fresh),
    }
}

/// The folder the CLI keeps a session's helper transcripts in:
/// `<project folder>/<session id>/subagents/`, beside `<session id>.jsonl`.
const SUBAGENTS_DIR: &str = "subagents";

/// Carry the helpers of the CLI session whose file is `from_file` into the
/// session `to_id` beside it (nightshift item 710): every file of
/// `<from>/subagents/` (each helper's `agent-*.jsonl`, `.meta.json` and
/// the rest) that `<to>/subagents/` does not already have, hard-linked —
/// one transcript on disk, so a helper continued in either chat is the same
/// helper — and copied where a link cannot be made. Measured cause
/// (`710-report-2026-11-15.md`): a reword, rewind, fork or continue made a
/// new CLI session with an empty helper folder, so a SendMessage to a
/// helper launched before it failed ("No transcript found") and the
/// launch list (`agent/brief.rs`) named no earlier helper. Best-effort: a
/// helper that cannot be carried never refuses the edit. Returns how many
/// files were carried.
pub fn carry_subagents(from_file: &Path, to_id: &str) -> usize {
    let (Some(dir), Some(from_id)) = (
        from_file.parent(),
        from_file.file_stem().and_then(|s| s.to_str()),
    ) else {
        return 0;
    };
    if from_id == to_id {
        return 0;
    }
    let src = dir.join(from_id).join(SUBAGENTS_DIR);
    let Ok(entries) = std::fs::read_dir(&src) else {
        return 0;
    };
    let dest = dir.join(to_id).join(SUBAGENTS_DIR);
    let mut carried = 0;
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let target = dest.join(entry.file_name());
        if target.exists() {
            continue;
        }
        if std::fs::create_dir_all(&dest).is_err() {
            return carried;
        }
        if std::fs::hard_link(entry.path(), &target).is_ok()
            || std::fs::copy(entry.path(), &target).is_ok()
        {
            carried += 1;
        }
    }
    carried
}

/// [`carry_subagents`] by ids: `from`'s file found under `projects` for
/// `cwd`, carried to `to` in the same folder. 0 when `from` has no file.
pub fn carry_subagents_by_id(projects: &Path, cwd: &Path, from: &str, to: &str) -> usize {
    match cli_session::find(projects, cwd, from) {
        Ok(file) => carry_subagents(&file, to),
        Err(_) => 0,
    }
}

/// After a turn that recorded CLI session `new_id` (item 710): the helpers
/// of the session the chat resumed before it — or, for the first turn of
/// a chat continued from a hand-off, its parent's — carried in. Covers the
/// copies the CLI makes itself (`--fork-session` on an edit-and-send) and
/// the hand-off's fresh session, which [`edit_cli_file`] never sees. A turn
/// that resumed the same id carries nothing and reads no folder.
pub fn carry_subagents_after_turn(session: &Session, cwd: &Path, new_id: &str) -> usize {
    match cli_session::projects_dir() {
        Some(projects) => carry_subagents_after_turn_in(session, &projects, cwd, new_id),
        None => 0,
    }
}

/// [`carry_subagents_after_turn`] with the CLI's projects root given.
pub fn carry_subagents_after_turn_in(
    session: &Session,
    projects: &Path,
    cwd: &Path,
    new_id: &str,
) -> usize {
    if session.mode() == ChatMode::Ephemeral {
        return 0;
    }
    let before = session
        .agent_session()
        .filter(|(agent, _)| *agent == AGENT)
        .map(|(_, id)| id.to_string())
        .or_else(|| handoff_parent_cli_session(session));
    let Some(before) = before.filter(|b| b != new_id) else {
        return 0;
    };
    carry_subagents_by_id(projects, cwd, &before, new_id)
}

/// The CLI session a hand-off parent last resumed, read from its log beside
/// this chat's; `None` for any chat not continued from a hand-off.
fn handoff_parent_cli_session(session: &Session) -> Option<String> {
    let from = session.forked_from()?;
    if from.reason.as_deref() != Some("handoff") {
        return None;
    }
    let path = session
        .log_path()?
        .with_file_name(format!("{}.jsonl", from.session));
    let parent = Session::load(path).ok()?;
    parent
        .agent_session()
        .filter(|(agent, _)| *agent == AGENT)
        .map(|(_, id)| id.to_string())
}

/// What an edit to a turn changed: the transcript, and the id of the chat
/// now open — the same one, or the fork.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageEdit {
    pub events: Vec<SessionEvent>,
    /// The open chat's id after the edit. Differs from the one before
    /// exactly when a fork was made (`mode: "send"`, `fork_session`), and
    /// the UI then sends the edited text as that chat's next turn.
    pub session: String,
    /// Whether a fork was made.
    pub forked: bool,
}

/// [`edit_on_cli`]'s counterpart for a restore: the current file and the
/// one the turn was removed from, the turn's nodes put back, a copy
/// written. `Untouched` when the chat has no CLI session now, or had none
/// when the turn was removed (no `AgentSession` before the marker, or the
/// same one as now — the removal then made no copy). With `block`, the
/// marker looked for is the one that named that block of the reply, and
/// only that block's nodes come back.
pub fn restore_on_cli(
    session: &Session,
    workspace: &Path,
    index: usize,
    block: Option<usize>,
) -> Result<CliChange, String> {
    // As in `edit_on_cli`: an ephemeral chat has an id but no file.
    if session.mode() == ChatMode::Ephemeral {
        return Ok(CliChange::Untouched);
    }
    let Some(current) = session
        .agent_session()
        .filter(|(agent, _)| *agent == AGENT)
        .map(|(_, id)| id.to_string())
    else {
        return Ok(CliChange::Untouched);
    };
    let marker = session
        .live_events()
        .into_iter()
        .rev()
        .find(|(_, e)| {
            matches!(e, SessionEvent::Elide { targets, block: b, .. } if targets.contains(&index) && *b == block)
        })
        .map(|(i, _)| i)
        .ok_or_else(|| format!("event {index} is not removed from the context"))?;
    let Some(original) = agent_session_before(session, marker).filter(|id| *id != current) else {
        return Ok(CliChange::Untouched);
    };
    if block.is_some_and(|b| is_narrative_block(session, index, b))
        || is_stand_in_reply(session, index)
    {
        return Ok(CliChange::Untouched);
    }
    let target = cli_target(session, index)?;
    let which = block.map(|b| cli_block(session, index, b)).transpose()?;
    let projects = cli_session::projects_dir()
        .ok_or_else(|| "no home directory, so no ~/.claude/projects to look in".to_string())?;
    restore_cli_file(
        &projects,
        workspace,
        &current,
        &original,
        &target,
        which.as_ref(),
    )
}

/// The pure half of [`restore_on_cli`], with the projects root as a
/// parameter for the test's sake, like [`edit_cli_file`].
pub fn restore_cli_file(
    projects: &Path,
    workspace: &Path,
    current: &str,
    original: &str,
    target: &Target,
    block: Option<&Block>,
) -> Result<CliChange, String> {
    let read = |id: &str| -> Result<(PathBuf, CliSession), String> {
        let path = cli_session::find(projects, workspace, id).map_err(|e| e.to_string())?;
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let parsed = CliSession::parse(&text).map_err(|e| e.to_string())?;
        Ok((path, parsed))
    };
    let (path, current) = read(current)?;
    let (_, original) = read(original)?;
    let restored = match block {
        Some(block) => current.restore_block(&original, target, block),
        None => current.restore(&original, target),
    }
    .map_err(|e| e.to_string())?;
    let copy = cli_session::write_copy(&path, &restored).map_err(|e| e.to_string())?;
    // The copy keeps the chat's helpers (item 710).
    carry_subagents(&path, &copy);
    Ok(CliChange::Resume(copy))
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- Move to project (backlog 370) ----

    fn move_scratch() -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("nightloom-370-{}", uuid::Uuid::new_v4()));
        let (a, b) = (root.join("a/sessions"), root.join("b/sessions"));
        std::fs::create_dir_all(&a).unwrap();
        (root, a, b)
    }

    #[test]
    fn a_moved_chat_keeps_its_id_and_bytes_and_leaves_nothing_behind() {
        let (root, a, b) = move_scratch();
        let log = a.join("c-1.jsonl");
        std::fs::write(&log, "{\"event\":\"user_message\",\"text\":\"hi\"}\n").unwrap();
        std::fs::create_dir_all(a.join("ask/c-1")).unwrap();
        std::fs::write(a.join("ask/c-1/budget.json"), "{}").unwrap();
        std::fs::create_dir_all(a.join("prompt-held")).unwrap();
        std::fs::write(a.join("prompt-held/c-1.json"), "{}").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
        std::fs::File::options()
            .append(true)
            .open(&log)
            .unwrap()
            .set_modified(old)
            .unwrap();

        let dest = move_chat(&a, &b, "c-1").unwrap();
        assert_eq!(dest, b.join("c-1.jsonl"));
        assert!(!log.exists(), "the old file goes");
        assert_eq!(
            std::fs::read_to_string(&dest).unwrap(),
            "{\"event\":\"user_message\",\"text\":\"hi\"}\n"
        );
        let mtime = std::fs::metadata(&dest).unwrap().modified().unwrap();
        assert!(
            mtime > old + std::time::Duration::from_secs(3600),
            "touched for capture"
        );
        assert!(b.join("ask/c-1/budget.json").is_file() && !a.join("ask/c-1").exists());
        assert!(
            b.join("prompt-held/c-1.json").is_file() && !a.join("prompt-held/c-1.json").exists()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The DoD's "it lists there at once": both folders' listing caches,
    /// read before the move, answer with the move after it.
    #[test]
    fn a_moved_chat_lists_in_its_new_folder_at_once_and_leaves_the_old() {
        let (root, a, b) = move_scratch();
        std::fs::create_dir_all(&b).unwrap();
        let mut s = Session::with_log(&a).unwrap();
        s.record_user("a chat about parsnips");
        s.record_title_by("Parsnips", nightloom_core::TitleBy::User);
        let id = s.id.clone();
        drop(s);
        let mut other = Session::with_log(&b).unwrap();
        other.record_user("already here");
        drop(other);
        assert_eq!(store::list(&a).unwrap().len(), 1);
        assert_eq!(store::list(&b).unwrap().len(), 1);

        move_chat(&a, &b, &id).unwrap();
        assert!(
            store::list(&a).unwrap().is_empty(),
            "gone from the old list"
        );
        let listed = store::list(&b).unwrap();
        assert_eq!(listed.len(), 2);
        let row = listed.iter().find(|r| r.id == id).expect("in the new list");
        assert_eq!(row.title.as_deref(), Some("Parsnips"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_move_onto_an_existing_chat_is_refused_and_moves_nothing() {
        let (root, a, b) = move_scratch();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("c-1.jsonl"), "mine").unwrap();
        std::fs::write(b.join("c-1.jsonl"), "theirs").unwrap();
        assert!(move_chat(&a, &b, "c-1").is_err());
        assert_eq!(
            std::fs::read_to_string(a.join("c-1.jsonl")).unwrap(),
            "mine"
        );
        assert_eq!(
            std::fs::read_to_string(b.join("c-1.jsonl")).unwrap(),
            "theirs"
        );
        assert!(move_chat(&a, &a, "c-1").is_err(), "same folder");
        assert!(move_chat(&a, &b, "../c-1").is_err(), "not an id");
        assert!(move_chat(&a, &b, "nope").is_err(), "missing");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_cross_volume_copy_is_read_back_before_it_takes_the_name() {
        let (root, a, b) = move_scratch();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("c-1.jsonl"), "every byte").unwrap();
        copy_verified(&a.join("c-1.jsonl"), &b.join("c-1.jsonl")).unwrap();
        assert_eq!(
            std::fs::read_to_string(b.join("c-1.jsonl")).unwrap(),
            "every byte"
        );
        assert!(
            a.join("c-1.jsonl").is_file(),
            "the copy leaves the source to its caller"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&b).unwrap().flatten().collect();
        assert_eq!(leftovers.len(), 1, "no temporary file left");
        // A name taken meanwhile is refused, the source untouched.
        assert!(copy_verified(&a.join("c-1.jsonl"), &b.join("c-1.jsonl")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    use nightloom_core::{DocumentInput, ImageInput};

    fn text_doc() -> DocumentInput {
        DocumentInput {
            media_type: "text/plain".into(),
            name: "a.txt".into(),
            data: "aGk=".into(),
        }
    }

    // Item 340: a words-only Save rebuilds the CLI's copy with what the
    // turn carries now — its own set, or the latest edit's — and leaves a
    // turn with none to the plain rewrite.
    #[test]
    fn a_words_only_save_finds_the_turns_current_attachments() {
        let mut s = Session::new();
        s.record_user("plain");
        s.record_user_with_attachments("with a file", vec![], vec![text_doc()]);
        let users: Vec<usize> = (0..s.events().len())
            .filter(|&i| matches!(s.events()[i], SessionEvent::UserMessage { .. }))
            .collect();
        let (plain, filed) = (users[0], users[1]);
        assert!(
            current_attachments(&s, plain).is_none(),
            "no attachments, no rebuild"
        );
        let own = current_attachments(&s, filed).unwrap();
        assert_eq!(own.documents.len(), 1);
        assert_eq!(own.documents[0].name, "a.txt");

        let edited = EditedAttachments {
            images: vec![ImageInput {
                media_type: "image/png".into(),
                data: "BBBB".into(),
            }],
            documents: vec![],
        };
        s.edit_with_attachments(filed, "with a picture", edited)
            .unwrap();
        let now = current_attachments(&s, filed).unwrap();
        assert_eq!(now.images.len(), 1, "the edit's set, not the turn's own");
        assert!(now.documents.is_empty());
        assert!(current_attachments(&s, 999).is_none());
    }

    /// Wave 8b review (2026-10-13): only 361's own words make a stand-in. A
    /// real reply cut off by an error before any usage has the same stop
    /// reason and usage, is in Claude Code's history, and must be edited
    /// or removed there too.
    #[test]
    fn a_real_reply_cut_off_by_an_error_is_not_a_stand_in() {
        use nightloom_core::{ContentBlock, Usage};
        let mut s = Session::new();
        s.record_user("hi");
        s.record_assistant(
            "m",
            vec![ContentBlock::Text {
                text: "Half of what the model said".into(),
            }],
            Some("error: overloaded".into()),
            Usage::default(),
        );
        s.record_user("again");
        s.record_assistant(
            "m",
            vec![ContentBlock::Text {
                text: crate::agent_turn::STOPPED_BEFORE_REPLY.into(),
            }],
            Some("stopped".into()),
            Usage::default(),
        );
        let replies: Vec<usize> = (0..s.events().len())
            .filter(|&i| matches!(s.events()[i], SessionEvent::AssistantMessage { .. }))
            .collect();
        assert_eq!(replies.len(), 2);
        assert!(!is_stand_in_reply(&s, replies[0]));
        assert!(is_stand_in_reply(&s, replies[1]));
    }

    /// The CLI's file for his 363 chat, by shape (never a copy of it): the
    /// first prompt stopped about a second in, so the CLI wrote its
    /// attachments and then its own `[Request interrupted by user]` line,
    /// and never his words.
    fn stopped_first_turn(sid: &str) -> String {
        use serde_json::json;
        let node = |uuid: &str, parent: Option<&str>, kind: &str, extra: serde_json::Value| {
            let mut o = json!({
                "parentUuid": parent, "isSidechain": false, "type": kind, "uuid": uuid,
                "timestamp": "2026-10-13T21:12:54.000Z", "userType": "external",
                "cwd": "/x", "sessionId": sid,
                "version": cli_session::MEASURED_VERSION, "gitBranch": "main"
            });
            for (k, v) in extra.as_object().unwrap() {
                o[k] = v.clone();
            }
            o.to_string()
        };
        let att = |uuid: &str, parent: Option<&str>| {
            node(
                uuid,
                parent,
                "attachment",
                json!({"attachment": {"type": "environment", "text": "x"}}),
            )
        };
        [
            json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "t", "sessionId": sid, "content": "Lecture 4 & 5"}).to_string(),
            json!({"type": "queue-operation", "operation": "dequeue", "timestamp": "t", "sessionId": sid}).to_string(),
            att("a1", None),
            att("a2", Some("a1")),
            node("i1", Some("a2"), "user", json!({"message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]}})),
            json!({"type": "last-prompt", "lastPrompt": "Lecture 4 & 5", "leafUuid": "i1", "sessionId": sid}).to_string(),
            json!({"type": "atis-latch", "atis": "", "sessionId": sid}).to_string(),
        ]
        .join("\n")
            + "\n"
    }

    /// Item 1264: a cut that finds neither the turn nor the one before it
    /// in Claude Code's history keeps the copy whole (blocker 1434) and
    /// says so — the notice every window path shows. A cut that finds its
    /// turn says nothing.
    #[test]
    fn a_copy_kept_whole_comes_with_a_notice() {
        use serde_json::json;
        let root = std::env::temp_dir().join(format!("nightloom-1264-{}", uuid::Uuid::new_v4()));
        let (logs, projects, cwd) = (root.join("sessions"), root.join("projects"), root.join("w"));
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::create_dir_all(&cwd).unwrap();
        let sid = "6b1f4a52-0c7e-4f3e-9d0a-1264aa000001";
        let folder = projects.join(cli_session::project_folder(&cwd));
        std::fs::create_dir_all(&folder).unwrap();
        let node = |uuid: &str, parent: Option<&str>, kind: &str, message: serde_json::Value| {
            json!({
                "parentUuid": parent, "isSidechain": false, "type": kind, "uuid": uuid,
                "timestamp": "2026-12-14T21:12:54.000Z", "userType": "external",
                "cwd": "/x", "sessionId": sid,
                "version": cli_session::MEASURED_VERSION, "gitBranch": "main",
                "message": message,
            })
            .to_string()
        };
        let reply = |uuid: &str, parent: &str, id: &str, text: &str| {
            node(
                uuid,
                Some(parent),
                "assistant",
                json!({"id": id, "role": "assistant", "model": "claude-opus", "content": [{"type": "text", "text": text}]}),
            )
        };
        let file = [
            node(
                "u1",
                None,
                "user",
                json!({"role": "user", "content": "alpha"}),
            ),
            reply("s1", "u1", "msg_1", "one"),
            node(
                "u2",
                Some("s1"),
                "user",
                json!({"role": "user", "content": "beta"}),
            ),
            reply("s2", "u2", "msg_2", "two"),
        ]
        .join("\n")
            + "\n";
        std::fs::write(folder.join(format!("{sid}.jsonl")), file).unwrap();

        let mut parent = Session::start(&logs, ChatMode::Normal, ChatKind::Build).unwrap();
        let said = |s: &mut Session, text: &str| {
            s.record_user(text);
            s.record_assistant(
                "claude-opus",
                vec![nightloom_core::ContentBlock::Text { text: "ok".into() }],
                Some("end_turn".into()),
                nightloom_core::Usage::default(),
            );
        };
        said(&mut parent, "alpha");
        said(&mut parent, "beta");
        // Two turns the CLI's history reads differently (the 1264 shape
        // before its matcher fix: wire notes the log never had).
        said(&mut parent, "gamma, as the log has it");
        said(&mut parent, "delta, as the log has it");
        parent.record_agent_session(AGENT, sid);
        let users: Vec<usize> = parent
            .events()
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, SessionEvent::UserMessage { .. }))
            .map(|(i, _)| i)
            .collect();
        let at = |p: &Session, upto: usize| {
            fork_in_noting(
                p,
                &logs,
                Some(OnCli::at(cwd.clone())),
                upto,
                Some(&projects),
                "Rewind",
            )
        };

        // Cut at "delta": neither it nor "gamma" before it is in the file.
        let (_, notice) = at(&parent, users[3]).unwrap();
        let notice = notice.expect("a copy kept whole is said");
        assert!(
            notice.starts_with("Rewind could not find that message"),
            "{notice}"
        );
        assert!(
            notice.contains("may still see the rewound reply"),
            "{notice}"
        );
        // Cut at "beta": found, so nothing to say.
        let (_, notice) = at(&parent, users[1]).unwrap();
        assert!(notice.is_none());
        // Cut at "gamma": not in the file, but "beta" before it is, and
        // the file ends there — whole by right, nothing to say.
        let (_, notice) = at(&parent, users[2]).unwrap();
        assert!(notice.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 363, his sequence: send a short first message to name the chat,
    /// Stop at once, then edit that message (adding the files) and press
    /// Enter. Edit and send forks before the first turn. It refused with
    /// "none of the turns being rewound is in Claude Code's history, and
    /// its history does not end at the turn before them"; now the fork
    /// starts a fresh CLI conversation and keeps the name.
    #[test]
    fn editing_a_stopped_first_message_forks_fresh_and_keeps_the_name() {
        let root = std::env::temp_dir().join(format!("nightloom-363-{}", uuid::Uuid::new_v4()));
        let (logs, projects, cwd) = (
            root.join("sessions"),
            root.join("projects"),
            root.join("STATS 67"),
        );
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::create_dir_all(&cwd).unwrap();
        let sid = "aaec4e58-d91e-4c7c-a1f9-484a00a68d8b";
        let folder = projects.join(cli_session::project_folder(&cwd));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("{sid}.jsonl")), stopped_first_turn(sid)).unwrap();

        let mut parent = Session::start(&logs, ChatMode::Normal, ChatKind::Build).unwrap();
        parent.record_user("Lecture 4 & 5");
        parent.record_agent_session(AGENT, sid);
        // Item 361's stand-in reply, which the CLI's history never has.
        parent.record_assistant_timed(
            "claude-opus".to_string(),
            vec![nightloom_core::ContentBlock::Text {
                text: "Stopped before any reply arrived.".into(),
            }],
            Some("stopped".into()),
            nightloom_core::Usage::default(),
            None,
            chrono::Utc::now(),
            None,
        );
        let first = parent
            .events()
            .iter()
            .position(|e| matches!(e, SessionEvent::UserMessage { .. }))
            .unwrap();
        let stand_in = parent.events().len() - 1;
        assert!(is_stand_in_reply(&parent, stand_in));
        assert!(!is_stand_in_reply(&parent, first));

        let fork = fork_in(
            &parent,
            &logs,
            Some(OnCli::at(cwd.clone())),
            first,
            Some(&projects),
        )
        .expect("the edit of a stopped first message forks");
        assert_eq!(
            fork.title(),
            Some("Lecture 4 & 5"),
            "the name he sent is kept"
        );
        assert!(fork.named_by_user(), "a naming pass leaves it alone");
        assert!(
            fork.agent_session().is_none(),
            "a fresh CLI conversation: nothing to resume"
        );
        assert!(
            !fork
                .events()
                .iter()
                .any(|e| matches!(e, SessionEvent::UserMessage { .. })),
            "the edited text is the fork's first turn, sent next"
        );
        assert!(parent.title().is_none(), "the parent is untouched");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A fork cut at a later turn keeps a first message of the parent's,
    /// and so its name; no title is written.
    #[test]
    fn a_later_fork_writes_no_title() {
        let root = std::env::temp_dir().join(format!("nightloom-363b-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let mut parent = Session::start(&root, ChatMode::Normal, ChatKind::Build).unwrap();
        parent.record_user("one");
        parent.record_user("two");
        let second = parent.events().len() - 1;
        let fork = fork_in(&parent, &root, None, second, None).unwrap();
        assert!(fork.title().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    // ---- item 710: a session copy keeps the chat's helpers ----

    /// A CLI project folder with session `sid` and two helpers under it.
    fn with_helpers(sid: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("nightloom-710-{}", uuid::Uuid::new_v4()));
        let (projects, cwd) = (root.join("projects"), root.join("work"));
        std::fs::create_dir_all(&cwd).unwrap();
        let folder = projects.join(cli_session::project_folder(&cwd));
        let helpers = folder.join(sid).join(SUBAGENTS_DIR);
        std::fs::create_dir_all(&helpers).unwrap();
        std::fs::write(folder.join(format!("{sid}.jsonl")), stopped_first_turn(sid)).unwrap();
        std::fs::write(helpers.join("agent-a1.jsonl"), "{\"helper\":1}\n").unwrap();
        std::fs::write(helpers.join("agent-a1.meta.json"), "{}").unwrap();
        (root, projects, cwd, folder)
    }

    fn helpers_of(folder: &Path, sid: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder.join(sid).join(SUBAGENTS_DIR))
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn a_carry_links_every_helper_once_and_leaves_the_source() {
        let sid = "11111111-1111-4111-8111-111111111111";
        let (root, _, _, folder) = with_helpers(sid);
        let file = folder.join(format!("{sid}.jsonl"));
        assert_eq!(carry_subagents(&file, "copy-1"), 2);
        assert_eq!(
            helpers_of(&folder, "copy-1"),
            vec!["agent-a1.jsonl", "agent-a1.meta.json"]
        );
        // One transcript on disk: a hard link, not a second copy (the inode
        // is Unix's; stable Rust has no Windows file index to compare).
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let a = std::fs::metadata(folder.join(sid).join(SUBAGENTS_DIR).join("agent-a1.jsonl"))
                .unwrap();
            let b = std::fs::metadata(
                folder
                    .join("copy-1")
                    .join(SUBAGENTS_DIR)
                    .join("agent-a1.jsonl"),
            )
            .unwrap();
            assert_eq!(a.ino(), b.ino());
        }
        // Again: nothing new to carry; a file the copy already has is kept.
        assert_eq!(carry_subagents(&file, "copy-1"), 0);
        assert_eq!(helpers_of(&folder, sid).len(), 2, "the source is untouched");
        // Onto itself, or from a session with no helpers: nothing.
        assert_eq!(carry_subagents(&file, sid), 0);
        assert_eq!(carry_subagents(&folder.join("none.jsonl"), "copy-2"), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Reword, rewind, fork and remove all go through `edit_cli_file`:
    /// the copy it writes has the helpers of the session it was cut from.
    #[test]
    fn an_edited_copy_of_the_cli_session_keeps_its_helpers() {
        let sid = "22222222-2222-4222-8222-222222222222";
        let (root, projects, cwd, folder) = with_helpers(sid);
        let change = edit_cli_file(&projects, &cwd, sid, |s| Ok(Some(s.clone()))).unwrap();
        let CliChange::Resume(copy) = change else {
            panic!("a copy to resume");
        };
        assert_ne!(copy, sid);
        assert_eq!(
            helpers_of(&folder, &copy),
            vec!["agent-a1.jsonl", "agent-a1.meta.json"]
        );
        // The launch list reads the copy's folder and names the helper.
        let listed =
            crate::agent::brief::earlier_agents(&folder.join(format!("{copy}.jsonl")), None);
        assert_eq!(
            listed.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec!["a1"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A turn that comes back on a new CLI session (the CLI's own fork on
    /// an edit-and-send) carries the helpers of the one it resumed; a turn
    /// on the same session reads nothing.
    #[test]
    fn a_turn_on_a_new_cli_session_carries_the_helpers() {
        let sid = "33333333-3333-4333-8333-333333333333";
        let (root, projects, cwd, folder) = with_helpers(sid);
        let logs = root.join("sessions");
        std::fs::create_dir_all(&logs).unwrap();
        let mut chat = Session::start(&logs, ChatMode::Normal, ChatKind::Build).unwrap();
        chat.record_agent_session(AGENT, sid);
        assert_eq!(
            carry_subagents_after_turn_in(&chat, &projects, &cwd, sid),
            0
        );
        assert_eq!(
            carry_subagents_after_turn_in(&chat, &projects, &cwd, "new-1"),
            2
        );
        assert_eq!(helpers_of(&folder, "new-1").len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A chat continued from a hand-off has no CLI session of its own until
    /// its first turn: that turn carries the parent's helpers.
    #[test]
    fn a_handoffs_first_turn_carries_the_parents_helpers() {
        let sid = "44444444-4444-4444-8444-444444444444";
        let (root, projects, cwd, folder) = with_helpers(sid);
        let logs = root.join("sessions");
        std::fs::create_dir_all(&logs).unwrap();
        let mut parent = Session::start(&logs, ChatMode::Normal, ChatKind::Build).unwrap();
        parent.record_user("one");
        parent.record_agent_session(AGENT, sid);
        let next = continue_from(&parent, &logs, None).unwrap();
        assert!(next.agent_session().is_none());
        assert_eq!(
            carry_subagents_after_turn_in(&next, &projects, &cwd, "next-1"),
            2
        );
        assert_eq!(helpers_of(&folder, "next-1").len(), 2);
        // A chat with no CLI session and no hand-off parent carries nothing.
        let fresh = Session::start(&logs, ChatMode::Normal, ChatKind::Build).unwrap();
        assert_eq!(
            carry_subagents_after_turn_in(&fresh, &projects, &cwd, "next-2"),
            0
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Item 1037, the spec's check: a hand-off of "Stuart POC 3 (x)" in a
    /// thread names its next chat "Stuart POC 4" at once — past a sibling
    /// that already holds 4 — and its first naming then writes only the
    /// description. A loose chat's hand-off starts untitled, as before.
    #[test]
    fn a_hand_off_in_a_thread_continues_the_series() {
        let root = std::env::temp_dir().join(format!("nl-1037-{}", uuid::Uuid::new_v4()));
        let logs = root.join("sessions");
        std::fs::create_dir_all(&logs).unwrap();
        let mut parent = Session::start(&logs, ChatMode::Normal, ChatKind::Build).unwrap();
        parent.record_thread(Some("proof-of-concept".into()));
        parent.record_user("check the Hertz demo");
        parent.record_title_by("Stuart POC 3 (x)", nightloom_core::TitleBy::Model);
        let next = continue_from(&parent, &logs, None).unwrap();
        assert_eq!(next.title(), Some("Stuart POC 4"));
        assert_eq!(next.thread(), Some("proof-of-concept"));
        assert!(!next.named_by_user());
        assert_eq!(
            crate::chat_name::title_state(&next),
            crate::chat_name::TitleState::Default,
            "its first naming is still due"
        );
        drop(next);
        let again = continue_from(&parent, &logs, None).unwrap();
        assert_eq!(again.title(), Some("Stuart POC 5"), "4 is taken");

        let mut loose = Session::start(&logs, ChatMode::Normal, ChatKind::Build).unwrap();
        loose.record_user("q");
        loose.record_title_by("Stuart POC 3 (x)", nightloom_core::TitleBy::Model);
        assert_eq!(continue_from(&loose, &logs, None).unwrap().title(), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod hold_tests {
    use super::*;

    /// Item 1088: a fork that resumes a copy of its parent's CLI
    /// conversation starts from the parent's prompt hold — what that
    /// conversation's cached prefix was built on — and never overwrites a
    /// hold the fork already has.
    #[test]
    fn a_fork_inherits_its_parents_prompt_hold() {
        let logs = std::env::temp_dir().join(format!("nightloom-1088-{}", uuid::Uuid::new_v4()));
        let held = logs.join(PROMPT_HELD_DIR);
        std::fs::create_dir_all(&held).unwrap();
        std::fs::write(held.join("parent.json"), r#"{"segments":[]}"#).unwrap();
        inherit_prompt_hold(&logs, "parent", "fork");
        assert_eq!(
            std::fs::read_to_string(held.join("fork.json")).unwrap(),
            r#"{"segments":[]}"#
        );
        std::fs::write(held.join("fork.json"), "its own").unwrap();
        inherit_prompt_hold(&logs, "parent", "fork");
        assert_eq!(
            std::fs::read_to_string(held.join("fork.json")).unwrap(),
            "its own"
        );
        // A parent with no hold leaves the fork with none.
        inherit_prompt_hold(&logs, "nobody", "other");
        assert!(!held.join("other.json").exists());
        let _ = std::fs::remove_dir_all(&logs);
    }
}
