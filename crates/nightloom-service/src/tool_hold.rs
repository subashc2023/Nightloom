//! A chat's tool definitions are held while its cache is warm (item 1267's
//! follow-up, his rule 2026-12-14: an update that changes the cached
//! prefix must never break a warm cache at install; each chat takes the
//! new prefix only when its cache would have died anyway).
//!
//! `prompt_hold` (desktop, backlog 174) holds the system prompt's layers;
//! this holds the other half of the prefix Nightloom writes: the tool
//! definitions (name, description, schema) and, for Nightloom's MCP
//! server, its `initialize` instructions. The Claude Code engine lists the
//! server's tools as deferred names in the first message and, once the
//! model has loaded one with ToolSearch, sends its whole definition in the
//! tools block on every request after (`notes/runner-design/750-report-
//! 2026-11-28.md`, point 5) — so a changed description or schema breaks
//! the cache of every warm chat that had loaded the tool, and a new tool
//! changes the deferred list. The in-process engines send every definition
//! on every request.
//!
//! Each chat keeps `prompt-held/<chat id>.tools.json` beside its log. When
//! a server (or an in-process chat) is built for it:
//!
//! - **cold** — the chat's newest cached reply has outlived its lifetime,
//!   and no keep-warm ping or aside held it longer (the rule
//!   `prompt_hold::log_warm` + `touched_warm` apply), or it was compacted
//!   since the hold was taken: the fresh definitions are served and taken
//!   into the hold;
//! - **warm** — each tool goes out with the definition the hold has for it;
//!   a tool the hold has never seen (new since) is left out until the cold
//!   moment; the instructions held for this set of tools go out.
//! - **no hold yet, warm** (the first build after this ships): the hold is
//!   seeded with what the chat was cached with — today's definitions,
//!   except the two item 1267 changed ([`legacy_def`]).
//!
//! An aside forks its chat with the chat's own server arguments, so it is
//! built for the same chat and serves the same held definitions. An
//! ephemeral chat has no log and holds nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use nightloom_core::tool::{CancellationToken, Effect, Tool};
use nightloom_core::{SessionEvent, ToolDef};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `<logs>/prompt-held/<chat>.tools.json`.
pub fn file_for(logs: &Path, chat: &str) -> PathBuf {
    logs.join(crate::chat_ops::PROMPT_HELD_DIR)
        .join(format!("{chat}.tools.json"))
}

/// One chat's held definitions.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HeldTools {
    /// Each tool's definition as the chat's cache holds it, by name.
    #[serde(default)]
    pub defs: BTreeMap<String, ToolDef>,
    /// The MCP server's instructions, by the names of the tools served
    /// with them (sorted, comma-joined).
    #[serde(default)]
    pub instructions: BTreeMap<String, String>,
    /// When the fresh definitions were last taken, unix ms.
    #[serde(default)]
    pub taken_ms: i64,
}

pub fn load(path: &Path) -> Option<HeldTools> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn save(path: &Path, held: &HeldTools) -> Result<(), String> {
    let dir = path.parent().ok_or("a hold with no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy(),
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::write(&tmp, serde_json::to_vec(held).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// What the chat's log says about its cache: the newest reply that went to
/// the cache (rewound ones count, item 1088), and whether a compaction
/// came after `since_ms`.
struct LogFacts {
    reply: Option<(i64, i64, u64)>,
    compacted_after: Option<i64>,
}

fn log_facts(log: &Path) -> Option<LogFacts> {
    let raw = std::fs::read(log).ok()?;
    let mut facts = LogFacts {
        reply: None,
        compacted_after: None,
    };
    for line in raw.split(|b| *b == b'\n').rev() {
        if facts.reply.is_some() && facts.compacted_after.is_some() {
            break;
        }
        let line = String::from_utf8_lossy(line);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(e) = serde_json::from_str::<SessionEvent>(line) else {
            continue;
        };
        match e {
            SessionEvent::AssistantMessage {
                sent_at: Some(sent),
                cache_ttl: Some(ttl),
                usage,
                ..
            } if facts.reply.is_none() && usage.input_tokens + usage.output_tokens > 0 => {
                facts.reply = Some((
                    sent.timestamp_millis(),
                    i64::try_from(ttl.duration().as_millis()).unwrap_or(i64::MAX),
                    usage.input_tokens + usage.output_tokens,
                ));
            }
            SessionEvent::Compaction { at, .. } if facts.compacted_after.is_none() => {
                facts.compacted_after = Some(at.timestamp_millis());
            }
            _ => {}
        }
    }
    Some(facts)
}

/// Item 1323b: whether the chat whose log is `log` is warm at `now_ms` —
/// [`hold`]'s rule without a hold (a compaction counts as cold only when
/// none came after its newest reply, which the reply's time already says).
pub fn is_warm(log: &Path, now_ms: i64) -> bool {
    let Some(chat) = log.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
        return false;
    };
    let Some(logs) = log.parent() else {
        return false;
    };
    let facts = log_facts(log);
    warm(
        facts.and_then(|f| f.reply),
        &logs.join("ask").join(chat),
        now_ms,
    )
}

/// Whether the chat's cache is warm at `now_ms`, by its log, its keep-warm
/// pings and its newest aside — `prompt_hold::log_warm` and
/// `touched_warm`'s rule, read from the files alone.
pub(crate) fn warm(reply: Option<(i64, i64, u64)>, ask_dir: &Path, now_ms: i64) -> bool {
    let Some((sent, ttl, context)) = reply else {
        return false;
    };
    let mut cold = sent.saturating_add(ttl);
    for p in crate::keep_warm::read_pings(ask_dir) {
        if p.hit && p.sent_ms > sent {
            cold = cold.max(p.sent_ms + crate::keep_warm::TTL_MS);
        }
    }
    if let Some(a) = crate::hand_off::last_aside_read(ask_dir)
        && a.sent_ms > sent
        && a.cache_read.saturating_mul(2) >= context
    {
        cold = cold.max(a.sent_ms.saturating_add(ttl));
    }
    cold > now_ms
}

/// The definition a chat cached before item 1267 changed it, for a warm
/// chat with no hold yet: `search_chats` without its asides sentence,
/// `read_chat` without its sentence and its `aside` property.
pub fn legacy_def(fresh: &ToolDef) -> ToolDef {
    let mut d = fresh.clone();
    match d.name.as_str() {
        "search_chats" => {
            d.description = d.description.replace(crate::tools::SEARCH_ASIDES_WORDS, "");
        }
        "read_chat" => {
            d.description = d.description.replace(crate::tools::READ_ASIDES_WORDS, "");
            if let Some(props) = d
                .input_schema
                .get_mut("properties")
                .and_then(Value::as_object_mut)
            {
                props.remove("aside");
            }
        }
        // Item 1216 slice 3 (2026-12-14): `ask_engine` before its `mode`.
        crate::agent::ask_engine::TOOL_NAME => {
            let poll = d
                .description
                .ends_with(crate::agent::ask_engine::POLL_DESCRIPTION);
            d.description = format!(
                "{}{}",
                crate::agent::ask_engine::DESCRIPTION_BEFORE_WRITE,
                if poll {
                    crate::agent::ask_engine::POLL_DESCRIPTION
                } else {
                    ""
                }
            );
            if let Some(props) = d
                .input_schema
                .get_mut("properties")
                .and_then(Value::as_object_mut)
            {
                props.remove(crate::agent::ask_engine::MODE_PROPERTY);
            }
        }
        _ => {}
    }
    d
}

fn same(a: &ToolDef, b: &ToolDef) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

/// A tool served under the definition its chat's cache holds.
struct Held {
    inner: Box<dyn Tool>,
    def: ToolDef,
}

#[async_trait::async_trait]
impl Tool for Held {
    fn def(&self) -> ToolDef {
        self.def.clone()
    }

    async fn call(&self, input: Value, cancel: &CancellationToken) -> Result<String, String> {
        self.inner.call(input, cancel).await
    }

    fn effect(&self) -> Effect {
        self.inner.effect()
    }

    fn drain_events(&self) -> Vec<SessionEvent> {
        self.inner.drain_events()
    }
}

/// `tools` (and the server's `instructions`, when it has some) as the chat
/// whose log is `log` may be sent them now — see the module notes. A chat
/// with no log on disk (ephemeral, or not yet created) gets them as they
/// are. A hold that cannot be saved is said on stderr; what is served
/// stands.
pub fn hold(
    tools: Vec<Box<dyn Tool>>,
    instructions: Option<String>,
    log: &Path,
    now_ms: i64,
) -> (Vec<Box<dyn Tool>>, Option<String>) {
    let (Some(logs), Some(chat)) = (
        log.parent(),
        log.file_stem().map(|s| s.to_string_lossy().into_owned()),
    ) else {
        return (tools, instructions);
    };
    if !log.is_file() {
        return (tools, instructions);
    }
    let file = file_for(logs, &chat);
    let held = load(&file);
    let facts = log_facts(log);
    let ask_dir = logs.join("ask").join(&chat);
    let taken = held.as_ref().map_or(0, |h| h.taken_ms);
    let compacted = facts
        .as_ref()
        .and_then(|f| f.compacted_after)
        .is_some_and(|at| at > taken);
    let is_warm = !compacted && warm(facts.and_then(|f| f.reply), &ask_dir, now_ms);

    let key_of = |tools: &[Box<dyn Tool>]| {
        let mut names: Vec<String> = tools.iter().map(|t| t.def().name).collect();
        names.sort();
        names.join(",")
    };
    let (served, instructions, next) = match (is_warm, held) {
        (true, Some(h)) => {
            let served: Vec<Box<dyn Tool>> = tools
                .into_iter()
                .filter_map(|t| {
                    let fresh = t.def();
                    let def = h.defs.get(&fresh.name)?.clone();
                    Some(if same(&def, &fresh) {
                        t
                    } else {
                        Box::new(Held { inner: t, def }) as Box<dyn Tool>
                    })
                })
                .collect();
            let key = key_of(&served);
            let mut next = h.clone();
            let instructions = match (h.instructions.get(&key), instructions) {
                (Some(kept), Some(_)) => Some(kept.clone()),
                (None, Some(fresh)) => {
                    next.instructions.insert(key, fresh.clone());
                    Some(fresh)
                }
                (_, None) => None,
            };
            (served, instructions, next)
        }
        (true, None) => {
            let mut next = HeldTools {
                taken_ms: now_ms,
                ..HeldTools::default()
            };
            let served: Vec<Box<dyn Tool>> = tools
                .into_iter()
                .map(|t| {
                    let fresh = t.def();
                    let def = legacy_def(&fresh);
                    next.defs.insert(def.name.clone(), def.clone());
                    if same(&def, &fresh) {
                        t
                    } else {
                        Box::new(Held { inner: t, def }) as Box<dyn Tool>
                    }
                })
                .collect();
            if let Some(i) = &instructions {
                next.instructions.insert(key_of(&served), i.clone());
            }
            (served, instructions, next)
        }
        (false, held) => {
            let mut next = held.unwrap_or_default();
            next.taken_ms = now_ms;
            for t in &tools {
                let d = t.def();
                next.defs.insert(d.name.clone(), d);
            }
            if let Some(i) = &instructions {
                next.instructions.insert(key_of(&tools), i.clone());
            }
            (tools, instructions, next)
        }
    };
    if let Err(e) = save(&file, &next) {
        eprintln!("tool hold not saved at {}: {e}", file.display());
    }
    (served, instructions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nightloom_core::{CacheTtl, ContentBlock, Session, Usage};
    use serde_json::json;

    struct Fake(&'static str, &'static str);

    #[async_trait::async_trait]
    impl Tool for Fake {
        fn def(&self) -> ToolDef {
            ToolDef {
                name: self.0.into(),
                description: self.1.into(),
                input_schema: json!({"type": "object", "properties": {}}),
            }
        }
        async fn call(&self, _: Value, _: &CancellationToken) -> Result<String, String> {
            Ok(format!("ran {}", self.0))
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nightloom-tool-hold-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A chat whose one reply was sent `ago_ms` before `now` under a
    /// 1-hour cache.
    fn chat_session(dir: &Path, now: i64, ago_ms: i64) -> (Session, PathBuf) {
        let mut s = Session::with_log(dir).unwrap();
        s.record_user("hi");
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
        let path = s.log_path().unwrap().to_path_buf();
        (s, path)
    }

    fn chat(dir: &Path, now: i64, ago_ms: i64) -> PathBuf {
        chat_session(dir, now, ago_ms).1
    }

    fn descs(tools: &[Box<dyn Tool>]) -> Vec<(String, String)> {
        tools
            .iter()
            .map(|t| (t.def().name, t.def().description))
            .collect()
    }

    fn set(v: &[(&'static str, &'static str)]) -> Vec<Box<dyn Tool>> {
        v.iter()
            .map(|(n, d)| Box::new(Fake(n, d)) as Box<dyn Tool>)
            .collect()
    }

    /// Warm: the held text goes out and a new tool waits; the call still
    /// runs the real tool. Cold: the fresh set is served and taken.
    #[tokio::test]
    async fn a_warm_chat_keeps_its_held_tools_until_cold() {
        let dir = scratch("warm");
        let now = 1_800_000_000_000;
        let log = chat(&dir, now, 10 * 60_000);
        let (first, i) = hold(set(&[("a", "old a")]), Some("I1".into()), &log, now - 1);
        assert_eq!(descs(&first), [("a".into(), "old a".into())]);
        assert_eq!(i.as_deref(), Some("I1"));

        let (warm, i) = hold(
            set(&[("a", "new a"), ("b", "new b")]),
            Some("I2".into()),
            &log,
            now,
        );
        assert_eq!(descs(&warm), [("a".into(), "old a".into())], "b waits");
        assert_eq!(i.as_deref(), Some("I1"));
        let ran = warm[0].call(json!({}), &CancellationToken::new()).await;
        assert_eq!(ran.unwrap(), "ran a");

        let later = now + 2 * 3_600_000;
        let (cold, i) = hold(
            set(&[("a", "new a"), ("b", "new b")]),
            Some("I2".into()),
            &log,
            later,
        );
        assert_eq!(
            descs(&cold),
            [("a".into(), "new a".into()), ("b".into(), "new b".into())]
        );
        assert_eq!(i.as_deref(), Some("I2"));
    }

    /// A keep-warm ping that hit holds the cache past the reply's lifetime.
    #[test]
    fn a_hit_ping_keeps_the_chat_warm() {
        let dir = scratch("ping");
        let now = 1_800_000_000_000;
        let log = chat(&dir, now, 70 * 60_000);
        hold(set(&[("a", "old a")]), None, &log, now - 65 * 60_000);
        let (cold, _) = hold(set(&[("a", "new a")]), None, &log, now);
        assert_eq!(
            descs(&cold),
            [("a".into(), "new a".into())],
            "no ping: cold"
        );

        let dir = scratch("ping2");
        let log = chat(&dir, now, 70 * 60_000);
        hold(set(&[("a", "old a")]), None, &log, now - 65 * 60_000);
        let ask = dir.join("ask").join(log.file_stem().unwrap());
        std::fs::create_dir_all(&ask).unwrap();
        std::fs::write(
            ask.join(crate::keep_warm::PINGS_FILE),
            format!(
                "{}\n",
                json!({"sent_ms": now - 5 * 60_000, "cache_read": 1000, "cache_write": 0,
                       "input": 0, "output": 1, "context": 1010, "hit": true})
            ),
        )
        .unwrap();
        let (warm, _) = hold(set(&[("a", "new a")]), None, &log, now);
        assert_eq!(descs(&warm), [("a".into(), "old a".into())]);
    }

    /// The first build after this ships, on a warm chat with no hold: the
    /// two tools item 1267 changed go out as they were before it, so the
    /// install breaks no warm cache; cold, they go out new.
    #[test]
    fn a_warm_chat_with_no_hold_keeps_the_pre_1267_chat_tools() {
        let dir = scratch("legacy");
        let now = 1_800_000_000_000;
        let log = chat(&dir, now, 5 * 60_000);
        let dirs = crate::tools::ChatDirs {
            active: dir.clone(),
            all: Vec::new(),
        };
        let fresh: Vec<Box<dyn Tool>> = vec![
            Box::new(crate::tools::SearchChats::new(dirs.clone())),
            Box::new(crate::tools::ReadChat::new(dirs)),
            Box::new(Fake("other", "same")),
        ];
        let (served, _) = hold(fresh, None, &log, now);
        let defs: Vec<ToolDef> = served.iter().map(|t| t.def()).collect();
        assert!(
            !defs[0].description.contains("aside"),
            "{}",
            defs[0].description
        );
        assert!(
            defs[0]
                .description
                .ends_with("cite the chat by its title and date.")
        );
        assert!(
            !defs[1].description.contains("aside"),
            "{}",
            defs[1].description
        );
        assert!(defs[1].input_schema["properties"].get("aside").is_none());
        assert!(
            defs[1].input_schema["properties"]
                .get("neighbours")
                .is_some()
        );
        assert_eq!(defs[2].description, "same");
        let held = load(&file_for(&dir, &log.file_stem().unwrap().to_string_lossy())).unwrap();
        assert!(!held.defs["read_chat"].description.contains("aside"));
    }

    /// A compaction after the hold was taken is a cold moment he chose.
    #[test]
    fn a_compaction_since_the_hold_takes_the_new_tools() {
        let dir = scratch("compact");
        let now = 1_800_000_000_000;
        let (mut s, log) = chat_session(&dir, now, 5 * 60_000);
        hold(set(&[("a", "old a")]), None, &log, now - 60_000);
        s.record(SessionEvent::Compaction {
            summary: "summary".into(),
            at: chrono::DateTime::from_timestamp_millis(now - 30_000).unwrap(),
        });
        let (served, _) = hold(set(&[("a", "new a")]), None, &log, now);
        assert_eq!(descs(&served), [("a".into(), "new a".into())]);
    }
}
