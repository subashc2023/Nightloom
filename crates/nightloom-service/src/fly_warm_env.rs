//! What a warm kit must carry beyond the session file so the away
//! server's ping sends the Mac's request (nightshift item 1063b; T1's
//! five points in `1053-keep-warm-from-fly-2026-11-30.md`): his Claude
//! Code config files, and a recorded stub for every MCP server the chat
//! loads, with the ping's command line rewritten to run the stubs.
//!
//! [`prepare`] is the Mac's half; `nightloom mcp-stub` ([`replay`])
//! replays a recording on the server. Until [`prepare`] answers `Ok`, a
//! kit goes up with `env_ready: false` and the server never pings it
//! ([`crate::fly_warm_server`]'s guard).
//!
//! **What goes** (each file at its path on the Mac, so the request's
//! paths match):
//!
//! - *Home* (relative to his home; every one passes [`home_allowed`] and
//!   [`kit_rel`], and one that does not is skipped, never an error):
//!   `~/.claude/CLAUDE.md` and every file it imports with `@`;
//!   `settings.json`; `agents/`, `skills/`, `commands/`, `rules/`,
//!   `output-styles/`, `hooks/`; every file a settings hook names under
//!   his home; the enabled plugins (their install folders, the install
//!   list and their marketplace's `marketplace.json`); the chat's project
//!   memory; a `CLAUDE.md`/`CLAUDE.local.md` of each folder from the
//!   chat's up to his home and of each `--add-dir`; Nightloom's vault when
//!   the chat has it as an `--add-dir`; and a **sanitised
//!   `~/.claude.json`** ([`sanitize_claude_json`]).
//! - *Work* (relative to the chat's folder): `CLAUDE.md`,
//!   `CLAUDE.local.md`, the files they import from inside the folder,
//!   `.claude/**` and a sanitised `.mcp.json`.
//! - *Stub* (`<sha256>.jsonl`): one recording per MCP server ([`record`]).
//!
//! Skipped everywhere: `node_modules`, `.git`, `__pycache__`, `.venv`,
//! `worktrees`, logs, binaries, anything over 1 MB, any name that looks
//! like a secret; the whole set is capped at 30 MB.
//!
//! **Cheap when nothing changed.** File hashes are kept in `scratch` by
//! path, length and modification time; a recording is kept a day per
//! server command line (a failure too), so a server is spawned at most
//! once a day.
//!
//! **Never logged:** a server's `env`, headers or URL. An error names the
//! server, never its configuration.

use crate::agent::fork::ForkSpec;
use crate::fly_warm::{FileKind, KitFile, STUBS_SLOT};
use crate::fly_warm_server::{home_allowed, kit_rel};
use crate::sync::manifest::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// The extra files of a kit and the stubbed command line.
#[derive(Debug, Clone, Default)]
pub struct Env {
    /// Each file with where it is on the Mac.
    pub files: Vec<(KitFile, PathBuf)>,
    /// The ping's argv with every MCP server a stub
    /// ([`crate::fly_warm::STUBS_SLOT`] for the recordings' folder).
    pub fly_argv: Vec<String>,
}

/// One file over this is skipped.
pub const MAX_FILE: u64 = 1024 * 1024;
/// The whole set over this fails `prepare`.
pub const MAX_TOTAL: u64 = 30 * 1024 * 1024;
/// A recording is made at most this often per server.
pub const RECORD_EVERY_MS: i64 = 24 * 60 * 60 * 1000;
/// The longest one server's recording may take.
pub const RECORD_WALL: Duration = Duration::from_secs(20);
/// The MCP protocol version Claude Code 2.1.334 offers (the
/// `LATEST_PROTOCOL_VERSION` of its bundled SDK, read from the binary on
/// 2026-12-02).
pub const PROTOCOL_VERSION: &str = "2025-11-25";
/// The methods a recording asks, after `initialize`.
pub const RECORDED: [&str; 4] = [
    "tools/list",
    "prompts/list",
    "resources/list",
    "resources/templates/list",
];
/// The binary on the server that replays a recording.
pub const STUB_BIN: &str = "nightloom";

// ---------------------------------------------------------------------------
// JSON that keeps its key order. The CLI sends a tool's schema in the order
// the server wrote it, so a stub must answer in the same order, and a
// rewritten config must list its servers in the order the Mac's did —
// `serde_json::Value` (no `preserve_order` here) would sort both.

#[derive(Debug, Clone, PartialEq)]
pub enum OJson {
    Null,
    Bool(bool),
    Num(serde_json::Number),
    Str(String),
    Arr(Vec<OJson>),
    Obj(Vec<(String, OJson)>),
}

impl OJson {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(bytes).map_err(|e| e.to_string())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    pub fn get(&self, key: &str) -> Option<&OJson> {
        match self {
            Self::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut OJson> {
        match self {
            Self::Obj(m) => m.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn entries(&self) -> &[(String, OJson)] {
        match self {
            Self::Obj(m) => m,
            _ => &[],
        }
    }

    /// The plain value, for reading (key order lost).
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    fn obj(pairs: Vec<(&str, OJson)>) -> Self {
        Self::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    fn s(v: &str) -> Self {
        Self::Str(v.to_string())
    }
}

impl Serialize for OJson {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self {
            Self::Null => s.serialize_unit(),
            Self::Bool(b) => s.serialize_bool(*b),
            Self::Num(n) => n.serialize(s),
            Self::Str(v) => s.serialize_str(v),
            Self::Arr(a) => {
                let mut seq = s.serialize_seq(Some(a.len()))?;
                for x in a {
                    seq.serialize_element(x)?;
                }
                seq.end()
            }
            Self::Obj(m) => {
                let mut map = s.serialize_map(Some(m.len()))?;
                for (k, v) in m {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for OJson {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = OJson;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<OJson, E> {
                Ok(OJson::Null)
            }
            fn visit_none<E>(self) -> Result<OJson, E> {
                Ok(OJson::Null)
            }
            fn visit_bool<E>(self, b: bool) -> Result<OJson, E> {
                Ok(OJson::Bool(b))
            }
            fn visit_i64<E>(self, n: i64) -> Result<OJson, E> {
                Ok(OJson::Num(n.into()))
            }
            fn visit_u64<E>(self, n: u64) -> Result<OJson, E> {
                Ok(OJson::Num(n.into()))
            }
            fn visit_f64<E>(self, n: f64) -> Result<OJson, E> {
                Ok(serde_json::Number::from_f64(n).map_or(OJson::Null, OJson::Num))
            }
            fn visit_str<E>(self, s: &str) -> Result<OJson, E> {
                Ok(OJson::Str(s.to_string()))
            }
            fn visit_string<E>(self, s: String) -> Result<OJson, E> {
                Ok(OJson::Str(s))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut a: A) -> Result<OJson, A::Error> {
                let mut v = Vec::new();
                while let Some(x) = a.next_element()? {
                    v.push(x);
                }
                Ok(OJson::Arr(v))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut a: A) -> Result<OJson, A::Error> {
                let mut v = Vec::new();
                while let Some((k, x)) = a.next_entry::<String, OJson>()? {
                    v.push((k, x));
                }
                Ok(OJson::Obj(v))
            }
        }
        d.deserialize_any(V)
    }
}

// ---------------------------------------------------------------------------
// Recordings and their replay.

/// One line of a recording: a method's answer, and for a paged list the
/// cursor it was asked with.
#[derive(Debug, Clone, PartialEq)]
pub struct RecLine {
    pub method: String,
    pub cursor: Option<String>,
    /// `("result", …)` or `("error", …)`.
    pub answer: (String, OJson),
}

impl RecLine {
    fn to_ojson(&self) -> OJson {
        let mut m = vec![("method".to_string(), OJson::s(&self.method))];
        if let Some(c) = &self.cursor {
            m.push(("cursor".into(), OJson::s(c)));
        }
        m.push(self.answer.clone());
        OJson::Obj(m)
    }

    fn of(o: &OJson) -> Option<Self> {
        let method = o.get("method")?.as_str()?.to_string();
        let cursor = o.get("cursor").and_then(|c| c.as_str()).map(str::to_string);
        let answer = ["result", "error"]
            .into_iter()
            .find_map(|k| o.get(k).map(|v| (k.to_string(), v.clone())))?;
        Some(Self {
            method,
            cursor,
            answer,
        })
    }
}

/// A recording's bytes: one JSON line per answer, in the order asked.
pub fn recording_bytes(lines: &[RecLine]) -> Vec<u8> {
    let mut out = Vec::new();
    for l in lines {
        out.extend(l.to_ojson().to_bytes());
        out.push(b'\n');
    }
    out
}

pub fn parse_recording(bytes: &[u8]) -> Vec<RecLine> {
    bytes
        .split(|b| *b == b'\n')
        .filter_map(|l| OJson::parse(l).ok())
        .filter_map(|o| RecLine::of(&o))
        .collect()
}

fn rpc_answer(id: &OJson, answer: (String, OJson)) -> OJson {
    OJson::Obj(vec![
        ("jsonrpc".into(), OJson::s("2.0")),
        ("id".into(), id.clone()),
        answer,
    ])
}

fn rpc_error(code: i64, message: &str) -> (String, OJson) {
    (
        "error".into(),
        OJson::obj(vec![
            ("code", OJson::Num(code.into())),
            ("message", OJson::s(message)),
        ]),
    )
}

/// `nightloom mcp-stub`: answer each request on `input` with the recorded
/// answer for its method (and cursor), under the request's id; an
/// unrecorded method is `-32601` (`ping` is `{}`, as the protocol
/// requires); notifications and lines that are not JSON are ignored.
/// Returns at the end of `input`.
pub fn replay(
    recording: &[u8],
    input: impl BufRead,
    mut output: impl Write,
) -> std::io::Result<()> {
    let rec = parse_recording(recording);
    for line in input.lines() {
        let line = line?;
        let Ok(msg) = OJson::parse(line.as_bytes()) else {
            continue;
        };
        let (Some(id), Some(method)) = (msg.get("id"), msg.get("method").and_then(|m| m.as_str()))
        else {
            continue;
        };
        let cursor = msg
            .get("params")
            .and_then(|p| p.get("cursor"))
            .and_then(|c| c.as_str());
        let found = rec
            .iter()
            .find(|r| r.method == method && r.cursor.as_deref() == cursor)
            .map(|r| r.answer.clone());
        let answer = match found {
            Some(a) => a,
            None if method == "ping" => ("result".into(), OJson::Obj(vec![])),
            None => rpc_error(-32601, "not recorded"),
        };
        output.write_all(&rpc_answer(id, answer).to_bytes())?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}

/// Where `nightloom mcp-stub <arg>` finds its recording: the path, if it
/// is a file; else, for a bare `<sha256>.jsonl` (the name a config file in
/// the kit gives — it cannot know the server's folder), the server's copy
/// of those bytes, `<NIGHTLOOM_HOME>/warm/blobs/<sha256>`, kept by content,
/// so any kit's copy is the same.
pub fn stub_source(arg: &str, nightloom_home: Option<&Path>) -> Option<PathBuf> {
    let p = PathBuf::from(arg);
    if p.is_file() {
        return Some(p);
    }
    let name = p.file_name()?.to_str()?;
    let sha = name.strip_suffix(".jsonl")?;
    if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let blob = nightloom_home?
        .join(crate::fly_warm_server::DIR)
        .join("blobs")
        .join(sha);
    blob.is_file().then_some(blob)
}

/// A stdio server's launch: what [`record`] runs. `env` is only ever
/// passed to the process and hashed, never logged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Launch {
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
}

fn line_of(o: &OJson) -> Vec<u8> {
    let mut b = o.to_bytes();
    b.push(b'\n');
    b
}

fn request(id: i64, method: &str, params: OJson) -> OJson {
    OJson::obj(vec![
        ("jsonrpc", OJson::s("2.0")),
        ("id", OJson::Num(id.into())),
        ("method", OJson::s(method)),
        ("params", params),
    ])
}

/// The `initialize` params the recorder sends, shaped as Claude Code's.
pub fn initialize_params(cli_version: &str) -> OJson {
    OJson::obj(vec![
        ("protocolVersion", OJson::s(PROTOCOL_VERSION)),
        (
            "capabilities",
            OJson::obj(vec![
                ("roots", OJson::Obj(vec![])),
                ("elicitation", OJson::Obj(vec![])),
            ]),
        ),
        (
            "clientInfo",
            OJson::obj(vec![
                ("name", OJson::s("claude-code")),
                ("title", OJson::s("Claude Code")),
                ("version", OJson::s(cli_version)),
            ]),
        ),
    ])
}

/// Spawn the server, ask `initialize`, send `notifications/initialized`,
/// ask each of [`RECORDED`] (following a list's `nextCursor`), keep each
/// answer, kill it; [`RECORD_WALL`] for the whole. The error names nothing
/// of the server's configuration.
pub fn record(
    launch: &Launch,
    cli_version: &str,
    base_env: &[(String, String)],
) -> Result<Vec<RecLine>, String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(crate::agent::resolve_binary(&launch.command));
    cmd.args(&launch.args)
        .current_dir(&launch.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("PATH", crate::agent::child_path());
    for (k, v) in base_env.iter().chain(launch.env.iter()) {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not start ({})", e.kind()))?;
    let (Some(stdout), Some(mut stdin)) = (child.stdout.take(), child.stdin.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("has no stdio".into());
    };
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + RECORD_WALL;
    let roots = OJson::obj(vec![(
        "roots",
        OJson::Arr(vec![OJson::obj(vec![
            (
                "uri",
                OJson::Str(format!("file://{}", launch.cwd.to_string_lossy())),
            ),
            (
                "name",
                OJson::Str(
                    launch
                        .cwd
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                ),
            ),
        ])]),
    )]);
    let late = |method: &str| format!("did not answer {method} in {}s", RECORD_WALL.as_secs());
    let ask = |stdin: &mut std::process::ChildStdin,
               id: i64,
               method: &str,
               params: OJson|
     -> Result<(String, OJson), String> {
        stdin
            .write_all(&line_of(&request(id, method, params)))
            .and_then(|()| stdin.flush())
            .map_err(|_| "closed its input".to_string())?;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(late(method));
            }
            let line = rx.recv_timeout(left).map_err(|e| match e {
                std::sync::mpsc::RecvTimeoutError::Timeout => late(method),
                std::sync::mpsc::RecvTimeoutError::Disconnected => {
                    format!("exited before answering {method}")
                }
            })?;
            let Ok(msg) = OJson::parse(line.as_bytes()) else {
                continue;
            };
            // A request from the server (roots, ping): answered as the CLI
            // would, then keep waiting.
            if let (Some(sid), Some(m)) =
                (msg.get("id"), msg.get("method").and_then(|m| m.as_str()))
            {
                let answer = match m {
                    "roots/list" => ("result".into(), roots.clone()),
                    "ping" => ("result".into(), OJson::Obj(vec![])),
                    _ => rpc_error(-32601, "not supported"),
                };
                let _ = stdin.write_all(&line_of(&rpc_answer(sid, answer)));
                let _ = stdin.flush();
                continue;
            }
            if msg.get("id") != Some(&OJson::Num(id.into())) {
                continue;
            }
            if let Some(r) = msg.get("result") {
                return Ok(("result".into(), r.clone()));
            }
            if let Some(e) = msg.get("error") {
                return Ok(("error".into(), e.clone()));
            }
        }
    };
    let mut run = || -> Result<Vec<RecLine>, String> {
        let mut out = Vec::new();
        let init = ask(&mut stdin, 0, "initialize", initialize_params(cli_version))?;
        if init.0 != "result" {
            return Err("refused initialize".to_string());
        }
        out.push(RecLine {
            method: "initialize".into(),
            cursor: None,
            answer: init,
        });
        let note = OJson::obj(vec![
            ("jsonrpc", OJson::s("2.0")),
            ("method", OJson::s("notifications/initialized")),
        ]);
        stdin
            .write_all(&line_of(&note))
            .and_then(|()| stdin.flush())
            .map_err(|_| "closed its input".to_string())?;
        let mut id = 1;
        for method in RECORDED {
            let mut cursor: Option<String> = None;
            for _page in 0..20 {
                let params = match &cursor {
                    Some(c) => OJson::obj(vec![("cursor", OJson::s(c))]),
                    None => OJson::Obj(vec![]),
                };
                let answer = ask(&mut stdin, id, method, params)?;
                id += 1;
                let next = (answer.0 == "result")
                    .then(|| answer.1.get("nextCursor").and_then(|c| c.as_str()))
                    .flatten()
                    .map(str::to_string);
                out.push(RecLine {
                    method: method.into(),
                    cursor: cursor.clone(),
                    answer,
                });
                match next {
                    Some(n) if Some(&n) != cursor.as_ref() => cursor = Some(n),
                    _ => break,
                }
            }
        }
        Ok(out)
    };
    let result = run();
    let _ = child.kill();
    let _ = child.wait();
    result
}

// ---------------------------------------------------------------------------
// Config files.

/// A key whose name says it may hold a credential.
fn secret_key(k: &str) -> bool {
    let k = k.to_ascii_lowercase();
    ["token", "secret", "key", "password"]
        .iter()
        .any(|s| k.contains(s))
}

/// A string shaped like an API key.
fn secret_value(s: &str) -> bool {
    s.starts_with("sk-ant-") || s.starts_with("sk-proj-")
}

fn scalar(x: &OJson) -> bool {
    matches!(x, OJson::Num(_) | OJson::Bool(_) | OJson::Null)
}

/// Drop credential-named keys (a number, a switch or null under such a
/// name is a counter or a flag and stays: `lastTotalInputTokens`) unless
/// `keep_names`, and any key-shaped string, at any depth.
fn scrub(v: &mut OJson, keep_names: bool) {
    match v {
        OJson::Obj(m) => {
            m.retain(|(k, x)| {
                !(x.as_str().is_some_and(secret_value)
                    || (!keep_names && secret_key(k) && !scalar(x)))
            });
            for (_, x) in m.iter_mut() {
                scrub(x, keep_names);
            }
        }
        OJson::Arr(a) => {
            a.retain(|x| !x.as_str().is_some_and(secret_value));
            for x in a.iter_mut() {
                scrub(x, keep_names);
            }
        }
        _ => {}
    }
}

/// The stub entry a config file gives a server: `nightloom mcp-stub
/// <arg>` ([`stub_source`]); `type` kept when the original had one.
pub fn stub_entry(original: &OJson, arg: &str) -> OJson {
    let mut m = Vec::new();
    if original.get("type").is_some() {
        m.push(("type".to_string(), OJson::s("stdio")));
    }
    m.push(("command".into(), OJson::s(STUB_BIN)));
    m.push((
        "args".into(),
        OJson::Arr(vec![OJson::s("mcp-stub"), OJson::s(arg)]),
    ));
    OJson::Obj(m)
}

/// A server callback: its replacement entry, or `None` to drop it.
pub type StubFn<'a> = dyn FnMut(&str, &OJson) -> Option<OJson> + 'a;

/// Replace every server of a `mcpServers` map by `stub`'s answer, in order.
fn rewrite_servers(map: &mut OJson, stub: &mut StubFn<'_>) {
    if let OJson::Obj(m) = map {
        let old = std::mem::take(m);
        for (name, entry) in old {
            if let Some(e) = stub(&name, &entry) {
                m.push((name, e));
            }
        }
    }
}

/// `~/.claude.json` as the server gets it: only the `projects` entries of
/// the chat's folder and the folders above it (`keep_project`; the
/// volatile `last…` figures dropped), every `mcpServers` map rewritten by
/// `stub(scope, name, entry)` (`scope` is `user` or `project:<path>`), and
/// every credential gone ([`scrub`]). The cached feature flags (top-level
/// `cached…`) keep their keys — T1's match relied on them — but still lose
/// any key-shaped string.
pub fn sanitize_claude_json(
    bytes: &[u8],
    keep_project: &dyn Fn(&str) -> bool,
    stub: &mut dyn FnMut(&str, &str, &OJson) -> Option<OJson>,
) -> Result<Vec<u8>, String> {
    let mut v = OJson::parse(bytes).map_err(|_| "~/.claude.json does not parse".to_string())?;
    let OJson::Obj(top) = &mut v else {
        return Err("~/.claude.json is not an object".into());
    };
    let mut out = Vec::new();
    for (k, mut x) in std::mem::take(top) {
        if k == "mcpServers" {
            rewrite_servers(&mut x, &mut |n, e| stub("user", n, e));
            scrub(&mut x, false);
        } else if k == "projects" {
            if let OJson::Obj(ps) = &mut x {
                ps.retain(|(p, _)| keep_project(p));
                for (p, entry) in ps.iter_mut() {
                    if let OJson::Obj(fields) = entry {
                        fields.retain(|(f, _)| !f.starts_with("last"));
                    }
                    if let Some(servers) = entry.get_mut("mcpServers") {
                        let scope = format!("project:{p}");
                        rewrite_servers(servers, &mut |n, e| stub(&scope, n, e));
                    }
                    scrub(entry, false);
                }
            }
        } else if k.starts_with("cached") {
            scrub(&mut x, true);
        } else if (secret_key(&k) && !scalar(&x)) || x.as_str().is_some_and(secret_value) {
            continue;
        } else {
            scrub(&mut x, false);
        }
        out.push((k, x));
    }
    *top = out;
    let mut b = v.to_bytes();
    b.push(b'\n');
    Ok(b)
}

/// A `.mcp.json` (the folder's or a plugin's): `{"mcpServers": {…}}` or
/// the bare map; servers rewritten by `stub`, credentials scrubbed.
pub fn sanitize_mcp_json(bytes: &[u8], stub: &mut StubFn<'_>) -> Result<Vec<u8>, String> {
    let mut v = OJson::parse(bytes).map_err(|_| ".mcp.json does not parse".to_string())?;
    match v.get_mut("mcpServers") {
        Some(m) => rewrite_servers(m, stub),
        None => rewrite_servers(&mut v, stub),
    }
    scrub(&mut v, false);
    let mut b = v.to_bytes();
    b.push(b'\n');
    Ok(b)
}

/// A string that holds a credential whatever key it sits under.
fn holds_secret(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    secret_value(s)
        || [
            "bearer ",
            "sk-ant-",
            "ghp_",
            "gho_",
            "github_pat_",
            "xoxb-",
            "xoxp-",
            "token=",
            "api_key=",
            "apikey=",
            "password=",
            "secret=",
        ]
        .iter()
        .any(|m| l.contains(m))
}

/// A `settings.json`/`settings.local.json` as the server gets it (review
/// fix 2): `apiKeyHelper` and the AWS credential commands dropped; an
/// `env` entry dropped when its name says credential (unless its value is
/// a plain number or switch, as `…_MAX_OUTPUT_TOKENS` is) or its value
/// holds one; any string holding a credential dropped at any depth (a
/// permission rule with a token in it); `hooks` dropped and
/// `disableAllHooks` set, so none of his hooks runs on the server; then
/// [`scrub`].
pub fn sanitize_settings(bytes: &[u8]) -> Result<Vec<u8>, String> {
    fn plain(v: &str) -> bool {
        let v = v.trim();
        !v.is_empty() && (v.parse::<f64>().is_ok() || v == "true" || v == "false")
    }
    fn drop_secret_strings(v: &mut OJson) {
        match v {
            OJson::Obj(m) => {
                m.retain(|(_, x)| !x.as_str().is_some_and(holds_secret));
                m.iter_mut().for_each(|(_, x)| drop_secret_strings(x));
            }
            OJson::Arr(a) => {
                a.retain(|x| !x.as_str().is_some_and(holds_secret));
                a.iter_mut().for_each(drop_secret_strings);
            }
            _ => {}
        }
    }
    let mut v = OJson::parse(bytes).map_err(|_| "does not parse".to_string())?;
    let OJson::Obj(top) = &mut v else {
        return Err("is not an object".into());
    };
    // Review nit: no hook of his runs on the server (a hook's output comes
    // after the cached prefix, so the request still matches).
    top.retain(|(k, _)| {
        !matches!(
            k.as_str(),
            "apiKeyHelper"
                | "awsAuthRefresh"
                | "awsCredentialExport"
                | "otelHeadersHelper"
                | "hooks"
                | "disableAllHooks"
        )
    });
    top.push(("disableAllHooks".into(), OJson::Bool(true)));
    if let Some((_, OJson::Obj(env))) = top.iter_mut().find(|(k, _)| k == "env") {
        env.retain(|(k, x)| match x.as_str() {
            Some(s) => !holds_secret(s) && !(secret_key(k) && !plain(s)),
            None => true,
        });
    }
    drop_secret_strings(&mut v);
    // `scrub` keeps the env names it would otherwise drop by name: they
    // were judged above, value by value.
    if let OJson::Obj(top) = &mut v {
        for (_, x) in top.iter_mut().filter(|(k, _)| k != "env") {
            scrub(x, false);
        }
    }
    let mut b = v.to_bytes();
    b.push(b'\n');
    Ok(b)
}

/// `${VAR}` and `${VAR:-default}`, as the CLI expands a config's strings.
pub fn expand(s: &str, env: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("${") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let inner = &after[..end];
        let (name, default) = match inner.split_once(":-") {
            Some((n, d)) => (n, Some(d)),
            None => (inner, None),
        };
        match env(name).or_else(|| default.map(str::to_string)) {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[i..i + 3 + end]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// Walking his files.

/// File hashes by path, kept in `scratch`: `(len, mtime ns, sha, binary)`.
#[derive(Default, Serialize, Deserialize)]
struct HashCache {
    #[serde(default)]
    files: HashMap<String, (u64, u128, String, bool)>,
    #[serde(skip)]
    changed: bool,
}

const HASH_CACHE: &str = "hash-cache.json";

fn mtime_ns(md: &std::fs::Metadata) -> u128 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos())
}

impl HashCache {
    fn load(scratch: &Path) -> Self {
        std::fs::read(scratch.join(HASH_CACHE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save(&mut self, scratch: &Path, seen: &HashSet<String>) {
        let before = self.files.len();
        self.files.retain(|k, _| seen.contains(k));
        if !self.changed && before == self.files.len() {
            return;
        }
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = write_atomic(&scratch.join(HASH_CACHE), &b);
        }
    }

    /// `(len, sha256, binary)`; an empty hash for a file over [`MAX_FILE`].
    fn hash(&mut self, path: &Path) -> Option<(u64, String, bool)> {
        let md = std::fs::metadata(path).ok()?;
        let mtime = mtime_ns(&md);
        let key = path.to_string_lossy().into_owned();
        if let Some((len, m, sha, bin)) = self.files.get(&key)
            && *len == md.len()
            && *m == mtime
        {
            return Some((*len, sha.clone(), *bin));
        }
        if md.len() > MAX_FILE {
            return Some((md.len(), String::new(), true));
        }
        let bytes = std::fs::read(path).ok()?;
        let bin = bytes.iter().take(8192).any(|b| *b == 0);
        let sha = sha256_hex(&bytes);
        self.files
            .insert(key, (bytes.len() as u64, mtime, sha.clone(), bin));
        self.changed = true;
        Some((bytes.len() as u64, sha, bin))
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension("tmp-1063");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

const SKIP_DIRS: [&str; 6] = [
    "node_modules",
    ".git",
    "__pycache__",
    ".venv",
    ".in_use",
    "worktrees",
];

fn skip_file(name: &str) -> bool {
    name == ".DS_Store"
        || name.ends_with(".log")
        || name.ends_with(".pyc")
        || name.ends_with(".tmp")
        || name.ends_with(".lock")
}

/// A name in the chat's folder that looks like a secret ([`home_allowed`]'s
/// rule, applied to the folder's files too).
fn secret_path(rel: &str) -> bool {
    crate::fly_warm_server::secret_name(rel)
}

fn rel_of(path: &Path, base: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

/// Gathers the kit's files.
struct Collect<'a> {
    home: &'a Path,
    work: &'a Path,
    cache: HashCache,
    seen: HashSet<String>,
    files: Vec<(KitFile, PathBuf)>,
    names: HashSet<(FileKind, String)>,
    total: u64,
}

impl Collect<'_> {
    /// Add the file at `logical` (its path on the Mac; a link is sent as
    /// the file it points to). A file the server would refuse, or one too
    /// big or binary, is skipped.
    fn add(&mut self, kind: FileKind, logical: &Path) -> Result<(), String> {
        let base = if kind == FileKind::Work {
            self.work
        } else {
            self.home
        };
        let Some(rel) = rel_of(logical, base) else {
            return Ok(());
        };
        let ok = match kind {
            FileKind::Home => home_allowed(&rel),
            FileKind::Work => kit_rel(&rel) && !secret_path(&rel),
            _ => false,
        };
        if !ok || self.names.contains(&(kind, rel.clone())) {
            return Ok(());
        }
        let name = logical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if skip_file(&name) || !logical.is_file() {
            return Ok(());
        }
        self.seen.insert(logical.to_string_lossy().into_owned());
        let Some((len, sha, bin)) = self.cache.hash(logical) else {
            return Ok(());
        };
        if bin || len > MAX_FILE {
            return Ok(());
        }
        self.push(kind, rel, sha, len, logical.to_path_buf())
    }

    fn push(
        &mut self,
        kind: FileKind,
        rel: String,
        sha: String,
        len: u64,
        src: PathBuf,
    ) -> Result<(), String> {
        if !self.names.insert((kind, rel.clone())) {
            return Ok(());
        }
        self.total += len;
        if self.total > MAX_TOTAL {
            return Err(format!(
                "his Claude Code config for this chat is over {} MB, more than the away server keeps",
                MAX_TOTAL / 1024 / 1024
            ));
        }
        self.files.push((
            KitFile {
                kind,
                rel,
                sha256: sha,
                len,
            },
            src,
        ));
        Ok(())
    }

    /// Whether `real` (a resolved path) lies inside his `~/.claude`, both
    /// sides resolved (blocker 2437: his agents are links into
    /// `~/.claude/practices/agents/`).
    fn in_claude(&self, real: &Path) -> bool {
        std::fs::canonicalize(self.home.join(".claude")).is_ok_and(|c| real.starts_with(c))
    }

    /// Every file under `dir` (links followed inside it, each real folder
    /// once). Review fix 2: a link that leads out of `dir` fails the whole
    /// `prepare` — following it could carry a repository's key files, and
    /// skipping it would send a request the Mac's does not match. Blocker
    /// 2437: a link whose target stays inside `~/.claude` is followed and
    /// its target's content sent at the link's path; one that leaves
    /// `~/.claude` is still refused.
    fn tree(&mut self, kind: FileKind, dir: &Path) -> Result<(), String> {
        let Ok(root) = std::fs::canonicalize(dir) else {
            return Ok(());
        };
        // The tree itself may be the link (`skills -> ~/repo`).
        if let Some(parent) = dir.parent().and_then(|p| std::fs::canonicalize(p).ok())
            && !root.starts_with(&parent)
            && !self.in_claude(&root)
        {
            return Err(format!(
                "a link in his Claude Code config ({}) leads outside it, which the away server is never sent",
                rel_of(dir, self.home).unwrap_or_default()
            ));
        }
        let mut visited = HashSet::new();
        self.tree_in(kind, dir, &root, &mut visited, 0)
    }

    fn tree_in(
        &mut self,
        kind: FileKind,
        dir: &Path,
        root: &Path,
        visited: &mut HashSet<PathBuf>,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 12 {
            return Ok(());
        }
        let Ok(real) = std::fs::canonicalize(dir) else {
            return Ok(());
        };
        if !visited.insert(real) {
            return Ok(());
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Ok(());
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink())
                && std::fs::canonicalize(&p)
                    .is_ok_and(|real| !real.starts_with(root) && !self.in_claude(&real))
            {
                return Err(format!(
                    "a link in his Claude Code config ({}) leads outside it, which the away server is never sent",
                    rel_of(&p, self.home).unwrap_or_default()
                ));
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if p.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) {
                    self.tree_in(kind, &p, root, visited, depth + 1)?;
                }
            } else {
                self.add(kind, &p)?;
            }
        }
        Ok(())
    }

    /// A file made here (a sanitised config), kept in `scratch` by content,
    /// replacing any copy of the original at that path.
    fn generated(
        &mut self,
        kind: FileKind,
        rel: &str,
        bytes: &[u8],
        scratch: &Path,
    ) -> Result<(), String> {
        let sha = sha256_hex(bytes);
        let path = scratch.join("files").join(&sha);
        if !path.is_file() {
            write_atomic(&path, bytes)
                .map_err(|e| format!("could not write to the app's scratch folder: {e}"))?;
        }
        if self.names.remove(&(kind, rel.to_string()))
            && let Some(i) = self
                .files
                .iter()
                .position(|(f, _)| f.kind == kind && f.rel == rel)
        {
            let (f, _) = self.files.remove(i);
            self.total -= f.len;
        }
        self.push(kind, rel.to_string(), sha, bytes.len() as u64, path)
    }
}

/// The `@` imports of a CLAUDE.md: tokens `@path` at a word start,
/// outside code spans and fences, resolved against the file's folder
/// (`~/` is his home).
pub fn imports(text: &str, dir: &Path, home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let mut in_code = false;
        let mut prev = ' ';
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '`' {
                in_code = !in_code;
            } else if c == '@' && !in_code && prev.is_whitespace() {
                let tok: String = chars[i + 1..]
                    .iter()
                    .take_while(|c| !c.is_whitespace() && !matches!(c, '`' | ')' | ','))
                    .collect();
                let n = tok.chars().count();
                let tok = tok.trim_end_matches(['.', ';', ':']);
                if !tok.is_empty() {
                    out.push(if let Some(r) = tok.strip_prefix("~/") {
                        home.join(r)
                    } else if tok.starts_with('/') {
                        PathBuf::from(tok)
                    } else {
                        dir.join(tok)
                    });
                }
                i += n + 1;
                prev = 'x';
                continue;
            }
            prev = c;
            i += 1;
        }
    }
    out
}

/// The folder Claude Code files a project under in `~/.claude/projects`.
pub fn project_slug(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

fn git_root(work: &Path, home: &Path) -> Option<PathBuf> {
    work.ancestors()
        .take_while(|p| p.starts_with(home))
        .find(|p| p.join(".git").exists())
        .map(Path::to_path_buf)
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
}

/// The value following `flag` in `argv`, each time it appears, with its index.
fn flag_values<'a>(argv: &'a [String], flag: &str) -> Vec<(usize, &'a str)> {
    argv.iter()
        .enumerate()
        .filter(|(_, a)| *a == flag)
        .filter_map(|(i, _)| argv.get(i + 1).map(|v| (i + 1, v.as_str())))
        .collect()
}

/// A recording kept in `scratch`: when it was made, and its hash or why
/// it failed.
#[derive(Serialize, Deserialize)]
struct Recorded {
    at_ms: i64,
    #[serde(default)]
    sha: Option<String>,
    #[serde(default)]
    err: Option<String>,
}

fn file_mtime(p: &Path) -> u128 {
    std::fs::metadata(p).map_or(0, |m| mtime_ns(&m))
}

/// The servers of one `prepare`, each recorded at most once a day.
struct Servers<'a> {
    scratch: &'a Path,
    work: &'a Path,
    cli_version: String,
    base_env: Vec<(String, String)>,
    now_ms: i64,
    done: HashMap<String, Result<String, String>>,
    /// Every recording the kit carries, by sha.
    stubs: Vec<String>,
    /// The processes this `prepare` started: `<server>: <program>`.
    spawned: Vec<String>,
    first_err: Option<String>,
}

impl Servers<'_> {
    /// The server's launch from its config entry, `${…}` expanded.
    fn launch(&self, name: &str, entry: &OJson, root: Option<&Path>) -> Result<Launch, String> {
        let e = entry.to_value();
        let ty = e.get("type").and_then(|t| t.as_str()).unwrap_or("stdio");
        if ty != "stdio" || e.get("url").is_some() {
            return Err(format!(
                "the MCP server {name} is not a local (stdio) server, which the away server cannot stand in for"
            ));
        }
        let server_env: Vec<(String, String)> = e
            .get("env")
            .and_then(|m| m.as_object())
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let lookup = |k: &str| -> Option<String> {
            if k == "CLAUDE_PLUGIN_ROOT" {
                return root.map(|r| r.to_string_lossy().into_owned());
            }
            std::env::var(k).ok()
        };
        let command = e
            .get("command")
            .and_then(|c| c.as_str())
            .map(|c| expand(c, &lookup))
            .ok_or_else(|| format!("the MCP server {name} has no command"))?;
        let args = e
            .get("args")
            .and_then(|a| a.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .map(|x| expand(x, &lookup))
                    .collect()
            })
            .unwrap_or_default();
        let env = server_env
            .iter()
            .map(|(k, v)| (k.clone(), expand(v, &lookup)))
            .collect();
        let cwd = e
            .get("cwd")
            .and_then(|c| c.as_str())
            .map_or_else(|| self.work.to_path_buf(), PathBuf::from);
        Ok(Launch {
            command,
            args,
            env,
            cwd,
        })
    }

    fn stub_path(&self, sha: &str) -> PathBuf {
        self.scratch.join("stubs").join(format!("{sha}.jsonl"))
    }

    /// The stub's sha for this server.
    fn record(&mut self, name: &str, entry: &OJson, root: Option<&Path>) -> Result<String, String> {
        let launch = self.launch(name, entry, root)?;
        // The key: the launch (its env only ever hashed), the CLI version
        // and the modification times of the program and its file arguments.
        let bin = crate::agent::resolve_binary(&launch.command);
        let mut stamp = vec![file_mtime(Path::new(&bin))];
        stamp.extend(
            launch
                .args
                .iter()
                .filter(|a| a.starts_with('/'))
                .map(|a| file_mtime(Path::new(a))),
        );
        let key = sha256_hex(
            &serde_json::to_vec(&(&launch, &stamp, &self.cli_version)).unwrap_or_default(),
        );
        if let Some(r) = self.done.get(&key) {
            return r.clone();
        }
        let meta = self.scratch.join("recorded").join(format!("{key}.json"));
        let kept: Option<Recorded> = read_json(&meta).and_then(|v| serde_json::from_value(v).ok());
        let fresh = kept.filter(|r| {
            self.now_ms - r.at_ms < RECORD_EVERY_MS
                && r.sha.as_ref().is_none_or(|s| self.stub_path(s).is_file())
        });
        let r = match fresh {
            Some(Recorded { sha: Some(s), .. }) => Ok(s),
            Some(Recorded { err: Some(e), .. }) => Err(e),
            _ => {
                let program = Path::new(&bin)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.spawned.push(format!("{name}: {program}"));
                let r = record(&launch, &self.cli_version, &self.base_env)
                    .map_err(|e| format!("the MCP server {name} {e}"))
                    .and_then(|lines| {
                        let bytes = recording_bytes(&lines);
                        let sha = sha256_hex(&bytes);
                        write_atomic(&self.stub_path(&sha), &bytes).map_err(|e| {
                            format!("the MCP server {name}'s recording could not be kept ({e})")
                        })?;
                        Ok(sha)
                    });
                let rec = Recorded {
                    at_ms: self.now_ms,
                    sha: r.as_ref().ok().cloned(),
                    err: r.as_ref().err().cloned(),
                };
                if let Ok(b) = serde_json::to_vec(&rec) {
                    let _ = write_atomic(&meta, &b);
                }
                r
            }
        };
        self.done.insert(key, r.clone());
        r
    }

    /// The stub entry's argument for this server, or `None` (and the first
    /// error kept) when it cannot be recorded.
    fn stub(&mut self, name: &str, entry: &OJson, root: Option<&Path>) -> Option<String> {
        match self.record(name, entry, root) {
            Ok(sha) => {
                if !self.stubs.contains(&sha) {
                    self.stubs.push(sha.clone());
                }
                Some(sha)
            }
            Err(e) => {
                self.first_err.get_or_insert(e);
                None
            }
        }
    }
}

/// The CLI's version from its binary's resolved path (`…/versions/2.1.334`),
/// or `unknown`: the `clientInfo` a recording sends.
fn cli_version_of(binary: &str) -> String {
    std::fs::canonicalize(crate::agent::resolve_binary(binary))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .filter(|n| n.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or_else(|| "unknown".into())
}

/// The plugins on for this chat: user settings, then the folder's, then
/// the command line's `--settings` (each later one wins).
fn enabled_plugins(settings: &[serde_json::Value]) -> Vec<String> {
    let mut on: BTreeMap<String, bool> = BTreeMap::new();
    for s in settings {
        if let Some(m) = s.get("enabledPlugins").and_then(|m| m.as_object()) {
            for (k, v) in m {
                on.insert(k.clone(), v.as_bool().unwrap_or(false));
            }
        }
    }
    on.into_iter().filter(|(_, v)| *v).map(|(k, _)| k).collect()
}

/// Paths a settings hook command names under his home (`/Users/x/…`,
/// `~/…`, `$HOME/…`).
fn hook_paths(settings: &serde_json::Value, home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Some(hooks) = settings.get("hooks").and_then(|h| h.as_object()) else {
        return out;
    };
    let h = home.to_string_lossy();
    for groups in hooks.values().filter_map(|g| g.as_array()) {
        for g in groups {
            let cmds = g.get("hooks").and_then(|x| x.as_array());
            for c in cmds.into_iter().flatten() {
                let Some(cmd) = c.get("command").and_then(|x| x.as_str()) else {
                    continue;
                };
                for tok in cmd.split_whitespace() {
                    let tok = tok.trim_matches(['\'', '"']);
                    if let Some(r) = tok
                        .strip_prefix("~/")
                        .or_else(|| tok.strip_prefix("$HOME/"))
                    {
                        out.push(home.join(r));
                    } else if tok.starts_with(h.as_ref()) {
                        out.push(PathBuf::from(tok));
                    }
                }
            }
        }
    }
    out
}

/// The config files and stubs for a ping of `command`, run from `home`.
/// `scratch` is a folder of the app's the recordings may be written to.
/// `Err` says why the server could not send the Mac's request for this
/// chat; the kit then goes up unarmed.
///
/// Spawns, at most once a day per distinct command line, each stdio MCP
/// server the ping would load (`--mcp-config`'s; unless
/// `--strict-mcp-config`, `~/.claude.json`'s user and project ones, the
/// folder's approved `.mcp.json` ones and the enabled plugins'), as the
/// CLI would, for [`RECORD_WALL`] at most each.
pub fn prepare(home: &Path, command: &ForkSpec, scratch: &Path) -> Result<Env, String> {
    prepare_at(
        home,
        command,
        scratch,
        chrono::Utc::now().timestamp_millis(),
    )
    .map(|(e, _)| e)
}

/// [`prepare`] with the clock given; also names the processes it started.
pub fn prepare_at(
    home: &Path,
    command: &ForkSpec,
    scratch: &Path,
    now_ms: i64,
) -> Result<(Env, Vec<String>), String> {
    let work = command.workspace.as_path();
    if !work.starts_with(home) {
        return Err("the chat's folder is outside his home".into());
    }
    std::fs::create_dir_all(scratch).map_err(|e| format!("no scratch folder: {e}"))?;
    let mut c = Collect {
        home,
        work,
        cache: HashCache::load(scratch),
        seen: HashSet::new(),
        files: Vec::new(),
        names: HashSet::new(),
        total: 0,
    };
    let argv = &command.argv;
    let strict = argv.iter().any(|a| a == "--strict-mcp-config");
    let claude = home.join(".claude");
    let add_dirs: Vec<PathBuf> = flag_values(argv, "--add-dir")
        .into_iter()
        .map(|(_, v)| PathBuf::from(v))
        .collect();

    // CLAUDE.md files and their imports (five deep, as the CLI).
    let mut memory: Vec<(PathBuf, usize)> = vec![(claude.join("CLAUDE.md"), 0)];
    for p in work.ancestors().take_while(|p| p.starts_with(home)) {
        memory.push((p.join("CLAUDE.md"), 0));
        memory.push((p.join("CLAUDE.local.md"), 0));
    }
    memory.push((work.join(".claude").join("CLAUDE.md"), 0));
    for a in &add_dirs {
        memory.push((a.join("CLAUDE.md"), 0));
    }
    let mut read: HashSet<PathBuf> = HashSet::new();
    while let Some((p, depth)) = memory.pop() {
        if !read.insert(p.clone()) || !p.is_file() {
            continue;
        }
        let kind = if p.starts_with(work) {
            FileKind::Work
        } else {
            FileKind::Home
        };
        c.add(kind, &p)?;
        if depth >= 5 {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&p) {
            let dir = p.parent().unwrap_or(home);
            memory.extend(
                imports(&text, dir, home)
                    .into_iter()
                    .map(|i| (i, depth + 1)),
            );
        }
    }

    // His user config.
    c.add(FileKind::Home, &claude.join("settings.json"))?;
    for sub in [
        "agents",
        "skills",
        "commands",
        "rules",
        "output-styles",
        "hooks",
    ] {
        c.tree(FileKind::Home, &claude.join(sub))?;
    }
    let user_settings = read_json(&claude.join("settings.json")).unwrap_or_default();
    for p in hook_paths(&user_settings, home) {
        c.add(FileKind::Home, &p)?;
    }
    // The chat's project memory, by its folder and by its repository.
    let mut roots = vec![work.to_path_buf()];
    roots.extend(git_root(work, home));
    for r in &roots {
        let dir = claude.join("projects").join(project_slug(r)).join("memory");
        c.tree(FileKind::Home, &dir)?;
    }
    // Nightloom's vault, when the chat has it.
    let vault = home.join(".nightloom").join("knowledge");
    if add_dirs.contains(&vault) {
        c.tree(FileKind::Home, &vault)?;
    }

    // The chat's folder. Review fix 2: when the folder is his home, its
    // `.claude` is his whole CLI state; the home files above cover his config.
    if work != home {
        c.tree(FileKind::Work, &work.join(".claude"))?;
    }
    let folder_settings: Vec<serde_json::Value> = ["settings.json", "settings.local.json"]
        .iter()
        .filter_map(|n| read_json(&work.join(".claude").join(n)))
        .collect();
    let flag_settings: Vec<serde_json::Value> = flag_values(argv, "--settings")
        .into_iter()
        .filter_map(|(_, v)| {
            serde_json::from_str(v)
                .ok()
                .or_else(|| read_json(Path::new(v)))
        })
        .collect();

    let mut servers = Servers {
        scratch,
        work,
        cli_version: cli_version_of(&command.binary),
        base_env: command
            .env
            .iter()
            .filter(|(k, _)| !command.env_remove.contains(k))
            .cloned()
            .collect(),
        now_ms,
        done: HashMap::new(),
        stubs: Vec::new(),
        spawned: Vec::new(),
        first_err: None,
    };

    // `--mcp-config`: every server a stub at the slot.
    let mut fly_argv = argv.clone();
    for (i, v) in flag_values(argv, "--mcp-config") {
        let bytes = if v.trim_start().starts_with('{') {
            v.as_bytes().to_vec()
        } else {
            std::fs::read(v)
                .map_err(|_| "the chat's --mcp-config file could not be read".to_string())?
        };
        let mut cfg = OJson::parse(&bytes)
            .map_err(|_| "the chat's --mcp-config does not parse".to_string())?;
        if let Some(m) = cfg.get_mut("mcpServers") {
            rewrite_servers(m, &mut |name, entry| {
                let sha = servers.stub(name, entry, None)?;
                Some(OJson::obj(vec![
                    ("command", OJson::s(STUB_BIN)),
                    (
                        "args",
                        OJson::Arr(vec![
                            OJson::s("mcp-stub"),
                            OJson::Str(format!("{STUBS_SLOT}/{sha}.jsonl")),
                        ]),
                    ),
                ]))
            });
        }
        fly_argv[i] = String::from_utf8(cfg.to_bytes()).unwrap_or_default();
    }

    // `~/.claude.json`: user and project servers stubbed, credentials out.
    let ancestors: HashSet<String> = work
        .ancestors()
        .take_while(|p| p.starts_with(home))
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let mut project_entry = serde_json::Value::Null;
    if let Ok(bytes) = std::fs::read(home.join(".claude.json")) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            project_entry = v
                .get("projects")
                .and_then(|p| p.get(work.to_string_lossy().as_ref()))
                .cloned()
                .unwrap_or_default();
        }
        let sanitized =
            sanitize_claude_json(&bytes, &|p| ancestors.contains(p), &mut |_, name, entry| {
                if strict {
                    // Never loaded under `--strict-mcp-config`: not recorded.
                    return Some(stub_entry(entry, "not-loaded.jsonl"));
                }
                let sha = servers.stub(name, entry, None)?;
                Some(stub_entry(entry, &format!("{sha}.jsonl")))
            })?;
        c.generated(FileKind::Home, ".claude.json", &sanitized, scratch)?;
    }

    // The folder's `.mcp.json`: its approved servers stubbed, the rest
    // left out (the CLI does not load them either; never spawned here).
    let mut settings_all = vec![user_settings.clone()];
    settings_all.extend(folder_settings);
    settings_all.extend(flag_settings);
    if let Ok(bytes) = std::fs::read(work.join(".mcp.json")) {
        let mut all = settings_all.clone();
        all.push(project_entry.clone());
        let list = |k: &str| -> Vec<String> {
            all.iter()
                .filter_map(|s| s.get(k).and_then(|x| x.as_array()))
                .flatten()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        };
        let all_on = all.iter().any(|s| {
            s.get("enableAllProjectMcpServers")
                .and_then(|x| x.as_bool())
                == Some(true)
        });
        let (on, off) = (
            list("enabledMcpjsonServers"),
            list("disabledMcpjsonServers"),
        );
        let sanitized = sanitize_mcp_json(&bytes, &mut |name, entry| {
            let approved =
                (all_on || on.iter().any(|n| n == name)) && !off.iter().any(|n| n == name);
            if !approved || strict {
                return None;
            }
            let sha = servers.stub(name, entry, None)?;
            Some(stub_entry(entry, &format!("{sha}.jsonl")))
        })?;
        c.generated(FileKind::Work, ".mcp.json", &sanitized, scratch)?;
    }

    // Enabled plugins: their files, and their servers stubbed.
    let plugins = enabled_plugins(&settings_all);
    if !plugins.is_empty() {
        let pdir = claude.join("plugins");
        c.add(FileKind::Home, &pdir.join("installed_plugins.json"))?;
        c.add(FileKind::Home, &pdir.join("known_marketplaces.json"))?;
        let installed = read_json(&pdir.join("installed_plugins.json")).unwrap_or_default();
        for id in &plugins {
            let (plugin_name, market) = id.rsplit_once('@').unwrap_or((id.as_str(), ""));
            let mfile = pdir
                .join("marketplaces")
                .join(market)
                .join(".claude-plugin")
                .join("marketplace.json");
            c.add(FileKind::Home, &mfile)?;
            let declared_in_market = read_json(&mfile).is_some_and(|m| {
                m.get("plugins")
                    .and_then(|p| p.as_array())
                    .and_then(|a| {
                        a.iter()
                            .find(|p| p.get("name").and_then(|n| n.as_str()) == Some(plugin_name))
                    })
                    .is_some_and(|p| p.get("mcpServers").is_some())
            });
            if declared_in_market && !strict {
                servers.first_err.get_or_insert(format!(
                    "the plugin {id} declares MCP servers in its marketplace, which the away server cannot stand in for"
                ));
            }
            let Some(root) = installed
                .get("plugins")
                .and_then(|p| p.get(id))
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .and_then(|x| x.get("installPath"))
                .and_then(|x| x.as_str())
                .map(PathBuf::from)
            else {
                continue;
            };
            c.tree(FileKind::Home, &root)?;
            if strict {
                continue;
            }
            // Its servers: `.mcp.json`, or `plugin.json`'s `mcpServers` (a
            // map, or the path of a file holding one).
            let manifest = root.join(".claude-plugin").join("plugin.json");
            let mut server_files = vec![root.join(".mcp.json")];
            match read_json(&manifest).and_then(|m| m.get("mcpServers").cloned()) {
                Some(serde_json::Value::String(s)) => {
                    server_files.push(root.join(s.trim_start_matches("./")));
                }
                Some(serde_json::Value::Object(_)) => server_files.push(manifest.clone()),
                _ => {}
            }
            for f in server_files {
                let Ok(bytes) = std::fs::read(&f) else {
                    continue;
                };
                let Some(rel) = rel_of(&f, home).filter(|r| home_allowed(r)) else {
                    continue;
                };
                let sanitized = if f == manifest {
                    let mut v = OJson::parse(&bytes)
                        .map_err(|_| format!("the plugin {id}'s manifest does not parse"))?;
                    if let Some(m) = v.get_mut("mcpServers") {
                        rewrite_servers(m, &mut |name, entry| {
                            let sha = servers.stub(name, entry, Some(&root))?;
                            Some(stub_entry(entry, &format!("{sha}.jsonl")))
                        });
                    }
                    line_of(&v)
                } else {
                    sanitize_mcp_json(&bytes, &mut |name, entry| {
                        let sha = servers.stub(name, entry, Some(&root))?;
                        Some(stub_entry(entry, &format!("{sha}.jsonl")))
                    })?
                };
                c.generated(FileKind::Home, &rel, &sanitized, scratch)?;
            }
        }
    }

    // Review fix 2: settings files go up with every credential out — an
    // `env` value under a key's name, a key helper, a rule that holds a
    // token.
    let settings_files: Vec<(FileKind, String)> = c
        .files
        .iter()
        .filter(|(f, _)| {
            matches!(f.kind, FileKind::Home | FileKind::Work)
                && f.rel
                    .rsplit('/')
                    .next()
                    .is_some_and(|n| n == "settings.json" || n == "settings.local.json")
        })
        .map(|(f, _)| (f.kind, f.rel.clone()))
        .collect();
    for (kind, rel) in settings_files {
        let src = if kind == FileKind::Work {
            work.join(&rel)
        } else {
            home.join(&rel)
        };
        let bytes = std::fs::read(&src).map_err(|e| format!("{rel} could not be read: {e}"))?;
        let clean = sanitize_settings(&bytes).map_err(|e| format!("{rel}: {e}"))?;
        c.generated(kind, &rel, &clean, scratch)?;
    }
    if !c
        .names
        .contains(&(FileKind::Home, ".claude/settings.json".to_string()))
    {
        // Hooks off even with no user settings (a plugin's hooks).
        c.generated(
            FileKind::Home,
            ".claude/settings.json",
            b"{\"disableAllHooks\":true}\n",
            scratch,
        )?;
    }

    c.cache.save(scratch, &c.seen);
    if let Some(e) = servers.first_err {
        return Err(e);
    }
    for sha in &servers.stubs {
        let path = servers.stub_path(sha);
        let len = std::fs::metadata(&path)
            .map(|m| m.len())
            .map_err(|e| format!("a recording went missing: {e}"))?;
        c.push(
            FileKind::Stub,
            format!("{sha}.jsonl"),
            sha.clone(),
            len,
            path,
        )?;
    }
    let keep: HashSet<PathBuf> = c.files.iter().map(|(_, p)| p.clone()).collect();
    prune(scratch, now_ms, &keep);
    Ok((
        Env {
            files: c.files,
            fly_argv,
        },
        servers.spawned,
    ))
}

/// Remove recordings and sanitised copies untouched for two days, except
/// what this kit names.
fn prune(scratch: &Path, now_ms: i64, keep: &HashSet<PathBuf>) {
    let cutoff = now_ms - 2 * RECORD_EVERY_MS;
    for sub in ["files", "stubs", "recorded"] {
        let Ok(rd) = std::fs::read_dir(scratch.join(sub)) else {
            continue;
        };
        for e in rd.flatten() {
            let old = e
                .metadata()
                .is_ok_and(|m| (mtime_ns(&m) / 1_000_000) < cutoff.max(0) as u128);
            if old && !keep.contains(&e.path()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

// Fly runs on a Linux server for a Mac's chats: Unix paths throughout (item 1163: Windows CI).
#[cfg(all(test, unix))]
#[path = "fly_warm_env_tests.rs"]
mod tests;
