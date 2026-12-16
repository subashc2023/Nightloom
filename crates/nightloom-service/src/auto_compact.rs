//! Auto-compact when a chat's cache is about to go cold (nightshift item
//! 1063; his go-ahead is blocker 2417, the evidence items 1058 and 1064).
//!
//! **The rule.** A Claude Code chat whose last reply left more than
//! [`floor_for`] tokens of context (per model; Sonnet never), that nothing is keeping warm any more (the
//! keep-warm schedule has no ping left: switched off, past its cap, cut by
//! his sleep), that is not incognito or ephemeral, and that is idle, is
//! compacted [`LEAD_MS`] before its 1-hour cache runs out — by the same
//! "ledger + record" compact his click runs ([`crate::compact_ledger`]).
//! His next message then starts from the ledger instead of paying to write
//! the whole context again. **Never a chat already cold** (item 1099, his
//! rule 2026-12-02: "unless i approve it myself"): a Mac that slept through
//! the moment, or a chat cold at launch, is left alone — a cold chat
//! compacts only by his Compact click or his explicit yes.
//! ~~(Item 1293 kept a catch-up window, [`COLD_CATCHUP_MS`], off at 0; the
//! rule above stands.)~~ Superseded 2026-12-15 (blocker 2718, his words:
//! "Wait, I thought this was the entire point of auto compaction, bro."):
//! the catch-up is ON at 24 h. A chat that went cold past its mark without
//! compacting (a sleeping Mac, a launch after the hour) compacts itself at
//! its next safe, idle moment within 24 h of going cold; older than that it
//! is left for his Compact click on the cold card.)
//!
//! **Never a surprise** ([`decide`]): never while a turn or an aside runs,
//! never with a message queued or scheduled for the chat, never a chat on
//! the 5-minute cache (it would compact five minutes after every reply),
//! once per reply (a failure, or his Undo, is not tried again until the
//! chat has a new reply), never a chat he marked "never auto-compact",
//! never a chat already handed off to a next chat (item 1113: PoC 6 was
//! compacted at 9:29 AM an hour after it continued in PoC 7 — a ledger for
//! a chat nobody will send in again), and not at all with his Settings
//! switch off.
//!
//! **Safe by 1064's two fixes.** A: an automatic compaction asks for the
//! ledger at most twice and keeps a reply only when it has all five
//! sections ([`ask_ledger`]); otherwise nothing is written and the chat is
//! as it was. B: the seed carries a code-written working set and a re-read
//! rule ([`crate::compact_ledger::working_set`]).
//!
//! **The way back.** The compaction is an in-place hand-off marked with the
//! CLI session it left; Undo records that session as the chat's own again
//! (`Session::undo_compact`). The CLI session file is never written by a
//! compaction, so the full chat is byte for byte what it was (tested below).
//!
//! This module is the rule, his two switches on disk, and the retry; the
//! shell (the desktop's `auto_compact.rs`, the Away server on Fly) owns the
//! clock and says what is busy.

use crate::compact_ledger::{self, CompactError};
use crate::keep_warm::{Reply, TTL_MS};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::path::Path;

/// The default token floor: a chat whose last reply left no more context
/// than this is not compacted (1064 fix C: under it the ledger is about as
/// long as the chat, and recall was lowest on the 62k chat). Opus and any
/// model without a rule of its own use it; see [`floor_for`].
///
/// Item 1271r: the rolling summary (`compact_ledger::rolling`) passed the
/// recall gate at 150k (1247's bias audit); offering a 150k floor is this
/// one line (Settings → Tuning's default reads it). Not changed: his pick
/// (blocker 2713) keeps 175k until he chooses.
pub const FLOOR: u64 = 175_000;

/// The Fable floor, lower because a Fable cold resume costs twice Opus's.
pub const FLOOR_FABLE: u64 = 125_000;

/// The floor, in tokens, for the model a chat's last reply ran on; `None`
/// means that model is never compacted automatically (his own Compact click
/// still works). Per-model, from the 1064 floor report (`notes/runner-design/
/// 1064-floor-report-2026-12-03.md`, follow-up 10:00 PM, `measured`): he
/// returns to a stopped chat with probability 0.54 (28 stops), a compaction
/// costs about $1.90 per million tokens of context, and a cold resume is
/// priced at the model's 1-hour write rate. Opus 5.5 (`claude-opus-5*`):
/// 175k (his pick 2026-12-10, blocker 2622; 200k before). Fable (`claude-fable-*`): 125k. Sonnet
/// (`claude-sonnet-*`): never, its expected net saving is about $0 at every
/// size. Unknown or unnamed models: 175k. The numbers are his pick, blocker 2453 (the middle option, pending item
/// 1145's recall re-run).
///
/// These are the **built-in** numbers (item 1246): the Mac and the away
/// server read his Settings → Tuning values through
/// [`crate::tuning::Tuning::floor_for`] at each use, and fall back to these.
pub fn floor_for(model: Option<&str>) -> Option<u64> {
    let m = model.unwrap_or("").trim().to_ascii_lowercase();
    if m.starts_with("claude-sonnet-") {
        None
    } else if m.starts_with("claude-fable-") {
        Some(FLOOR_FABLE)
    } else {
        // `claude-opus-5*`, and any model with no rule of its own.
        Some(FLOOR)
    }
}

/// Whether a reply that left `context` tokens is too small to compact under
/// `floor` ([`floor_for`]): at or under it, or the model is never compacted.
pub fn too_small(context: u64, floor: Option<u64>) -> bool {
    floor.is_none_or(|f| context <= f)
}

/// How long before the cache goes cold the compaction starts: the ledger
/// takes one to two minutes (1064: 105 s for a 375k chat), and an Undo
/// inside what is left still reads the full chat's cache.
pub const LEAD_MS: i64 = 5 * 60_000;

/// Item 1293: how long after its cache went cold a chat the clock missed
/// is still compacted at its next safe moment ([`decide`]). **24 h** (his
/// answer to blocker 2718, 2026-12-15). ~~0: off — his item-1099 rule: a
/// cold chat compacts only by his click on the cold card.~~ Superseded
/// 2026-12-15: past the window the cold card's Compact is still his click.
pub const COLD_CATCHUP_MS: i64 = 24 * 60 * 60_000;

/// His Settings switch, `<config dir>/auto-compact.json`; on with no file.
pub const DEFAULT_FILE: &str = "auto-compact.json";

/// The chat's own file, beside its keep-warm files (`<log dir>/ask/<chat>/`).
pub const CHAT_FILE: &str = "auto-compact.json";

/// The trigger an automatic compaction on the Mac records.
pub const TRIGGER_MAC: &str = "auto-cold";
/// The trigger a compaction made by the Away server records.
pub const TRIGGER_FLY: &str = "fly";

/// Whether `trigger` names an automatic compaction (fix A applies).
pub fn is_auto(trigger: &str) -> bool {
    trigger == TRIGGER_MAC || trigger == TRIGGER_FLY
}

/// His Settings switch; on with no file or an unreadable one.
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

/// Write his Settings switch.
pub fn save_default(config_dir: &Path, on: bool) -> Result<(), String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    write_json(&config_dir.join(DEFAULT_FILE), &format!("{{\"on\":{on}}}"))
}

fn write_json(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// How the last automatic attempt on a chat ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    pub at_ms: i64,
    pub ok: bool,
    /// Why it did not happen, when it did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// `auto-cold` or `fly`.
    #[serde(default)]
    pub trigger: String,
}

/// A chat's own auto-compact file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatFile {
    /// His "never auto-compact this chat".
    #[serde(default)]
    pub never: bool,
    /// The send time of the reply an automatic compaction was last tried
    /// for: one try per reply, so a failure or his Undo is not retried
    /// every tick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tried_reply_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<Last>,
}

impl ChatFile {
    /// The chat's file in `dir`; the default with none or an unreadable one.
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(CHAT_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        write_json(&dir.join(CHAT_FILE), &text)
    }
}

/// Set his "never auto-compact this chat", keeping the rest of the file.
pub fn set_never(dir: &Path, never: bool) -> Result<ChatFile, String> {
    let mut f = ChatFile::load(dir);
    f.never = never;
    f.save(dir)?;
    Ok(f)
}

/// Mark that an automatic compaction is being tried for the reply sent at
/// `reply_ms` (written before the attempt, so a crash is not a loop).
pub fn mark_tried(dir: &Path, reply_ms: i64) -> Result<(), String> {
    let mut f = ChatFile::load(dir);
    f.tried_reply_ms = Some(reply_ms);
    f.save(dir)
}

/// Record how the attempt ended.
pub fn mark_outcome(dir: &Path, last: Last) -> Result<(), String> {
    let mut f = ChatFile::load(dir);
    f.last = Some(last);
    f.save(dir)
}

/// What the shell knows about a chat at one tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// His Settings switch.
    pub on: bool,
    /// His "never auto-compact this chat".
    pub never: bool,
    /// Item 1113: the chat was handed off — a next chat continues it
    /// (`keep_warm::handed_off_once`, the hand-off's mark in its folder).
    pub handed_off: bool,
    /// The chat runs on Claude Code with a session to compact (Codex and
    /// the API engine have none).
    pub claude_code: bool,
    /// An ordinary chat: not incognito, not ephemeral.
    pub ordinary: bool,
    /// The chat's newest reply; `None` while a message is out or before one.
    pub reply: Option<Reply>,
    /// When the cache was last read (a keep-warm ping or an aside), if
    /// after the reply.
    pub touched_ms: Option<i64>,
    /// Keep-warm still has a ping scheduled or running for the chat.
    pub kept_warm: bool,
    /// A turn, an aside or a compaction is running in the chat.
    pub busy: bool,
    /// A message is queued, held or scheduled to send in the chat.
    pub queued: bool,
    /// An automatic compaction was already tried for this reply.
    pub tried: bool,
    /// The chat's model's floor ([`floor_for`]); `None`: never compacted.
    pub floor: Option<u64>,
}

/// Why nothing is compacted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    Off,
    Never,
    /// Item 1113: a next chat continues it.
    HandedOff,
    NotClaudeCode,
    NotOrdinary,
    NoReply,
    /// At or under the model's floor, or a model never compacted.
    Small,
    /// The reply's cache is the 5-minute kind.
    NotOneHour,
    /// Keep-warm is still holding the cache.
    KeptWarm,
    Busy,
    Queued,
    /// Tried once for this reply (done, failed or undone).
    Tried,
    /// The cache is already cold (item 1099): never compacted
    /// automatically, on the Mac or the away server; only his own click.
    Cold,
}

/// What the rule says at `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Compact,
    /// Compact at this time (unix ms) if nothing changes.
    Wait(i64),
    No(Why),
}

/// When the chat's cache goes cold with nothing more keeping it: an hour
/// after its last read.
pub fn cold_at(reply: &Reply, touched_ms: Option<i64>) -> i64 {
    touched_ms.unwrap_or(reply.sent_ms).max(reply.sent_ms) + TTL_MS
}

/// The rule, whole (the module docs give the why of each line).
pub fn decide(f: &Facts, now: i64) -> Decision {
    decide_with(f, now, COLD_CATCHUP_MS)
}

/// [`decide`] with the cold catch-up window `catchup_ms` (item 1293).
pub fn decide_with(f: &Facts, now: i64, catchup_ms: i64) -> Decision {
    if !f.on {
        return Decision::No(Why::Off);
    }
    if f.never {
        return Decision::No(Why::Never);
    }
    if f.handed_off {
        return Decision::No(Why::HandedOff);
    }
    if !f.claude_code {
        return Decision::No(Why::NotClaudeCode);
    }
    if !f.ordinary {
        return Decision::No(Why::NotOrdinary);
    }
    let Some(reply) = f.reply else {
        return Decision::No(Why::NoReply);
    };
    if too_small(reply.context, f.floor) {
        return Decision::No(Why::Small);
    }
    if !reply.one_hour {
        return Decision::No(Why::NotOneHour);
    }
    if f.tried {
        return Decision::No(Why::Tried);
    }
    if f.kept_warm {
        return Decision::No(Why::KeptWarm);
    }
    let cold = cold_at(&reply, f.touched_ms);
    let at = cold - LEAD_MS;
    if now < at {
        return Decision::Wait(at);
    }
    // Item 1099 (~~never compacted automatically once cold~~, superseded
    // 2026-12-15, blocker 2718): already cold (the Mac slept through it, or
    // the app just launched) — within the catch-up window (`catchup_ms`,
    // 24 h) a missed chat compacts at its next safe moment; past it, his
    // click on the cold card.
    if now >= cold + catchup_ms {
        return Decision::No(Why::Cold);
    }
    if f.queued {
        return Decision::No(Why::Queued);
    }
    if f.busy {
        return Decision::No(Why::Busy);
    }
    Decision::Compact
}

/// Item 1113 (his rule, item 1110: when he has left a chat past the
/// hand-off mark, compact it instead of handing it off): whether this rule
/// will compact the chat before its cache goes cold, whatever the clock,
/// keep-warm or a running turn says now — the away wrap-up yields to it.
/// What [`decide`] would refuse for good (off, never, handed off, not a
/// Claude Code chat, small, the 5-minute cache, already tried, already
/// cold) is `false`; what passes (busy, queued, kept warm, not yet time)
/// is `true`.
pub fn will_compact(f: &Facts, now: i64) -> bool {
    will_compact_with(f, now, COLD_CATCHUP_MS)
}

/// [`will_compact`] with the cold catch-up window `catchup_ms` (item 1293).
pub fn will_compact_with(f: &Facts, now: i64, catchup_ms: i64) -> bool {
    let Some(reply) = f.reply else {
        return false;
    };
    f.on && !f.never
        && !f.handed_off
        && f.claude_code
        && f.ordinary
        && !too_small(reply.context, f.floor)
        && reply.one_hour
        && !f.tried
        && now < cold_at(&reply, f.touched_ms) + catchup_ms
}

/// Item 1293: whether `f`'s chat is past its mark, uncompacted for its
/// newest reply, and cold — what the daily check ([`missed`]) warns about.
pub fn is_cold(f: &Facts, now: i64) -> bool {
    f.reply.is_some_and(|r| now >= cold_at(&r, f.touched_ms))
}

/// Item 1293's guard: a chat over its floor, switched on, on the 1-hour
/// cache, whose cache went cold with no automatic compaction tried for its
/// newest reply. The rule above should never leave one; the shell logs
/// every one it finds once a day, so a clock that stops is seen.
/// A cold chat that [`decide`] compacts right now (the catch-up, blocker
/// 2718) is not missed: the guard looks before the tick compacts it, and
/// logged a false "MISSED" for it (full review 2026-12-16, S6).
pub fn missed(f: &Facts, now: i64) -> bool {
    let Some(reply) = f.reply else {
        return false;
    };
    f.on && !f.never
        && !f.handed_off
        && f.claude_code
        && f.ordinary
        && reply.one_hour
        && !too_small(reply.context, f.floor)
        && !f.tried
        && is_cold(f, now)
        && decide(f, now) != Decision::Compact
}

/// One ledger request's answer, as [`ask_ledger`] saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// The reply's text, or the request's error.
    pub reply: Result<String, String>,
    /// Why it was refused; `None` for the one kept.
    pub refused: Option<String>,
}

/// What asking for the ledger gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The reply to finish with, or why there is none (nothing changes).
    pub reply: Result<String, String>,
    /// Every request made, in order (one, or two on a retry).
    pub attempts: Vec<Attempt>,
    /// The kept reply has all five sections (always checked, even for his
    /// click, so telemetry can say).
    pub sections_ok: bool,
}

impl Asked {
    /// Requests after the first.
    pub fn retries(&self) -> u32 {
        self.attempts.len().saturating_sub(1) as u32
    }
}

/// Ask for the ledger. His click (`strict` false) asks once and keeps
/// today's check. An automatic compaction (`strict`, fix A) keeps a reply
/// only when it has all five sections, and asks once more when the first
/// request fails or its reply is refused (1064: a retry of the same request
/// succeeded both times Sonnet's first reply was a classifier's refusal).
/// Item 1111 (fix 2): when both replies came back but were refused (cut
/// short — 5 of 23 first tries in 1108), it asks once more in two halves
/// (attempts 3 and 4, [`compact_ledger::request_for`]) and keeps the two
/// joined when each half and the whole are complete. Two failed requests
/// (no reply at all) do not start the halves.
/// `ask` runs one request; it gets the attempt's number from 1 and sends
/// `compact_ledger::request_for(request, n)`.
pub async fn ask_ledger<F, Fut>(strict: bool, mut ask: F) -> Asked
where
    F: FnMut(u32) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    let tries = if strict { 2 } else { 1 };
    let mut attempts = Vec::new();
    let mut why = String::new();
    for n in 1..=tries {
        let reply = ask(n).await;
        let refused = match &reply {
            Ok(text) => compact_ledger::check_reply(text, strict)
                .err()
                .map(|e: CompactError| e.to_string()),
            Err(e) => Some(format!(
                "The ledger request failed: {} — nothing changed",
                e.trim()
            )),
        };
        let kept = refused.is_none();
        attempts.push(Attempt {
            reply: reply.clone(),
            refused: refused.clone(),
        });
        if kept {
            let text = reply.unwrap_or_default();
            let sections_ok = compact_ledger::missing_sections(&text).is_empty();
            return Asked {
                reply: Ok(text),
                attempts,
                sections_ok,
            };
        }
        why = refused.unwrap_or_default();
    }
    if strict {
        let cut = attempts
            .iter()
            .any(|a| a.reply.is_ok() && a.refused.is_some());
        if cut {
            let mut parts = Vec::new();
            for (i, want) in compact_ledger::PART_SECTIONS.iter().enumerate() {
                let reply = ask(3 + i as u32).await;
                let refused = match &reply {
                    Ok(text) => {
                        let missing = compact_ledger::missing_of(text, want);
                        (!missing.is_empty()).then(|| {
                            format!(
                                "{} (part {} of 2)",
                                CompactError::MissingSections(missing),
                                i + 1
                            )
                        })
                    }
                    Err(e) => Some(format!(
                        "The ledger request failed: {} — nothing changed (part {} of 2)",
                        e.trim(),
                        i + 1
                    )),
                };
                attempts.push(Attempt {
                    reply: reply.clone(),
                    refused: refused.clone(),
                });
                match refused {
                    Some(r) => {
                        why = r;
                        break;
                    }
                    None => parts.push(reply.unwrap_or_default()),
                }
            }
            if let [a, b] = parts.as_slice() {
                let joined = compact_ledger::join_parts(a, b);
                match compact_ledger::check_reply(&joined, true) {
                    Ok(()) => {
                        return Asked {
                            reply: Ok(joined),
                            attempts,
                            sections_ok: true,
                        };
                    }
                    Err(e) => why = e.to_string(),
                }
            }
            why = format!("{why} (asked twice, then in two parts)");
        } else {
            why = format!("{why} (asked twice)");
        }
    }
    Asked {
        reply: Err(why),
        attempts,
        sections_ok: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compact_ledger::{Folder, plan};
    use nightloom_core::{ChatKind, ChatMode, CompactMark, Session};

    fn reply(context: u64, sent_ms: i64) -> Reply {
        Reply {
            sent_ms,
            context,
            one_hour: true,
        }
    }

    fn facts(context: u64) -> Facts {
        Facts {
            on: true,
            never: false,
            handed_off: false,
            claude_code: true,
            ordinary: true,
            reply: Some(reply(context, 0)),
            touched_ms: None,
            kept_warm: false,
            busy: false,
            queued: false,
            tried: false,
            floor: floor_for(Some("claude-opus-5-5")),
        }
    }

    const WHOLE: &str = "## 1. Now\nstate\n\n## 2. His standing instructions from this chat\nnone\n\n## 3. Topics\n- **a: b**\n\n## 4. Things said once\nnone\n\n## 5. Open questions\nnone\n";
    const CUT: &str = "## 1. Now\nstate\n\n## 2. His standing instructions from this chat\nnone\n\n## 3. Topics\n- cut off by a safety classi";

    #[test]
    fn it_compacts_five_minutes_before_the_cache_goes_cold_and_not_before() {
        let f = facts(250_000);
        let at = TTL_MS - LEAD_MS;
        assert_eq!(decide(&f, 0), Decision::Wait(at));
        assert_eq!(decide(&f, at - 1), Decision::Wait(at));
        assert_eq!(decide(&f, at), Decision::Compact);
        assert_eq!(decide(&f, TTL_MS - 1), Decision::Compact);
        // Blocker 2718 (supersedes item 1099's "never once cold"): a chat
        // already cold (a Mac that slept through it, or one cold at launch)
        // compacts at its next idle moment within the 24 h catch-up window.
        assert_eq!(COLD_CATCHUP_MS, 24 * 60 * 60_000, "catch-up on: 24 h");
        assert_eq!(decide(&f, TTL_MS), Decision::Compact);
        assert_eq!(decide(&f, 9 * TTL_MS), Decision::Compact);
        assert_eq!(decide(&f, TTL_MS + COLD_CATCHUP_MS - 1), Decision::Compact);
        assert_eq!(
            decide(&f, TTL_MS + COLD_CATCHUP_MS),
            Decision::No(Why::Cold)
        );
        // A ping or an aside that read the cache moves the hour.
        let touched = Facts {
            touched_ms: Some(30 * 60_000),
            ..f
        };
        assert_eq!(decide(&touched, at), Decision::Wait(at + 30 * 60_000));
    }

    /// Item 1293: his PoC 7 chat — 252k, cold overnight, never tried — is,
    /// with the catch-up on (24 h, blocker 2718), compacted at its next safe
    /// moment and so not reported as missed (full review S6); held (busy,
    /// queued) or past the window it is missed and left for his click.
    /// Tried, never, small still hold it.
    #[test]
    fn a_chat_that_went_cold_uncompacted_is_reported_and_caught_up_only_when_on() {
        let f = facts(252_000);
        let morning = 10 * TTL_MS;
        // On by default: inside 24 h of going cold — compacted this tick,
        // so the guard that looks first does not call it missed.
        assert_eq!(decide(&f, morning), Decision::Compact);
        assert!(!missed(&f, morning));
        assert!(will_compact(&f, morning));
        // Past the default window it is left for his click.
        let late = TTL_MS + COLD_CATCHUP_MS;
        assert_eq!(decide(&f, late), Decision::No(Why::Cold));
        assert!(!will_compact(&f, late));
        assert!(missed(&f, late));
        // An explicit window works the same, and ends with it.
        let day = 24 * TTL_MS;
        assert!(will_compact_with(&f, morning, day));
        assert_eq!(decide_with(&f, morning, day), Decision::Compact);
        assert_eq!(decide_with(&f, TTL_MS + day, day), Decision::No(Why::Cold));
        for held in [Facts { busy: true, ..f }, Facts { queued: true, ..f }] {
            assert_ne!(decide_with(&held, morning, day), Decision::Compact);
            assert!(missed(&held, morning));
        }
        for gone in [
            Facts { tried: true, ..f },
            Facts { never: true, ..f },
            facts(100_000),
        ] {
            assert_ne!(decide_with(&gone, morning, day), Decision::Compact);
            assert!(!missed(&gone, morning));
        }
        // A warm chat is not missed.
        assert!(!missed(&f, TTL_MS - 1));
    }

    #[test]
    fn every_guard_holds_it_back() {
        // Inside the window: past the lead, before the cache is cold.
        let at = TTL_MS - LEAD_MS;
        let no = |f: Facts| match decide(&f, at) {
            Decision::No(w) => Some(w),
            _ => None,
        };
        let f = facts(250_000);
        assert_eq!(no(Facts { on: false, ..f }), Some(Why::Off));
        assert_eq!(no(Facts { never: true, ..f }), Some(Why::Never));
        // Item 1113: a chat that continues in a next chat is left alone.
        assert_eq!(
            no(Facts {
                handed_off: true,
                ..f
            }),
            Some(Why::HandedOff)
        );
        assert_eq!(
            no(Facts {
                claude_code: false,
                ..f
            }),
            Some(Why::NotClaudeCode),
            "Codex and the API engine"
        );
        assert_eq!(
            no(Facts {
                ordinary: false,
                ..f
            }),
            Some(Why::NotOrdinary),
            "incognito and ephemeral"
        );
        assert_eq!(no(Facts { reply: None, ..f }), Some(Why::NoReply));
        assert_eq!(no(facts(170_000)), Some(Why::Small), "Opus 5.5 at 170k");
        assert_eq!(decide(&facts(210_000), at), Decision::Compact);
        let five_min = Facts {
            reply: Some(Reply {
                one_hour: false,
                ..reply(250_000, 0)
            }),
            ..f
        };
        assert_eq!(no(five_min), Some(Why::NotOneHour));
        assert_eq!(
            no(Facts {
                kept_warm: true,
                ..f
            }),
            Some(Why::KeptWarm)
        );
        assert_eq!(no(Facts { busy: true, ..f }), Some(Why::Busy));
        assert_eq!(no(Facts { queued: true, ..f }), Some(Why::Queued));
        assert_eq!(no(Facts { tried: true, ..f }), Some(Why::Tried));
    }

    #[test]
    fn the_floor_is_per_model() {
        let small = |model: Option<&str>, ctx: u64| too_small(ctx, floor_for(model));
        let opus = Some("claude-opus-5-5");
        assert!(
            small(opus, 175_000) && !small(opus, 175_001),
            "Opus 5.5: 175k"
        );
        assert!(!small(Some("claude-opus-5-5[1m]"), 210_000));
        assert!(!small(Some("claude-opus-5"), 210_000));
        let fable = Some("claude-fable-5-2");
        assert!(
            small(fable, 125_000) && !small(fable, 125_001),
            "Fable: 125k"
        );
        assert!(small(fable, 90_000));
        assert_eq!(floor_for(Some("claude-sonnet-5-5")), None);
        assert!(small(Some("claude-sonnet-5-5"), 900_000), "Sonnet is never");
        for m in [None, Some("some-unknown-model"), Some("claude-haiku-5-5")] {
            assert_eq!(floor_for(m), Some(175_000), "{m:?}");
        }
        assert!(small(None, 175_000) && !small(None, 175_001));
    }

    #[test]
    fn will_compact_says_whether_the_away_wrap_up_yields() {
        // Item 1113 (1110): a chat the rule will compact before its cache
        // goes cold — now, or once keep-warm, a turn or a queued message is
        // done — is compacted rather than wrapped up while he is away.
        let f = facts(250_000);
        assert!(will_compact(&f, 0));
        assert!(will_compact(
            &Facts {
                kept_warm: true,
                ..f
            },
            0
        ));
        assert!(will_compact(&Facts { busy: true, ..f }, 0));
        assert!(will_compact(&Facts { queued: true, ..f }, 0));
        assert!(will_compact(&f, TTL_MS - 1));
        // What the rule refuses for good, the wrap-up does not wait on.
        // Blocker 2718: cold, but inside the 24 h catch-up, still compacts.
        assert!(will_compact(&f, TTL_MS), "cold, inside the catch-up");
        assert!(!will_compact(&f, TTL_MS + COLD_CATCHUP_MS), "cold past it");
        assert!(!will_compact(&Facts { on: false, ..f }, 0));
        assert!(!will_compact(&Facts { never: true, ..f }, 0));
        assert!(!will_compact(
            &Facts {
                handed_off: true,
                ..f
            },
            0
        ));
        assert!(!will_compact(&Facts { tried: true, ..f }, 0));
        assert!(!will_compact(
            &Facts {
                claude_code: false,
                ..f
            },
            0
        ));
        assert!(!will_compact(
            &Facts {
                ordinary: false,
                ..f
            },
            0
        ));
        assert!(!will_compact(&Facts { reply: None, ..f }, 0));
        assert!(!will_compact(&facts(170_000), 0));
        let five_min = Facts {
            reply: Some(Reply {
                one_hour: false,
                ..reply(250_000, 0)
            }),
            ..f
        };
        assert!(!will_compact(&five_min, 0));
    }

    #[test]
    fn his_switches_are_kept_on_disk_and_default_to_on_and_not_never() {
        let dir = std::env::temp_dir().join(format!("nightloom-auto-{}", uuid::Uuid::new_v4()));
        assert!(load_default(Some(&dir)), "on with no file");
        save_default(&dir, false).unwrap();
        assert!(!load_default(Some(&dir)));
        let chat = dir.join("ask").join("c");
        assert_eq!(ChatFile::load(&chat), ChatFile::default());
        mark_tried(&chat, 42).unwrap();
        assert!(set_never(&chat, true).unwrap().never);
        mark_outcome(
            &chat,
            Last {
                at_ms: 50,
                ok: false,
                reason: Some("cut short".into()),
                trigger: TRIGGER_MAC.into(),
            },
        )
        .unwrap();
        let f = ChatFile::load(&chat);
        assert!(f.never && f.tried_reply_ms == Some(42));
        assert_eq!(f.last.unwrap().reason.as_deref(), Some("cut short"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A CLI session with his message, a read, an edit and a reply.
    fn cli_session() -> String {
        let line = |kind: &str, uuid: &str, content: serde_json::Value| {
            serde_json::json!({"type": kind, "uuid": uuid, "timestamp": "2026-12-01T20:00:00Z",
                "message": {"role": kind, "content": content}})
            .to_string()
        };
        [
            line("user", "u1", serde_json::json!("Fix the parser and tell me what changed")),
            line("assistant", "a1", serde_json::json!([{"type": "tool_use", "name": "Read", "input": {"file_path": "/p/src/parser.rs"}}])),
            line("assistant", "a2", serde_json::json!([{"type": "tool_use", "name": "Edit", "input": {"file_path": "/p/src/parser.rs"}}])),
            line("assistant", "a3", serde_json::json!([{"type": "text", "text": "Fixed: the parser now accepts a trailing comma."}])),
        ]
        .join("\n")
            + "\n"
    }

    /// The spec's check (fix A): on an automatic compaction a ledger
    /// missing a section is rejected and the request retried once; the
    /// second, whole reply is kept.
    #[tokio::test]
    async fn a_cut_ledger_is_rejected_on_auto_and_retried_once() {
        let mut calls = Vec::new();
        let asked = ask_ledger(true, |n| {
            calls.push(n);
            async move { Ok(if n == 1 { CUT } else { WHOLE }.to_string()) }
        })
        .await;
        assert_eq!(calls, vec![1, 2], "asked again once");
        assert_eq!(asked.retries(), 1);
        assert!(asked.sections_ok);
        assert_eq!(asked.reply.as_deref(), Ok(WHOLE));
        assert!(
            asked.attempts[0]
                .refused
                .as_deref()
                .is_some_and(|r| r.contains("no section 4, 5")),
            "{:?}",
            asked.attempts[0].refused
        );
        assert!(asked.attempts[1].refused.is_none());

        // Cut twice, then the first half cut too (item 1111): three
        // requests, no reply, and the reason says so.
        let mut n_calls = 0;
        let twice = ask_ledger(true, |_| {
            n_calls += 1;
            async { Ok(CUT.to_string()) }
        })
        .await;
        assert_eq!(n_calls, 3);
        assert!(
            twice
                .reply
                .as_ref()
                .is_err_and(|e| e.contains("asked twice"))
        );
        assert!(!twice.sections_ok);

        // A request that fails is retried once too.
        let failed = ask_ledger(true, |n| async move {
            if n == 1 {
                Err("overloaded".to_string())
            } else {
                Ok(WHOLE.to_string())
            }
        })
        .await;
        assert_eq!(failed.retries(), 1);
        assert!(failed.reply.is_ok());

        // His click asks once and keeps today's check: the cut reply passes,
        // and telemetry is told its sections are not whole.
        let mut clicks = 0;
        let click = ask_ledger(false, |_| {
            clicks += 1;
            async { Ok(CUT.to_string()) }
        })
        .await;
        assert_eq!(clicks, 1);
        assert!(click.reply.is_ok() && !click.sections_ok);
    }

    /// Item 1111 (fix 2): cut twice, then asked in two halves; the halves
    /// joined are the ledger, in section order, and each half's request
    /// names its sections ahead of the whole request.
    #[tokio::test]
    async fn a_ledger_cut_twice_is_asked_in_two_halves_and_joined() {
        const A: &str = "## 1. Now\nstate\n\n## 2. His standing instructions from this chat\nnone\n\n## 5. Open questions\n- q (T0003)\n";
        const B: &str = "Here are sections 3 and 4.\n\n## 3. Topics\n- **a: b**\n\n## 4. Things said once\n- x (T0002)\n";
        let mut sent = Vec::new();
        let asked = ask_ledger(true, |n| {
            sent.push(compact_ledger::request_for("REQ", n));
            async move {
                Ok(match n {
                    1 | 2 => CUT,
                    3 => A,
                    _ => B,
                }
                .to_string())
            }
        })
        .await;
        assert_eq!(sent.len(), 4);
        assert_eq!(&sent[..2], &["REQ".to_string(), "REQ".to_string()]);
        assert!(sent[2].contains("part 1 of 2") && sent[2].contains("ONLY sections 1, 2 and 5"));
        assert!(sent[3].contains("part 2 of 2") && sent[3].contains("ONLY sections 3 and 4"));
        assert!(sent[2].ends_with("\n\nREQ") && sent[3].ends_with("\n\nREQ"));
        assert_eq!(asked.retries(), 3);
        assert!(asked.sections_ok);
        let ledger = asked.reply.unwrap();
        assert!(compact_ledger::missing_sections(&ledger).is_empty());
        let at = |h: &str| ledger.find(h).unwrap();
        assert!(at("## 1.") < at("## 2.") && at("## 2.") < at("## 3."));
        assert!(at("## 3.") < at("## 4.") && at("## 4.") < at("## 5."));
        assert!(
            !ledger.contains("Here are sections"),
            "text outside the sections is dropped"
        );
        assert!(ledger.contains("- q (T0003)") && ledger.contains("- x (T0002)"));

        // A half that comes back cut stops there: no reply, and it says which half.
        let mut calls = 0;
        let half = ask_ledger(true, |n| {
            calls += 1;
            async move {
                Ok(if n == 3 {
                    CUT
                } else if n == 4 {
                    B
                } else {
                    CUT
                }
                .to_string())
            }
        })
        .await;
        assert_eq!(calls, 3, "part 2 is not asked once part 1 failed");
        let why = half.reply.unwrap_err();
        assert!(
            why.contains("part 1 of 2") && why.contains("asked twice, then in two parts"),
            "{why}"
        );

        // Two failed requests (no reply at all) do not start the halves.
        let mut down = 0;
        let failed = ask_ledger(true, |_| {
            down += 1;
            async { Err("overloaded".to_string()) }
        })
        .await;
        assert_eq!(down, 2);
        assert!(failed.reply.is_err_and(|e| e.ends_with("(asked twice)")));

        // His click never splits.
        let mut clicks = 0;
        let _ = ask_ledger(false, |_| {
            clicks += 1;
            async { Ok(String::new()) }
        })
        .await;
        assert_eq!(clicks, 1);
    }

    /// Fix A, the other half: a ledger refused twice leaves the chat and
    /// the disk exactly as they were.
    #[tokio::test]
    async fn a_refused_automatic_compaction_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("nightloom-auto-{}", uuid::Uuid::new_v4()));
        let folder = dir.join(".nightloom").join("compact").join("c");
        let text = cli_session();
        let p = plan(Folder::new(&folder), &text, &chrono::Utc).unwrap();
        let asked = ask_ledger(true, |_| async { Ok(CUT.to_string()) }).await;
        assert!(asked.reply.is_err());
        // Even handed the cut reply directly, the strict finish refuses it.
        assert!(matches!(
            p.finish_with(CUT, "old", "c", true),
            Err(CompactError::MissingSections(_))
        ));
        assert!(!folder.exists(), "no record, no ledger, no state");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The spec's check: Undo after an automatic compaction restores the
    /// session byte for byte. The compaction (record, ledger, the chat's
    /// hand-off) and the Undo never write the CLI session file, and the
    /// chat is back on that session's id — so the next message resumes
    /// exactly the conversation that was there before.
    #[tokio::test]
    async fn undo_after_an_automatic_compaction_restores_the_session_byte_for_byte() {
        let dir = std::env::temp_dir().join(format!("nightloom-auto-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let cli = dir.join("old-session.jsonl");
        std::fs::write(&cli, cli_session()).unwrap();
        let before = std::fs::read(&cli).unwrap();

        let mut s = Session::start(dir.join("log"), ChatMode::Normal, ChatKind::Build).unwrap();
        s.record_user_message(
            "Fix the parser and tell me what changed",
            vec![],
            vec![],
            false,
        );
        s.record_agent_session("claude-code", "old-session");
        assert_eq!(s.agent_session().map(|(_, id)| id), Some("old-session"));

        // The automatic compaction: plan, ask (first reply cut, retried), finish strictly.
        let text = std::fs::read_to_string(&cli).unwrap();
        let folder = dir.join("ws").join(".nightloom").join("compact").join("c");
        let p = plan(Folder::new(&folder), &text, &chrono::Utc).unwrap();
        assert_eq!(p.working.len(), 1, "fix B: the file it read and edited");
        let asked = ask_ledger(true, |n| async move {
            Ok(if n == 1 { CUT } else { WHOLE }.to_string())
        })
        .await;
        let done = p
            .finish_with(&asked.reply.unwrap(), "old-session", "c", true)
            .unwrap();
        assert!(done.seed.contains("- `/p/src/parser.rs` — edited"));
        s.record_compact(
            done.seed.clone(),
            200_000,
            CompactMark {
                from_session: "old-session".into(),
                record: done.record.to_string_lossy().into_owned(),
                turn: done.turn.clone(),
                trigger: Some(TRIGGER_MAC.into()),
            },
        );
        assert_eq!(
            s.agent_session(),
            None,
            "the next message starts from the ledger"
        );
        assert_eq!(
            s.active_compact().and_then(|m| m.trigger.as_deref()),
            Some(TRIGGER_MAC),
            "the chat's notice knows it was automatic"
        );
        assert_eq!(
            std::fs::read(&cli).unwrap(),
            before,
            "compacting wrote nothing to it"
        );

        // Turns sent on the ledger, then his Undo.
        s.record_agent_session("claude-code", "ledger-session");
        s.record_user_message("one more thing", vec![], vec![], false);
        assert_eq!(s.undo_compact().as_deref(), Some("old-session"));
        assert_eq!(
            s.agent_session().map(|(_, id)| id),
            Some("old-session"),
            "back on the full chat's session"
        );
        assert!(s.active_compact().is_none());
        assert_eq!(
            std::fs::read(&cli).unwrap(),
            before,
            "the full chat's session is byte for byte what it was"
        );
        // Nothing was deleted: the record and the ledger stay for a later look.
        assert!(done.record.exists() && done.record.with_file_name("ledger.md").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
