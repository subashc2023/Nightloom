//! Keep a chat's 1-hour prompt cache warm (nightshift backlog 582,
//! 2026-11-10; the research is item 541, his yes is blocker 1786).
//!
//! **What it is.** A chat's cache — Anthropic's server-side copy of its
//! processed history — lives one hour from the last request that read
//! it. Left alone past that, his next message pays to write the whole
//! context again (2x the input price) instead of reading it (0.05x on
//! Opus 5.5). A *keep-warm ping* is a small request made only to read it:
//! here a throwaway fork of the chat's Claude Code session
//! ([`AgentSpec::keep_warm_ping`] — `--resume <id> --fork-session
//! --no-session-persistence`, the aside's shape), measured to read the
//! parent's cache, refresh it, and leave the parent's history untouched
//! (blocker 1787: a fork ping at +50 min, the chat at +105 min read all
//! 163,740 tokens and rebuilt nothing).
//!
//! **The policy** (item 541's replay of his real chats): **on by default
//! for every chat** since item 608 (his "i dont have to like click it",
//! 2026-11-10) — the default is his Settings switch, kept in
//! [`DEFAULT_FILE`]; a chat's own switch, once he sets it, is kept in its
//! folder and wins over the default. On, a ping every [`PING_EVERY_MS`] (55 min) after the last
//! reply, none later than [`CAP_MS`] (6 h) after it — **the one cap, here
//! and in `<config>/keep-warm-policy.json`; items 580 and 579 retune it
//! there** — only on the 1-hour cache, only for contexts of
//! [`MIN_CONTEXT`] tokens or more. It ends when he sends (the next reply
//! starts it again), when the chat's tab is closed or the chat deleted,
//! or when the app quits (the facts a ping needs are held in memory only;
//! the switch itself is on disk and stays). A close ends the run but
//! leaves the switch as it was (item 608: written "off", every chat he
//! ever closed would be off for good under an on default).
//!
//! **Holding one chat longer** (item 643): a chat can be held for 12 or
//! 24 h instead of the cap ([`Registry::set_hold`], [`HOLD_FILE`]). While
//! held its cap is the hold's hours after each reply; once a whole hold
//! passes with no reply, the hold goes and the chat is back on the cap.
//!
//! **Never a second writer, never a surprise.** A ping does not run while
//! the chat's own turn does ([`Registry::due`]'s `busy`), is cancelled
//! when he sends ([`Registry::sent`]), is not sent once the cache has
//! already gone cold (the Mac slept: it would pay the rebuild he may
//! never need — [`Why::Cold`]), and stops for good after a ping that read
//! under half the context ([`Why::Missed`]: the prefix did not match, and
//! every further ping would be a rebuild).
//!
//! **Where it is kept.** Beside the chat's reply figures
//! (`<log dir>/ask/<chat>/`): the switch in [`MODE_FILE`], one line per
//! ping in [`PINGS_FILE`] — its cache read and write, output and the
//! CLI's cost estimate — so the chat's figures can count what keeping it
//! warm spent. Nothing goes into the chat's log, and the fork leaves no
//! session file (`--no-session-persistence`), so no list, search or
//! history can show one.
//!
//! **An aside counts as a read** (item 677, his "it doesn't update in the
//! aside that cache bar still stays where it was"): an aside is the
//! ping's shape — a fork of the chat on its cache — so an answer that read
//! at least half the reply's context ([`aside_refreshes`], the ping's own
//! hit rule) moves the cache's hour, and the next ping, to when the aside
//! was sent ([`Registry::aside_read`]). Kept apart from the pings' read,
//! so an aside never uses up a hold (blocker 1954 counts only a ping that
//! had to keep the cache).
//!
//! This module is the schedule ([`step`]), the per-chat state
//! ([`Registry`]) and the ping ([`ping`]); the shell owns the clock and
//! says which chats are busy.

use crate::agent::{AgentSpec, ClaudeCodeAgent};
use crate::hold_policy::{self, Rule, Sleep};
use nightloom_core::{CacheTtl, Session, SessionEvent};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use tokio_util::sync::CancellationToken;

/// A ping this long after the cache was last read: 55 minutes, five
/// under the hour the entry lives.
pub const PING_EVERY_MS: i64 = 55 * 60_000;
/// **The cap**: no ping later than this after the chat's last reply. Six
/// hours until items 580 / 579 retune it (`keep-warm-policy.json`).
pub const CAP_MS: i64 = 6 * 3_600_000;
/// Contexts under this are not kept warm: a rebuild costs under $0.40.
pub const MIN_CONTEXT: u64 = 50_000;
/// The 1-hour cache's lifetime.
pub const TTL_MS: i64 = 3_600_000;
/// The switch, per chat, beside `turn-usage.jsonl`.
pub const MODE_FILE: &str = "keep-warm.json";
/// One line per ping, per chat, beside `turn-usage.jsonl`.
pub const PINGS_FILE: &str = "keep-warm.jsonl";
/// Item 1341: a pinned aside's newest answer, kept in its folder
/// (`<chat's ask dir>/asides/<thread>/`) by the shell's auto-compact clock
/// for asides; item 1344 reads it at launch to put the aside's keep-warm
/// run back, and [`sleep_on_disk`] to hold a warm one stopped. Its
/// `sent_ms` and `one_hour` are the answer's [`Reply`] fields.
pub const ASIDE_WATCH_FILE: &str = "auto-compact-watch.json";
/// The policy file in the config directory; every field optional.
pub const POLICY_FILE: &str = "keep-warm-policy.json";
/// His Settings switch "Keep chats' caches warm automatically", in the
/// config directory: `{"on": bool}`; no file reads as on (item 608). Its
/// own file, so a retune of the policy (580/579) never touches it.
pub const DEFAULT_FILE: &str = "keep-warm-default.json";
/// A chat's "hold longer" (item 643, his "click hold for logner"), beside
/// [`MODE_FILE`]: `{"hours": 12|24, "until_ms": …}`. Its own file, so the
/// on/off choice (item 608) is never rewritten by it.
pub const HOLD_FILE: &str = "keep-warm-hold.json";
/// The longer caps a chat can be held for, in hours; the default is the
/// policy's cap (6 h).
pub const HOLD_HOURS: [u32; 2] = [12, 24];
/// Item 728: the hand-off has switched this chat's keep-warm off once,
/// beside [`MODE_FILE`]: `{"ms": …}`. Its presence is the "once": a later
/// hand-off signal on the chat does nothing, so his switch back on stays.
pub const HANDOFF_FILE: &str = "keep-warm-handoff.json";
/// Item 913 (blocker 2282): Stop in Settings' "Chats kept warm now" holds
/// the chat stopped until its next send or reply, beside [`MODE_FILE`]:
/// `{"ms": …}`. Its presence is the stop, so showing the chat, or the
/// app's restart offering its restored tab (item 972), does not start the
/// pings again.
pub const STOP_FILE: &str = "keep-warm-stopped.json";
/// A test-only interval in seconds (a measurement, a dev run): read from
/// the environment, never from the shipped defaults.
pub const TEST_EVERY_ENV: &str = "NIGHTLOOM_KEEP_WARM_EVERY_S";
/// What the fork is asked. Not one word, on purpose: a bare "ok" after a
/// reply that ended on a question reads as his assent, and `--max-turns
/// 1` runs a tool call before it stops (081-report, M4).
pub const PING_PROMPT: &str = "Keep-warm ping from Nightloom, not a message from the user: reply with the single word ok. Do not call any tool and do not continue any task.";

/// The schedule's three numbers, and the hold rule (item 878).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Policy {
    pub every_ms: i64,
    pub cap_ms: i64,
    pub min_context: u64,
    /// Item 878: which pings of the cap's run the rule allows; flat (all
    /// of them) by default, a hold's and "until I'm back"'s always.
    #[serde(skip)]
    pub rule: Rule,
    /// The rule's id, [`crate::hold_policy::sim::POLICIES`] (`flat-6`, …).
    pub rule_id: &'static str,
    /// His sleep, when the rule uses it.
    pub sleep: Option<Sleep>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            every_ms: PING_EVERY_MS,
            cap_ms: CAP_MS,
            min_context: MIN_CONTEXT,
            rule: Rule::Flat,
            rule_id: "flat-6",
            sleep: None,
        }
    }
}

#[derive(Deserialize, Default)]
struct PolicyFile {
    every_min: Option<f64>,
    cap_hours: Option<f64>,
    min_context: Option<u64>,
}

impl Policy {
    /// The defaults, overridden field by field from `text` (the policy
    /// file) and then by the test-only interval. The interval is kept
    /// under the cache's lifetime, or a ping would always come too late.
    pub fn from_parts(text: Option<&str>, test_every_s: Option<&str>) -> Self {
        let file: PolicyFile = text
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default();
        let mut p = Self::default();
        if let Some(m) = file.every_min.filter(|m| m.is_finite() && *m > 0.0) {
            p.every_ms = (m * 60_000.0) as i64;
        }
        if let Some(h) = file.cap_hours.filter(|h| h.is_finite() && *h >= 0.0) {
            p.cap_ms = (h * 3_600_000.0) as i64;
        }
        if let Some(n) = file.min_context {
            p.min_context = n;
        }
        if let Some(s) = test_every_s.and_then(|s| s.trim().parse::<i64>().ok()) {
            p.every_ms = s * 1000;
        }
        p.every_ms = p.every_ms.clamp(5_000, TTL_MS - 2 * 60_000);
        p
    }

    /// As [`Self::from_parts`], from `<config dir>/keep-warm-policy.json`
    /// and the environment, under the active hold rule (item 878: his
    /// pick, else stop at his sleep with up to 8 h awake). A `cap_hours`
    /// in the policy file still wins over the rule's cap.
    pub fn load(config_dir: Option<&Path>) -> Self {
        let text = config_dir.and_then(|d| std::fs::read_to_string(d.join(POLICY_FILE)).ok());
        let mut p = Self::from_parts(
            text.as_deref(),
            std::env::var(TEST_EVERY_ENV).ok().as_deref(),
        );
        let capped = text
            .as_deref()
            .and_then(|t| serde_json::from_str::<PolicyFile>(t).ok())
            .is_some_and(|f| f.cap_hours.is_some());
        let (id, rule, cap) = hold_policy::active_rule(config_dir, p.every_ms);
        p.rule = rule;
        p.rule_id = id;
        p.sleep = rule.sleep();
        if !capped && let Some(c) = cap {
            p.cap_ms = c;
        }
        p
    }

    /// The policy as `mode` runs it: "until I'm back" holds the whole
    /// cap, his sleep or not (he said he is coming back).
    pub fn for_mode(&self, mode: Mode) -> Self {
        if mode == Mode::Once {
            Self {
                rule: Rule::Flat,
                ..*self
            }
        } else {
            *self
        }
    }

    /// The last moment a ping may be due for `reply` under the rule, and
    /// why past it nothing is: the cap's end for a flat run (item 541's
    /// rule exactly), else half a ping after the rule's last ping.
    pub fn limit(&self, reply: &Reply) -> (i64, Why) {
        let cap_end = reply.sent_ms + self.cap_ms;
        let base = u32::try_from((self.cap_ms / self.every_ms.max(1)).max(0)).unwrap_or(0);
        let k = self.rule.pings(
            hold_policy::At {
                t0_ms: reply.sent_ms,
                ctx: reply.context,
                fable: false,
            },
            base,
            self.every_ms,
            &hold_policy::local_hw,
        );
        if k == base {
            return (cap_end, Why::Cap);
        }
        let why = if k < base && self.rule.sleep().is_some() {
            Why::Sleep
        } else {
            Why::Cap
        };
        (
            reply.sent_ms + i64::from(k) * self.every_ms + self.every_ms / 2,
            why,
        )
    }
}

/// The chat's switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Off,
    /// On after every reply, until he switches it off.
    On,
    /// "Keep warm until I'm back": on until his next message in the chat.
    Once,
}

/// The chat's last reply, as the schedule needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reply {
    /// When its request was sent — where the cache's hour starts.
    pub sent_ms: i64,
    /// The prefix the next request sends: the reply's input plus output.
    pub context: u64,
    /// The cache it left is the 1-hour kind.
    pub one_hour: bool,
}

/// The newest live reply of `session`, or nothing before the first that
/// recorded when it was sent (the cache timer's rule, backlog 063).
pub fn reply_of(session: &Session) -> Option<Reply> {
    let live = session.live_events();
    let (_, last) = live
        .iter()
        .rev()
        .find(|(_, e)| matches!(e, SessionEvent::AssistantMessage { .. }))?;
    let SessionEvent::AssistantMessage {
        usage,
        sent_at,
        cache_ttl,
        ..
    } = last
    else {
        return None;
    };
    Some(Reply {
        sent_ms: (*sent_at)?.timestamp_millis(),
        context: usage.input_tokens + usage.output_tokens,
        one_hour: *cache_ttl == Some(CacheTtl::OneHour),
    })
}

/// The model the chat's newest live reply ran on, as the log names it
/// (item 972): a chat offered to keep-warm without an agent of its own is
/// pinged on this model, so the ping reads the cache the reply wrote.
pub fn reply_model(session: &Session) -> Option<String> {
    let live = session.live_events();
    live.iter().rev().find_map(|(_, e)| match e {
        SessionEvent::AssistantMessage { model, .. } if !model.trim().is_empty() => {
            Some(model.clone())
        }
        _ => None,
    })
}

/// Item 1107: the chat's own prompt and model as its last reply's request
/// sent them, kept beside its keep-warm files ([`OWN_PROMPT_FILE`]) so a
/// relaunch can ping on them before the chat's own agent connects.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct OwnPrompt {
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub append: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub fallback_model: Option<String>,
    #[serde(default)]
    pub snapshot_off: bool,
}

/// Item 1107: the file [`OwnPrompt`] is kept in, in the chat's folder.
pub const OWN_PROMPT_FILE: &str = "keep-warm-prompt.json";

impl OwnPrompt {
    pub fn of(spec: &AgentSpec) -> Self {
        Self {
            system: spec.system_prompt.clone(),
            append: spec.append_system_prompt.clone(),
            model: spec.model.clone(),
            effort: spec.effort.clone(),
            fallback_model: spec.fallback_model.clone(),
            snapshot_off: spec.system_prompt_snapshot_off,
        }
    }

    /// From a command line (the chat's `fork-spec.json`, written before and
    /// after each turn): what its flags say, a missing flag as unset.
    pub fn from_argv(argv: &[String]) -> Self {
        let value = |flag: &str| {
            argv.iter()
                .position(|a| a == flag)
                .and_then(|i| argv.get(i + 1))
                .cloned()
        };
        Self {
            system: value("--system-prompt"),
            append: value("--append-system-prompt"),
            model: value("--model"),
            effort: value("--effort"),
            fallback_model: value("--fallback-model"),
            snapshot_off: value("--system-prompt-snapshot").as_deref() == Some("off"),
        }
    }

    /// `spec` with this prompt and model in place of its own.
    pub fn apply(&self, spec: &mut AgentSpec) {
        spec.system_prompt = self.system.clone();
        spec.append_system_prompt = self.append.clone();
        spec.model = self.model.clone();
        spec.effort = self.effort.clone();
        spec.fallback_model = self.fallback_model.clone();
        spec.system_prompt_snapshot_off = self.snapshot_off;
    }
}

/// Keep the chat's own prompt on disk (item 1107); unchanged, nothing is
/// written.
pub fn save_own_prompt(dir: &Path, spec: &AgentSpec) {
    let path = dir.join(OWN_PROMPT_FILE);
    let Ok(next) = serde_json::to_string(&OwnPrompt::of(spec)) else {
        return;
    };
    if std::fs::read_to_string(&path).is_ok_and(|have| have == next) {
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, next).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// The chat's own prompt as its folder holds it: [`OWN_PROMPT_FILE`], else
/// the command line in its `fork-spec.json` (a chat that replied before
/// this file existed). `None` with neither.
pub fn read_own_prompt(dir: &Path) -> Option<OwnPrompt> {
    std::fs::read_to_string(dir.join(OWN_PROMPT_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .or_else(|| crate::agent::fork::read_fork_spec(dir).map(|f| OwnPrompt::from_argv(&f.argv)))
}

/// Item 1107: the spec a restored chat with no agent of its own is pinged
/// on, from `rail` (the newest connection's, pointed at this chat's
/// session). The rail's own prompt is another chat's (item 1093 found a
/// relaunch's rail was New chat's: no thread block), so when its ping would
/// not send the chat's own prefix, the chat's own prompt and model from its
/// folder take the rail's place. Taken only when the ping's prefix then
/// matches the chat's last request ([`crate::cache_miss::gate_fork`]);
/// otherwise why not, for the log.
pub fn restored_ping_spec(rail: AgentSpec, dir: &Path) -> Result<AgentSpec, String> {
    use crate::cache_miss::{ForkGate, gate_fork};
    let gate = |spec: &AgentSpec| match spec.keep_warm_ping() {
        Some(fork) => gate_fork(dir, &fork),
        None => ForkGate::Differs(vec!["session".into()]),
    };
    let first = match gate(&rail) {
        ForkGate::Same => return Ok(rail),
        ForkGate::Differs(parts) => parts.join(", "),
        ForkGate::NoBaseline => "no print of its own request to compare with".into(),
    };
    let Some(own) = read_own_prompt(dir) else {
        return Err(format!(
            "the rail's spec differs ({first}) and the chat's folder holds no prompt of its own"
        ));
    };
    let mut spec = rail;
    own.apply(&mut spec);
    match gate(&spec) {
        ForkGate::Same => Ok(spec),
        ForkGate::Differs(parts) => Err(format!(
            "with its own prompt its {} still differ",
            parts.join(", ")
        )),
        ForkGate::NoBaseline => Err("no print of its own request to compare with".into()),
    }
}

/// Whether an aside sent at `sent_ms` that read `cache_read` tokens from
/// cache (its newest round's read: every round sends the chat's prefix)
/// refreshed `reply`'s cache (item 677): sent after the reply, and a read
/// of at least half its context — a ping's hit ([`Registry::done`]). A
/// read of less matched only the head of the prefix; the rest still
/// runs out on the reply's (or the last ping's) hour.
pub fn aside_refreshes(reply: &Reply, sent_ms: i64, cache_read: u64) -> bool {
    sent_ms > reply.sent_ms && cache_read.saturating_mul(2) >= reply.context
}

/// Item 1265 follow-up (2026-12-15): a pinned aside is its own Claude Code
/// session with its own cache, so it gets a keep-warm run of its own, in
/// this registry under `<chat>__<thread key>` ([`aside_key`]) and in its
/// own folder (`<chat's ask dir>/asides/<key>/`, the aside's seat) — the
/// switch, its pings and its hold kept there, his Settings default
/// followed as a chat follows it. The spec held is the thread's follow-up
/// ([`crate::agent::aside_pin::followup_spec`]), so a ping forks the
/// thread's own session on its prefix.
pub const ASIDE_KEY_SEP: &str = "__";

/// The registry key of a pinned aside's own run: the chat's id, then the
/// thread key kept as its seat folder keeps it (letters, digits, `-`, `_`).
pub fn aside_key(chat: &str, thread: &str) -> String {
    let clean: String = thread
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    format!("{chat}{ASIDE_KEY_SEP}{clean}")
}

/// `(chat, thread key)` of an [`aside_key`]; `None` for a chat's own id
/// (chat ids carry no `__`).
pub fn aside_of(key: &str) -> Option<(&str, &str)> {
    let (chat, thread) = key.split_once(ASIDE_KEY_SEP)?;
    (!chat.is_empty() && !thread.is_empty()).then_some((chat, thread))
}

/// A pinned aside's answer as the schedule needs it: sent at `sent_ms`, its
/// newest round's prompt and output the context the next request sends.
/// `None` for a round that touched no cache (nothing to keep).
pub fn aside_reply(sent_ms: i64, last_round: &nightloom_core::Usage) -> Option<Reply> {
    let ttl = last_round.cache_ttl(Some(CacheTtl::OneHour))?;
    Some(Reply {
        sent_ms,
        context: last_round.input_tokens + last_round.output_tokens,
        one_hour: ttl == CacheTtl::OneHour,
    })
}

/// Item 1265 follow-up (review): an aside's first words, kept in its
/// keep-warm folder so Settings' list can name it ("Aside · <chat> · <words>").
pub const ASIDE_TITLE_FILE: &str = "keep-warm-aside-title.txt";

/// The first words of `text` for a list row: one line, at most 48 characters
/// (cut at a word, with "…").
pub fn aside_title_words(text: &str) -> String {
    let line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= 48 {
        return line;
    }
    let cut: String = line.chars().take(48).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if i > 16 => cut[..i].to_string(),
        _ => cut,
    };
    format!("{cut}…")
}

/// Keep the aside's first words in `dir`, once: a later question leaves them.
pub fn save_aside_title(dir: &Path, text: &str) {
    let file = dir.join(ASIDE_TITLE_FILE);
    let words = aside_title_words(text);
    if file.exists() || words.is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(file, words);
}

/// The aside's first words, as [`save_aside_title`] kept them.
pub fn read_aside_title(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join(ASIDE_TITLE_FILE))
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// Item 1270: `reply` as the cap and the sleep rule count it. A run an
/// aside restarted (item 1196: the aside read the chat's cache after the
/// reply) counts its "up to 8 h awake" from the aside — his latest use —
/// not from the reply. Before this, an aside in a chat whose reply was
/// older than the cap restarted the run with its cap already spent: no
/// ping on the Mac or on Away, and the chip went cold an hour after the
/// aside (12-14: chat d2b1b57f, aside at 2:25 PM on a 6.5-day-old reply,
/// cold at 3:25 PM). `run_from_ms` later than the reply moves only the
/// count's start; the reply's identity (`sent_ms` for touches and the
/// server's lines) stays with the caller's own copy.
pub fn run_reply(reply: &Reply, run_from_ms: Option<i64>) -> Reply {
    match run_from_ms {
        Some(t) if t > reply.sent_ms => Reply {
            sent_ms: t,
            ..*reply
        },
        _ => *reply,
    }
}

/// Why nothing is scheduled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// The switch is off.
    Off,
    /// No reply to keep warm yet (none since the app started, or since
    /// he last sent).
    NoReply,
    /// The context is under the floor.
    Small,
    /// The reply's cache is not the 1-hour kind.
    NotOneHour,
    /// The cap after the last reply has passed; the cache runs out its hour.
    Cap,
    /// The cache went cold before a ping could run (the Mac slept).
    Cold,
    /// A ping read under half the context: pinging stopped.
    Missed,
    /// The chat's own turn is running; the ping waits for it.
    Busy,
    /// Item 728: the switch is off because the chat was handed off (the
    /// next chat continues it); he can switch it back on.
    #[serde(rename = "handedoff")]
    HandedOff,
    /// Item 878: the next ping would fall in his sleep; the run ended at
    /// its start (a hold, or "until I'm back", runs through it).
    Sleep,
    /// Item 913: he stopped it from Settings' list; it starts again at
    /// his next message or the chat's next reply.
    Stopped,
}

/// What the schedule says at `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Ping,
    /// The next ping's time, unix ms.
    Wait(i64),
    Idle(Why),
}

/// The schedule, whole. `touched_ms` is when the cache was last read by
/// a ping (the reply's send before the first); `missed` that a ping read
/// too little; `busy` that the chat's own turn runs.
pub fn step(
    mode: Mode,
    reply: Option<&Reply>,
    touched_ms: Option<i64>,
    missed: bool,
    busy: bool,
    policy: &Policy,
    now: i64,
) -> Step {
    if mode == Mode::Off {
        return Step::Idle(Why::Off);
    }
    let Some(reply) = reply else {
        return Step::Idle(Why::NoReply);
    };
    if !reply.one_hour {
        return Step::Idle(Why::NotOneHour);
    }
    if reply.context < policy.min_context {
        return Step::Idle(Why::Small);
    }
    if missed {
        return Step::Idle(Why::Missed);
    }
    let policy = policy.for_mode(mode);
    let touched = touched_ms.unwrap_or(reply.sent_ms);
    let due = touched + policy.every_ms;
    let (limit, why) = policy.limit(reply);
    if due > limit {
        return Step::Idle(why);
    }
    // Never a ping inside his sleep, even one an aside moved there.
    if policy.rule.forbids(hold_policy::local_hw(due).0) {
        return Step::Idle(Why::Sleep);
    }
    if now < due {
        return Step::Wait(due);
    }
    if now >= touched + TTL_MS {
        return Step::Idle(Why::Cold);
    }
    if busy {
        return Step::Idle(Why::Busy);
    }
    Step::Ping
}

/// When the cache goes cold if every remaining ping runs on time: the
/// last ping the cap allows, plus the hour. With nothing scheduled, the
/// hour after the last read.
pub fn warm_until(reply: &Reply, touched_ms: Option<i64>, scheduled: bool, policy: &Policy) -> i64 {
    let touched = touched_ms.unwrap_or(reply.sent_ms);
    if !scheduled {
        return touched + TTL_MS;
    }
    let (limit, _) = policy.limit(reply);
    let mut t = touched;
    while t + policy.every_ms <= limit
        && !policy
            .rule
            .forbids(hold_policy::local_hw(t + policy.every_ms).0)
    {
        t += policy.every_ms;
    }
    t + TTL_MS
}

/// Item 878: whether the run for `reply` ends early for his sleep — the
/// chip then says "you're usually asleep".
pub fn cut_by_sleep(reply: &Reply, touched_ms: Option<i64>, policy: &Policy) -> bool {
    if policy.rule.sleep().is_none() {
        return false;
    }
    let touched = touched_ms.unwrap_or(reply.sent_ms);
    let (limit, why) = policy.limit(reply);
    let mut t = touched;
    while t + policy.every_ms <= limit {
        if policy
            .rule
            .forbids(hold_policy::local_hw(t + policy.every_ms).0)
        {
            return true;
        }
        t += policy.every_ms;
    }
    why == Why::Sleep
}

/// One ping's line in [`PINGS_FILE`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PingLine {
    /// When the ping's request was sent, unix ms.
    pub sent_ms: i64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub input: u64,
    pub output: u64,
    /// The CLI's API-equivalent estimate; not a bill on the plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The context it was meant to read.
    pub context: u64,
    /// It read at least half of it.
    pub hit: bool,
    /// What went wrong, when something did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Who sent it (item 1063b): absent is this Mac; [`crate::fly_warm::BY_FLY`]
    /// is the away server, while the Mac was closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

impl PingLine {
    /// The away server sent it (item 1063b).
    pub fn by_fly(&self) -> bool {
        self.by.as_deref() == Some(crate::fly_warm::BY_FLY)
    }
}

/// The newest ping in `dir`'s file that the away server sent after
/// `after_ms` and that hit (item 1063b): where the cache's hour counts
/// from when the Mac comes back to a chat Fly kept warm.
pub fn last_fly_hit(dir: &Path, after_ms: i64) -> Option<i64> {
    read_pings(dir)
        .iter()
        .filter(|l| l.by_fly() && l.hit && l.sent_ms > after_ms)
        .map(|l| l.sent_ms)
        .max()
}

/// Item 1293: what the chat's folder says about its cache since the reply
/// sent at `after_ms`, for a run that starts over (a relaunch): the newest
/// ping that hit — the Mac's or the away server's — and whether the newest
/// ping after the reply missed. Before 1293 only the away server's hits
/// were read back, so a relaunch inside the warm hour forgot the Mac's own
/// last ping: the cache counted from the reply, was judged cold, and
/// neither keep-warm nor the auto-compact clock acted on it (his PoC 7
/// chat, 2026-12-15: pinged 07:00Z, relaunched 07:33Z, never compacted).
pub fn last_hit(dir: &Path, after_ms: i64) -> (Option<i64>, bool) {
    let lines: Vec<PingLine> = read_pings(dir)
        .into_iter()
        .filter(|l| l.sent_ms > after_ms)
        .collect();
    let hit = lines.iter().filter(|l| l.hit).map(|l| l.sent_ms).max();
    let missed = lines
        .iter()
        .max_by_key(|l| l.sent_ms)
        .is_some_and(|l| !l.hit);
    (hit, missed)
}

/// Item 1293: the aside read kept on disk ([`crate::hand_off::ASIDE_READ_FILE`])
/// that refreshed `reply`'s cache, when there is one — what the run's
/// in-memory `aside_ms` was before a relaunch.
pub fn aside_read_on_disk(dir: &Path, reply: &Reply) -> Option<i64> {
    crate::hand_off::last_aside_read(dir)
        .filter(|a| aside_refreshes(reply, a.sent_ms, a.cache_read))
        .map(|a| a.sent_ms)
}

/// Item 1293: when `reply`'s cache was last read, from the folder alone:
/// the newest hit ping or refreshing aside read after it.
pub fn last_read_on_disk(dir: &Path, reply: &Reply) -> Option<i64> {
    let (hit, _) = last_hit(dir, reply.sent_ms);
    match (hit, aside_read_on_disk(dir, reply)) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// What a chat's pings have spent, summed from its file.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Spent {
    pub pings: u32,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    pub cost_usd: f64,
}

impl Spent {
    fn add(&mut self, l: &PingLine) {
        self.pings += 1;
        self.cache_read += l.cache_read;
        self.cache_write += l.cache_write;
        self.output += l.output;
        self.cost_usd += l.cost_usd.unwrap_or(0.0);
    }
}

pub fn read_pings(dir: &Path) -> Vec<PingLine> {
    std::fs::read_to_string(dir.join(PINGS_FILE))
        .map(|t| {
            t.lines()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn append_ping(dir: &Path, line: &PingLine) {
    use std::io::Write as _;
    let _ = std::fs::create_dir_all(dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(PINGS_FILE))
        && let Ok(text) = serde_json::to_string(line)
    {
        let _ = writeln!(f, "{text}");
    }
}

#[derive(Serialize, Deserialize, Default)]
struct ModeFile {
    mode: Mode,
    #[serde(default)]
    set_ms: i64,
    /// Item 728: this off was the hand-off's, not his.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    handoff: bool,
}

/// Whether the chat's switch, as its folder holds it, is the hand-off's
/// off (item 728).
fn read_off_by_handoff(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(MODE_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<ModeFile>(&t).ok())
        .is_some_and(|f| f.handoff && f.mode == Mode::Off)
}

/// Whether a hand-off has already switched the chat off once (item 728).
pub fn handed_off_once(dir: &Path) -> bool {
    dir.join(HANDOFF_FILE).exists()
}

/// Whether the chat is held stopped (item 913), as its folder holds it.
pub fn stopped_on_disk(dir: &Path) -> bool {
    dir.join(STOP_FILE).exists()
}

fn write_stop_mark(dir: &Path, now: i64) {
    let path = dir.join(STOP_FILE);
    let _ = std::fs::create_dir_all(dir);
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, format!("{{\"ms\":{now}}}")).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn clear_stop_mark(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(STOP_FILE));
}

fn write_handoff_mark(dir: &Path, now: i64) {
    let path = dir.join(HANDOFF_FILE);
    let _ = std::fs::create_dir_all(dir);
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, format!("{{\"ms\":{now}}}")).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Item 1240 (finding 5, night2): whether the chat's cache is warm at
/// `now_ms` as its folder tells it: its newest reply, or the newest ping
/// that hit, was sent within the cache's life (the hour for the 1-hour
/// kind, else five minutes). A chat with no timed reply is not warm.
fn warm_on_disk(session: &Session, dir: &Path, now_ms: i64) -> bool {
    let Some(reply) = reply_of(session) else {
        return false;
    };
    let touched = read_pings(dir)
        .iter()
        .filter(|l| l.hit && l.error.is_none())
        .map(|l| l.sent_ms)
        .fold(reply.sent_ms, i64::max);
    let life = if reply.one_hour { TTL_MS } else { 5 * 60_000 };
    now_ms < touched + life
}

/// Item 1240: Sleep with no app running — every chat in `folders` (chats
/// folders, each chat's keep-warm beside it in `ask/<id>/`) that is warm
/// now ([`warm_on_disk`]) and whose switch is on (`default_on` for one he
/// never set), is held stopped on disk as [`Registry::stop_until_next`]
/// holds it, its hold dropped — so the app's next launch does not start
/// its pings again; its next send does. A cold chat is left alone (no
/// ping would run for it anyway). Returns those chats, sorted.
pub fn sleep_on_disk(folders: &[PathBuf], default_on: bool, now_ms: i64) -> Vec<String> {
    // A log older than this cannot be warm: the cheap gate before a log
    // is opened.
    let horizon = std::time::Duration::from_millis(
        (HOLD_HOURS[HOLD_HOURS.len() - 1] as u64) * 3_600_000 + TTL_MS as u64,
    );
    let now = std::time::UNIX_EPOCH + std::time::Duration::from_millis(now_ms.max(0) as u64);
    let mut out = Vec::new();
    for folder in folders {
        // Item 1344: a pinned aside's run comes back at launch too, so a
        // warm one is held stopped the same way (its next question or
        // answer ends the hold). Not listed: the list is chats.
        sleep_asides_on_disk(folder, default_on, now_ms);
        let Ok(rd) = std::fs::read_dir(folder) else {
            continue;
        };
        for f in rd.flatten() {
            let path = f.path();
            if path.extension().is_none_or(|x| x != "jsonl") {
                continue;
            }
            let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            if !crate::store::is_log_id(&id) {
                continue;
            }
            let recent = f
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .is_some_and(|t| now.duration_since(t).map_or(true, |d| d <= horizon));
            if !recent {
                continue;
            }
            let dir = folder.join("ask").join(&id);
            let mode = read_choice(&dir).unwrap_or(if default_on { Mode::On } else { Mode::Off });
            if mode == Mode::Off || stopped_on_disk(&dir) {
                continue;
            }
            let Ok(session) = Session::load(&path) else {
                continue;
            };
            if !warm_on_disk(&session, &dir, now_ms) {
                continue;
            }
            write_stop_mark(&dir, now_ms);
            clear_hold(&dir);
            out.push(id);
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Item 1344: a pinned aside's answer as its folder keeps it
/// ([`ASIDE_WATCH_FILE`]); `None` with no answer to keep warm (none yet,
/// or a question went out since).
pub fn aside_watch_reply(dir: &Path) -> Option<Reply> {
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(ASIDE_WATCH_FILE)).ok()?).ok()?;
    Some(Reply {
        sent_ms: v.get("sent_ms")?.as_i64()?,
        context: v.get("context").and_then(|c| c.as_u64()).unwrap_or(0),
        one_hour: v.get("one_hour").and_then(|o| o.as_bool()).unwrap_or(false),
    })
}

/// Item 1344: whether `reply`'s cache is warm at `now` as the folder tells
/// it — the answer, or the newest ping that hit after it, inside the
/// cache's life (the hour for the 1-hour kind, else five minutes).
pub fn warm_in_dir(dir: &Path, reply: &Reply, now: i64) -> bool {
    let touched = last_hit(dir, reply.sent_ms)
        .0
        .map_or(reply.sent_ms, |h| h.max(reply.sent_ms));
    let life = if reply.one_hour { TTL_MS } else { 5 * 60_000 };
    now < touched + life
}

/// Item 1344: [`sleep_on_disk`]'s half for pinned asides — every aside
/// folder under `folder`'s chats (`ask/<chat>/asides/<thread>/`) whose
/// answer is warm now and whose switch is on is held stopped, its hold
/// dropped. Returns how many.
fn sleep_asides_on_disk(folder: &Path, default_on: bool, now_ms: i64) -> usize {
    let Ok(chats) = std::fs::read_dir(folder.join("ask")) else {
        return 0;
    };
    let mut n = 0;
    for chat in chats.flatten() {
        let Ok(threads) = std::fs::read_dir(chat.path().join("asides")) else {
            continue;
        };
        for thread in threads.flatten() {
            let dir = thread.path();
            let Some(reply) = aside_watch_reply(&dir) else {
                continue;
            };
            let mode = read_choice(&dir).unwrap_or(if default_on { Mode::On } else { Mode::Off });
            if mode == Mode::Off || stopped_on_disk(&dir) || !warm_in_dir(&dir, &reply, now_ms) {
                continue;
            }
            write_stop_mark(&dir, now_ms);
            clear_hold(&dir);
            n += 1;
        }
    }
    n
}

/// His own choice for the chat, as its folder holds it; `None` when he
/// never set it (the default applies).
pub fn read_choice(dir: &Path) -> Option<Mode> {
    std::fs::read_to_string(dir.join(MODE_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<ModeFile>(&t).ok())
        .map(|f| f.mode)
}

/// The chat's own switch; off when he never set it.
pub fn read_mode(dir: &Path) -> Mode {
    read_choice(dir).unwrap_or_default()
}

fn clear_choice(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(MODE_FILE));
}

/// His Settings default from `<config dir>/keep-warm-default.json`; on
/// with no file or an unreadable one.
pub fn load_default(config_dir: Option<&Path>) -> bool {
    #[derive(Deserialize)]
    struct DefaultFile {
        on: bool,
    }
    config_dir
        .and_then(|d| std::fs::read_to_string(d.join(DEFAULT_FILE)).ok())
        .and_then(|t| serde_json::from_str::<DefaultFile>(&t).ok())
        .map(|f| f.on)
        .unwrap_or(true)
}

/// Write his Settings default.
pub fn save_default(config_dir: &Path, on: bool) -> Result<(), String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let path = config_dir.join(DEFAULT_FILE);
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, format!("{{\"on\":{on}}}")).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// A chat held longer than the default cap (item 643): its cap is
/// `hours` while `now < until_ms`; `until_ms` is the newest reply's send
/// plus `hours`, moved on at each reply. Past it the chat is back on the
/// policy's cap and the file goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    pub hours: u32,
    pub until_ms: i64,
}

impl Hold {
    pub fn ms(&self) -> i64 {
        i64::from(self.hours) * 3_600_000
    }

    /// The policy in force while held: the hold's cap, never shorter
    /// than the policy's own.
    pub fn apply(&self, policy: &Policy) -> Policy {
        Policy {
            cap_ms: policy.cap_ms.max(self.ms()),
            rule: Rule::Flat,
            ..*policy
        }
    }
}

/// The chat's hold as its folder holds it; `None` without one, or with
/// hours that are not one of [`HOLD_HOURS`].
pub fn read_hold(dir: &Path) -> Option<Hold> {
    std::fs::read_to_string(dir.join(HOLD_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Hold>(&t).ok())
        .filter(|h| HOLD_HOURS.contains(&h.hours))
}

fn write_hold(dir: &Path, hold: &Hold) {
    let path = dir.join(HOLD_FILE);
    let _ = std::fs::create_dir_all(dir);
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string(hold).unwrap_or_default();
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn clear_hold(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(HOLD_FILE));
}

fn write_mode(dir: &Path, mode: Mode, now: i64) {
    write_mode_by(dir, mode, now, false);
}

fn write_mode_by(dir: &Path, mode: Mode, now: i64, handoff: bool) {
    let path = dir.join(MODE_FILE);
    let _ = std::fs::create_dir_all(dir);
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string(&ModeFile {
        mode,
        set_ms: now,
        handoff,
    })
    .unwrap_or_default();
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// What a ping came back with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PingResult {
    pub cache_read: u64,
    pub cache_write: u64,
    pub input: u64,
    pub output: u64,
    pub cost_usd: Option<f64>,
    pub model: Option<String>,
    pub error: Option<String>,
}

/// Item 750: a ping's line when it was not sent because the chat's last
/// turn holds a tool result the CLI repaired ([`crate::cache_miss::last_turn_repaired`]).
pub const SKIPPED_REPAIRED: &str = "not sent: the chat's last turn has a tool result Claude Code repaired, so a fork cannot read its cache (item 750)";

/// Run one ping: a fork of the session `spec` resumes, one round, the
/// chat's own model and tools so the prefix is the chat's. `Err` when the
/// spec has no session to fork or the process could not run.
///
/// Item 750: a chat whose last turn the CLI repaired is not pinged — the
/// fork rebuilds the repaired message and reads only the system and tools
/// (26,919 of 119,118 on 2026-11-27, $0.36 for a write), and his own next
/// send rebuilds it the same way and writes it then anyway. The result is
/// a miss with [`SKIPPED_REPAIRED`] on its line and nothing spent, so the
/// run ends for this reply (`Why::Missed`) and starts again at the next,
/// which the CLI writes from the rebuilt history.
pub async fn ping(spec: &AgentSpec, cancel: &CancellationToken) -> Result<PingResult, String> {
    let file = crate::cache_miss::cli_file(&spec.workspace, spec.resume.as_deref());
    ping_with_file(spec, file, cancel).await
}

/// [`ping`] with the CLI session file to check named (`None`: not found,
/// so no check).
pub(crate) async fn ping_with_file(
    spec: &AgentSpec,
    cli_file: Option<PathBuf>,
    cancel: &CancellationToken,
) -> Result<PingResult, String> {
    let fork = spec
        .keep_warm_ping()
        .ok_or_else(|| "no Claude Code session to fork".to_string())?;
    if let Some(file) = cli_file {
        let repaired =
            tokio::task::spawn_blocking(move || crate::cache_miss::last_turn_repaired(&file))
                .await
                .unwrap_or(false);
        if repaired {
            return Ok(PingResult {
                error: Some(SKIPPED_REPAIRED.to_string()),
                ..PingResult::default()
            });
        }
    }
    let agent = ClaudeCodeAgent::new(spec.clone());
    let out = agent
        .run_with(&fork, PING_PROMPT, cancel, &mut |_| {})
        .await
        .map_err(|e| e.to_string())?;
    let read = out.usage.cache_read_tokens.unwrap_or(0);
    let write = out.usage.cache_write_tokens.unwrap_or(0);
    Ok(PingResult {
        cache_read: read,
        cache_write: write,
        // `input_tokens` is the whole prompt here (the gauge's reading);
        // what was neither read nor written is the uncached part.
        input: out.usage.input_tokens.saturating_sub(read + write),
        output: out.usage.output_tokens,
        cost_usd: out.cost_usd,
        model: out.model,
        error: out.is_error.then(|| {
            if out.text.trim().is_empty() {
                "the fork ended in an error".to_string()
            } else {
                out.text.chars().take(200).collect()
            }
        }),
    })
}

/// A chat's keep-warm, as the window shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub chat: String,
    /// The switch as it acts: his choice, else the default.
    pub mode: Mode,
    /// Whether the chat has his own choice (else `mode` is the default's).
    pub chosen: bool,
    /// His Settings default (item 608).
    pub default_on: bool,
    /// A ping is scheduled or running.
    pub scheduled: bool,
    /// When the cache goes cold if the schedule runs, unix ms; `None`
    /// with no reply on hand.
    pub warm_until_ms: Option<i64>,
    /// When the cache was last read by a ping or, since item 677, an
    /// aside, unix ms.
    pub touched_ms: Option<i64>,
    pub next_ping_ms: Option<i64>,
    /// Why nothing is scheduled, when nothing is.
    pub why: Option<Why>,
    pub spent: Spent,
    /// Item 1063b: the part of `spent` the away server's pings spent while
    /// the Mac was closed (zero with the Fly half off).
    pub spent_fly: Spent,
    /// The policy's own numbers (the default cap among them).
    pub policy: Policy,
    /// The cap in force for this chat: the hold's while held, else the
    /// policy's (item 643).
    pub cap_ms: i64,
    /// The chat's hold, 12 or 24 h; `None` on the default cap.
    pub hold_hours: Option<u32>,
    /// When the hold runs out and the chat goes back to the default cap,
    /// unix ms (the newest reply's send plus the hold).
    pub hold_until_ms: Option<i64>,
    /// Item 878: the run ends early because the next ping would fall in
    /// his sleep (the chip says so).
    pub sleep_cut: bool,
    /// Item 878: his sleep as the rule in force uses it; `None` for a
    /// rule without one (a hold, "until I'm back", a flat cap).
    pub sleep: Option<Sleep>,
}

/// [`Registry::kit_facts`]'s answer (item 1063b).
#[derive(Debug, Clone)]
pub struct KitFacts {
    pub dir: PathBuf,
    pub spec: AgentSpec,
    pub reply: Reply,
    pub mode: Mode,
    pub hold: Option<Hold>,
    pub touched_ms: Option<i64>,
    /// Item 1270: the aside that restarted the run, when one did after
    /// the reply ([`run_reply`]).
    pub run_from_ms: Option<i64>,
}

/// A ping to run: [`Registry::due`] hands these out, [`Registry::done`]
/// takes the result.
pub struct Job {
    pub chat: String,
    pub spec: AgentSpec,
    pub cancel: CancellationToken,
    pub context: u64,
    /// The chat's folder (`<log dir>/ask/<chat>/`), for the cache-miss
    /// check's prefix print (item 727, [`crate::cache_miss`]).
    pub dir: PathBuf,
    /// The chat's previous request that read its cache — the reply's send,
    /// or a later ping or aside that hit — unix ms (item 727: the gap a
    /// miss is judged expired by).
    pub last_ms: i64,
    /// The reply's cache is the 1-hour kind (it always is when a ping runs).
    pub one_hour: bool,
}

struct Entry {
    /// His own choice for the chat; `None` follows the default.
    chosen: Option<Mode>,
    dir: PathBuf,
    spec: Option<AgentSpec>,
    reply: Option<Reply>,
    touched_ms: Option<i64>,
    /// When an aside last refreshed the cache (item 677), unix ms. Counts
    /// only while it is later than the held reply's send, so a new reply
    /// (or none) needs no reset.
    aside_ms: Option<i64>,
    missed: bool,
    flying: Option<CancellationToken>,
    spent: Spent,
    /// Item 1063b: the away server's share of `spent`.
    spent_fly: Spent,
    /// His "hold longer" for the chat (item 643), as on disk.
    hold: Option<Hold>,
    /// Item 728: the switch is off because the chat was handed off.
    off_by_handoff: bool,
    /// Item 913: stopped from Settings' list until the next send or reply
    /// ([`STOP_FILE`]).
    stopped: bool,
    /// Item 1240: what Sleep took from a keeping chat, so its Undo puts
    /// the run back as it was (this run only; a send makes it moot).
    asleep: Option<Asleep>,
}

/// Item 1240: a keeping chat's run as Sleep found it.
#[derive(Debug, Clone)]
struct Asleep {
    spec: Option<AgentSpec>,
    reply: Option<Reply>,
    touched_ms: Option<i64>,
    missed: bool,
    hold: Option<Hold>,
    /// merge10 review: "until I'm back" ends at the stop (`end_once`); the
    /// Undo puts the switch back as it was, on disk too.
    chosen: Option<Mode>,
    off_by_handoff: bool,
    at_ms: i64,
}

impl Entry {
    fn load(dir: &Path) -> Self {
        let mut spent = Spent::default();
        let mut spent_fly = Spent::default();
        for l in read_pings(dir) {
            spent.add(&l);
            if l.by_fly() {
                spent_fly.add(&l);
            }
        }
        Self {
            spent_fly,
            chosen: read_choice(dir),
            hold: read_hold(dir),
            off_by_handoff: read_off_by_handoff(dir),
            stopped: stopped_on_disk(dir),
            asleep: None,
            dir: dir.to_path_buf(),
            spec: None,
            reply: None,
            touched_ms: None,
            aside_ms: None,
            missed: false,
            flying: None,
            spent,
        }
    }

    /// A chat no folder has been read for.
    fn blank() -> Self {
        Self {
            chosen: None,
            dir: PathBuf::new(),
            spec: None,
            reply: None,
            touched_ms: None,
            aside_ms: None,
            missed: false,
            flying: None,
            spent: Spent::default(),
            spent_fly: Spent::default(),
            hold: None,
            off_by_handoff: false,
            stopped: false,
            asleep: None,
        }
    }

    /// The stop from Settings' list (item 913) is over: a send, a reply,
    /// or his own switch or hold.
    fn unstop(&mut self) {
        // merge10 review: a send or reply makes Sleep's Undo moot.
        self.asleep = None;
        if self.stopped {
            self.stopped = false;
            clear_stop_mark(&self.dir);
        }
    }

    /// When the cache was last read since the held reply: by a ping or by
    /// an aside (item 677), the later. `None` before either.
    fn last_read(&self) -> Option<i64> {
        let aside = self.run_from();
        match (self.touched_ms, aside) {
            (Some(t), Some(a)) => Some(t.max(a)),
            (t, a) => t.or(a),
        }
    }

    /// Item 1270: the aside that read the held reply's cache, when one did
    /// after it — the run counts its cap from there ([`run_reply`]).
    fn run_from(&self) -> Option<i64> {
        self.aside_ms
            .filter(|&a| self.reply.is_some_and(|r| a > r.sent_ms))
    }

    /// Item 1270: the held reply as the schedule counts it.
    fn run_reply(&self) -> Option<Reply> {
        self.reply.map(|r| run_reply(&r, self.run_from()))
    }

    /// The switch as it acts: his choice, else the default.
    fn mode(&self, default: Mode) -> Mode {
        self.chosen.unwrap_or(default)
    }

    /// The hold, once it has run out (`now` past its end): gone, on disk
    /// too, and the chat back on the default cap.
    fn expire_hold(&mut self, now: i64) {
        if self.hold.is_some_and(|h| now >= h.until_ms) {
            self.hold = None;
            clear_hold(&self.dir);
        }
    }

    /// The policy in force for the chat at `now` (item 643): the hold's
    /// cap while it lasts, else `policy` as it is.
    fn policy(&mut self, policy: &Policy, now: i64) -> Policy {
        self.expire_hold(now);
        self.hold.map_or(*policy, |h| h.apply(policy))
    }

    /// "Until I'm back" was answered (or its tab closed): back to off —
    /// his off when the default is on, the default's off otherwise.
    fn end_once(&mut self, default: Mode, now: i64) {
        self.off_by_handoff = false;
        if default == Mode::Off {
            self.chosen = None;
            clear_choice(&self.dir);
        } else {
            self.chosen = Some(Mode::Off);
            write_mode(&self.dir, Mode::Off, now);
        }
    }
}

/// Every chat's keep-warm the process knows. A std mutex, never held
/// across an await.
pub struct Registry {
    inner: Mutex<HashMap<String, Entry>>,
    /// His Settings default (item 608); on until the shell reads the file.
    default_on: AtomicBool,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            inner: Mutex::default(),
            default_on: AtomicBool::new(true),
        }
    }
}

impl Registry {
    fn inner(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// His Settings default: every chat without a choice of its own
    /// follows it. Switching it off stops the pings of those chats.
    pub fn set_default(&self, on: bool) {
        self.default_on.store(on, Ordering::Relaxed);
        if !on {
            for e in self.inner().values_mut() {
                if e.chosen.is_none()
                    && let Some(c) = e.flying.take()
                {
                    c.cancel();
                }
            }
        }
    }

    pub fn default_on(&self) -> bool {
        self.default_on.load(Ordering::Relaxed)
    }

    fn default_mode(&self) -> Mode {
        if self.default_on() {
            Mode::On
        } else {
            Mode::Off
        }
    }

    /// Set the chat's switch, on disk and here. `facts` — the chat's spec
    /// (pointed at its session) and last reply — start the schedule now;
    /// without them it starts at the chat's next reply.
    pub fn set_mode(
        &self,
        chat: &str,
        dir: &Path,
        mode: Mode,
        facts: Option<(AgentSpec, Reply)>,
        now: i64,
    ) {
        let mut inner = self.inner();
        let e = inner
            .entry(chat.to_string())
            .or_insert_with(|| Entry::load(dir));
        e.dir = dir.to_path_buf();
        e.unstop();
        e.chosen = Some(mode);
        e.missed = false;
        e.off_by_handoff = false;
        write_mode(dir, mode, now);
        if mode == Mode::Off {
            if let Some(c) = e.flying.take() {
                c.cancel();
            }
            // Off is off: a hold longer goes with it (item 643).
            if e.hold.take().is_some() {
                clear_hold(dir);
            }
            return;
        }
        if let Some((spec, reply)) = facts {
            // The same reply as before keeps what its pings refreshed.
            if e.reply != Some(reply) {
                e.touched_ms = None;
            }
            e.spec = Some(spec);
            e.reply = Some(reply);
        }
    }

    /// Hold the chat warm longer (item 643): `hours` one of
    /// [`HOLD_HOURS`] caps it at that many hours after each reply until a
    /// gap that long passes without one; anything else (the default's 6)
    /// takes the hold away. A chat whose switch reads off is switched on
    /// — his own on — since a hold on an off chat would keep nothing.
    /// `facts` as for [`Self::set_mode`].
    pub fn set_hold(
        &self,
        chat: &str,
        dir: &Path,
        hours: u32,
        facts: Option<(AgentSpec, Reply)>,
        now: i64,
    ) {
        let default = self.default_mode();
        let hold = HOLD_HOURS.contains(&hours).then(|| {
            let from = {
                let inner = self.inner();
                facts
                    .as_ref()
                    .map(|(_, r)| r.sent_ms)
                    .or_else(|| inner.get(chat).and_then(|e| e.reply.map(|r| r.sent_ms)))
                    .unwrap_or(now)
            };
            Hold {
                hours,
                until_ms: from + i64::from(hours) * 3_600_000,
            }
        });
        let off = {
            let mut inner = self.inner();
            let e = inner
                .entry(chat.to_string())
                .or_insert_with(|| Entry::load(dir));
            e.dir = dir.to_path_buf();
            e.unstop();
            e.hold = hold;
            match &hold {
                Some(h) => write_hold(dir, h),
                None => clear_hold(dir),
            }
            e.mode(default) == Mode::Off
        };
        if hold.is_some() && off {
            self.set_mode(chat, dir, Mode::On, facts, now);
        } else if let Some((spec, reply)) = facts {
            let mut inner = self.inner();
            if let Some(e) = inner.get_mut(chat)
                && e.mode(default) != Mode::Off
            {
                if e.reply != Some(reply) {
                    e.touched_ms = None;
                }
                e.spec = Some(spec);
                e.reply = Some(reply);
            }
        }
    }

    /// He sent a message in the chat: a ping in flight is stopped, the
    /// reply it kept warm is no longer the newest, and "until I'm back"
    /// has been answered. `true` when the switch changed.
    pub fn sent(&self, chat: &str, dir: Option<&Path>, now: i64) -> bool {
        let default = self.default_mode();
        let mut inner = self.inner();
        // Item 913: his message ends a stop from Settings' list.
        if let Some(d) = dir {
            clear_stop_mark(d);
        }
        if !inner.contains_key(chat) {
            // A chat switched on in an earlier run of the app: its file
            // is the only trace until something reads it.
            match dir {
                Some(d) if read_choice(d).unwrap_or(default) != Mode::Off => {
                    inner.insert(chat.to_string(), Entry::load(d));
                }
                _ => return false,
            }
        }
        let Some(e) = inner.get_mut(chat) else {
            return false;
        };
        if let Some(c) = e.flying.take() {
            c.cancel();
        }
        e.unstop();
        e.reply = None;
        e.touched_ms = None;
        e.missed = false;
        if e.chosen == Some(Mode::Once) {
            e.end_once(default, now);
            return true;
        }
        false
    }

    /// The chat's turn ended with a reply: the schedule starts from it,
    /// when the switch is on.
    pub fn replied(&self, chat: &str, dir: &Path, spec: &AgentSpec, reply: Option<Reply>) {
        let default = self.default_mode();
        let mut inner = self.inner();
        // Item 913: a reply ends a stop from Settings' list.
        clear_stop_mark(dir);
        if let Some(e) = inner.get_mut(chat) {
            e.stopped = false;
            e.asleep = None;
        }
        if !inner.contains_key(chat) {
            if read_choice(dir).unwrap_or(default) == Mode::Off {
                return;
            }
            inner.insert(chat.to_string(), Entry::load(dir));
        }
        let Some(e) = inner.get_mut(chat) else {
            return;
        };
        if e.mode(default) == Mode::Off {
            return;
        }
        // Item 643: a hold that ran out before this message went out is
        // gone; one still running counts its hours from this reply.
        // Blocker 1954 (his answer, 2026-11-12): back within the cache's own
        // hour (no ping had to keep it) and the hold goes on; back later,
        // after a ping kept it warm, and the hold is used — the default again.
        if let Some(r) = reply {
            e.expire_hold(r.sent_ms);
            if e.touched_ms.is_some() && e.hold.is_some() {
                e.hold = None;
                clear_hold(&e.dir);
            }
            if let Some(h) = e.hold.as_mut() {
                h.until_ms = h.until_ms.max(r.sent_ms + h.ms());
                let h = *h;
                write_hold(&e.dir, &h);
            }
        }
        // Item 1107: a relaunch forgets this run; the chat's own prompt on
        // disk lets the launch's offer ping on it before its agent connects.
        save_own_prompt(dir, spec);
        e.spec = Some(spec.clone());
        e.reply = reply;
        e.touched_ms = None;
        e.missed = false;
    }

    /// The chat's tab was closed or the chat deleted: its run ends (a ping
    /// in flight is cancelled, the reply forgotten). The switch stays as
    /// he left it (item 608) — but "until I'm back" ends, as at a send.
    /// `true` when it was on.
    pub fn stop(&self, chat: &str, now: i64) -> bool {
        let default = self.default_mode();
        let mut inner = self.inner();
        let Some(mut e) = inner.remove(chat) else {
            return false;
        };
        if let Some(c) = e.flying.take() {
            c.cancel();
        }
        let was_on = e.mode(default) != Mode::Off;
        if e.chosen == Some(Mode::Once) {
            e.end_once(default, now);
        }
        was_on
    }

    /// Item 1265 follow-up: every run whose ping resumes `session` ends —
    /// a past aside deleted (its session went to the trash), so nothing
    /// pings a file that is gone. The keys stopped.
    pub fn stop_session(&self, session: &str, now: i64) -> Vec<String> {
        let keys: Vec<String> = self
            .inner()
            .iter()
            .filter(|(_, e)| {
                e.spec
                    .as_ref()
                    .and_then(|s| s.resume.as_deref())
                    .is_some_and(|r| r == session)
            })
            .map(|(k, _)| k.clone())
            .collect();
        for k in &keys {
            self.stop(k, now);
        }
        keys
    }

    /// Item 1265 follow-up (review): the chat was deleted or moved, or its
    /// tab closed — its pinned asides' runs end with its own. The keys stopped.
    pub fn stop_asides_of(&self, chat: &str, now: i64) -> Vec<String> {
        let keys: Vec<String> = self
            .inner()
            .keys()
            .filter(|k| aside_of(k).is_some_and(|(c, _)| c == chat))
            .cloned()
            .collect();
        for k in &keys {
            self.stop(k, now);
        }
        keys
    }

    /// Item 1265 follow-up (review): the aside `thread` was closed (its ×):
    /// its run ends, in whichever chat. The keys stopped.
    pub fn stop_thread(&self, thread: &str, now: i64) -> Vec<String> {
        let want = aside_key("", thread);
        let want = want.trim_start_matches(ASIDE_KEY_SEP);
        let keys: Vec<String> = self
            .inner()
            .keys()
            .filter(|k| aside_of(k).is_some_and(|(_, t)| !t.is_empty() && t == want))
            .cloned()
            .collect();
        for k in &keys {
            self.stop(k, now);
        }
        keys
    }

    /// Item 913 (blocker 2282): Stop from Settings' "Chats kept warm now".
    /// The run ends as at [`Self::stop`] (a ping in flight is cancelled,
    /// the reply forgotten, "until I'm back" ends), and the chat is held
    /// stopped — on disk too — so showing it, or a restart's offer, does
    /// not start it again; its next send or reply, or his own switch or
    /// hold, does. `true` when it was on.
    pub fn stop_until_next(&self, chat: &str, now: i64) -> bool {
        let default = self.default_mode();
        let mut inner = self.inner();
        let Some(e) = inner.get_mut(chat) else {
            return false;
        };
        if let Some(c) = e.flying.take() {
            c.cancel();
        }
        let was_on = e.mode(default) != Mode::Off;
        if e.chosen == Some(Mode::Once) {
            e.end_once(default, now);
        }
        e.spec = None;
        e.reply = None;
        e.touched_ms = None;
        e.missed = false;
        e.stopped = true;
        // Item 1006: the hold was this run's ("Extend"); Stop ends it with
        // the run, so the switch no longer shows a "· 12 h" the stopped
        // chat does not have (blocker 2331).
        if e.hold.take().is_some() {
            clear_hold(&e.dir);
        }
        write_stop_mark(&e.dir, now);
        was_on
    }

    /// Item 1240 (his "a sleep button … stop all the cache saving"): every
    /// chat keeping its cache warm now — on, not stopped, its cache warm
    /// past `now` — is stopped as [`Self::stop_until_next`] stops it, until
    /// its next send or reply. Returns those chats, sorted; each one's run
    /// is kept aside for [`Self::wake`] (the Undo).
    pub fn sleep(&self, policy: &Policy, now: i64) -> Vec<String> {
        let keeping: Vec<String> = self
            .known()
            .into_iter()
            .filter(|c| {
                let s = self.status(c, None, policy, now);
                s.mode != Mode::Off
                    && s.why != Some(Why::Stopped)
                    && s.warm_until_ms.is_some_and(|w| w > now)
            })
            .collect();
        for chat in &keeping {
            let kept = self.inner().get(chat).map(|e| Asleep {
                spec: e.spec.clone(),
                reply: e.reply,
                touched_ms: e.touched_ms,
                missed: e.missed,
                hold: e.hold,
                chosen: e.chosen,
                off_by_handoff: e.off_by_handoff,
                at_ms: now,
            });
            self.stop_until_next(chat, now);
            if let Some(e) = self.inner().get_mut(chat) {
                e.asleep = kept;
            }
        }
        keeping
    }

    /// Item 1240: Sleep's Undo — each of `chats` still stopped by it (no
    /// send or reply since) gets its run back as Sleep found it, its hold
    /// too; `step`'s guards decide from there. Returns the chats woken.
    pub fn wake(&self, chats: &[String]) -> Vec<String> {
        let mut inner = self.inner();
        let mut woke = Vec::new();
        for chat in chats {
            let Some(e) = inner.get_mut(chat) else {
                continue;
            };
            if !e.stopped {
                e.asleep = None;
                continue;
            }
            let Some(a) = e.asleep.take() else { continue };
            e.stopped = false;
            clear_stop_mark(&e.dir);
            e.spec = a.spec;
            e.reply = a.reply;
            e.touched_ms = a.touched_ms;
            e.missed = a.missed;
            if let Some(h) = a.hold {
                write_hold(&e.dir, &h);
                e.hold = Some(h);
            }
            if e.chosen != a.chosen {
                match a.chosen {
                    Some(m) => write_mode_by(&e.dir, m, a.at_ms, a.off_by_handoff),
                    None => clear_choice(&e.dir),
                }
                e.chosen = a.chosen;
            }
            e.off_by_handoff = a.off_by_handoff;
            woke.push(chat.clone());
        }
        woke
    }

    /// A chat shown with its last reply and agent on hand (after an app
    /// restart, or a tab reopened): when its switch is on and no run is
    /// held, the run starts from that reply — the default needs no reply
    /// first. `step`'s guards decide whether anything is pinged.
    pub fn offer(&self, chat: &str, dir: &Path, spec: &AgentSpec, reply: Reply) -> bool {
        let default = self.default_mode();
        let mut inner = self.inner();
        Self::offer_in(&mut inner, default, chat, dir, spec, reply)
    }

    /// [`Self::offer`] under the lock its caller holds.
    fn offer_in(
        inner: &mut HashMap<String, Entry>,
        default: Mode,
        chat: &str,
        dir: &Path,
        spec: &AgentSpec,
        reply: Reply,
    ) -> bool {
        let e = inner
            .entry(chat.to_string())
            .or_insert_with(|| Entry::load(dir));
        // Item 1093: a chat whose spec was set aside ([`Self::wait_for_spec`])
        // takes one again, its reply's schedule kept.
        let held = e.reply.is_some() && e.spec.is_some();
        if e.mode(default) == Mode::Off || e.stopped || held || e.flying.is_some() {
            return false;
        }
        if e.reply != Some(reply) {
            // Item 1063b: a chat the away server kept warm while the Mac was
            // closed counts from its last ping there (none with the Fly half
            // off, so this is `None` exactly as before).
            // Item 1293: and from the Mac's own last ping and the last
            // aside read, which a relaunch used to forget.
            e.touched_ms = last_hit(dir, reply.sent_ms).0;
            e.missed = false;
            e.aside_ms = aside_read_on_disk(dir, &reply);
        }
        e.spec = Some(spec.clone());
        e.reply = Some(reply);
        true
    }

    /// Item 1093: `job`'s spec would not send the chat's own prefix
    /// ([`crate::cache_miss::gate_fork`]): the ping is not sent, and the
    /// chat waits for a spec of its own — its next reply, or an
    /// [`Self::offer`] of its own agent's — before it is pinged again.
    /// Nothing is spent or recorded. A ping his send already cancelled is
    /// left as that send left it.
    pub fn wait_for_spec(&self, job: &Job) {
        let mut inner = self.inner();
        let Some(e) = inner.get_mut(&job.chat) else {
            return;
        };
        if e.flying.is_none() || job.cancel.is_cancelled() {
            return;
        }
        e.flying = None;
        e.spec = None;
    }

    /// Item 972: at launch, every restored tab's chat is offered from its
    /// last reply, not only the one shown (`keep_warm_status` was the one
    /// caller, so a chat in a background tab was never pinged again after a
    /// restart). Each goes through [`Self::offer`], so the switch (default
    /// on), a run already held and `step`'s guards (1-hour cache, 50k
    /// context, cap, awake Mac) decide exactly as for a shown chat. Returns
    /// the chats that took the offer.
    pub fn offer_restored(
        &self,
        chats: Vec<(String, std::path::PathBuf, AgentSpec, Reply)>,
    ) -> Vec<String> {
        chats
            .into_iter()
            .filter(|(chat, dir, spec, reply)| self.offer(chat, dir, spec, *reply))
            .map(|(chat, ..)| chat)
            .collect()
    }

    /// Item 1344: a pinned aside restored at launch (`key` is its
    /// [`aside_key`], `dir` its folder), as [`Self::offer`] takes a chat —
    /// its switch, a stop or Sleep on disk, a hold and `step`'s guards
    /// decide — and, so a relaunch spends nothing staying open would not
    /// have, a run whose last ping read too little stays stopped as it did.
    ///
    /// 1344 review: the answer must still be the thread's newest as its
    /// folder keeps it, read under the registry's lock — a question sent
    /// since the launch read removes the watch file before its
    /// [`Self::sent`] takes this lock (`ask_aside`), so a stale answer is
    /// never installed beside a live question.
    pub fn offer_aside(&self, key: &str, dir: &Path, spec: &AgentSpec, reply: Reply) -> bool {
        let default = self.default_mode();
        let mut inner = self.inner();
        if aside_watch_reply(dir) != Some(reply) {
            return false;
        }
        if !Self::offer_in(&mut inner, default, key, dir, spec, reply) {
            return false;
        }
        if let Some(e) = inner.get_mut(key) {
            e.missed = last_hit(dir, reply.sent_ms).1;
        }
        true
    }

    /// Whether the chat would take [`Self::offer`]'s facts: on, nothing held.
    pub fn wants_facts(&self, chat: &str, dir: &Path) -> bool {
        let default = self.default_mode();
        match self.inner().get(chat) {
            Some(e) => {
                e.mode(default) != Mode::Off
                    && !e.stopped
                    && (e.reply.is_none() || e.spec.is_none())
                    && e.flying.is_none()
            }
            None => read_choice(dir).unwrap_or(default) != Mode::Off && !stopped_on_disk(dir),
        }
    }

    /// The pings to run now. Each is marked in flight until
    /// [`Self::done`]; `busy` says whether a chat's own turn is running.
    pub fn due(&self, policy: &Policy, now: i64, busy: impl Fn(&str) -> bool) -> Vec<Job> {
        let default = self.default_mode();
        let mut inner = self.inner();
        let mut jobs = Vec::new();
        for (chat, e) in inner.iter_mut() {
            let mode = e.mode(default);
            if mode == Mode::Off || e.flying.is_some() {
                continue;
            }
            let held = e.policy(policy, now);
            let (Some(spec), Some(reply)) = (&e.spec, &e.reply) else {
                continue;
            };
            // Asked only when a ping is otherwise due: the answer takes a lock.
            if step(
                mode,
                Some(&run_reply(reply, e.run_from())),
                e.last_read(),
                e.missed,
                false,
                &held,
                now,
            ) != Step::Ping
                || busy(chat)
            {
                continue;
            }
            let cancel = CancellationToken::new();
            e.flying = Some(cancel.clone());
            jobs.push(Job {
                chat: chat.clone(),
                spec: spec.clone(),
                cancel,
                context: reply.context,
                dir: e.dir.clone(),
                last_ms: e.last_read().unwrap_or(reply.sent_ms).max(reply.sent_ms),
                one_hour: reply.one_hour,
            });
        }
        jobs
    }

    /// A ping ended. Its line is written; a read of at least half the
    /// context moves the cache's hour to `sent_ms`, anything less stops
    /// the pinging. A ping he cancelled by sending leaves no trace.
    pub fn done(&self, job: &Job, sent_ms: i64, result: Result<PingResult, String>) {
        let mut inner = self.inner();
        let Some(e) = inner.get_mut(&job.chat) else {
            return;
        };
        // His send (or a switch-off) took the token away; this ping is
        // about a reply that is no longer the newest.
        let ours = e
            .flying
            .as_ref()
            .is_some_and(|_| !job.cancel.is_cancelled());
        if !ours {
            return;
        }
        e.flying = None;
        let r = match result {
            Ok(r) => r,
            Err(error) => PingResult {
                error: Some(error),
                ..PingResult::default()
            },
        };
        let hit = r.cache_read * 2 >= job.context;
        let line = PingLine {
            sent_ms,
            cache_read: r.cache_read,
            cache_write: r.cache_write,
            input: r.input,
            output: r.output,
            cost_usd: r.cost_usd,
            model: r.model,
            context: job.context,
            hit,
            error: r.error,
            by: None,
        };
        append_ping(&e.dir, &line);
        e.spent.add(&line);
        if hit {
            e.touched_ms = Some(sent_ms);
        } else {
            e.missed = true;
        }
    }

    /// An aside in `chat`, sent at `sent_ms`, read `cache_read` tokens
    /// from cache (item 677): when that refreshed the held reply's cache
    /// ([`aside_refreshes`]), the cache's hour and the next ping count
    /// from it. `true` when the schedule moved. A chat with nothing held
    /// (switched off, or no reply yet) has no schedule to move.
    ///
    /// Item 1196: a run a ping stopped ([`Why::Missed`]) starts again here
    /// — the aside read the chat's own prefix from cache, so it is warm and
    /// the Mac's requests match it (12-05: a ping rebuilt the cache and
    /// keep-warm stayed stopped while his asides kept reading it).
    pub fn aside_read(&self, chat: &str, sent_ms: i64, cache_read: u64) -> bool {
        let mut inner = self.inner();
        let Some(e) = inner.get_mut(chat) else {
            return false;
        };
        let Some(reply) = e.reply else {
            return false;
        };
        if !aside_refreshes(&reply, sent_ms, cache_read) || e.aside_ms.is_some_and(|a| a >= sent_ms)
        {
            return false;
        }
        e.aside_ms = Some(sent_ms);
        e.missed = false;
        true
    }

    /// Item 728: chat `chat` was handed off — a next chat continues it.
    /// The first time only, its keep-warm switches off (a ping scheduled
    /// or in flight is cancelled, a hold goes with it) and the off is
    /// marked as the hand-off's; a mark on disk makes every later call a
    /// no-op, so his switch back on stays on. A chat already off is left
    /// as it is (the mark is still written). `true` when the switch
    /// changed.
    pub fn handed_off(&self, chat: &str, dir: &Path, now: i64) -> bool {
        if handed_off_once(dir) {
            return false;
        }
        write_handoff_mark(dir, now);
        let default = self.default_mode();
        let mut inner = self.inner();
        let e = inner
            .entry(chat.to_string())
            .or_insert_with(|| Entry::load(dir));
        e.dir = dir.to_path_buf();
        if e.mode(default) == Mode::Off {
            return false;
        }
        if let Some(c) = e.flying.take() {
            c.cancel();
        }
        if e.hold.take().is_some() {
            clear_hold(dir);
        }
        e.chosen = Some(Mode::Off);
        e.missed = false;
        e.off_by_handoff = true;
        write_mode_by(dir, Mode::Off, now, true);
        true
    }

    /// The chat's status. A chat this run has not seen is read from `dir`.
    pub fn status(&self, chat: &str, dir: Option<&Path>, policy: &Policy, now: i64) -> Status {
        let default = self.default_mode();
        let mut inner = self.inner();
        if !inner.contains_key(chat)
            && let Some(d) = dir
            && (d.join(MODE_FILE).exists()
                || d.join(PINGS_FILE).exists()
                || d.join(HOLD_FILE).exists()
                || d.join(STOP_FILE).exists())
        {
            inner.insert(chat.to_string(), Entry::load(d));
        }
        let mut blank = Entry::blank();
        let e = inner.get_mut(chat).unwrap_or(&mut blank);
        let held = e.policy(policy, now);
        let e = &*e;
        let mode = e.mode(default);
        let flying = e.flying.is_some();
        let read = e.last_read();
        // Item 1270: the cap and the sleep rule count from an aside that
        // restarted the run.
        let run = e.run_reply();
        let s = step(mode, run.as_ref(), read, e.missed, false, &held, now);
        let scheduled = flying || matches!(s, Step::Ping | Step::Wait(_));
        let held = held.for_mode(mode);
        Status {
            chat: chat.to_string(),
            mode,
            chosen: e.chosen.is_some(),
            default_on: default == Mode::On,
            scheduled,
            warm_until_ms: run.as_ref().map(|r| warm_until(r, read, scheduled, &held)),
            touched_ms: read,
            next_ping_ms: match s {
                Step::Wait(at) => Some(at),
                Step::Ping => Some(now),
                Step::Idle(_) => None,
            },
            why: match s {
                Step::Idle(Why::Off) if !flying && e.off_by_handoff => Some(Why::HandedOff),
                Step::Idle(Why::NoReply) if !flying && e.stopped => Some(Why::Stopped),
                Step::Idle(w) if !flying => Some(w),
                _ => None,
            },
            spent: e.spent,
            spent_fly: e.spent_fly,
            policy: *policy,
            cap_ms: held.cap_ms,
            hold_hours: e.hold.map(|h| h.hours),
            hold_until_ms: e.hold.map(|h| h.until_ms),
            sleep_cut: mode != Mode::Off
                && run.as_ref().is_some_and(|r| cut_by_sleep(r, read, &held)),
            sleep: held.sleep,
        }
    }

    /// Item 1063b: what the away server needs to keep `chat` warm in the
    /// Mac's place — its folder, agent, reply, switch, hold and last read —
    /// when the chat has a run here (on, a reply held, not missed, not
    /// stopped). `None` otherwise: nothing is sent.
    pub fn kit_facts(&self, chat: &str) -> Option<KitFacts> {
        let default = self.default_mode();
        let inner = self.inner();
        let e = inner.get(chat)?;
        let mode = e.mode(default);
        if mode == Mode::Off || e.missed || e.stopped {
            return None;
        }
        Some(KitFacts {
            dir: e.dir.clone(),
            spec: e.spec.clone()?,
            reply: e.reply?,
            mode,
            hold: e.hold,
            touched_ms: e.last_read(),
            run_from_ms: e.run_from(),
        })
    }

    /// Item 1063 (2026-12-08): the facts for the away server to **compact**
    /// `chat` while the Mac is closed, when it will not keep it warm: the
    /// run's own facts while it has one ([`Self::kit_facts`]); for a chat
    /// whose run missed or he stopped, the same facts with mode
    /// [`Mode::Off`] (the server never pings it, and compacts it 5 minutes
    /// before the reply's hour ends, as the Mac's rule would). `None` for a
    /// chat switched off (keep-warm never tracked it) or with no reply.
    pub fn compact_facts(&self, chat: &str) -> Option<KitFacts> {
        if let Some(f) = self.kit_facts(chat) {
            return Some(f);
        }
        let default = self.default_mode();
        let inner = self.inner();
        let e = inner.get(chat)?;
        if e.mode(default) == Mode::Off {
            return None;
        }
        Some(KitFacts {
            dir: e.dir.clone(),
            spec: e.spec.clone()?,
            reply: e.reply?,
            mode: Mode::Off,
            hold: None,
            touched_ms: e.last_read(),
            run_from_ms: e.run_from(),
        })
    }

    /// Item 1063b: the away server's pings of `chat`, pulled when the Mac
    /// came back. Each line not already in the chat's file is written
    /// there marked as Fly's and counted in what keeping it warm spent;
    /// for the reply this run still holds (`reply_sent_ms`), a hit moves
    /// the cache's hour — so the next ping and the cache bar are right
    /// instead of [`Why::Cold`] — and a miss stops the pinging, as a Mac
    /// ping's would. Returns how many lines were new.
    pub fn fly_pinged(
        &self,
        chat: &str,
        dir: &Path,
        reply_sent_ms: i64,
        lines: &[PingLine],
    ) -> usize {
        let have: Vec<i64> = read_pings(dir)
            .iter()
            .filter(|l| l.by_fly())
            .map(|l| l.sent_ms)
            .collect();
        let mut inner = self.inner();
        let mut new = 0;
        for l in lines.iter().filter(|l| !have.contains(&l.sent_ms)) {
            let mut line = l.clone();
            line.by = Some(crate::fly_warm::BY_FLY.to_string());
            append_ping(dir, &line);
            new += 1;
            let Some(e) = inner.get_mut(chat) else {
                continue;
            };
            e.spent.add(&line);
            e.spent_fly.add(&line);
            if e.reply.is_some_and(|r| r.sent_ms == reply_sent_ms) {
                if line.hit {
                    e.touched_ms = Some(e.touched_ms.map_or(line.sent_ms, |t| t.max(line.sent_ms)));
                } else {
                    e.missed = true;
                }
            }
        }
        new
    }

    /// Every chat the registry holds, sorted.
    pub fn known(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.inner().keys().cloned().collect();
        ids.sort();
        ids
    }

    /// The chats whose switch is on, sorted.
    /// Item 1270: the keep-warm folder this run holds for `chat`.
    pub fn dir_of(&self, chat: &str) -> Option<PathBuf> {
        self.inner()
            .get(chat)
            .map(|e| e.dir.clone())
            .filter(|d| !d.as_os_str().is_empty())
    }

    pub fn on(&self) -> Vec<String> {
        let default = self.default_mode();
        let mut ids: Vec<String> = self
            .inner()
            .iter()
            .filter(|(_, e)| e.mode(default) != Mode::Off)
            .map(|(id, _)| id.clone())
            .collect();
        ids.sort();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;
    const HOUR: i64 = 3_600_000;

    fn reply(context: u64) -> Reply {
        Reply {
            sent_ms: 0,
            context,
            one_hour: true,
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nightloom-kw-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn spec() -> AgentSpec {
        let mut s = AgentSpec::new(PathBuf::from("/tmp"));
        s.resume = Some("sess-1".into());
        s
    }

    /// Item 1265 follow-up: a pinned aside's run is its own — keyed apart
    /// from its chat, kept in its own folder, pinged on the thread's own
    /// session at 55 minutes after its answer, cancelled by a send in the
    /// aside, untouched by the chat's own send, and ended when its session
    /// goes to the trash.
    #[test]
    fn a_pinned_aside_keeps_its_own_session_warm() {
        let key = aside_key("chat-1", "t/1 x");
        assert_eq!(key, "chat-1__t1x");
        assert_eq!(aside_of(&key), Some(("chat-1", "t1x")));
        assert_eq!(aside_of("chat-1"), None);
        let chat_dir = scratch("aside-chat");
        let dir = chat_dir.join("asides").join("t1x");
        std::fs::create_dir_all(&dir).unwrap();
        let reg = Registry::default();
        let mut follow = spec();
        follow.resume = Some("aside-sess".into());
        let usage = nightloom_core::Usage {
            input_tokens: 90_000,
            output_tokens: 500,
            cache_read_tokens: Some(80_000),
            cache_write_tokens: Some(9_000),
            cache_write_1h_tokens: Some(9_000),
            ..Default::default()
        };
        let r = aside_reply(10 * MIN, &usage).unwrap();
        assert_eq!(r.context, 90_500);
        assert!(r.one_hour);
        // The chat has a run of its own on its session.
        reg.replied("chat-1", &chat_dir, &spec(), Some(reply(120_000)));
        reg.replied(&key, &dir, &follow, Some(r));
        assert!(
            dir.join(OWN_PROMPT_FILE).exists() || !chat_dir.join("asides").as_os_str().is_empty()
        );
        let p = Policy::default();
        let jobs = reg.due(&p, 65 * MIN, |_| false);
        let aside_job = jobs
            .iter()
            .find(|j| j.chat == key)
            .expect("the aside's ping is due");
        assert_eq!(aside_job.spec.resume.as_deref(), Some("aside-sess"));
        assert_eq!(aside_job.dir, dir);
        assert_eq!(aside_job.context, 90_500);
        // The chat's own send leaves the aside's run alone…
        for j in &jobs {
            reg.done(
                j,
                65 * MIN,
                Ok(PingResult {
                    cache_read: j.context,
                    ..PingResult::default()
                }),
            );
        }
        reg.sent("chat-1", Some(&chat_dir), 70 * MIN);
        assert!(reg.status(&key, Some(&dir), &p, 70 * MIN).scheduled);
        // …a send in the aside stops it until its answer.
        reg.sent(&key, Some(&dir), 71 * MIN);
        assert!(!reg.status(&key, Some(&dir), &p, 71 * MIN).scheduled);
        reg.replied(&key, &dir, &follow, aside_reply(72 * MIN, &usage));
        assert!(reg.status(&key, Some(&dir), &p, 73 * MIN).scheduled);
        // The thread deleted: its session went to the trash, its run ends.
        assert_eq!(reg.stop_session("aside-sess", 80 * MIN), vec![key.clone()]);
        assert!(!reg.known().contains(&key));
        assert!(reg.known().contains(&"chat-1".to_string()));
        let _ = std::fs::remove_dir_all(&chat_dir);
    }

    /// Item 1265 follow-up (review): deleting, moving or closing a chat ends
    /// its asides' runs; closing one aside ends only that one's; another
    /// chat's asides and the chat itself (for a thread close) are left.
    #[test]
    fn a_chat_or_thread_closed_stops_its_aside_runs() {
        let root = scratch("aside-stop");
        let reg = Registry::default();
        let mut follow = spec();
        follow.resume = Some("aside-sess".into());
        let r = Some(reply(120_000));
        let a1 = aside_key("chat-1", "t1");
        let a2 = aside_key("chat-1", "t2");
        let b1 = aside_key("chat-10", "t3");
        for k in ["chat-1", a1.as_str(), a2.as_str(), "chat-10", b1.as_str()] {
            reg.replied(k, &root.join(k), &follow, r);
        }
        assert_eq!(reg.stop_thread("t2", 1), vec![a2.clone()]);
        assert!(reg.known().contains(&"chat-1".to_string()));
        assert!(reg.known().contains(&a1));
        let mut gone = reg.stop_asides_of("chat-1", 2);
        gone.sort();
        assert_eq!(gone, vec![a1.clone()]);
        // "chat-10" shares a prefix with "chat-1" but is its own chat.
        assert!(reg.known().contains(&b1));
        assert!(reg.known().contains(&"chat-10".to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The aside's first words for Settings' list, kept once.
    #[test]
    fn an_asides_first_words_are_kept_once() {
        let dir = scratch("aside-title");
        assert_eq!(
            aside_title_words("  why is\nthe   cache cold? "),
            "why is the cache cold?"
        );
        let long = aside_title_words(
            "what does the keep warm ping actually read when the thread was rewound twice",
        );
        assert!(long.ends_with('…') && long.chars().count() <= 49, "{long}");
        save_aside_title(&dir, "first question here");
        save_aside_title(&dir, "a later question");
        assert_eq!(
            read_aside_title(&dir).as_deref(),
            Some("first question here")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A round that neither read nor wrote the cache leaves nothing to keep.
    #[test]
    fn an_aside_round_without_cache_is_no_reply() {
        let u = nightloom_core::Usage {
            input_tokens: 10,
            output_tokens: 1,
            ..Default::default()
        };
        assert_eq!(aside_reply(0, &u), None);
    }

    /// The whole run at the shipped numbers: a ping at 55 min and every
    /// 55 after, six in all, none past six hours; then the cache runs out
    /// its hour and nothing more is sent.
    #[test]
    fn pings_run_every_55_minutes_and_stop_at_the_cap() {
        let p = Policy::default();
        let r = reply(120_000);
        let mut touched = None;
        let mut now = 0;
        let mut pings = Vec::new();
        loop {
            match step(Mode::On, Some(&r), touched, false, false, &p, now) {
                Step::Wait(at) => now = at,
                Step::Ping => {
                    pings.push(now / MIN);
                    touched = Some(now);
                }
                Step::Idle(why) => {
                    assert_eq!(why, Why::Cap);
                    break;
                }
            }
        }
        assert_eq!(pings, vec![55, 110, 165, 220, 275, 330]);
        // Warm until the last ping plus the hour: 6 h 30 min after the reply.
        assert_eq!(warm_until(&r, None, true, &p), 390 * MIN);
        assert_eq!(warm_until(&r, touched, false, &p), 390 * MIN);
        // The cap is the one number: at four hours, four pings.
        let four = Policy {
            cap_ms: 4 * HOUR,
            ..p
        };
        assert_eq!(warm_until(&r, None, true, &four), (220 + 60) * MIN);
        // A cap under the interval pings never.
        let none = Policy {
            cap_ms: 30 * MIN,
            ..p
        };
        assert_eq!(
            step(Mode::On, Some(&r), None, false, false, &none, 0),
            Step::Idle(Why::Cap)
        );
    }

    #[test]
    fn nothing_is_pinged_off_small_short_lived_missed_or_without_a_reply() {
        let p = Policy::default();
        let at = 56 * MIN;
        let idle = |mode, r: Option<&Reply>, missed| step(mode, r, None, missed, false, &p, at);
        assert_eq!(
            idle(Mode::Off, Some(&reply(200_000)), false),
            Step::Idle(Why::Off)
        );
        assert_eq!(idle(Mode::On, None, false), Step::Idle(Why::NoReply));
        // The 50k floor: 49,999 no, 50,000 yes.
        assert_eq!(
            idle(Mode::On, Some(&reply(49_999)), false),
            Step::Idle(Why::Small)
        );
        assert_eq!(idle(Mode::On, Some(&reply(50_000)), false), Step::Ping);
        assert_eq!(idle(Mode::Once, Some(&reply(50_000)), false), Step::Ping);
        let five = Reply {
            one_hour: false,
            ..reply(200_000)
        };
        assert_eq!(
            idle(Mode::On, Some(&five), false),
            Step::Idle(Why::NotOneHour)
        );
        assert_eq!(
            idle(Mode::On, Some(&reply(200_000)), true),
            Step::Idle(Why::Missed)
        );
    }

    #[test]
    fn a_ping_waits_for_the_chats_turn_and_is_not_sent_into_a_cold_cache() {
        let p = Policy::default();
        let r = reply(100_000);
        let s = |busy, now| step(Mode::On, Some(&r), None, false, busy, &p, now);
        assert_eq!(s(false, 54 * MIN), Step::Wait(55 * MIN));
        assert_eq!(s(true, 56 * MIN), Step::Idle(Why::Busy));
        assert_eq!(s(false, 59 * MIN), Step::Ping);
        // The Mac slept through the hour: no ping, the rebuild is his to
        // pay only if he comes back.
        assert_eq!(s(false, 60 * MIN), Step::Idle(Why::Cold));
        assert_eq!(s(true, 3 * HOUR), Step::Idle(Why::Cold));
    }

    #[test]
    fn the_policy_file_and_the_test_interval_override_the_defaults() {
        assert_eq!(Policy::from_parts(None, None), Policy::default());
        let p = Policy::from_parts(Some(r#"{"cap_hours": 4}"#), None);
        assert_eq!(
            (p.cap_ms, p.every_ms, p.min_context),
            (4 * HOUR, PING_EVERY_MS, MIN_CONTEXT)
        );
        let p = Policy::from_parts(Some(r#"{"every_min": 50, "min_context": 80000}"#), None);
        assert_eq!((p.every_ms, p.min_context), (50 * MIN, 80_000));
        // Never at or past the cache's hour; a broken file is the defaults.
        assert_eq!(
            Policy::from_parts(Some(r#"{"every_min": 90}"#), None).every_ms,
            58 * MIN
        );
        assert_eq!(
            Policy::from_parts(Some("not json"), None),
            Policy::default()
        );
        assert_eq!(Policy::from_parts(None, Some("20")).every_ms, 20_000);
    }

    /// The registry end to end, no process: on, a reply, a ping due and
    /// handed out once, its result moving the hour, his send ending it.
    #[test]
    fn the_registry_hands_out_a_ping_once_and_his_send_ends_the_run() {
        let dir = scratch("reg");
        let reg = Registry::default();
        let p = Policy::default();
        reg.set_mode("c", &dir, Mode::On, Some((spec(), reply(100_000))), 0);
        assert_eq!(read_mode(&dir), Mode::On);
        assert!(reg.due(&p, 10 * MIN, |_| false).is_empty(), "not yet");
        assert!(reg.due(&p, 55 * MIN, |_| true).is_empty(), "its turn runs");
        let jobs = reg.due(&p, 55 * MIN, |_| false);
        assert_eq!(jobs.len(), 1);
        assert!(reg.due(&p, 55 * MIN, |_| false).is_empty(), "one in flight");
        let st = reg.status("c", None, &p, 55 * MIN);
        assert!(st.scheduled && st.why.is_none());
        reg.done(
            &jobs[0],
            55 * MIN,
            Ok(PingResult {
                cache_read: 99_800,
                cache_write: 300,
                output: 4,
                cost_usd: Some(0.02),
                ..PingResult::default()
            }),
        );
        let st = reg.status("c", None, &p, 56 * MIN);
        assert_eq!(st.touched_ms, Some(55 * MIN));
        assert_eq!(st.next_ping_ms, Some(110 * MIN));
        assert_eq!(st.warm_until_ms, Some(390 * MIN));
        assert_eq!((st.spent.pings, st.spent.cache_read), (1, 99_800));
        let lines = read_pings(&dir);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].hit);
        // He sends: nothing is due until the next reply; On stays on.
        assert!(!reg.sent("c", Some(&dir), 111 * MIN));
        assert!(reg.due(&p, 112 * MIN, |_| false).is_empty());
        assert_eq!(reg.status("c", None, &p, 112 * MIN).why, Some(Why::NoReply));
        let next = Reply {
            sent_ms: 113 * MIN,
            ..reply(101_000)
        };
        reg.replied("c", &dir, &spec(), Some(next));
        assert_eq!(
            reg.status("c", None, &p, 114 * MIN).next_ping_ms,
            Some((113 + 55) * MIN)
        );
        // The spent figures outlive the process: a fresh registry reads them.
        let again = Registry::default();
        let st = again.status("c", Some(&dir), &p, 0);
        assert_eq!((st.mode, st.spent.pings), (Mode::On, 1));
        assert_eq!(st.why, Some(Why::NoReply), "no facts after a restart");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn until_im_back_ends_at_his_send_and_a_send_cancels_a_ping_in_flight() {
        let dir = scratch("once");
        let reg = Registry::default();
        let p = Policy::default();
        reg.set_mode("c", &dir, Mode::Once, Some((spec(), reply(100_000))), 0);
        let jobs = reg.due(&p, 55 * MIN, |_| false);
        assert_eq!(jobs.len(), 1);
        assert!(reg.sent("c", Some(&dir), 56 * MIN), "the switch went off");
        assert!(jobs[0].cancel.is_cancelled());
        assert_eq!(read_mode(&dir), Mode::Off);
        // The cancelled ping's late result is dropped: no line, no hour moved.
        reg.done(&jobs[0], 55 * MIN, Ok(PingResult::default()));
        assert!(read_pings(&dir).is_empty());
        // And the next reply does not start it again.
        reg.replied("c", &dir, &spec(), Some(reply(100_000)));
        assert!(reg.due(&p, 55 * MIN, |_| false).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_ping_that_read_too_little_stops_the_pinging_and_a_close_ends_the_run() {
        let dir = scratch("miss");
        let reg = Registry::default();
        let p = Policy::default();
        reg.set_mode("c", &dir, Mode::On, Some((spec(), reply(100_000))), 0);
        let jobs = reg.due(&p, 55 * MIN, |_| false);
        reg.done(
            &jobs[0],
            55 * MIN,
            Ok(PingResult {
                cache_read: 11_000,
                cache_write: 89_000,
                ..PingResult::default()
            }),
        );
        assert_eq!(reg.status("c", None, &p, 56 * MIN).why, Some(Why::Missed));
        assert!(reg.due(&p, 3 * HOUR, |_| false).is_empty());
        assert!(!read_pings(&dir)[0].hit);
        // A failed process is a miss too, with its reason on the line.
        reg.set_mode("c", &dir, Mode::On, None, 0);
        let jobs = reg.due(&p, 55 * MIN, |_| false);
        reg.done(&jobs[0], 55 * MIN, Err("claude not found".into()));
        assert_eq!(
            read_pings(&dir)[1].error.as_deref(),
            Some("claude not found")
        );
        // His tab closed: the run ends and the chat leaves the registry,
        // but his switch stays on disk as he set it (item 608).
        reg.set_mode("c", &dir, Mode::On, None, 0);
        assert_eq!(reg.on(), vec!["c".to_string()]);
        assert!(reg.stop("c", 0));
        assert_eq!(read_mode(&dir), Mode::On);
        assert!(reg.on().is_empty());
        assert!(!reg.stop("c", 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 608: a chat he never set follows the default — on unless he
    /// switched the default off — with every guard of `step` intact.
    #[test]
    fn every_chat_is_kept_warm_by_default_and_his_own_choice_wins() {
        let dir = scratch("default");
        let reg = Registry::default();
        let p = Policy::default();
        assert!(reg.default_on(), "the shipped default is on");
        // A chat never touched: on, no file written for it.
        let st = reg.status("c", Some(&dir), &p, 0);
        assert_eq!((st.mode, st.chosen, st.default_on), (Mode::On, false, true));
        assert_eq!(st.why, Some(Why::NoReply));
        // Its reply starts the schedule without a click.
        reg.replied("c", &dir, &spec(), Some(reply(100_000)));
        assert_eq!(reg.on(), vec!["c".to_string()]);
        assert_eq!(reg.due(&p, 55 * MIN, |_| false).len(), 1);
        assert_eq!(read_choice(&dir), None, "the default writes nothing");
        // The guards still hold: a small context, a 5-minute cache.
        reg.replied("small", &dir, &spec(), Some(reply(49_999)));
        assert!(reg.due(&p, 55 * MIN, |_| false).is_empty());
        let short = Reply {
            one_hour: false,
            ..reply(200_000)
        };
        reg.replied("short", &dir, &spec(), Some(short));
        assert!(reg.due(&p, 55 * MIN, |_| false).is_empty());
        let _ = std::fs::remove_dir_all(&dir);

        // His off for one chat is kept, and outlives the process.
        let dir = scratch("default-off");
        let reg = Registry::default();
        reg.set_mode("c", &dir, Mode::Off, None, 0);
        assert_eq!(read_choice(&dir), Some(Mode::Off));
        reg.replied("c", &dir, &spec(), Some(reply(100_000)));
        assert!(reg.due(&p, 55 * MIN, |_| false).is_empty());
        let again = Registry::default();
        let st = again.status("c", Some(&dir), &p, 0);
        assert_eq!((st.mode, st.chosen), (Mode::Off, true));
        again.replied("c", &dir, &spec(), Some(reply(100_000)));
        assert!(again.due(&p, 55 * MIN, |_| false).is_empty());
        // A close does not turn a default chat off for good.
        let d2 = scratch("default-close");
        again.replied("d", &d2, &spec(), Some(reply(100_000)));
        assert!(again.stop("d", 0));
        assert_eq!(read_choice(&d2), None);
        assert_eq!(again.status("d", Some(&d2), &p, 0).mode, Mode::On);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&d2);
    }

    /// Item 728: a hand-off switches the chat's keep-warm off once and
    /// says so; his switch back on stays on through a second hand-off
    /// signal and a restart; a chat not handed off is untouched.
    #[test]
    fn a_hand_off_switches_keep_warm_off_once_and_his_on_stays() {
        let dir = scratch("handoff");
        let other = scratch("handoff-other");
        let reg = Registry::default();
        let p = Policy::default();
        reg.replied("c", &dir, &spec(), Some(reply(100_000)));
        reg.replied("o", &other, &spec(), Some(reply(100_000)));
        assert!(reg.status("c", Some(&dir), &p, 10 * MIN).scheduled);
        // The hand-off: off, the reason said, the scheduled ping gone.
        assert!(reg.handed_off("c", &dir, 10 * MIN));
        let st = reg.status("c", Some(&dir), &p, 10 * MIN);
        assert_eq!((st.mode, st.chosen, st.scheduled), (Mode::Off, true, false));
        assert_eq!(st.why, Some(Why::HandedOff));
        assert!(handed_off_once(&dir));
        let due = reg.due(&p, 55 * MIN, |_| false);
        assert_eq!(
            due.iter().map(|j| j.chat.as_str()).collect::<Vec<_>>(),
            vec!["o"]
        );
        // The chat not handed off is untouched.
        let so = reg.status("o", Some(&other), &p, 55 * MIN);
        assert_eq!((so.mode, so.chosen), (Mode::On, false));
        assert!(!handed_off_once(&other));
        // The reason outlives a restart; the default (608) does not undo it.
        let again = Registry::default();
        let st = again.status("c", Some(&dir), &p, 0);
        assert_eq!((st.mode, st.why), (Mode::Off, Some(Why::HandedOff)));
        // He switches it back on: on, and a second hand-off signal does nothing.
        again.set_mode("c", &dir, Mode::On, None, 20 * MIN);
        assert!(!again.handed_off("c", &dir, 30 * MIN));
        let st = again.status("c", Some(&dir), &p, 30 * MIN);
        assert_eq!((st.mode, st.why), (Mode::On, Some(Why::NoReply)));
        // Through a restart too.
        let third = Registry::default();
        assert!(!third.handed_off("c", &dir, 40 * MIN));
        assert_eq!(third.status("c", Some(&dir), &p, 40 * MIN).mode, Mode::On);
        // His own off later is his, not the hand-off's.
        third.set_mode("c", &dir, Mode::Off, None, 50 * MIN);
        assert_eq!(
            third.status("c", Some(&dir), &p, 50 * MIN).why,
            Some(Why::Off)
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);

        // A chat already off at its hand-off keeps its off, unchanged.
        let off = scratch("handoff-off");
        let reg = Registry::default();
        reg.set_mode("c", &off, Mode::Off, None, 0);
        assert!(!reg.handed_off("c", &off, MIN));
        assert_eq!(reg.status("c", Some(&off), &p, MIN).why, Some(Why::Off));
        let _ = std::fs::remove_dir_all(&off);
    }

    /// Item 608: the Settings default switched off: chats without a
    /// choice stop (a ping in flight is cancelled); his on stays on.
    #[test]
    fn the_default_off_stops_the_chats_that_follow_it_only() {
        let a = scratch("dflt-a");
        let b = scratch("dflt-b");
        let reg = Registry::default();
        let p = Policy::default();
        reg.replied("a", &a, &spec(), Some(reply(100_000)));
        reg.set_mode("b", &b, Mode::On, Some((spec(), reply(100_000))), 0);
        let jobs = reg.due(&p, 55 * MIN, |_| false);
        assert_eq!(jobs.len(), 2);
        reg.set_default(false);
        let a_job = jobs.iter().find(|j| j.chat == "a").unwrap();
        let b_job = jobs.iter().find(|j| j.chat == "b").unwrap();
        assert!(a_job.cancel.is_cancelled());
        assert!(!b_job.cancel.is_cancelled());
        assert_eq!(reg.on(), vec!["b".to_string()]);
        let st = reg.status("a", None, &p, 56 * MIN);
        assert_eq!(
            (st.mode, st.chosen, st.default_on),
            (Mode::Off, false, false)
        );
        // A new chat follows the off default; "until I'm back" then ends
        // back at the default's off, leaving no choice on disk.
        let c = scratch("dflt-c");
        assert_eq!(reg.status("c", Some(&c), &p, 0).mode, Mode::Off);
        reg.replied("c", &c, &spec(), Some(reply(100_000)));
        assert!(!reg.on().contains(&"c".to_string()));
        reg.set_mode("c", &c, Mode::Once, Some((spec(), reply(100_000))), 0);
        assert!(reg.sent("c", Some(&c), MIN));
        assert_eq!(read_choice(&c), None);
        for d in [a, b, c] {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// Item 608: a chat shown after a restart takes its last reply as the
    /// start, once; a chat already running or off does not.
    #[test]
    fn a_shown_chat_starts_from_its_last_reply_without_waiting() {
        let dir = scratch("offer");
        let reg = Registry::default();
        let p = Policy::default();
        assert!(reg.wants_facts("c", &dir));
        assert!(reg.offer("c", &dir, &spec(), reply(100_000)));
        assert!(!reg.wants_facts("c", &dir));
        assert!(!reg.offer("c", &dir, &spec(), reply(100_000)), "once");
        assert_eq!(reg.due(&p, 55 * MIN, |_| false).len(), 1);
        let off = scratch("offer-off");
        reg.set_mode("o", &off, Mode::Off, None, 0);
        assert!(!reg.wants_facts("o", &off));
        assert!(!reg.offer("o", &off, &spec(), reply(100_000)));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&off);
    }

    /// Item 1240: Sleep stops every keeping chat as Stop does (on disk too,
    /// its hold dropped) and leaves an off or already-stopped one alone;
    /// its Undo puts each run back, hold and all, but not one sent to since.
    #[test]
    fn sleep_stops_every_keeper_and_its_undo_puts_them_back() {
        let (a, b, off) = (scratch("sleep-a"), scratch("sleep-b"), scratch("sleep-off"));
        let reg = Registry::default();
        let p = Policy::default();
        assert!(reg.offer("a", &a, &spec(), reply(100_000)));
        assert!(reg.offer("b", &b, &spec(), reply(100_000)));
        reg.set_hold("b", &b, 12, None, 0);
        reg.set_mode("off", &off, Mode::Off, None, 0);
        let now = 10 * MIN;
        assert_eq!(reg.sleep(&p, now), vec!["a".to_string(), "b".to_string()]);
        for (c, d) in [("a", &a), ("b", &b)] {
            assert_eq!(reg.status(c, Some(d), &p, now).why, Some(Why::Stopped));
            assert!(d.join(STOP_FILE).exists());
        }
        assert!(!b.join(HOLD_FILE).exists(), "the hold ends with the run");
        assert!(
            reg.due(&p, 2 * HOUR, |_| false).is_empty(),
            "nothing pinged"
        );
        assert!(
            reg.sleep(&p, now).is_empty(),
            "a second Sleep finds nothing"
        );
        // He sent in a since: its Undo leaves it as the send left it.
        reg.sent("a", Some(&a), 11 * MIN);
        assert_eq!(
            reg.wake(&["a".into(), "b".into(), "off".into()]),
            vec!["b".to_string()]
        );
        assert!(!b.join(STOP_FILE).exists());
        assert!(b.join(HOLD_FILE).exists(), "the hold is back");
        let s = reg.status("b", Some(&b), &p, now);
        assert_ne!(s.why, Some(Why::Stopped));
        assert_eq!(s.hold_hours, Some(12));
        assert_eq!(reg.due(&p, 55 * MIN, |_| false).len(), 1, "b pings again");
        assert!(reg.wake(&["b".into()]).is_empty(), "once");
        for d in [a, b, off] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// merge10 review: Sleep ends "until I'm back" (as any stop does); its
    /// Undo puts the switch back, on disk too, so the chat pings again.
    #[test]
    fn sleep_undo_puts_until_im_back_back() {
        let c = scratch("sleep-once");
        let reg = Registry::default();
        let p = Policy::default();
        reg.set_mode("c", &c, Mode::Once, Some((spec(), reply(100_000))), 0);
        let now = 10 * MIN;
        assert_eq!(reg.sleep(&p, now), vec!["c".to_string()]);
        assert_eq!(read_choice(&c), Some(Mode::Off), "the stop ended it");
        assert_eq!(reg.wake(&["c".into()]), vec!["c".to_string()]);
        assert_eq!(read_choice(&c), Some(Mode::Once), "back on disk");
        let s = reg.status("c", Some(&c), &p, now);
        assert_eq!(s.mode, Mode::Once);
        assert_ne!(s.why, Some(Why::Stopped));
        assert_eq!(reg.due(&p, 55 * MIN, |_| false).len(), 1, "it pings again");
        // A send after a Sleep makes its Undo moot, even after a later stop.
        assert_eq!(reg.sleep(&p, now), vec!["c".to_string()]);
        reg.sent("c", Some(&c), 11 * MIN);
        reg.stop_until_next("c", 12 * MIN);
        assert!(
            reg.wake(&["c".into()]).is_empty(),
            "the old Undo does nothing"
        );
        let _ = std::fs::remove_dir_all(c);
    }

    /// A chat in `folder` whose last reply was sent at `sent_ms` (1-hour
    /// cache). Its id.
    fn timed_chat(folder: &Path, sent_ms: i64) -> String {
        use nightloom_core::{ChatKind, ChatMode, ContentBlock, Usage};
        let mut s = Session::start(folder, ChatMode::Normal, ChatKind::Build).unwrap();
        s.record_user("hi");
        s.record_assistant_timed(
            "m",
            vec![ContentBlock::Text { text: "ok".into() }],
            Some("end_turn".into()),
            Usage {
                cache_read_tokens: Some(10),
                ..Usage::default()
            },
            None,
            chrono::DateTime::from_timestamp_millis(sent_ms).unwrap(),
            Some(CacheTtl::OneHour),
        );
        s.id.clone()
    }

    /// Item 1240 (night2): Sleep with no app holds only the chats that are
    /// warm now (a reply, or a hitting ping, inside the cache's hour) and
    /// whose switch is on; a cold one, an off one and a non-log file are
    /// left, and a held one is not counted twice.
    #[test]
    fn sleep_on_disk_holds_only_warm_on_chats_stopped_for_the_next_launch() {
        let folder = scratch("sleep-disk");
        let folders = vec![folder.clone()];
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        let warm = timed_chat(&folder, now - 20 * MIN);
        let cold = timed_chat(&folder, now - 3 * HOUR);
        let off = timed_chat(&folder, now - 5 * MIN);
        let pinged = timed_chat(&folder, now - 3 * HOUR);
        std::fs::write(folder.join("notes.txt"), "x").unwrap();
        Registry::default().set_mode(&off, &folder.join("ask").join(&off), Mode::Off, None, 0);
        // A ping that hit 10 minutes ago keeps an old reply's chat warm.
        append_ping(
            &folder.join("ask").join(&pinged),
            &PingLine {
                sent_ms: now - 10 * MIN,
                cache_read: 10,
                cache_write: 0,
                input: 1,
                output: 1,
                cost_usd: None,
                model: None,
                context: 10,
                hit: true,
                error: None,
                by: None,
            },
        );
        let mut want = vec![warm.clone(), pinged.clone()];
        want.sort();
        assert_eq!(sleep_on_disk(&folders, true, now), want);
        let dir = folder.join("ask").join(&warm);
        assert!(dir.join(STOP_FILE).exists());
        assert!(!folder.join("ask").join(&cold).join(STOP_FILE).exists());
        let fresh = Registry::default();
        assert!(!fresh.wants_facts(&warm, &dir));
        assert!(
            sleep_on_disk(&folders, true, now).is_empty(),
            "already stopped"
        );
        // A day and more later the logs are too old to be warm.
        assert!(sleep_on_disk(&folders, true, now + 26 * HOUR).is_empty());
        // His default off: a chat he never switched is not kept warm.
        let _plain = timed_chat(&folder, now - MIN);
        assert!(sleep_on_disk(&folders, false, now).is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Item 913 (blocker 2282): Stop from Settings' list holds until the
    /// chat's next send or reply — showing the chat (an offer), a tab
    /// close and reopen, or a restart (a new registry reading the folder)
    /// does not start the pings again; a reply does, and so does a send.
    #[test]
    fn a_stop_from_the_list_holds_until_the_next_send_or_reply() {
        let dir = scratch("stop-913");
        let reg = Registry::default();
        let p = Policy::default();
        assert!(reg.offer("c", &dir, &spec(), reply(100_000)));
        assert_eq!(reg.due(&p, 55 * MIN, |_| false).len(), 1, "a ping flies");
        assert!(reg.stop_until_next("c", 56 * MIN), "it was on");
        assert!(dir.join(STOP_FILE).exists());
        let s = reg.status("c", Some(&dir), &p, 56 * MIN);
        assert!(!s.scheduled);
        assert_eq!(s.why, Some(Why::Stopped));
        assert_eq!(s.mode, Mode::On, "the switch stays as he set it");
        // He opens the chat: no offer is taken, nothing is due.
        assert!(!reg.wants_facts("c", &dir));
        assert!(!reg.offer("c", &dir, &spec(), reply(100_000)));
        assert!(reg.due(&p, 2 * HOUR, |_| false).is_empty());
        // The tab closed and reopened, or the app restarted: still stopped.
        reg.stop("c", 57 * MIN);
        assert!(!reg.wants_facts("c", &dir));
        assert!(!reg.offer("c", &dir, &spec(), reply(100_000)));
        let fresh = Registry::default();
        assert!(!fresh.wants_facts("c", &dir));
        assert!(
            fresh
                .offer_restored(vec![("c".into(), dir.clone(), spec(), reply(100_000))])
                .is_empty()
        );
        // The chat's next reply ends the stop: the schedule runs from it.
        let r = Reply {
            sent_ms: 3 * HOUR,
            ..reply(100_000)
        };
        fresh.replied("c", &dir, &spec(), Some(r));
        assert!(!dir.join(STOP_FILE).exists());
        assert_eq!(fresh.due(&p, 3 * HOUR + 55 * MIN, |_| false).len(), 1);
        // A send ends it too, before any reply (the switch reads on again).
        assert!(fresh.stop_until_next("c", 4 * HOUR));
        assert!(!fresh.wants_facts("c", &dir));
        fresh.sent("c", Some(&dir), 4 * HOUR + MIN);
        assert!(!dir.join(STOP_FILE).exists());
        assert!(fresh.wants_facts("c", &dir));
        // His own Extend (a hold) ends it as well.
        assert!(fresh.stop_until_next("c", 5 * HOUR));
        fresh.set_hold("c", &dir, 12, None, 5 * HOUR);
        assert!(fresh.wants_facts("c", &dir));
        // A chat the registry does not hold: nothing to stop.
        assert!(!fresh.stop_until_next("unknown", 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1006: Stop after Extend drops the hold with the run — the
    /// switch's "· 12 h" tail went stale (verify sweep 2, shot 64).
    #[test]
    fn a_stop_from_the_list_drops_the_runs_hold() {
        let dir = scratch("stop-hold-1006");
        let reg = Registry::default();
        let p = Policy::default();
        assert!(reg.offer("c", &dir, &spec(), reply(100_000)));
        reg.set_hold("c", &dir, 12, None, MIN);
        assert_eq!(
            reg.status("c", Some(&dir), &p, 2 * MIN).hold_hours,
            Some(12)
        );
        assert!(reg.stop_until_next("c", 3 * MIN));
        let s = reg.status("c", Some(&dir), &p, 4 * MIN);
        assert_eq!(s.why, Some(Why::Stopped));
        assert_eq!(s.hold_hours, None);
        assert!(!dir.join(HOLD_FILE).exists());
        // A restart reads the folder: still no hold.
        let fresh = Registry::default();
        assert_eq!(fresh.status("c", Some(&dir), &p, 5 * MIN).hold_hours, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1006: a reply at 1:07 AM under "stop at his sleep" (2–9 AM):
    /// the first ping (2:02 AM) falls in his sleep, so none is sent — the
    /// rule as decided — but the reply's own hour runs to 2:07 AM, and the
    /// status says so: warm until then, cut by his sleep, not scheduled.
    #[test]
    fn a_reply_an_hour_before_his_sleep_stays_warm_its_hour_without_a_ping() {
        use chrono::{Local, TimeZone};
        let day = Local::now().date_naive();
        let at = |h: u32, m: u32| {
            Local
                .from_local_datetime(&day.and_hms_opt(h, m, 0).unwrap())
                .single()
                .unwrap()
                .timestamp_millis()
        };
        let sleep = Sleep { start: 2, end: 9 };
        let p = Policy {
            rule: Rule::SleepCut(sleep),
            sleep: Some(sleep),
            ..Policy::default()
        };
        let dir = scratch("sleep-1006");
        let reg = Registry::default();
        let r = Reply {
            sent_ms: at(1, 7),
            ..reply(100_000)
        };
        assert!(reg.offer("c", &dir, &spec(), r));
        let s = reg.status("c", Some(&dir), &p, at(1, 8));
        assert!(!s.scheduled, "2:02 AM is in his sleep: no ping");
        assert_eq!(s.why, Some(Why::Sleep));
        assert!(s.sleep_cut);
        assert_eq!(s.warm_until_ms, Some(at(2, 7)));
        // A reply at 12:30 AM still gets its 1:25 AM ping, then stops.
        let early = Reply {
            sent_ms: at(0, 30),
            ..reply(100_000)
        };
        assert_eq!(
            step(Mode::On, Some(&early), None, false, false, &p, at(0, 31)),
            Step::Wait(at(1, 25))
        );
        assert_eq!(warm_until(&early, None, true, &p), at(2, 25));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 972: three restored tabs, one of them shown — all three are
    /// offered at launch and each is pinged by the same gates; a chat that is
    /// off, or one whose last reply is under 50k or the 5-minute cache, is
    /// taken in but never pinged.
    #[test]
    fn every_restored_tabs_chat_is_offered_at_launch_and_the_gates_decide() {
        let reg = Registry::default();
        let p = Policy::default();
        let dirs: Vec<_> = ["a", "b", "c"]
            .iter()
            .map(|t| scratch(&format!("restored-{t}")))
            .collect();
        let shown = reply(100_000);
        let mut small = reply(10_000);
        small.sent_ms = 0;
        let mut five = reply(100_000);
        five.one_hour = false;
        // The shown chat reaches the registry as before (keep_warm_status).
        assert!(reg.offer("a", &dirs[0], &spec(), shown));
        // Launch: all three restored tabs, the shown one included.
        let took = reg.offer_restored(vec![
            ("a".into(), dirs[0].clone(), spec(), shown),
            ("b".into(), dirs[1].clone(), spec(), small),
            ("c".into(), dirs[2].clone(), spec(), five),
        ]);
        assert_eq!(
            took,
            vec!["b".to_string(), "c".to_string()],
            "a was already held"
        );
        for (c, d) in ["a", "b", "c"].iter().zip(&dirs) {
            assert!(!reg.wants_facts(c, d), "{c} is held");
        }
        let due: Vec<_> = reg
            .due(&p, 55 * MIN, |_| false)
            .into_iter()
            .map(|j| j.chat)
            .collect();
        assert_eq!(
            due,
            vec!["a".to_string()],
            "only the 1-hour, 50k-context chat is pinged"
        );
        // A chat switched off is not taken.
        let off = scratch("restored-off");
        reg.set_mode("o", &off, Mode::Off, None, 0);
        assert!(
            reg.offer_restored(vec![("o".into(), off.clone(), spec(), shown)])
                .is_empty()
        );
        for d in dirs.iter().chain([&off]) {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// Item 1093: a ping whose spec is not the chat's own is set aside —
    /// nothing sent, nothing spent, no ping due — until the chat's own spec
    /// is offered, which picks the same reply's schedule back up.
    #[test]
    fn a_ping_set_aside_waits_for_the_chats_own_spec() {
        let reg = Registry::default();
        let p = Policy::default();
        let dir = scratch("1093-wait");
        let mut rail = spec();
        rail.model = Some("rail".into());
        assert!(reg.offer("a", &dir, &rail, reply(100_000)));
        let jobs = reg.due(&p, 55 * MIN, |_| false);
        assert_eq!(jobs.len(), 1);
        reg.wait_for_spec(&jobs[0]);
        assert!(read_pings(&dir).is_empty(), "nothing recorded or spent");
        assert!(
            reg.due(&p, 56 * MIN, |_| false).is_empty(),
            "no spec, no ping"
        );
        assert!(reg.wants_facts("a", &dir), "it waits for its own spec");
        let own = spec();
        assert!(reg.offer("a", &dir, &own, reply(100_000)));
        let jobs = reg.due(&p, 57 * MIN, |_| false);
        assert_eq!(jobs.len(), 1, "the same reply, still warm, pinged now");
        assert_eq!(jobs[0].spec.model, None, "on the chat's own spec");
        assert!(!reg.wants_facts("a", &dir));
        // A ping his send cancelled is left as the send left it.
        reg.sent("a", Some(&dir), 58 * MIN);
        reg.wait_for_spec(&jobs[0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Pings every 55 min from 55 min up to `until`, each a hit; the
    /// minutes (after the reply) at which one ran.
    fn run_pings(reg: &Registry, p: &Policy, until: i64) -> Vec<i64> {
        let mut at = Vec::new();
        let mut t = 55 * MIN;
        while t <= until {
            for job in reg.due(p, t, |_| false) {
                let hit = PingResult {
                    cache_read: job.context,
                    ..PingResult::default()
                };
                reg.done(&job, t, Ok(hit));
                at.push(t / MIN);
            }
            t += 55 * MIN;
        }
        at
    }

    /// Item 643's proof: a chat held 24 h, idle 8 h, still pings; the
    /// same chat on the default 6 h has stopped.
    #[test]
    fn a_chat_held_24_hours_still_pings_at_8_hours_and_a_6_hour_one_stops() {
        let p = Policy::default();
        let eight = 8 * HOUR;

        let d6 = scratch("hold-6");
        let six = Registry::default();
        six.replied("c", &d6, &spec(), Some(reply(150_000)));
        let pings = run_pings(&six, &p, eight);
        assert_eq!(pings, vec![55, 110, 165, 220, 275, 330], "the 6 h cap");
        let st = six.status("c", Some(&d6), &p, eight);
        assert_eq!(
            (st.why, st.cap_ms, st.hold_hours),
            (Some(Why::Cap), 6 * HOUR, None)
        );

        let d24 = scratch("hold-24");
        let held = Registry::default();
        held.replied("c", &d24, &spec(), Some(reply(150_000)));
        held.set_hold("c", &d24, 24, None, 0);
        let pings = run_pings(&held, &p, eight);
        assert_eq!(pings.len(), 8, "a ping every 55 min through 8 h: {pings:?}");
        assert_eq!(pings.last(), Some(&440));
        let st = held.status("c", Some(&d24), &p, eight);
        assert!(st.scheduled, "still on schedule at 8 h");
        assert_eq!(
            (st.cap_ms, st.hold_hours, st.hold_until_ms),
            (24 * HOUR, Some(24), Some(24 * HOUR))
        );
        // The last ping the 24 h cap allows is at 23 h 50 min (26 × 55 min);
        // the cache stays warm an hour past it.
        assert_eq!(st.warm_until_ms, Some(26 * 55 * MIN + HOUR));
        // 12 h: a ping at 8 h too, none past 12 h.
        let d12 = scratch("hold-12");
        let twelve = Registry::default();
        twelve.replied("c", &d12, &spec(), Some(reply(150_000)));
        twelve.set_hold("c", &d12, 12, None, 0);
        let pings = run_pings(&twelve, &p, 30 * HOUR);
        assert_eq!(pings.len(), 13);
        assert_eq!(pings.last(), Some(&715));
        for d in [d6, d24, d12] {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// The hold is kept with the chat (a restart reads it), moves on with
    /// each reply, runs out after a whole hold with no reply, and goes
    /// with an off or a pick of the default.
    #[test]
    fn a_hold_is_kept_moves_on_with_each_reply_and_runs_out() {
        let p = Policy::default();
        let dir = scratch("hold-keep");
        let reg = Registry::default();
        reg.set_hold("c", &dir, 24, None, 0);
        assert_eq!(
            read_hold(&dir),
            Some(Hold {
                hours: 24,
                until_ms: 24 * HOUR
            })
        );
        // A restart: a new registry reads the hold from the folder.
        let again = Registry::default();
        let st = again.status("c", Some(&dir), &p, HOUR);
        assert_eq!((st.hold_hours, st.cap_ms), (Some(24), 24 * HOUR));
        // A reply at 10 h: the hold now ends 24 h after it.
        let late = Reply {
            sent_ms: 10 * HOUR,
            ..reply(100_000)
        };
        again.replied("c", &dir, &spec(), Some(late));
        assert_eq!(read_hold(&dir).map(|h| h.until_ms), Some(34 * HOUR));
        // Past its end with no reply: gone, on disk too; the default cap.
        let st = again.status("c", Some(&dir), &p, 34 * HOUR);
        assert_eq!((st.hold_hours, st.cap_ms), (None, 6 * HOUR));
        assert_eq!(read_hold(&dir), None);
        // A message after the hold ran out does not bring it back: held
        // 12 h from the 10 h reply (ends at 22 h), next message at 23 h.
        again.set_hold("c", &dir, 12, None, 0);
        assert_eq!(read_hold(&dir).map(|h| h.until_ms), Some(22 * HOUR));
        let after = Reply {
            sent_ms: 23 * HOUR,
            ..reply(100_000)
        };
        again.replied("c", &dir, &spec(), Some(after));
        assert_eq!(read_hold(&dir), None);
        // Picking the default (6) or switching off takes it away.
        again.set_hold("c", &dir, 12, None, 0);
        again.set_hold("c", &dir, 6, None, 0);
        assert_eq!(read_hold(&dir), None);
        again.set_hold("c", &dir, 24, None, 0);
        again.set_mode("c", &dir, Mode::Off, None, 0);
        assert_eq!(read_hold(&dir), None);
        assert_eq!(again.status("c", Some(&dir), &p, 0).hold_hours, None);
        // Hours that are not 12 or 24 on disk read as no hold.
        std::fs::write(dir.join(HOLD_FILE), r#"{"hours":100,"until_ms":0}"#).unwrap();
        assert_eq!(read_hold(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Blocker 1954: a reply within the cache's own hour (no ping since the
    /// last reply) keeps the hold going; a reply after a ping kept the
    /// cache warm uses the hold up, and the chat is back on the default.
    #[test]
    fn a_hold_is_used_once_a_ping_has_kept_the_cache() {
        let p = Policy::default();
        let dir = scratch("hold-used");
        let reg = Registry::default();
        reg.set_hold("c", &dir, 24, None, 0);
        let at = |h: i64| Reply {
            sent_ms: h * HOUR,
            ..reply(100_000)
        };
        // Back within the hour: no ping fired; the hold moves on.
        reg.replied("c", &dir, &spec(), Some(at(0)));
        assert_eq!(read_hold(&dir).map(|h| h.until_ms), Some(24 * HOUR));
        // A ping kept the cache at 1 h; he is back at 3 h: the hold is used.
        reg.inner().get_mut("c").unwrap().touched_ms = Some(HOUR);
        reg.replied("c", &dir, &spec(), Some(at(3)));
        assert_eq!(read_hold(&dir), None);
        let st = reg.status("c", Some(&dir), &p, 3 * HOUR);
        assert_eq!((st.hold_hours, st.cap_ms), (None, 6 * HOUR));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 677: an aside that read at least half the context moves the
    /// cache's hour and the next ping to when it was sent; one that read
    /// less, or was sent before the reply, moves nothing.
    #[test]
    fn an_aside_that_read_the_cache_moves_the_next_ping() {
        let p = Policy::default();
        let dir = scratch("aside-read");
        let reg = Registry::default();
        reg.replied("c", &dir, &spec(), Some(reply(100_000)));
        assert_eq!(
            reg.status("c", Some(&dir), &p, MIN).next_ping_ms,
            Some(55 * MIN)
        );
        // Under half: only the head of the prefix was read.
        assert!(!reg.aside_read("c", 20 * MIN, 49_999));
        assert!(!reg.aside_read("c", 0, 100_000), "not after the reply");
        assert_eq!(
            reg.status("c", Some(&dir), &p, 21 * MIN).next_ping_ms,
            Some(55 * MIN)
        );
        // Half or more (his aside read 53%): the hour runs from the aside.
        assert!(reg.aside_read("c", 20 * MIN, 53_000));
        let st = reg.status("c", Some(&dir), &p, 21 * MIN);
        assert_eq!(st.next_ping_ms, Some(75 * MIN));
        assert_eq!(st.touched_ms, Some(20 * MIN));
        assert!(
            !reg.aside_read("c", 10 * MIN, 100_000),
            "an older aside moves nothing back"
        );
        // A ping later than the aside wins; a new reply leaves the aside behind.
        reg.inner().get_mut("c").unwrap().touched_ms = Some(70 * MIN);
        assert_eq!(
            reg.status("c", Some(&dir), &p, 71 * MIN).next_ping_ms,
            Some(125 * MIN)
        );
        reg.replied(
            "c",
            &dir,
            &spec(),
            Some(Reply {
                sent_ms: 2 * HOUR,
                ..reply(100_000)
            }),
        );
        assert_eq!(reg.status("c", Some(&dir), &p, 2 * HOUR).touched_ms, None);
        // Nothing held (an off chat): nothing to move.
        assert!(!reg.aside_read("nobody", HOUR, 100_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1270: an aside in a chat whose reply is past the cap restarts
    /// a run that counts its cap from the aside — the Mac pings it, the
    /// kit carries the aside for the away server, and the chip's warm-until
    /// runs past the aside's hour. 12-14: chat d2b1b57f, a 6.5-day-old
    /// reply, an aside at 2:25 PM, no ping anywhere, cold at 3:25 PM.
    #[test]
    fn an_aside_on_an_old_reply_restarts_a_run_with_its_own_cap() {
        let p = Policy::default();
        let dir = scratch("aside-old-reply");
        let reg = Registry::default();
        reg.replied("c", &dir, &spec(), Some(reply(100_000)));
        let aside = 7 * 24 * HOUR;
        let before = reg.status("c", Some(&dir), &p, aside - MIN);
        assert!(!before.scheduled, "the old reply's run is long over");
        assert!(reg.aside_read("c", aside, 90_000));
        let st = reg.status("c", Some(&dir), &p, aside + MIN);
        assert!(st.scheduled, "{:?}", st.why);
        assert_eq!(st.next_ping_ms, Some(aside + 55 * MIN));
        assert!(st.warm_until_ms.unwrap() > aside + HOUR);
        let jobs = reg.due(&p, aside + 55 * MIN, |_| false);
        assert_eq!(jobs.len(), 1, "the Mac pings it");
        let facts = reg.kit_facts("c").unwrap();
        assert_eq!(facts.run_from_ms, Some(aside));
        assert_eq!(facts.reply.sent_ms, 0, "the reply's identity is kept");
        // The next reply leaves the aside behind: its own cap again.
        reg.replied(
            "c",
            &dir,
            &spec(),
            Some(Reply {
                sent_ms: aside + 2 * HOUR,
                ..reply(100_000)
            }),
        );
        assert_eq!(reg.kit_facts("c").unwrap().run_from_ms, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_reply_moves_only_a_later_start() {
        let r = reply(100_000);
        assert_eq!(run_reply(&r, None), r);
        assert_eq!(run_reply(&r, Some(r.sent_ms - 1)), r);
        let moved = run_reply(&r, Some(r.sent_ms + HOUR));
        assert_eq!(
            (moved.sent_ms, moved.context),
            (r.sent_ms + HOUR, r.context)
        );
    }

    /// Item 677 with blocker 1954: an aside is him using the chat, not a
    /// ping keeping it — it never uses up a hold.
    #[test]
    fn an_aside_read_does_not_use_up_a_hold() {
        let dir = scratch("aside-hold");
        let reg = Registry::default();
        reg.set_hold("c", &dir, 24, None, 0);
        reg.replied("c", &dir, &spec(), Some(reply(100_000)));
        assert!(reg.aside_read("c", 30 * MIN, 100_000));
        reg.replied(
            "c",
            &dir,
            &spec(),
            Some(Reply {
                sent_ms: 3 * HOUR,
                ..reply(100_000)
            }),
        );
        assert_eq!(read_hold(&dir).map(|h| h.until_ms), Some(27 * HOUR));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A hold on a chat he switched off switches it on (his own on); on
    /// a chat on by default it leaves the choice as it was.
    #[test]
    fn a_hold_on_an_off_chat_switches_it_on() {
        let p = Policy::default();
        let dir = scratch("hold-off");
        let reg = Registry::default();
        reg.set_mode("c", &dir, Mode::Off, None, 0);
        reg.set_hold("c", &dir, 12, Some((spec(), reply(100_000))), 0);
        assert_eq!(read_choice(&dir), Some(Mode::On));
        let st = reg.status("c", Some(&dir), &p, 0);
        assert_eq!(
            (st.mode, st.scheduled, st.hold_hours),
            (Mode::On, true, Some(12))
        );
        let d2 = scratch("hold-dflt");
        reg.set_hold("d", &d2, 24, Some((spec(), reply(100_000))), 0);
        assert_eq!(
            read_choice(&d2),
            None,
            "the default's on stays the default's"
        );
        assert!(reg.status("d", Some(&d2), &p, 0).scheduled);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&d2);
    }

    #[test]
    fn the_settings_default_reads_on_without_a_file() {
        let dir = scratch("dfile");
        assert!(load_default(None));
        assert!(load_default(Some(&dir)));
        save_default(&dir, false).unwrap();
        assert!(!load_default(Some(&dir)));
        save_default(&dir, true).unwrap();
        assert!(load_default(Some(&dir)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 750: a chat whose last turn Claude Code repaired is not
    /// pinged — no process starts (the binary here does not exist, so a
    /// start would be an `Err`) and the line says why — while a chat
    /// without the repair, or whose file is not found, is pinged as before.
    #[tokio::test]
    async fn a_chat_whose_last_turn_was_repaired_is_not_pinged() {
        let dir = scratch("750");
        let file = dir.join("sess-1.jsonl");
        crate::cache_miss::repaired_session_fixture(&file);
        let mut s = spec();
        s.binary = dir.join("no-such-claude").to_string_lossy().into_owned();
        let cancel = CancellationToken::new();
        let r = ping_with_file(&s, Some(file.clone()), &cancel)
            .await
            .expect("skipped, not started");
        assert_eq!(r.error.as_deref(), Some(SKIPPED_REPAIRED));
        assert_eq!((r.cache_read, r.cache_write, r.cost_usd), (0, 0, None));
        // Its line is a miss: the run ends for this reply.
        let reg = Registry::default();
        let p = Policy::default();
        reg.set_mode("c", &dir, Mode::On, Some((s.clone(), reply(119_118))), 0);
        let jobs = reg.due(&p, 55 * MIN, |_| false);
        reg.done(&jobs[0], 55 * MIN, Ok(r));
        assert_eq!(reg.status("c", None, &p, 56 * MIN).why, Some(Why::Missed));
        assert_eq!(read_pings(&dir)[0].error.as_deref(), Some(SKIPPED_REPAIRED));
        // His next prompt ends the repaired turn: the ping would start.
        let plain = dir.join("plain.jsonl");
        std::fs::write(&plain, "").unwrap();
        assert!(ping_with_file(&s, Some(plain), &cancel).await.is_err());
        assert!(ping_with_file(&s, None, &cancel).await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The ping's command line: the chat's own, as a throwaway fork — no
    /// session file, one round — so nothing can list it.
    #[test]
    fn the_ping_is_a_fork_that_keeps_no_session_file() {
        let s = spec();
        let f = s.keep_warm_ping().expect("a session to fork");
        assert!(f.fork_session && f.no_session_persistence);
        assert_eq!(f.max_turns, Some(1));
        assert_eq!(
            (f.model.clone(), f.resume.clone()),
            (s.model.clone(), s.resume.clone())
        );
        let mut fresh = spec();
        fresh.resume = None;
        assert!(fresh.keep_warm_ping().is_none(), "nothing to fork");
    }

    /// A ping line as the away server writes it (item 1063).
    fn fly_line(sent_ms: i64, cache_read: u64) -> PingLine {
        PingLine {
            sent_ms,
            cache_read,
            cache_write: 300,
            input: 3,
            output: 2,
            cost_usd: Some(0.05),
            model: Some("claude-opus".into()),
            context: 100_000,
            hit: cache_read * 2 >= 100_000,
            error: None,
            by: Some(crate::fly_warm::BY_FLY.into()),
        }
    }

    /// Item 1063: the away server's pings, pulled when the Mac is back,
    /// are written once, counted in what keeping warm spent and in the
    /// server's share, and move the cache's hour — so the chat is not
    /// taken for cold, and its next ping is 55 minutes after the server's.
    #[test]
    fn the_away_servers_pings_are_pulled_once_and_count_and_move_the_hour() {
        let dir = scratch("fly");
        let reg = Registry::default();
        let p = Policy::default();
        reg.set_mode("c", &dir, Mode::On, Some((spec(), reply(100_000))), 0);
        // Asleep through the hour: without the server's lines, cold.
        assert_eq!(reg.status("c", None, &p, 100 * MIN).why, Some(Why::Cold));
        let mut one = fly_line(55 * MIN, 99_000);
        one.by = None; // the server's line, whatever it says, is marked Fly's
        assert_eq!(reg.fly_pinged("c", &dir, 0, &[one.clone()]), 1);
        assert_eq!(
            reg.fly_pinged("c", &dir, 0, &[one]),
            0,
            "a second pull adds nothing"
        );
        let lines = read_pings(&dir);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].by_fly());
        let st = reg.status("c", None, &p, 100 * MIN);
        assert_eq!(st.why, None, "not cold: the server kept it");
        assert_eq!(st.touched_ms, Some(55 * MIN));
        assert_eq!(st.next_ping_ms, Some(110 * MIN));
        assert_eq!((st.spent.pings, st.spent.cache_read), (1, 99_000));
        assert_eq!(st.spent_fly, st.spent);
        // A Mac ping counts in spent, not in the server's share.
        let jobs = reg.due(&p, 110 * MIN, |_| false);
        assert_eq!(jobs.len(), 1);
        reg.done(
            &jobs[0],
            110 * MIN,
            Ok(PingResult {
                cache_read: 99_500,
                cost_usd: Some(0.04),
                ..PingResult::default()
            }),
        );
        let st = reg.status("c", None, &p, 111 * MIN);
        assert_eq!((st.spent.pings, st.spent_fly.pings), (2, 1));
        // The pull of both lines again plus a newer one: only the newer is new.
        let lines = [fly_line(55 * MIN, 99_000), fly_line(165 * MIN, 99_000)];
        assert_eq!(reg.fly_pinged("c", &dir, 0, &lines), 1);
        let st = reg.status("c", None, &p, 166 * MIN);
        assert_eq!(st.touched_ms, Some(165 * MIN));
        assert_eq!((st.spent.pings, st.spent_fly.pings), (3, 2));
        // The counts outlive the process.
        let again = Registry::default();
        let st = again.status("c", Some(&dir), &p, 0);
        assert_eq!((st.spent.pings, st.spent_fly.pings), (3, 2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A miss on the server stops this reply's pinging as a Mac miss
    /// would; lines for an older reply are counted but move nothing.
    #[test]
    fn a_miss_pulled_from_the_away_server_stops_the_pinging() {
        let dir = scratch("fly-miss");
        let reg = Registry::default();
        let p = Policy::default();
        let next = Reply {
            sent_ms: 200 * MIN,
            ..reply(100_000)
        };
        reg.set_mode("c", &dir, Mode::On, Some((spec(), next)), 0);
        // The server's lines for the reply before: counted, nothing moves.
        assert_eq!(reg.fly_pinged("c", &dir, 0, &[fly_line(55 * MIN, 10)]), 1);
        let st = reg.status("c", None, &p, 210 * MIN);
        assert_eq!((st.why, st.touched_ms), (None, None));
        assert_eq!(st.spent_fly.pings, 1);
        // This reply's: a miss.
        assert_eq!(
            reg.fly_pinged("c", &dir, 200 * MIN, &[fly_line(255 * MIN, 10_000)]),
            1
        );
        assert_eq!(reg.status("c", None, &p, 256 * MIN).why, Some(Why::Missed));
        assert!(reg.due(&p, 310 * MIN, |_| false).is_empty());
        assert!(reg.kit_facts("c").is_none(), "no kit for a missed run");
        // A chat this run does not hold: the lines are still written.
        let other = scratch("fly-other");
        assert_eq!(
            reg.fly_pinged("x", &other, 0, &[fly_line(55 * MIN, 99_000)]),
            1
        );
        assert_eq!(read_pings(&other).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    /// Item 1063 (2026-12-08): a missed run has no kit for pings but still
    /// one for the away server to compact (mode Off: never pinged there);
    /// a chat switched off or with no reply has neither.
    #[test]
    fn a_missed_run_still_goes_up_to_be_compacted_but_never_pinged() {
        let dir = scratch("1063-compact-facts");
        let reg = Registry::default();
        let next = Reply {
            sent_ms: 200 * MIN,
            ..reply(250_000)
        };
        reg.set_mode("c", &dir, Mode::On, Some((spec(), next)), 0);
        let on = reg.compact_facts("c").unwrap();
        assert_eq!(on.mode, Mode::On, "a running chat goes up as it is");
        assert_eq!(
            reg.fly_pinged("c", &dir, 200 * MIN, &[fly_line(255 * MIN, 10_000)]),
            1
        );
        assert!(reg.kit_facts("c").is_none(), "no pings for a missed run");
        let f = reg.compact_facts("c").expect("compacted on the server");
        assert_eq!(f.mode, Mode::Off, "the server never pings it");
        assert_eq!(f.reply.sent_ms, 200 * MIN);
        assert_eq!(f.hold, None);
        // Switched off: keep-warm forgets it, so nothing goes up.
        reg.set_mode("c", &dir, Mode::Off, None, 0);
        assert!(reg.compact_facts("c").is_none());
        assert!(reg.compact_facts("never-seen").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1196: a chat whose ping had to rebuild the cache (a Mac ping
    /// or the away server's) resumes keep-warm at its next reply — and at
    /// an aside that read the chat's cache, which proves it warm again.
    #[test]
    fn a_chat_whose_ping_rebuilt_resumes_at_its_next_reply_or_an_aside_that_read() {
        let dir = scratch("1196");
        let reg = Registry::default();
        let p = Policy::default();
        reg.set_mode("c", &dir, Mode::On, Some((spec(), reply(94_612))), 0);
        // The away server's ping read nothing and wrote the whole context.
        assert_eq!(reg.fly_pinged("c", &dir, 0, &[fly_line(55 * MIN, 0)]), 1);
        assert_eq!(reg.status("c", None, &p, 56 * MIN).why, Some(Why::Missed));
        assert!(reg.due(&p, 110 * MIN, |_| false).is_empty());
        // An aside that read the chat's prefix: on again, from the aside.
        assert!(reg.aside_read("c", 70 * MIN, 94_610));
        let st = reg.status("c", None, &p, 71 * MIN);
        assert_eq!((st.why, st.next_ping_ms), (None, Some(125 * MIN)));
        assert!(
            reg.kit_facts("c").is_some(),
            "the away server can hold it again"
        );
        let jobs = reg.due(&p, 125 * MIN, |_| false);
        assert_eq!(jobs.len(), 1);
        // A Mac ping that rebuilt: stopped again, and an aside that read
        // only the system and tools does not start it.
        reg.done(
            &jobs[0],
            125 * MIN,
            Ok(PingResult {
                cache_read: 0,
                cache_write: 90_028,
                ..PingResult::default()
            }),
        );
        assert_eq!(reg.status("c", None, &p, 126 * MIN).why, Some(Why::Missed));
        assert!(!reg.aside_read("c", 130 * MIN, 13_244));
        assert_eq!(reg.status("c", None, &p, 131 * MIN).why, Some(Why::Missed));
        // His next reply: on again, from the reply.
        let next = Reply {
            sent_ms: 200 * MIN,
            ..reply(98_000)
        };
        reg.replied("c", &dir, &spec(), Some(next));
        let st = reg.status("c", None, &p, 201 * MIN);
        assert_eq!((st.why, st.next_ping_ms), (None, Some(255 * MIN)));
        assert_eq!(reg.due(&p, 255 * MIN, |_| false).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// After a restart a shown chat counts from the last hit for its
    /// reply, not from the reply — the away server's or (item 1293) the
    /// Mac's own — and only from a hit, only after the reply.
    #[test]
    fn a_shown_chat_after_a_restart_counts_from_the_away_servers_last_hit() {
        let dir = scratch("fly-offer");
        let p = Policy::default();
        let r = Reply {
            sent_ms: 100 * MIN,
            ..reply(100_000)
        };
        let mut mac = fly_line(150 * MIN, 99_000);
        mac.by = None;
        append_ping(&dir, &mac);
        append_ping(&dir, &fly_line(90 * MIN, 99_000));
        assert_eq!(
            last_fly_hit(&dir, r.sent_ms),
            None,
            "the Mac's, and one before the reply"
        );
        let fresh = Registry::default();
        assert!(fresh.offer("c", &dir, &spec(), r));
        // Item 1293: the Mac's own hit at 150 counts (it used to be
        // forgotten, the next ping put at 155 from the reply).
        assert_eq!(
            fresh.status("c", None, &p, 160 * MIN).next_ping_ms,
            Some(205 * MIN)
        );
        append_ping(&dir, &fly_line(155 * MIN, 99_000));
        append_ping(&dir, &fly_line(210 * MIN, 99_000));
        append_ping(&dir, &fly_line(265 * MIN, 10));
        assert_eq!(
            last_fly_hit(&dir, r.sent_ms),
            Some(210 * MIN),
            "a miss is not a hit"
        );
        let restarted = Registry::default();
        assert!(restarted.offer("c", &dir, &spec(), r));
        let st = restarted.status("c", None, &p, 240 * MIN);
        assert_eq!(st.touched_ms, Some(210 * MIN));
        assert_eq!(st.next_ping_ms, Some(265 * MIN));
        assert_eq!(st.spent_fly.pings, 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1293 (his PoC 7 chat, 2026-12-15): pinged by the Mac at 07:00,
    /// relaunched at 07:33 — the run must count from that ping, not from
    /// the reply three hours earlier, or keep-warm and the auto-compact
    /// clock both judge a warm cache cold and neither acts.
    #[test]
    fn a_relaunch_inside_the_warm_hour_keeps_the_macs_last_ping() {
        let dir = scratch("relaunch-1293");
        let p = Policy::default();
        let r = Reply {
            sent_ms: 0,
            ..reply(250_000)
        };
        let mut mac = fly_line(180 * MIN, 250_000);
        mac.by = None;
        mac.context = 250_000;
        mac.hit = true;
        append_ping(&dir, &mac);
        assert_eq!(last_hit(&dir, r.sent_ms).0, Some(180 * MIN));
        assert_eq!(last_read_on_disk(&dir, &r), Some(180 * MIN));
        let relaunched = Registry::default();
        assert!(relaunched.offer("c", &dir, &spec(), r));
        let st = relaunched.status("c", None, &p, 213 * MIN);
        assert_eq!(st.touched_ms, Some(180 * MIN));
        assert_ne!(st.why, Some(Why::Cold), "warm until 240");
        assert_eq!(st.next_ping_ms, Some(235 * MIN));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Item 1293: an aside's read kept on disk counts after a relaunch
    /// when it read at least half the reply's context.
    #[test]
    fn a_relaunch_keeps_the_last_aside_read() {
        let dir = scratch("relaunch-aside-1293");
        let r = Reply {
            sent_ms: 0,
            ..reply(250_000)
        };
        crate::hand_off::note_aside_read(&dir, 120 * MIN, 1_000);
        assert_eq!(
            last_read_on_disk(&dir, &r),
            None,
            "a small read is no refresh"
        );
        crate::hand_off::note_aside_read(&dir, 125 * MIN, 200_000);
        assert_eq!(last_read_on_disk(&dir, &r), Some(125 * MIN));
        let relaunched = Registry::default();
        assert!(relaunched.offer("c", &dir, &spec(), r));
        let st = relaunched.status("c", None, &Policy::default(), 150 * MIN);
        assert_eq!(st.touched_ms, Some(125 * MIN));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
