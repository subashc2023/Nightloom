//! The next message's `claude` process, started while he types (nightshift
//! item 256, 2026-10-03).
//!
//! Every Nightloom message starts a new Claude Code process, and before
//! that process sends anything to the model it loads the CLI, runs his
//! `SessionStart` hooks and connects every MCP server: 1.2–1.4 s of the
//! median message in his `turn-timing.log` (`spawned → init`), measured
//! again on 2026-10-03. claude.ai and an interactive CLI pay that once per
//! session; Nightloom paid it on every message.
//!
//! Measured with the real CLI (`notes/runner-design/256-report.md` in
//! nightshift-code, 2026-10-03): a process started with
//! `--input-format stream-json` does all of that start-up **before** its
//! first stdin line arrives, waits idle for it (two minutes tested), and
//! reads the resumed session file only when the line comes — a turn
//! another process added meanwhile is seen. So the window asks for a
//! process ([`WarmSlot::fill`]) as soon as the open chat's composer holds
//! a draft, and again the moment the open chat's turn ends (blocker 1240,
//! 2026-10-08: a message pasted or dictated and sent at once otherwise
//! found a process still starting), and the turn takes it ([`WarmSlot::take`]) when
//! its command line, environment and folder are exactly the ones the turn
//! would have spawned — anything else (another model, a granted folder, a
//! new session id after a turn) and the warm one is killed and a fresh one
//! spawned, as before. A killed idle process writes nothing to the session
//! file (measured; closing its stdin instead appends a `cost-state` line,
//! which is why it is killed).
//!
//! One per agent, [`MAX_AGE`] at most: after that it is killed by a timer
//! — a CLAUDE.md edited or a git status changed since it started would be
//! stale in it, and an idle CLI holds ~300 MB with its MCP servers.

use super::AgentSpec;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use tokio::process::{Child, Command};

/// How long a started process waits for its message before it is killed.
pub const MAX_AGE: Duration = Duration::from_secs(5 * 60);

/// Whether a message goes to the CLI as a stdin line. Every chat message
/// does, warm or not — the stdin shape reached its first text ~0.6 s
/// sooner than the prompt on argv (measured, 2026-10-03) — except one
/// that starts with `/`: on argv the CLI reads that as a slash command,
/// and this keeps it so.
pub fn suits_stdin(text: &str) -> bool {
    !text.trim_start().starts_with('/')
}

/// Everything that makes two processes the same process: what the turn
/// would spawn is compared with what was started, field by field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    binary: String,
    args: Vec<String>,
    cwd: PathBuf,
    env_set: Vec<(&'static str, String)>,
    env_removed: Vec<&'static str>,
}

impl Key {
    pub fn of(spec: &AgentSpec, args: &[String]) -> Self {
        Self {
            binary: super::resolve_binary(&spec.binary),
            args: args.to_vec(),
            cwd: spec.workspace.clone(),
            env_set: spec.env_set(),
            env_removed: spec.env_removed().to_vec(),
        }
    }

    /// The command this key names, its stdin as given.
    pub fn command(&self, stdin: Stdio) -> Command {
        let mut cmd = Command::new(&self.binary);
        cmd.args(&self.args)
            .stdin(stdin)
            .current_dir(&self.cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // The environment, spelled once for this process and for the
        // checkpoint fork's (`AgentSpec::env_removed` / `env_set`, backlog
        // 104): the key kept out so the subscription is what pays, the
        // compaction switch, the CLI's own subagent limits, fork mode.
        for k in &self.env_removed {
            cmd.env_remove(k);
        }
        for (k, v) in &self.env_set {
            cmd.env(k, v);
        }
        // Homebrew and the CLI's installs on PATH (item 897).
        cmd.env("PATH", super::child_path());
        cmd
    }
}

impl Key {
    /// What differs between this key and `other`, as names only (item
    /// 722's timing line carries no value and no path): the flag each
    /// differing argument belongs to, `cwd`, `env`, `binary`. At most
    /// four, in argument order.
    pub fn differs_in(&self, other: &Key) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut note = |name: String| {
            if !out.contains(&name) {
                out.push(name);
            }
        };
        if self.binary != other.binary {
            note("binary".into());
        }
        if self.cwd != other.cwd {
            note("cwd".into());
        }
        if self.env_set != other.env_set || self.env_removed != other.env_removed {
            note("env".into());
        }
        // The flag an argument belongs to: itself, or the nearest one
        // before it.
        let flag_at = |args: &[String], i: usize| {
            args[..=i.min(args.len().saturating_sub(1))]
                .iter()
                .rev()
                .find(|a| a.starts_with("--"))
                .cloned()
                .unwrap_or_else(|| "argument".into())
        };
        let n = self.args.len().max(other.args.len());
        for i in 0..n {
            if self.args.get(i) == other.args.get(i) {
                continue;
            }
            // Named from the longer list: there the first difference is
            // the flag the other lacks.
            let args = if other.args.len() > self.args.len() {
                &other.args
            } else {
                &self.args
            };
            note(flag_at(args, i));
            // One flag added or dropped shifts every argument after it:
            // the first difference is the one worth naming.
            if self.args.len() != other.args.len() {
                break;
            }
        }
        out.truncate(4);
        out
    }
}

/// Why a turn found no waiting process to take (item 722), for its
/// timing line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Miss {
    /// Nothing was waiting, and why not: `none asked for`, `aged out`,
    /// `none started since the last one was taken`.
    Nothing(&'static str),
    /// One was waiting for another command; what differed, by name.
    OtherCommand(Vec<String>),
    /// The waiting process had exited.
    Exited,
    /// It was past [`MAX_AGE`] and its timer had not yet run.
    TooOld,
}

impl std::fmt::Display for Miss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Miss::Nothing(why) => f.write_str(why),
            Miss::OtherCommand(names) if names.is_empty() => f.write_str("another command"),
            Miss::OtherCommand(names) => write!(f, "another command ({})", names.join(", ")),
            Miss::Exited => f.write_str("exited"),
            Miss::TooOld => f.write_str("too old"),
        }
    }
}

struct Warm {
    child: Child,
    key: Key,
    born: Instant,
    /// Which fill this is, so a timer kills only the process it was set for.
    n: u64,
}

#[derive(Default)]
struct Inner {
    warm: Option<Warm>,
    fills: u64,
    /// Why `warm` is empty, when something emptied it (item 722).
    gone: Option<&'static str>,
}

/// An agent's one waiting process, if any. Dropping the slot (the agent
/// dropped on a disconnect or a closed chat) kills it.
#[derive(Default)]
pub struct WarmSlot(Arc<Mutex<Inner>>);

impl WarmSlot {
    /// The same slot, shared (item 1265): a pinned aside's side agent
    /// ([`super::Published::side_agent`]) takes the process its box started.
    pub(super) fn share(&self) -> Self {
        WarmSlot(self.0.clone())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Start a process for `key` unless one for it is already waiting.
    /// `true` when a new one was started. Needs a tokio runtime.
    pub fn fill(&self, key: Key) -> std::io::Result<bool> {
        let mut inner = self.lock();
        if let Some(w) = &mut inner.warm
            && w.key == key
            && w.born.elapsed() < MAX_AGE
            && matches!(w.child.try_wait(), Ok(None))
        {
            return Ok(false);
        }
        // Another key, too old, or exited: dropped, which kills it.
        inner.warm = None;
        let child = key.command(Stdio::piped()).spawn()?;
        inner.fills += 1;
        inner.gone = None;
        let n = inner.fills;
        inner.warm = Some(Warm {
            child,
            key,
            born: Instant::now(),
            n,
        });
        drop(inner);
        let weak: Weak<Mutex<Inner>> = Arc::downgrade(&self.0);
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                tokio::time::sleep(MAX_AGE).await;
                if let Some(slot) = weak.upgrade() {
                    let mut inner = slot.lock().unwrap_or_else(|p| p.into_inner());
                    if inner.warm.as_ref().is_some_and(|w| w.n == n) {
                        inner.warm = None;
                        inner.gone = Some("aged out");
                    }
                }
            });
        }
        Ok(true)
    }

    /// The waiting process, if it is exactly the one `key` would spawn,
    /// still running and young enough, with how long it has run (item 301:
    /// one younger than the CLI's start-up is still starting); any other
    /// is killed.
    pub fn take(&self, key: &Key) -> Option<(Child, Duration)> {
        self.take_or_why(key).ok()
    }

    /// [`Self::take`], saying why when there was none to take (item 722).
    pub fn take_or_why(&self, key: &Key) -> Result<(Child, Duration), Miss> {
        let mut inner = self.lock();
        let Some(mut w) = inner.warm.take() else {
            return Err(Miss::Nothing(inner.gone.unwrap_or("none asked for")));
        };
        let age = w.born.elapsed();
        if w.key != *key {
            inner.gone = Some("killed for another command");
            return Err(Miss::OtherCommand(key.differs_in(&w.key)));
        }
        if !matches!(w.child.try_wait(), Ok(None)) {
            inner.gone = Some("exited");
            return Err(Miss::Exited);
        }
        if age >= MAX_AGE {
            inner.gone = Some("aged out");
            return Err(Miss::TooOld);
        }
        inner.gone = Some("none started since the last one was taken");
        Ok((w.child, age))
    }

    /// [`Self::take`] for a side process (an aside's, item 1192c): the
    /// waiting one only when it is exactly `key`'s; another command's is
    /// left waiting, not killed — a keep-warm ping or a council seat also
    /// forks the chat's session, and must not cost an aside its head start.
    pub fn take_if_same(&self, key: &Key) -> Option<(Child, Duration)> {
        let mut inner = self.lock();
        if inner.warm.as_ref().is_none_or(|w| w.key != *key) {
            return None;
        }
        let mut w = inner.warm.take()?;
        let age = w.born.elapsed();
        if !matches!(w.child.try_wait(), Ok(None)) {
            inner.gone = Some("exited");
            return None;
        }
        if age >= MAX_AGE {
            inner.gone = Some("aged out");
            return None;
        }
        inner.gone = Some("none started since the last one was taken");
        Some((w.child, age))
    }

    /// Whether the waiting process has exited (tests; they are Unix only).
    #[cfg(all(test, unix))]
    fn exited(&self) -> bool {
        self.lock()
            .warm
            .as_mut()
            .is_some_and(|w| !matches!(w.child.try_wait(), Ok(None)))
    }

    /// Whether a process is waiting (for tests and the report).
    pub fn waiting(&self) -> bool {
        self.lock().warm.is_some()
    }
}

// Unix only: every test here runs a `#!/bin/sh` stand-in made executable
// with a Unix mode, which Windows can neither mark nor run.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn spec_with(dir: &std::path::Path, body: &str) -> AgentSpec {
        let path = dir.join("claude-stand-in");
        std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut spec = AgentSpec::new(dir);
        spec.binary = path.to_string_lossy().into_owned();
        spec
    }

    fn scratch() -> PathBuf {
        let d = std::env::temp_dir().join(format!("nightloom-warm-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_slash_command_stays_on_argv() {
        assert!(suits_stdin("hello"));
        assert!(suits_stdin("a/b"));
        assert!(!suits_stdin("/compact"));
        assert!(!suits_stdin("  /review"));
    }

    #[tokio::test]
    async fn the_waiting_process_is_taken_only_by_the_same_command() {
        let dir = scratch();
        // Waits on stdin as the CLI does.
        let spec = spec_with(&dir, "read line\n");
        let slot = WarmSlot::default();
        let key = Key::of(&spec, &spec.stdin_args());
        assert!(slot.fill(key.clone()).unwrap());
        // The same key again starts nothing new.
        assert!(!slot.fill(key.clone()).unwrap());
        // Another model: not taken, and the waiting one is gone.
        let mut other = spec.clone();
        other.model = Some("haiku".into());
        assert!(slot.take(&Key::of(&other, &other.stdin_args())).is_none());
        assert!(!slot.waiting());
        // Refilled, then taken by its own key.
        assert!(slot.fill(key.clone()).unwrap());
        let (child, age) = slot.take(&key).expect("the same command");
        assert!(age < MAX_AGE);
        assert!(child.id().is_some());
        assert!(!slot.waiting());
    }

    /// Item 722: a cold turn's line says why nothing was taken — never
    /// asked, taken already, another command (the flag by name, no
    /// value), or exited.
    #[tokio::test]
    async fn a_miss_says_why() {
        let dir = scratch();
        let spec = spec_with(&dir, "read line\n");
        let slot = WarmSlot::default();
        let key = Key::of(&spec, &spec.stdin_args());
        assert_eq!(
            slot.take_or_why(&key).unwrap_err().to_string(),
            "none asked for"
        );
        slot.fill(key.clone()).unwrap();
        let mut other = spec.clone();
        other.model = Some("haiku".into());
        let other_key = Key::of(&other, &other.stdin_args());
        assert_eq!(
            slot.take_or_why(&other_key).unwrap_err().to_string(),
            "another command (--model)"
        );
        assert_eq!(
            slot.take_or_why(&key).unwrap_err().to_string(),
            "killed for another command"
        );
        slot.fill(key.clone()).unwrap();
        assert!(slot.take_or_why(&key).is_ok());
        assert_eq!(
            slot.take_or_why(&key).unwrap_err().to_string(),
            "none started since the last one was taken"
        );
        // A changed value names its flag; a changed folder is `cwd`.
        let mut resumed = spec.clone();
        resumed.resume = Some("s-1".into());
        let mut again = spec.clone();
        again.resume = Some("s-2".into());
        assert_eq!(
            Key::of(&resumed, &resumed.stdin_args())
                .differs_in(&Key::of(&again, &again.stdin_args())),
            vec!["--resume".to_string()]
        );
        let mut moved = spec.clone();
        moved.workspace = dir.join("elsewhere");
        assert!(
            key.differs_in(&Key::of(&moved, &moved.stdin_args()))
                .contains(&"cwd".to_string())
        );
        assert!(key.differs_in(&key.clone()).is_empty());
    }

    #[tokio::test]
    async fn an_exited_process_is_never_taken() {
        let dir = scratch();
        let spec = spec_with(&dir, "exit 0\n");
        let slot = WarmSlot::default();
        let key = Key::of(&spec, &spec.stdin_args());
        slot.fill(key.clone()).unwrap();
        // Until it has exited — a fixed 300 ms was too short with the
        // machine under load (load average ~245, 2026-10-08).
        for _ in 0..200 {
            if slot.exited() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(slot.exited());
        assert!(slot.take(&key).is_none());
    }

    /// A stand-in CLI that, like the real one, says `init` only once its
    /// stdin line has come, then streams one word.
    const READS_THEN_ANSWERS: &str = r##"read line
printf '%s\n' '{"type":"system","subtype":"init","cwd":"x","tools":[],"mcp_servers":[],"model":"claude-haiku-4-5","permissionMode":"default","session_id":"s-1"}'
printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hi"}},"parent_tool_use_id":null,"session_id":"s-1"}'
printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"hi","session_id":"s-1","stop_reason":"end_turn","usage":{"input_tokens":3,"output_tokens":2}}'
"##;

    #[tokio::test]
    async fn a_turn_takes_the_waiting_process_and_says_so_on_its_line() {
        use crate::agent::ClaudeCodeAgent;
        use crate::turn_timing::{self, TurnTiming};
        let dir = scratch();
        let mut agent = ClaudeCodeAgent::new(spec_with(&dir, READS_THEN_ANSWERS));
        assert!(agent.prewarm().unwrap());
        assert!(!agent.prewarm().unwrap(), "the same one is already waiting");
        for want_warm in [true, false] {
            let timing = TurnTiming::begin(turn_timing::SERVE, None, None);
            agent.set_timing(Some(timing.clone()));
            let cancel = tokio_util::sync::CancellationToken::new();
            let out = agent.run_turn("hello", &cancel, &mut |_| {}).await.unwrap();
            agent.set_timing(None);
            assert_eq!(out.text, "hi");
            let s = timing.stages();
            assert_eq!(s.warm, Some(want_warm));
            // Item 301: a taken process says how long it had run.
            assert_eq!(s.warm_age.is_some(), want_warm);
            assert!(s.first_event.is_some() && s.first_text.is_some());
            // Taken: nothing waits after the turn.
            assert!(!agent.warm.waiting());
        }
    }

    /// Item 723: a process taken while it is still starting — the real
    /// CLI needs ~1.2 s; the one in his chat 8e2f20a1 was 838 ms old — gets
    /// its message and the turn reads every event it prints. The stand-in
    /// starts for 1.2 s before it reads stdin, and is taken at once.
    #[tokio::test]
    async fn a_process_taken_while_still_starting_streams_its_reply() {
        use crate::agent::ClaudeCodeAgent;
        use crate::turn_timing::{self, TurnTiming};
        let dir = scratch();
        let body = format!("sleep 1.2\n{READS_THEN_ANSWERS}");
        let mut agent = ClaudeCodeAgent::new(spec_with(&dir, &body));
        assert!(agent.prewarm().unwrap());
        let timing = TurnTiming::begin(turn_timing::SERVE, None, None);
        agent.set_timing(Some(timing.clone()));
        let cancel = tokio_util::sync::CancellationToken::new();
        let mut text = String::new();
        let out = agent
            .run_turn("hello", &cancel, &mut |e| {
                if let crate::TurnEvent::TextDelta { text: t } = e {
                    text.push_str(&t);
                }
            })
            .await
            .unwrap();
        agent.set_timing(None);
        let s = timing.stages();
        assert_eq!(s.warm, Some(true));
        assert!(s.warm_age.unwrap() < 1000, "{:?}", s.warm_age);
        assert!(s.first_event.is_some() && s.first_text.is_some());
        assert_eq!(text, "hi");
        assert_eq!(out.stream_events, 1);
    }

    /// Blocker 1240: the window asks for the next process the moment a
    /// turn ends, after `follow_on` has adopted the turn's session id. That
    /// process is the next turn's exact command, so the next turn takes it.
    #[tokio::test]
    async fn a_process_started_at_turn_end_is_taken_by_the_next_turn() {
        use crate::agent::ClaudeCodeAgent;
        use crate::turn_timing::{self, TurnTiming};
        let dir = scratch();
        let mut agent = ClaudeCodeAgent::new(spec_with(&dir, READS_THEN_ANSWERS));
        let cancel = tokio_util::sync::CancellationToken::new();
        // The first turn: nothing waiting, so a cold spawn.
        let out = agent.run_turn("hello", &cancel, &mut |_| {}).await.unwrap();
        agent.follow_on(&out);
        assert_eq!(agent.spec().resume.as_deref(), Some("s-1"));
        // Turn end: one started for the resumed session.
        assert!(agent.prewarm().unwrap());
        let timing = TurnTiming::begin(turn_timing::SERVE, None, None);
        agent.set_timing(Some(timing.clone()));
        let out = agent.run_turn("again", &cancel, &mut |_| {}).await.unwrap();
        agent.set_timing(None);
        assert_eq!(out.text, "hi");
        assert_eq!(timing.stages().warm, Some(true));
    }

    /// Item 1192c: an aside's box asks for the aside's next process while
    /// he types; the aside asked with the same model and effort takes it,
    /// and the chat's own waiting process is left alone (two slots). Another
    /// side command (a keep-warm ping's shape) neither takes nor kills it.
    #[tokio::test]
    async fn an_aside_takes_the_process_its_box_started_and_leaves_the_chats() {
        use crate::agent::ClaudeCodeAgent;
        use crate::turn_timing::{self, TurnTiming};
        let dir = scratch();
        let mut agent = ClaudeCodeAgent::new(spec_with(&dir, READS_THEN_ANSWERS));
        let cancel = tokio_util::sync::CancellationToken::new();
        // No session yet: nothing to fork, nothing started.
        assert!(!agent.prewarm_aside(None, None, None).unwrap());
        let out = agent.run_turn("hello", &cancel, &mut |_| {}).await.unwrap();
        agent.follow_on(&out);
        assert!(agent.prewarm().unwrap());
        assert!(agent.prewarm_aside(None, None, None).unwrap());
        assert!(
            !agent.prewarm_aside(None, None, None).unwrap(),
            "the same one is already waiting"
        );
        // A ping's command (one round) is another one: left waiting.
        let ping = agent.spec().keep_warm_ping().unwrap();
        assert!(
            agent
                .aside_warm
                .take_if_same(&Key::of(&ping, &ping.stdin_args()))
                .is_none()
        );
        assert!(agent.aside_warm_waiting());
        for want_warm in [true, false] {
            let timing = TurnTiming::begin(turn_timing::ASIDE, None, None);
            let out = agent
                .ask_aside(
                    "aside?".into(),
                    None,
                    None,
                    Some(timing.clone()),
                    &cancel,
                    &mut |_| {},
                )
                .await
                .unwrap()
                .unwrap();
            assert_eq!(out.text, "hi");
            assert_eq!(timing.stages().warm, Some(want_warm));
            assert!(!agent.aside_warm_waiting());
            assert!(agent.warm.waiting(), "the chat's own process still waits");
        }
        // Another model than the one warmed: a cold spawn, as before.
        assert!(agent.prewarm_aside(None, None, None).unwrap());
        let timing = TurnTiming::begin(turn_timing::ASIDE, None, None);
        agent
            .ask_aside(
                "aside?".into(),
                Some("haiku"),
                None,
                Some(timing.clone()),
                &cancel,
                &mut |_| {},
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(timing.stages().warm, Some(false));
        assert!(
            agent.aside_warm_waiting(),
            "the other command's process is not killed"
        );
    }

    #[test]
    fn the_key_names_a_new_session_or_a_granted_folder_as_different() {
        let dir = scratch();
        let spec = spec_with(&dir, "");
        let a = Key::of(&spec, &spec.stdin_args());
        let mut resumed = spec.clone();
        resumed.resume = Some("s-2".into());
        assert_ne!(a, Key::of(&resumed, &resumed.stdin_args()));
        let mut granted = spec.clone();
        granted.add_dirs.push(dir.join("more"));
        assert_ne!(a, Key::of(&granted, &granted.stdin_args()));
        assert_eq!(a, Key::of(&spec.clone(), &spec.stdin_args()));
    }

    /// The 256 measurement with the real CLI (`cargo test -p
    /// nightloom-service --lib measure_warm -- --ignored --nocapture`):
    /// Send → first text for the old shape (prompt on argv), the new cold
    /// shape (stdin line) and a warm process, `N` rounds each, haiku, no
    /// session kept. Bills a few one-word replies to whatever the CLI is
    /// logged in as.
    #[tokio::test]
    #[ignore]
    async fn measure_warm_against_cold_with_the_real_cli() {
        use crate::agent::ClaudeCodeAgent;
        use crate::turn_timing::{self, TurnTiming, median};
        const N: usize = 6;
        let dir = scratch();
        let mut spec = AgentSpec::new(&dir);
        spec.binary = "claude".into();
        spec.model = Some("haiku".into());
        spec.no_session_persistence = true;
        let mut agent = ClaudeCodeAgent::new(spec.clone());
        let prompt = "Reply with the single word: ok";
        let mut rows: Vec<(&str, Vec<i64>, Vec<i64>)> = Vec::new();
        for shape in ["argv (before)", "stdin, cold", "stdin, warm"] {
            let (mut init, mut text) = (Vec::new(), Vec::new());
            for _ in 0..N {
                if shape == "stdin, warm" {
                    agent.prewarm().unwrap();
                    // He is typing.
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
                let timing = TurnTiming::begin(turn_timing::SERVE, None, None);
                agent.set_timing(Some(timing.clone()));
                let cancel = tokio_util::sync::CancellationToken::new();
                let out = if shape == "argv (before)" {
                    agent.run_with(&spec, prompt, &cancel, &mut |_| {}).await
                } else {
                    agent.run_turn(prompt, &cancel, &mut |_| {}).await
                };
                agent.set_timing(None);
                out.unwrap();
                let s = timing.stages();
                let at = |x: Option<u64>| x.unwrap() as i64 - s.entered.unwrap() as i64;
                init.push(at(s.init));
                text.push(at(s.first_text));
            }
            println!("{shape}: init {init:?} first text {text:?}");
            rows.push((shape, init, text));
        }
        for (shape, init, text) in rows {
            println!(
                "{shape}: median send→init {} ms, send→first text {} ms",
                median(init).unwrap(),
                median(text).unwrap()
            );
        }
    }

    /// Blocker 1240 with the real CLI (`cargo test -p nightloom-service
    /// --lib measure_turn_end -- --ignored --nocapture`): Send → `init`
    /// for a message pasted or dictated and sent at once, with the process
    /// asked for only by the draft (`before`: started `NIGHTLOOM_1240_PASTE`
    /// ms, default 300, before Send) against one asked for at the previous
    /// turn's end (`after`: started then, Send `NIGHTLOOM_1240_READ` ms
    /// later, default 5000). The two alternate, `NIGHTLOOM_1240_N` rounds
    /// each (default 10), so both see the same machine load. Haiku, no
    /// session kept; bills one one-word reply per turn.
    #[tokio::test]
    #[ignore]
    async fn measure_turn_end_prewarm_with_the_real_cli() {
        use crate::agent::ClaudeCodeAgent;
        use crate::turn_timing::{self, TurnTiming, median};
        let env = |k: &str, d: u64| {
            std::env::var(k)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(d)
        };
        let n = env("NIGHTLOOM_1240_N", 10) as usize;
        let paste = env("NIGHTLOOM_1240_PASTE", 300);
        let read = env("NIGHTLOOM_1240_READ", 5000);
        let dir = scratch();
        let mut spec = AgentSpec::new(&dir);
        spec.binary = "claude".into();
        spec.model = Some("haiku".into());
        spec.no_session_persistence = true;
        let mut agent = ClaudeCodeAgent::new(spec);
        let prompt = "Reply with the single word: ok";
        let cancel = tokio_util::sync::CancellationToken::new();
        // A first turn, so every measured one follows a turn end.
        agent.run_turn(prompt, &cancel, &mut |_| {}).await.unwrap();
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for round in 0..n {
            for at_end in [false, true] {
                if at_end {
                    // The turn has just ended: asked for now, then he reads.
                    agent.prewarm().unwrap();
                    tokio::time::sleep(Duration::from_millis(read)).await;
                } else {
                    // He reads with nothing waiting, then pastes and sends.
                    tokio::time::sleep(Duration::from_millis(read)).await;
                    agent.prewarm().unwrap();
                    tokio::time::sleep(Duration::from_millis(paste)).await;
                }
                let timing = TurnTiming::begin(turn_timing::SERVE, None, None);
                agent.set_timing(Some(timing.clone()));
                agent.run_turn(prompt, &cancel, &mut |_| {}).await.unwrap();
                agent.set_timing(None);
                let s = timing.stages();
                let init = s.init.unwrap() as i64 - s.entered.unwrap() as i64;
                let text = s.first_text.unwrap() as i64 - s.entered.unwrap() as i64;
                println!(
                    "1240 row {round} {}: warm {:?}, age {:?}, init {init} ms, first text {text} ms",
                    if at_end { "after" } else { "before" },
                    s.warm,
                    s.warm_age
                );
                if at_end {
                    after.push(init);
                } else {
                    before.push(init);
                }
            }
        }
        println!("1240 before (draft only, {paste} ms old): send→init {before:?}");
        println!("1240 after (asked at turn end, {read} ms old): send→init {after:?}");
        println!(
            "1240 medians: before {} ms, after {} ms",
            median(before).unwrap(),
            median(after).unwrap()
        );
    }

    /// Item 301 with the real CLI (`cargo test -p nightloom-service --lib
    /// measure_init_by_age -- --ignored --nocapture`): Send → `init` for a
    /// waiting process taken `age` ms after it was started, and one cold
    /// spawn first as the baseline. Haiku, no session kept; bills one
    /// one-word reply per row. `NIGHTLOOM_301_AGES` (ms, comma-separated)
    /// overrides the ages.
    #[tokio::test]
    #[ignore]
    async fn measure_init_by_age_with_the_real_cli() {
        use crate::agent::ClaudeCodeAgent;
        use crate::turn_timing::{self, TurnTiming};
        let ages: Vec<u64> = std::env::var("NIGHTLOOM_301_AGES")
            .ok()
            .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
            .unwrap_or_else(|| vec![0, 250, 500, 1000, 1500, 2500, 5000]);
        let dir = scratch();
        let mut spec = AgentSpec::new(&dir);
        spec.binary = "claude".into();
        spec.model = Some("haiku".into());
        spec.no_session_persistence = true;
        let mut agent = ClaudeCodeAgent::new(spec.clone());
        let prompt = "Reply with the single word: ok";
        for age in std::iter::once(None).chain(ages.into_iter().map(Some)) {
            if let Some(age) = age {
                assert!(agent.prewarm().unwrap());
                tokio::time::sleep(Duration::from_millis(age)).await;
            }
            let timing = TurnTiming::begin(turn_timing::SERVE, None, None);
            agent.set_timing(Some(timing.clone()));
            let cancel = tokio_util::sync::CancellationToken::new();
            agent.run_turn(prompt, &cancel, &mut |_| {}).await.unwrap();
            agent.set_timing(None);
            let s = timing.stages();
            let at = |x: Option<u64>| x.map(|x| x as i64 - s.entered.unwrap() as i64);
            println!(
                "301 row: age {} ms (taken at {:?} ms), warm {:?}, init {:?}, first event {:?}, first text {:?}",
                age.map_or("cold".into(), |a| a.to_string()),
                s.warm_age,
                s.warm,
                at(s.init),
                at(s.first_event),
                at(s.first_text)
            );
        }
    }
}
