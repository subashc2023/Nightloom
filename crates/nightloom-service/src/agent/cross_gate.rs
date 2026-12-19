//! The approval gate of a write-mode helper on another engine (nightshift
//! item 1216, slice 3, 2026-12-14).
//!
//! His words (item 1216; "Yes bro do it" to "helpers that can edit, with
//! approvals", 2026-12-14): a cross-engine helper may edit files and run
//! commands in the calling chat's folder, but **each** write or command
//! waits for his click on Nightloom's own approval card, in the calling
//! chat — never auto-approved.
//!
//! A helper runs in a process the app does not own (the Claude chat's brief
//! hook, or the `--ask-engine` MCP server a ChatGPT or Gemini chat spawns),
//! so its questions travel as files, one folder per helper run beside its
//! stream: `<chat dir>/forks/<stamp>-<engine>[-<key>].gate/`.
//!
//! - The helper's side ([`ask`]) writes `ask-<id>.json` (the call, the
//!   engine, its own pid) and waits for `answer-<id>.json`; it removes both
//!   when it has read the answer, or when it gives up. One file per call:
//!   a helper that asks twice at once (two parallel tool calls) has two.
//! - The app's side ([`pending`], [`answer`]) — the calling chat's turn
//!   puts each waiting call on the chat's card and writes his answer.
//!
//! No answer within [`CARD_WAIT`] (he is away), the chat stopped, or the
//! helper's run ended: the call is refused, in words the helper's model
//! reads, and nothing ran.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A gate folder's extension, beside the stream `<stamp>-<tag>.jsonl`.
pub const GATE_EXT: &str = "gate";
/// How long a helper's call waits on his card before it is refused: long
/// enough to walk back to the Mac or open the phone, short enough that a
/// helper he forgot does not hold the chat's turn for the helper's whole
/// wall clock (blocker 2692, default applied).
pub const CARD_WAIT: Duration = Duration::from_secs(15 * 60);
/// How often the helper's side looks for his answer.
pub const POLL: Duration = Duration::from_millis(250);

/// The helper's model reads this when he declined.
pub const DECLINED: &str = "The user declined this action on Nightloom's approval card, so it did not run. Do not try it another way; carry on without it, or report what you would have done.";
/// … when nobody answered in time.
pub const UNANSWERED: &str = "Nobody answered this action's approval card in time (the user may be away), so it did not run. Do not try it another way; finish what you can without it and report what you would have done.";
/// … when the chat's turn was stopped or ended under it.
pub const STOPPED: &str =
    "The chat that called this helper stopped before the user answered, so this did not run.";

/// The gate folder of the run whose stream is `stream` (`….jsonl`).
pub fn gate_for(stream: &Path) -> PathBuf {
    stream.with_extension(GATE_EXT)
}

/// One call waiting on his card, as the helper wrote it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    /// The engine's own id for the call (`tool_use_id`, Codex's item id, the
    /// ACP `toolCallId`).
    pub id: String,
    /// The tool, as the card names it (`Bash`, `Edit`, `Write`; Codex's
    /// `command_execution` / `file_change` become `Bash` / `Edit`).
    pub name: String,
    #[serde(default)]
    pub input: Value,
    /// `chatgpt`, `gemini`, `openrouter` or `claude`.
    pub engine: String,
    /// The helper-side process waiting (the hook, or the driver): the app
    /// withdraws a card whose waiter is gone.
    pub pid: u32,
}

/// His answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Said {
    /// `allow` or `deny`.
    pub decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What the helper does with its call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny(String),
}

/// A file-name-safe form of a call id.
fn safe(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    if s.is_empty() { "call".into() } else { s }
}

fn ask_path(gate: &Path, id: &str) -> PathBuf {
    gate.join(format!("ask-{}.json", safe(id)))
}

fn answer_path(gate: &Path, id: &str) -> PathBuf {
    gate.join(format!("answer-{}.json", safe(id)))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// The helper's side: put `call` on his card and wait — polling every
/// `poll` — for his answer, `give_up`, `alive` turning false (the process
/// that runs the helper is gone) or `stop` being set. Every way out but his
/// Allow is a refusal.
pub fn ask(
    gate: &Path,
    call: &Asked,
    poll: Duration,
    give_up: Duration,
    alive: &dyn Fn() -> bool,
    stop: Option<&AtomicBool>,
) -> Verdict {
    let asked = ask_path(gate, &call.id);
    let answered = answer_path(gate, &call.id);
    // Item 1216d review: an answer left from an earlier call of the same
    // id (his Allow landing as that call gave up) must never answer this
    // one before its card is shown.
    let _ = std::fs::remove_file(&answered);
    let written = std::fs::create_dir_all(gate).is_ok()
        && serde_json::to_vec(call)
            .ok()
            .is_some_and(|b| write_atomic(&asked, &b).is_ok());
    if !written {
        return Verdict::Deny(UNANSWERED.into());
    }
    let started = Instant::now();
    let verdict = loop {
        if let Some(said) = std::fs::read(&answered)
            .ok()
            .and_then(|b| serde_json::from_slice::<Said>(&b).ok())
        {
            break if said.decision == "allow" {
                Verdict::Allow
            } else {
                Verdict::Deny(
                    said.reason
                        .filter(|r| !r.trim().is_empty())
                        .unwrap_or_else(|| DECLINED.into()),
                )
            };
        }
        if stop.is_some_and(|s| s.load(Ordering::Relaxed)) || !alive() {
            break Verdict::Deny(STOPPED.into());
        }
        if started.elapsed() >= give_up {
            break Verdict::Deny(UNANSWERED.into());
        }
        std::thread::sleep(poll);
    };
    let _ = std::fs::remove_file(&asked);
    let _ = std::fs::remove_file(&answered);
    verdict
}

/// One call waiting on his card, found by the app.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub gate: PathBuf,
    pub call: Asked,
}

impl Pending {
    /// The card's id: unique across helpers and chats (the gate folder's
    /// name carries the run's stamp, pid and counter).
    pub fn card_id(&self) -> String {
        let run = self
            .gate
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("helper:{run}:{}", self.call.id)
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only probes.
    pid > 1 && unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

#[cfg(not(unix))]
fn alive(_pid: u32) -> bool {
    true
}

/// Which of a chat's helpers a watch covers (item 1216d): the chat's own
/// turns' (`<chat dir>/forks`), its asides' (`<chat dir>/asides/*/forks`,
/// a Claude aside's own folder), or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    pub chat: bool,
    pub asides: bool,
}

impl Scope {
    /// A chat's turn: its own helpers.
    pub const CHAT: Self = Self {
        chat: true,
        asides: false,
    };
    /// An aside that runs beside the chat's turn (a pinned one): only the
    /// asides' folders, never the turn's.
    pub const ASIDES: Self = Self {
        chat: false,
        asides: true,
    };
    /// An aside that holds the chat (no turn runs beside it): both.
    pub const ALL: Self = Self {
        chat: true,
        asides: true,
    };

    /// The `forks/` folders it covers under `chat_dir`, as they are now.
    fn runs(self, chat_dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if self.chat {
            out.push(chat_dir.join(super::cross::CROSS_DIR));
        }
        if self.asides
            && let Ok(asides) = std::fs::read_dir(chat_dir.join("asides"))
        {
            out.extend(
                asides
                    .flatten()
                    .map(|e| e.path().join(super::cross::CROSS_DIR)),
            );
        }
        out
    }
}

/// What an aside's helper-card watch covers (item 1216e): `(dir, scope)`
/// for [`pending_in`]. A pinned aside (`seat` = its own folder,
/// `<chat dir>/asides/<key>`) runs beside the chat's turn and beside other
/// pinned asides, so it watches only `<seat>/forks` — one aside ending never
/// refuses another's waiting call. An aside that holds the chat (`pinned`
/// false) covers the chat's folder and every aside's. A pinned aside with no
/// seat has no folder of its own to watch: `None`.
pub fn aside_watch(chat_dir: &Path, pinned: bool, seat: Option<&Path>) -> Option<(PathBuf, Scope)> {
    if pinned {
        seat.map(|s| (s.to_path_buf(), Scope::CHAT))
    } else {
        Some((chat_dir.to_path_buf(), Scope::ALL))
    }
}

/// The app's side: every call a helper of the chat whose directory is
/// `chat_dir` waits on, unanswered, whose waiter is alive. Oldest first.
pub fn pending(chat_dir: &Path) -> Vec<Pending> {
    pending_in(chat_dir, Scope::CHAT)
}

/// [`pending`] over `scope`'s folders.
pub fn pending_in(chat_dir: &Path, scope: Scope) -> Vec<Pending> {
    let mut out: Vec<(std::time::SystemTime, Pending)> = Vec::new();
    for runs in scope.runs(chat_dir) {
        let Ok(runs) = std::fs::read_dir(runs) else {
            continue;
        };
        collect(runs, &mut out);
    }
    out.sort_by_key(|(w, _)| *w);
    out.into_iter().map(|(_, p)| p).collect()
}

/// The waiting calls of one `forks/` folder's gates into `out`.
fn collect(runs: std::fs::ReadDir, out: &mut Vec<(std::time::SystemTime, Pending)>) {
    for gate in runs.flatten().map(|e| e.path()) {
        if gate.extension().and_then(|x| x.to_str()) != Some(GATE_EXT) || !gate.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&gate) else {
            continue;
        };
        for f in files.flatten().map(|e| e.path()) {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned());
            if !name
                .as_deref()
                .is_some_and(|n| n.starts_with("ask-") && n.ends_with(".json"))
            {
                continue;
            }
            let Some(call) = std::fs::read(&f)
                .ok()
                .and_then(|b| serde_json::from_slice::<Asked>(&b).ok())
            else {
                continue;
            };
            if answer_path(&gate, &call.id).exists() || !alive(call.pid) {
                continue;
            }
            let when = f
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            out.push((
                when,
                Pending {
                    gate: gate.clone(),
                    call,
                },
            ));
        }
    }
}

/// Whether `p` still waits (its file is there, unanswered, its waiter alive).
pub fn still_waiting(p: &Pending) -> bool {
    ask_path(&p.gate, &p.call.id).exists()
        && !answer_path(&p.gate, &p.call.id).exists()
        && alive(p.call.pid)
}

/// The app's side: his answer for `p`. `reason` is what the helper's model
/// reads on a refusal (default [`DECLINED`]).
pub fn answer(p: &Pending, allow: bool, reason: Option<String>) -> std::io::Result<()> {
    let said = Said {
        decision: if allow { "allow" } else { "deny" }.into(),
        reason: if allow { None } else { reason },
    };
    write_atomic(
        &answer_path(&p.gate, &p.call.id),
        &serde_json::to_vec(&said).map_err(std::io::Error::other)?,
    )
}

/// The flag after `--permission-hook <gate>` that makes the hook a write
/// helper's gate (a Claude-shaped helper: OpenRouter's or Claude's own).
pub const HOOK_ARG: &str = "--helper-gate";

/// The engine name after [`HOOK_ARG`] (`--helper-gate openrouter`).
fn hook_engine(args: &[String]) -> String {
    args.iter()
        .position(|a| a == HOOK_ARG)
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_else(|| "claude".into())
}

/// The `PreToolUse` hook of a Claude-shaped write helper: every call it is
/// registered for ([`HOOK_MATCHER`]) waits on his card, then is allowed or
/// denied. Measured 2026-12-14 (CLI 2.1.347): a `--settings` hook fires
/// under `--setting-sources ""`, its `allow` runs a `Write` in `-p`'s
/// default mode, and its `deny` stops it.
pub fn decide_hook(gate: &Path, args: &[String], stdin_json: &str) -> super::ask::HookReply {
    decide_hook_within(gate, args, stdin_json, CARD_WAIT)
}

/// [`decide_hook`] with the card's wait as given (tests).
pub fn decide_hook_within(
    gate: &Path,
    args: &[String],
    stdin_json: &str,
    card_wait: Duration,
) -> super::ask::HookReply {
    let v: Value = serde_json::from_str(stdin_json).unwrap_or(Value::Null);
    let id = v
        .get("tool_use_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let name = v
        .get("tool_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if id.is_empty() || name.is_empty() {
        return super::ask::HookReply::deny(UNANSWERED.into());
    }
    #[cfg(unix)]
    let parent = unsafe { libc::getppid() };
    #[cfg(unix)]
    let alive = move || unsafe { libc::getppid() } == parent;
    #[cfg(not(unix))]
    let alive = || true;
    let call = Asked {
        id,
        name,
        input: v.get("tool_input").cloned().unwrap_or(Value::Null),
        engine: hook_engine(args),
        pid: std::process::id(),
    };
    match ask(gate, &call, POLL, card_wait, &alive, None) {
        Verdict::Allow => super::ask::HookReply::allow(None),
        Verdict::Deny(why) => super::ask::HookReply::deny(why),
    }
}

/// What the write helper's hook is registered for: every tool that can
/// change something (its reading tools pass without asking).
pub const HOOK_MATCHER: &str = "Bash|Write|Edit|MultiEdit|NotebookEdit";

/// The `--settings` JSON that registers the gate's hook on a Claude-shaped
/// helper: `exe` is Nightloom's own binary, `gate` the run's gate folder.
/// The hook's timeout is past [`CARD_WAIT`] so the CLI never cancels it
/// first (a cancelled hook would let the call through as an error).
pub fn hook_settings(exe: &Path, gate: &Path, engine: &str) -> String {
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let command = format!(
        "{} --permission-hook {} {HOOK_ARG} {} {}",
        q(&exe.to_string_lossy()),
        q(&gate.to_string_lossy()),
        q(engine),
        super::ask::FAIL_CLOSED
    );
    serde_json::json!({
        "hooks": {
            "PreToolUse": [{
                "matcher": HOOK_MATCHER,
                "hooks": [{
                    "type": "command",
                    "command": command,
                    "timeout": CARD_WAIT.as_secs() + 120,
                }]
            }]
        }
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "nightloom-gate-test-{tag}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(d.join("forks")).unwrap();
        d
    }

    fn call(id: &str) -> Asked {
        Asked {
            id: id.into(),
            name: "Write".into(),
            input: serde_json::json!({"file_path": "a.txt", "content": "hi"}),
            engine: "openrouter".into(),
            pid: std::process::id(),
        }
    }

    /// Answer the first pending call of `chat` with `allow` once it shows.
    fn answer_when_shown(chat: PathBuf, allow: bool) -> std::thread::JoinHandle<Pending> {
        std::thread::spawn(move || {
            for _ in 0..200 {
                if let Some(p) = pending(&chat).into_iter().next() {
                    answer(&p, allow, None).unwrap();
                    return p;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("no card shown");
        })
    }

    #[test]
    fn a_call_waits_for_his_allow_or_deny_and_leaves_no_files() {
        let chat = scratch("ad");
        let gate = gate_for(&chat.join("forks/20261214T220000-1-0-openrouter-abc.jsonl"));
        for (allow, want) in [
            (true, Verdict::Allow),
            (false, Verdict::Deny(DECLINED.into())),
        ] {
            let h = answer_when_shown(chat.clone(), allow);
            let v = ask(
                &gate,
                &call("t1"),
                Duration::from_millis(10),
                Duration::from_secs(10),
                &|| true,
                None,
            );
            let shown = h.join().unwrap();
            assert_eq!(v, want);
            assert_eq!(shown.call.name, "Write");
            assert!(
                shown
                    .card_id()
                    .starts_with("helper:20261214T220000-1-0-openrouter-abc:")
            );
            assert!(pending(&chat).is_empty());
            assert_eq!(
                std::fs::read_dir(&gate).unwrap().count(),
                0,
                "both files gone"
            );
        }
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn no_answer_stop_or_a_dead_waiter_refuse_and_nothing_runs() {
        let chat = scratch("none");
        let gate = gate_for(&chat.join("forks/r-claude.jsonl"));
        let v = ask(
            &gate,
            &call("t2"),
            Duration::from_millis(5),
            Duration::from_millis(60),
            &|| true,
            None,
        );
        assert_eq!(v, Verdict::Deny(UNANSWERED.into()));
        let stop = AtomicBool::new(true);
        let v = ask(
            &gate,
            &call("t3"),
            Duration::from_millis(5),
            Duration::from_secs(5),
            &|| true,
            Some(&stop),
        );
        assert_eq!(v, Verdict::Deny(STOPPED.into()));
        let v = ask(
            &gate,
            &call("t4"),
            Duration::from_millis(5),
            Duration::from_secs(5),
            &|| false,
            None,
        );
        assert_eq!(v, Verdict::Deny(STOPPED.into()));
        // A file whose waiter is gone is not shown.
        std::fs::create_dir_all(&gate).unwrap();
        let mut dead = call("t5");
        dead.pid = 999_999;
        std::fs::write(ask_path(&gate, "t5"), serde_json::to_vec(&dead).unwrap()).unwrap();
        assert!(pending(&chat).is_empty());
        let _ = std::fs::remove_dir_all(&chat);
    }

    /// Item 1216d review: an Allow left behind by an earlier call of the
    /// same id (it landed as that call gave up) never answers a new one.
    #[test]
    fn a_left_over_answer_never_answers_a_new_call() {
        let chat = scratch("stale");
        let gate = gate_for(&chat.join("forks/r.jsonl"));
        std::fs::create_dir_all(&gate).unwrap();
        std::fs::write(answer_path(&gate, "c1"), br#"{"decision":"allow"}"#).unwrap();
        let v = ask(
            &gate,
            &call("c1"),
            Duration::from_millis(10),
            Duration::from_millis(200),
            &|| true,
            None,
        );
        assert_eq!(v, Verdict::Deny(UNANSWERED.into()));
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn two_calls_at_once_get_two_cards_answered_apart() {
        let chat = scratch("two");
        let gate = gate_for(&chat.join("forks/r-chatgpt.jsonl"));
        let g2 = gate.clone();
        let a = std::thread::spawn(move || {
            ask(
                &g2,
                &call("x/1"),
                Duration::from_millis(10),
                Duration::from_secs(10),
                &|| true,
                None,
            )
        });
        let g3 = gate.clone();
        let b = std::thread::spawn(move || {
            ask(
                &g3,
                &call("x/2"),
                Duration::from_millis(10),
                Duration::from_secs(10),
                &|| true,
                None,
            )
        });
        let mut seen = Vec::new();
        for _ in 0..200 {
            seen = pending(&chat);
            if seen.len() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(seen.len(), 2);
        let one = seen.iter().find(|p| p.call.id == "x/1").unwrap();
        let two = seen.iter().find(|p| p.call.id == "x/2").unwrap();
        assert_ne!(one.card_id(), two.card_id());
        answer(two, false, Some("no".into())).unwrap();
        answer(one, true, None).unwrap();
        assert_eq!(a.join().unwrap(), Verdict::Allow);
        assert_eq!(b.join().unwrap(), Verdict::Deny("no".into()));
        let _ = std::fs::remove_dir_all(&chat);
    }

    /// Item 1216d: an aside's helpers (a Claude aside's own folder,
    /// `asides/<key>/forks`) are found by an aside's watch, never by the
    /// chat turn's — and the turn's by both of a holding aside's.
    #[test]
    fn a_scope_finds_the_chats_or_the_asides_helpers() {
        let chat = scratch("scope");
        let turn = gate_for(&chat.join("forks/r-claude.jsonl"));
        let aside = gate_for(&chat.join("asides/u1/forks/r-openrouter.jsonl"));
        for (g, id) in [(&turn, "t"), (&aside, "a")] {
            std::fs::create_dir_all(g).unwrap();
            std::fs::write(ask_path(g, id), serde_json::to_vec(&call(id)).unwrap()).unwrap();
        }
        let ids = |s: Scope| -> Vec<String> {
            let mut v: Vec<String> = pending_in(&chat, s)
                .into_iter()
                .map(|p| p.call.id)
                .collect();
            v.sort();
            v
        };
        assert_eq!(ids(Scope::CHAT), ["t"]);
        assert_eq!(ids(Scope::ASIDES), ["a"]);
        assert_eq!(ids(Scope::ALL), ["a", "t"]);
        assert_eq!(pending(&chat).len(), 1);
        let _ = std::fs::remove_dir_all(&chat);
    }

    /// Item 1216e (review of 1216d): two pinned asides answering in one
    /// chat each watch only their own folder, so aside A ending (its watch
    /// refuses every call still waiting in its scope) leaves aside B's
    /// waiting call — and the chat turn's — untouched; a holding aside
    /// still covers them all.
    #[test]
    fn a_pinned_aside_watches_only_its_own_helpers() {
        let chat = scratch("pinned");
        let turn = gate_for(&chat.join("forks/r-claude.jsonl"));
        let (seat_a, seat_b) = (chat.join("asides/a"), chat.join("asides/b"));
        let ga = gate_for(&seat_a.join("forks/r-chatgpt.jsonl"));
        let gb = gate_for(&seat_b.join("forks/r-chatgpt.jsonl"));
        for (g, id) in [(&turn, "t"), (&ga, "a"), (&gb, "b")] {
            std::fs::create_dir_all(g).unwrap();
            std::fs::write(ask_path(g, id), serde_json::to_vec(&call(id)).unwrap()).unwrap();
        }
        let ids = |w: Option<(PathBuf, Scope)>| -> Vec<String> {
            let (dir, scope) = w.expect("a watch");
            let mut v: Vec<String> = pending_in(&dir, scope)
                .into_iter()
                .map(|p| p.call.id)
                .collect();
            v.sort();
            v
        };
        assert_eq!(ids(aside_watch(&chat, true, Some(&seat_a))), ["a"]);
        assert_eq!(ids(aside_watch(&chat, true, Some(&seat_b))), ["b"]);
        assert_eq!(ids(aside_watch(&chat, false, None)), ["a", "b", "t"]);
        assert_eq!(aside_watch(&chat, true, None), None);
        // Aside A ends: what its watch's end refuses is only its own.
        let (dir, scope) = aside_watch(&chat, true, Some(&seat_a)).unwrap();
        for p in pending_in(&dir, scope) {
            answer(&p, false, Some(STOPPED.into())).unwrap();
        }
        assert_eq!(
            ids(aside_watch(&chat, false, None)),
            ["b", "t"],
            "B's and the turn's still wait"
        );
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn the_hook_settings_register_the_gate_on_the_writing_tools() {
        let s = hook_settings(Path::new("/A pp/nl"), Path::new("/g/r.gate"), "openrouter");
        let v: Value = serde_json::from_str(&s).unwrap();
        let h = &v["hooks"]["PreToolUse"][0];
        assert_eq!(h["matcher"], HOOK_MATCHER);
        let cmd = h["hooks"][0]["command"].as_str().unwrap();
        assert!(
            cmd.starts_with("'/A pp/nl' --permission-hook '/g/r.gate' --helper-gate 'openrouter'")
        );
        assert!(cmd.contains("exit 2"), "fails closed");
        assert!(h["hooks"][0]["timeout"].as_u64().unwrap() > CARD_WAIT.as_secs());
        assert_eq!(
            hook_engine(&["/g".into(), HOOK_ARG.into(), "claude".into()]),
            "claude"
        );
    }
}
