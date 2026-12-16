//! The away server keeps Mac chats warm while the Mac is closed (nightshift
//! item 1063b, 2026-12-01; research `1053-keep-warm-from-fly-2026-11-30.md`,
//! design (d), proven for a ping by T2').
//!
//! **What it is.** [`crate::keep_warm`] keeps a chat's 1-hour cache alive
//! with a small ping every 55 minutes — but only while the Mac is awake.
//! Here the Mac hands the away server (Fly) a **warm kit** for each chat it
//! is keeping warm: a copy of the chat's Claude Code session file, the
//! ping's exact command line, the reply's facts, the schedule in force
//! (policy, hold, switch), his auto-compact switches and the Mac's CLI
//! version ([`Kit`]). While the Mac is silent the server runs the same
//! schedule ([`crate::keep_warm::step`]) over its kits
//! ([`crate::fly_warm_server`]); when the Mac is back it pulls the
//! server's ping lines into the chat's `keep-warm.jsonl`, marked as Fly's
//! ([`crate::keep_warm::Registry::fly_pinged`]).
//!
//! **One writer per chat.** The Mac says it is here with every request
//! (`sync::lease::mac_seen`, the presence signal item 781 built) and, while
//! the server holds a kit, a heartbeat every [`HEARTBEAT_MS`]
//! (`POST /api/sync/warm/here`). The server pings only once the Mac has
//! been silent for [`AWAY_AFTER_MS`]; the Mac pings a chat the server
//! holds only while its last answered heartbeat is under [`FRESH_MS`] old
//! — so after a sleep its first act is a heartbeat, which stops the
//! server (a ping in flight there is cancelled) and brings its lines down.
//! When the server cannot be reached the Mac asks for [`ASK_MS`], then
//! pings as it always did: the one case two pings are possible is a Mac
//! that reaches Anthropic but not its own server.
//!
//! **Off unless he switches it on** ([`SWITCH_FILE`], default off): with
//! it off no kit, heartbeat or pull is ever sent, and the Mac behaves
//! exactly as before this module. A server from an older build answers 404
//! and is treated the same way.
//!
//! This file is the wire's types, the switch, and the Mac's half of each
//! call; the desktop shell (`apps/desktop/src-tauri/src/fly_warm.rs`)
//! decides when.

use crate::agent::AgentSpec;
use crate::agent::fork::ForkSpec;
use crate::hold_policy::Rule;
use crate::keep_warm::{Hold, KitFacts, Mode, PingLine, Policy, Reply};
use crate::sync::Client;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// [`PingLine::by`] for a ping the away server sent.
pub const BY_FLY: &str = "fly";
/// His switch for the whole Fly half, in the config directory:
/// `{"on": bool}`. No file reads as **off**.
pub const SWITCH_FILE: &str = "fly-warm.json";
/// The Mac's heartbeat while the server holds a kit.
pub const HEARTBEAT_MS: i64 = 45_000;
/// The server takes the Mac for away after this much silence (three
/// missed heartbeats and a margin). A ping is due 55 minutes after the
/// last read and the cache lives 60, so a Mac that closed just before its
/// own ping still leaves the server over two minutes. One that went quiet
/// later without pinging left it none (item 1196), so the server also
/// pings at `fly_warm_server::LAST_CALL_MS` whatever the Mac's presence.
pub const AWAY_AFTER_MS: i64 = 150_000;
/// The Mac pings a chat the server holds only while its last answered
/// heartbeat is this fresh — under [`AWAY_AFTER_MS`] by a minute, so the
/// server cannot have started.
pub const FRESH_MS: i64 = 90_000;
/// How long the Mac keeps asking a server that does not answer before it
/// pings anyway (as it did before this module).
pub const ASK_MS: i64 = 60_000;
/// The placeholder in [`Kit::fly_argv`] the server replaces with the
/// folder its stub recordings were staged into.
pub const STUBS_SLOT: &str = "{{NIGHTLOOM_STUBS}}";

#[derive(Serialize, Deserialize, Default)]
struct SwitchFile {
    on: bool,
}

/// His switch: off with no file, or none that parses.
pub fn load_switch(config_dir: Option<&Path>) -> bool {
    config_dir
        .and_then(|d| std::fs::read_to_string(d.join(SWITCH_FILE)).ok())
        .and_then(|t| serde_json::from_str::<SwitchFile>(&t).ok())
        .is_some_and(|f| f.on)
}

pub fn save_switch(config_dir: &Path, on: bool) -> Result<(), String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let path = config_dir.join(SWITCH_FILE);
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string(&SwitchFile { on }).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Where a kit's file belongs on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    /// The chat's CLI session file: `<home>/.claude/projects/<dir>/<id>.jsonl`.
    Session,
    /// A config file under the Mac's home, by its path there.
    Home,
    /// A file of the chat's folder, by its path there.
    Work,
    /// An MCP server's recorded answers, replayed by `nightloom mcp-stub`.
    Stub,
}

impl FileKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Home => "home",
            Self::Work => "work",
            Self::Stub => "stub",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Session, Self::Home, Self::Work, Self::Stub]
            .into_iter()
            .find(|k| k.as_str() == s)
    }
}

/// One file of a kit, as the manifest names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitFile {
    pub kind: FileKind,
    /// Relative, `/`-separated, [`crate::sync::manifest::safe_rel`].
    pub rel: String,
    pub sha256: String,
    pub len: u64,
}

/// The schedule's numbers and rule, as the Mac runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitPolicy {
    pub every_ms: i64,
    pub cap_ms: i64,
    pub min_context: u64,
    pub rule: Rule,
}

impl KitPolicy {
    pub fn of(p: &Policy) -> Self {
        Self {
            every_ms: p.every_ms,
            cap_ms: p.cap_ms,
            min_context: p.min_context,
            rule: p.rule,
        }
    }

    pub fn policy(&self) -> Policy {
        Policy {
            every_ms: self.every_ms,
            cap_ms: self.cap_ms,
            min_context: self.min_context,
            rule: self.rule,
            rule_id: "kit",
            sleep: self.rule.sleep(),
        }
    }
}

/// [`Reply`], on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitReply {
    pub sent_ms: i64,
    pub context: u64,
    pub one_hour: bool,
}

impl KitReply {
    pub fn of(r: &Reply) -> Self {
        Self {
            sent_ms: r.sent_ms,
            context: r.context,
            one_hour: r.one_hour,
        }
    }

    pub fn reply(&self) -> Reply {
        Reply {
            sent_ms: self.sent_ms,
            context: self.context,
            one_hour: self.one_hour,
        }
    }
}

/// His auto-compact switches for the chat when the kit was made, and what
/// "the chat has not moved" is checked against when a compaction made on
/// the server comes back ([`crate::fly_compact`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KitCompact {
    /// The Fly compaction may run for this chat: his Settings switch on,
    /// the chat not marked "never", and the Mac's own rule allows it.
    #[serde(default)]
    pub on: bool,
    /// The floor in tokens (175k for Opus and unknown models; his tuned
    /// Opus floor since item 1246).
    #[serde(default)]
    pub floor: u64,
    /// His Settings → Tuning floors when the kit was made (item 1246): the
    /// server applies them to the kit's model. Absent from a Mac build
    /// before 1246; the server then uses its built-in floors. An older
    /// server ignores the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floors: Option<KitFloors>,
    /// Replies in the chat's log when the kit was made.
    #[serde(default)]
    pub replies: usize,
    /// His messages in the chat's log when the kit was made.
    #[serde(default)]
    pub his_messages: usize,
    /// Whatever else the compaction needs (the model, the ledger's
    /// request), owned by [`crate::fly_compact`].
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub extra: serde_json::Value,
}

/// His auto-compact floors as the kit carries them (item 1246).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitFloors {
    pub opus: u64,
    pub fable: u64,
    pub sonnet_never: bool,
}

impl KitFloors {
    pub fn of(t: &crate::tuning::Tuning) -> Self {
        Self {
            opus: t.opus_floor,
            fable: t.fable_floor,
            sonnet_never: t.sonnet_never,
        }
    }

    /// The floor for `model` by these numbers ([`crate::tuning::Tuning::floor_for`]).
    pub fn floor_for(&self, model: Option<&str>) -> Option<u64> {
        crate::tuning::Tuning {
            opus_floor: self.opus,
            fable_floor: self.fable,
            sonnet_never: self.sonnet_never,
            ..crate::tuning::Tuning::default()
        }
        .floor_for(model)
    }
}

/// A warm kit: everything the server needs to send one chat's ping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kit {
    pub chat: String,
    /// The chat's keep-warm folder on the Mac (`…/ask/<chat>`), so a Mac
    /// that restarted knows where the server's lines go.
    pub ask_dir: String,
    /// The CLI session the ping forks, and the folder its file lives in
    /// under `~/.claude/projects/`.
    pub session_id: String,
    pub session_dir: String,
    /// The Mac's home, user and shell: the ping runs with them, so the
    /// request's stored paths match (T1: the prefix holds the home path).
    pub home: String,
    pub user: String,
    #[serde(default)]
    pub shell: Option<String>,
    /// The chat's folder: the ping's working directory.
    pub workspace: String,
    /// The ping's command line as the Mac runs it.
    pub argv: Vec<String>,
    /// The same with every MCP server replaced by a stub of its recorded
    /// answers ([`STUBS_SLOT`] for the recordings' folder). Without it —
    /// and without [`Self::env_ready`] — the server never pings.
    #[serde(default)]
    pub fly_argv: Option<Vec<String>>,
    pub env: Vec<(String, String)>,
    pub env_remove: Vec<String>,
    #[serde(default)]
    pub model: Option<String>,
    pub reply: KitReply,
    /// When the cache was last read on the Mac, if after the reply.
    #[serde(default)]
    pub touched_ms: Option<i64>,
    /// Item 1270: an aside restarted the run after the reply: the cap and
    /// the sleep rule count from it ([`crate::keep_warm::run_reply`]). A server
    /// older than 1270 ignores it and counts from the reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_from_ms: Option<i64>,
    pub mode: Mode,
    #[serde(default)]
    pub hold: Option<Hold>,
    pub policy: KitPolicy,
    /// The Mac's offset from UTC, seconds east: the sleep rule counts in
    /// his local hours, so a server on another clock refuses to ping.
    pub utc_offset_s: i32,
    /// The Mac's `claude --version`. A server on another version refuses
    /// to ping: its request would not match, and would rewrite the cache.
    pub cli_version: String,
    /// The Mac vouches that the kit carries what the prefix needs: his
    /// config files and a stub for every MCP server the chat loads.
    #[serde(default)]
    pub env_ready: bool,
    #[serde(default)]
    pub compact: KitCompact,
    pub files: Vec<KitFile>,
    pub pushed_ms: i64,
}

/// Why a chat gets no kit. Each is a chat the Mac alone keeps warm.
pub fn eligible(spec: &AgentSpec, home: &Path) -> Result<(), &'static str> {
    if spec.incognito {
        return Err("incognito chats never leave the Mac");
    }
    if spec.no_session_persistence {
        return Err("an ephemeral chat has no session to copy");
    }
    if spec.resume.is_none() {
        return Err("no Claude Code session");
    }
    if spec.claude_ai_connectors {
        return Err("the chat uses claude.ai connectors, which the server cannot match");
    }
    if !spec.use_subscription {
        // Review fix 5: the server pings on his subscription login; a chat
        // whose Mac pings use an API key keeps its cache under the key's
        // organisation, so the server's first ping would miss and stop every
        // chat's server pings.
        return Err("the chat runs on an API key, and the server pings on his subscription");
    }
    if !spec.workspace.is_absolute() || !spec.workspace.starts_with(home) {
        return Err("the chat's folder is outside his home");
    }
    Ok(())
}

/// What the Mac knows when it makes a kit.
pub struct KitInput<'a> {
    pub chat: &'a str,
    pub facts: &'a KitFacts,
    pub policy: &'a Policy,
    pub command: &'a ForkSpec,
    /// The session file on the Mac, with its hash and length.
    pub session_file: &'a Path,
    pub session: (String, u64),
    pub home: &'a Path,
    pub user: &'a str,
    pub shell: Option<String>,
    pub utc_offset_s: i32,
    pub cli_version: &'a str,
    pub compact: KitCompact,
    /// The config files and stubs ([`crate::fly_warm_env`]), and the
    /// stubbed command line; `None` when they could not be made.
    pub env: Option<(Vec<KitFile>, Vec<String>)>,
    pub now_ms: i64,
}

/// The kit for a chat, or why it gets none.
pub fn build_kit(i: KitInput<'_>) -> Result<Kit, String> {
    eligible(&i.facts.spec, i.home).map_err(str::to_string)?;
    let session_id = i
        .facts
        .spec
        .resume
        .clone()
        .ok_or("no Claude Code session")?;
    let session_dir = i
        .session_file
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or("the session file has no folder")?;
    let mut files = vec![KitFile {
        kind: FileKind::Session,
        rel: format!("{session_id}.jsonl"),
        sha256: i.session.0,
        len: i.session.1,
    }];
    let (env_ready, fly_argv) = match i.env {
        Some((more, argv)) => {
            files.extend(more);
            (true, Some(argv))
        }
        None => (false, None),
    };
    Ok(Kit {
        chat: i.chat.to_string(),
        ask_dir: i.facts.dir.to_string_lossy().into_owned(),
        session_id,
        session_dir,
        home: i.home.to_string_lossy().into_owned(),
        user: i.user.to_string(),
        shell: i.shell,
        workspace: i.command.workspace.to_string_lossy().into_owned(),
        argv: i.command.argv.clone(),
        fly_argv,
        env: i.command.env.clone(),
        env_remove: i.command.env_remove.clone(),
        model: i.facts.spec.model.clone(),
        reply: KitReply::of(&i.facts.reply),
        touched_ms: i.facts.touched_ms.filter(|t| *t > i.facts.reply.sent_ms),
        run_from_ms: i.facts.run_from_ms.filter(|t| *t > i.facts.reply.sent_ms),
        mode: i.facts.mode,
        hold: i.facts.hold,
        policy: KitPolicy::of(i.policy),
        utc_offset_s: i.utc_offset_s,
        cli_version: i.cli_version.to_string(),
        env_ready,
        compact: i.compact,
        files,
        pushed_ms: i.now_ms,
    })
}

/// `POST /sync/warm/kit`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KitPut {
    pub kit: Kit,
    /// His switch was just turned on: a stop the server set after a miss
    /// is lifted.
    #[serde(default)]
    pub rearm: bool,
}

/// Its answer: the files the server does not have yet.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KitNeed {
    pub need: Vec<KitFile>,
}

/// `POST /sync/warm/touch`: the Mac's own ping read the cache.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Touch {
    pub chat: String,
    pub reply_sent_ms: i64,
    pub touched_ms: i64,
}

/// `POST /sync/warm/claim`: the Mac asks before its own ping of a chat
/// the server holds; the answer is [`Claimed`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claim {
    pub chat: String,
}

/// The server's answer to a [`Claim`]: `ok` = the Mac may ping (the
/// server now counts its schedule from this moment).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Claimed {
    pub ok: bool,
}

/// `POST /sync/warm/release`: these chats are the Mac's alone again (he
/// sent, switched keep-warm off, closed the tab, deleted the chat).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    pub chats: Vec<String>,
}

/// One kit in the heartbeat's answer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HereKit {
    pub chat: String,
    pub ask_dir: String,
    pub reply_sent_ms: i64,
    /// Every file arrived; the server would ping it.
    pub armed: bool,
    /// Why the server will not ping it, when it will not.
    #[serde(default)]
    pub refused: Option<String>,
    /// Every ping the server sent for this kit.
    #[serde(default)]
    pub pings: Vec<PingLine>,
    /// A compaction the server made for the chat, waiting for the Mac
    /// ([`crate::fly_compact`]); its files come down on their own routes.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub compaction: serde_json::Value,
}

/// `POST /sync/warm/here`'s answer: the heartbeat, and the pull.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Here {
    /// The server's own switch (`NIGHTLOOM_FLY_WARM=1` in `fly.toml`).
    pub enabled: bool,
    /// The server stopped all its pings (a ping missed) and why; lifted
    /// by [`KitPut::rearm`].
    #[serde(default)]
    pub stopped: Option<String>,
    /// The server's `claude --version`.
    #[serde(default)]
    pub cli_version: Option<String>,
    #[serde(default)]
    pub kits: Vec<HereKit>,
}

/// The server has no warm routes: an older build. The Mac then behaves as
/// with the switch off.
pub fn server_is_old(err: &str) -> bool {
    err.contains("has no sync routes")
}

/// The server has the warm routes but its own switch is off
/// (`NIGHTLOOM_FLY_WARM` unset: `Refuse::Off`, a 503). The Mac then
/// behaves as with its switch off.
pub fn server_is_off(err: &str) -> bool {
    err.contains("answered 503")
}

/// The away server's client, from `<config>/away.json`'s `url` and the
/// away token (as `sync::lease::MacAway::load` reads them) — `None` while
/// no server is set up (no URL, or no token). The token goes only into
/// the client.
pub fn away_client(config: &Path) -> Option<Result<Client, String>> {
    #[derive(Deserialize, Default)]
    struct AwayUrl {
        #[serde(default)]
        url: String,
    }
    let file: AwayUrl = std::fs::read(config.join("away.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if file.url.trim().is_empty() {
        return None;
    }
    let token = crate::sync::read_away_token(config)?;
    Some(Client::new(&file.url, &token))
}

impl Client {
    /// Send the kit's manifest; the answer names the files to send.
    pub async fn warm_kit(&self, put: &KitPut) -> Result<KitNeed, String> {
        self.post_json("warm/kit", put).await
    }

    pub async fn warm_file(&self, chat: &str, f: &KitFile, body: Vec<u8>) -> Result<(), String> {
        let rel: Vec<String> = f.rel.split('/').map(crate::sync::encode_segment).collect();
        self.put_bytes(
            &format!("warm/files/{chat}/{}/{}", f.kind.as_str(), rel.join("/")),
            &f.sha256,
            body,
        )
        .await
    }

    pub async fn warm_touch(&self, t: &Touch) -> Result<(), String> {
        self.post_empty("warm/touch", t).await
    }

    /// Ask before the Mac's own ping of a held chat ([`Claim`]).
    pub async fn warm_claim(&self, chat: &str) -> Result<bool, String> {
        let c: Claimed = self
            .post_json(
                "warm/claim",
                &Claim {
                    chat: chat.to_string(),
                },
            )
            .await?;
        Ok(c.ok)
    }

    pub async fn warm_release(&self, chats: &[String]) -> Result<(), String> {
        self.post_empty(
            "warm/release",
            &Release {
                chats: chats.to_vec(),
            },
        )
        .await
    }

    /// The heartbeat: the Mac is here; what did the server do meanwhile.
    pub async fn warm_here(&self) -> Result<Here, String> {
        self.post_json("warm/here", &serde_json::json!({})).await
    }
}

/// Send `kit` whole: the manifest, then each file the server asks for,
/// read from `sources` (same order and length as `kit.files`).
pub async fn push(
    client: &Client,
    kit: &Kit,
    sources: &[PathBuf],
    rearm: bool,
) -> Result<usize, String> {
    let need = client
        .warm_kit(&KitPut {
            kit: kit.clone(),
            rearm,
        })
        .await?
        .need;
    let mut sent = 0;
    for f in &need {
        let Some(i) = kit.files.iter().position(|k| k == f) else {
            continue;
        };
        let path = sources.get(i).ok_or("a kit file has no source")?.clone();
        let body = tokio::task::spawn_blocking(move || std::fs::read(path))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("could not read a kit file: {e}"))?;
        if body.len() as u64 != f.len || crate::sync::manifest::sha256_hex(&body) != f.sha256 {
            // The chat moved on while the kit was going up: the next
            // reply's kit replaces this one.
            return Err("a kit file changed while it was being sent".into());
        }
        client.warm_file(&kit.chat, f, body).await?;
        sent += 1;
    }
    Ok(sent)
}

// Fly runs on a Linux server for a Mac's chats: Unix paths throughout (item 1163: Windows CI).
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_off_until_he_turns_it_on() {
        let d = std::env::temp_dir().join(format!("nl-1063b-switch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(!load_switch(Some(&d)), "no file is off");
        assert!(!load_switch(None));
        save_switch(&d, true).unwrap();
        assert!(load_switch(Some(&d)));
        save_switch(&d, false).unwrap();
        assert!(!load_switch(Some(&d)));
        std::fs::write(d.join(SWITCH_FILE), "not json").unwrap();
        assert!(!load_switch(Some(&d)), "a broken file is off");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn no_away_url_or_no_token_is_no_server() {
        let d = std::env::temp_dir().join(format!("nl-1063-away-client-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("remote")).unwrap();
        assert!(away_client(&d).is_none(), "no away.json");
        std::fs::write(d.join("away.json"), r#"{"url":""}"#).unwrap();
        assert!(away_client(&d).is_none(), "sync off");
        std::fs::write(d.join("away.json"), r#"{"url":"https://x.example"}"#).unwrap();
        assert!(away_client(&d).is_none(), "no token file");
        std::fs::write(crate::sync::away_token_path(&d), "t\n").unwrap();
        assert!(matches!(away_client(&d), Some(Ok(_))));
        assert!(server_is_off("the away server answered 503: off"));
        assert!(!server_is_off("the away server answered 500: x"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_ordinary_chats_under_his_home_get_a_kit() {
        let home = Path::new("/Users/someone");
        let mut spec = AgentSpec::new("/Users/someone/work");
        spec.resume = Some("s1".into());
        assert_eq!(eligible(&spec, home), Ok(()));
        let mut s = spec.clone();
        s.incognito = true;
        assert!(eligible(&s, home).unwrap_err().contains("incognito"));
        let mut s = spec.clone();
        s.no_session_persistence = true;
        assert!(eligible(&s, home).unwrap_err().contains("ephemeral"));
        let mut s = spec.clone();
        s.resume = None;
        assert!(eligible(&s, home).is_err(), "Codex and new chats have none");
        let mut s = spec.clone();
        s.claude_ai_connectors = true;
        assert!(eligible(&s, home).unwrap_err().contains("connectors"));
        let mut s = spec.clone();
        s.use_subscription = false;
        assert!(eligible(&s, home).unwrap_err().contains("API key"));
        let mut s = spec.clone();
        s.workspace = "/private/tmp/x".into();
        assert!(eligible(&s, home).unwrap_err().contains("outside"));
    }

    #[test]
    fn the_policy_and_reply_survive_the_wire() {
        let p = Policy {
            rule: Rule::SleepCut(crate::hold_policy::Sleep { start: 1, end: 9 }),
            ..Policy::default()
        };
        let k = KitPolicy::of(&p);
        let back: KitPolicy = serde_json::from_str(&serde_json::to_string(&k).unwrap()).unwrap();
        assert_eq!(back, k);
        let q = back.policy();
        assert_eq!(
            (q.every_ms, q.cap_ms, q.min_context, q.rule),
            (p.every_ms, p.cap_ms, p.min_context, p.rule)
        );
        assert_eq!(q.sleep, p.rule.sleep());
        let r = Reply {
            sent_ms: 5,
            context: 200_000,
            one_hour: true,
        };
        assert_eq!(KitReply::of(&r).reply(), r);
    }
}
