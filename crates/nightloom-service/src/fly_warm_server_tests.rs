//! Tests of the away server's keep-warm half (nightshift item 1063). No
//! model or network request: pings come from a fake [`Pinger`]; the
//! `run_cli` tests run `/bin/sh` only; the route tests listen on 127.0.0.1.

use super::*;
use crate::fly_warm::{KitCompact, KitPolicy, KitReply};
use crate::keep_warm::{Hold, Mode, Policy, SKIPPED_REPAIRED, Why};
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

const MIN: i64 = 60_000;
const HOUR: i64 = 3_600_000;
const SENT: i64 = 1_764_000_000_000;
/// The first ping's time after a reply at [`SENT`].
const DUE: i64 = SENT + 55 * MIN;
const CTX: u64 = 200_000;
const SID: &str = "sess-1";
const VERSION: &str = "2.1.0";

#[derive(Clone)]
enum Answer {
    Read(u64),
    Fail(String),
    /// Runs until it is cancelled.
    Hang,
}

struct Fake {
    answer: Mutex<Answer>,
    calls: AtomicUsize,
    seen: Mutex<Vec<Staged>>,
    started: tokio::sync::Notify,
}

impl Fake {
    fn answer(&self, a: Answer) {
        *lock(&self.answer) = a;
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
    fn last(&self) -> Staged {
        lock(&self.seen).last().cloned().expect("a ping was sent")
    }
}

fn pinger(fake: Arc<Fake>) -> Pinger {
    Arc::new(move |staged, cancel| {
        let fake = fake.clone();
        Box::pin(async move {
            fake.calls.fetch_add(1, Ordering::SeqCst);
            lock(&fake.seen).push(staged);
            let a = lock(&fake.answer).clone();
            match a {
                Answer::Read(n) => Ok(PingResult {
                    cache_read: n,
                    cache_write: 300,
                    output: 2,
                    cost_usd: Some(0.05),
                    model: Some("claude-opus".into()),
                    ..PingResult::default()
                }),
                Answer::Fail(e) => Err(e),
                Answer::Hang => {
                    fake.started.notify_one();
                    cancel.cancelled().await;
                    Err("cancelled: the Mac is back".into())
                }
            }
        })
    })
}

/// A server's scratch: the Mac's home (where pings are staged), the
/// server's Nightloom home, the fake pinger, clock offset and CLI version.
struct Rig {
    root: PathBuf,
    mac: PathBuf,
    nl: PathBuf,
    fake: Arc<Fake>,
    offset: Arc<AtomicI32>,
    version: Arc<Mutex<Option<String>>>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn config(mac: &Path) -> Config {
    Config {
        enabled: true,
        mac_home: Some(mac.to_path_buf()),
        binary: "claude".into(),
        max_bytes: 1 << 30,
    }
}

impl Rig {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("nl-1063-{tag}-{}", uuid::Uuid::new_v4()));
        let mac = root.join("Users").join("him");
        let nl = root.join("data").join("nightloom");
        std::fs::create_dir_all(&mac).unwrap();
        std::fs::create_dir_all(&nl).unwrap();
        Self {
            root,
            mac,
            nl,
            fake: Arc::new(Fake {
                answer: Mutex::new(Answer::Read(CTX)),
                calls: AtomicUsize::new(0),
                seen: Mutex::default(),
                started: tokio::sync::Notify::new(),
            }),
            offset: Arc::new(AtomicI32::new(0)),
            version: Arc::new(Mutex::new(Some(VERSION.into()))),
        }
    }

    /// A server over this rig's home with `cfg`, its pings, clock and CLI
    /// version the rig's fakes.
    fn server_with(&self, cfg: Config) -> FlyWarm {
        let mut w = FlyWarm::new(&self.nl, cfg).with_fakes(pinger(self.fake.clone()), None, 0);
        let v = self.version.clone();
        w.version = Arc::new(move || lock(&v).clone());
        let o = self.offset.clone();
        w.offset = Arc::new(move |_| o.load(Ordering::SeqCst));
        w
    }

    fn server(&self) -> FlyWarm {
        self.server_with(config(&self.mac))
    }

    fn work(&self) -> PathBuf {
        self.mac.join("p")
    }
}

type Files = Vec<(FileKind, String, Vec<u8>)>;

fn session_text(tag: &str) -> Vec<u8> {
    format!(
        "{}\n",
        serde_json::json!({"type": "user", "uuid": "u1", "message": {"role": "user", "content": tag}})
    )
    .into_bytes()
}

/// A session copy, a home config file, a folder file and a stub.
fn files(tag: &str) -> Files {
    vec![
        (FileKind::Session, format!("{SID}.jsonl"), session_text(tag)),
        (
            FileKind::Home,
            ".claude/settings.json".into(),
            format!("{{\"tag\":\"{tag}\"}}").into_bytes(),
        ),
        (
            FileKind::Work,
            "CLAUDE.md".into(),
            b"# the folder\n".to_vec(),
        ),
        (
            FileKind::Stub,
            "ab12.jsonl".into(),
            format!("{{\"stub\":\"{tag}\"}}\n").into_bytes(),
        ),
    ]
}

fn kit_of(r: &Rig, chat: &str, sent: i64, files: &Files) -> Kit {
    Kit {
        chat: chat.into(),
        ask_dir: format!("/Users/him/ask/{chat}"),
        session_id: SID.into(),
        session_dir: "-Users-him-p".into(),
        home: r.mac.to_string_lossy().into_owned(),
        user: "him".into(),
        shell: Some("/bin/zsh".into()),
        workspace: r.work().to_string_lossy().into_owned(),
        argv: vec!["-p".into(), "ping".into()],
        fly_argv: Some(vec![
            "-p".into(),
            "ping".into(),
            "--mcp-config".into(),
            format!("{STUBS_SLOT}/ab12.jsonl"),
            "--add-dir".into(),
            r.mac.join("extra").to_string_lossy().into_owned(),
        ]),
        env: vec![
            ("PATH".into(), "/mac/only/bin".into()),
            ("NIGHTLOOM_HOME".into(), "/Users/him/.nightloom".into()),
            ("NIGHTLOOM_MARK".into(), "1".into()),
        ],
        env_remove: vec![
            "ANTHROPIC_API_KEY".into(),
            "PATH".into(),
            "NIGHTLOOM_HOME".into(),
            "CLAUDE_CODE_OAUTH_TOKEN".into(),
        ],
        model: Some("claude-opus".into()),
        reply: KitReply {
            sent_ms: sent,
            context: CTX,
            one_hour: true,
        },
        touched_ms: None,
        run_from_ms: None,
        mode: Mode::On,
        hold: None,
        policy: KitPolicy::of(&Policy::default()),
        utc_offset_s: 0,
        cli_version: VERSION.into(),
        env_ready: true,
        compact: KitCompact::default(),
        files: files
            .iter()
            .map(|(kind, rel, bytes)| KitFile {
                kind: *kind,
                rel: rel.clone(),
                sha256: sha256_hex(bytes),
                len: bytes.len() as u64,
            })
            .collect(),
        pushed_ms: sent,
    }
}

/// Send every file of `need`.
fn send_all(w: &FlyWarm, kit: &Kit, files: &Files, need: &[KitFile]) {
    for f in need {
        let (_, _, bytes) = files
            .iter()
            .find(|(k, rel, _)| *k == f.kind && *rel == f.rel)
            .unwrap();
        w.put(&kit.chat, f.kind, &f.rel, &f.sha256, bytes).unwrap();
    }
}

/// Hand `kit` to `w` whole.
fn hold(w: &FlyWarm, kit: &Kit, files: &Files) {
    let need = w.accept(kit.clone(), false).unwrap();
    send_all(w, kit, files, &need);
}

/// Chat `chat`'s kit for a reply at [`SENT`], held whole.
fn held(r: &Rig, w: &FlyWarm, chat: &str) -> Kit {
    let fs = files(chat);
    let kit = kit_of(r, chat, SENT, &fs);
    hold(w, &kit, &fs);
    kit
}

fn seen_at(home: &Path, ms: i64) {
    crate::sync::lease::mac_seen(home, chrono::DateTime::from_timestamp_millis(ms).unwrap());
}

// ---- Taking kits and files ----

#[test]
fn a_kit_is_accepted_and_names_its_missing_files() {
    let r = Rig::new("accept");
    let w = r.server();
    let fs = files("a");
    let kit = kit_of(&r, "a", SENT, &fs);
    let need = w.accept(kit.clone(), false).unwrap();
    assert_eq!(need, kit.files, "nothing is held yet");
    send_all(&w, &kit, &fs, &need[..2]);
    let need = w.accept(kit.clone(), false).unwrap();
    assert_eq!(need, kit.files[2..].to_vec(), "only what has not come");
    let h = w.here();
    assert!(!h.kits[0].armed);
    assert!(
        h.kits[0]
            .refused
            .as_deref()
            .unwrap()
            .contains("has not arrived")
    );
    send_all(&w, &kit, &fs, &need);
    assert!(w.accept(kit.clone(), false).unwrap().is_empty());
    let h = w.here();
    assert!(h.enabled && h.kits[0].armed);
    assert_eq!(h.kits[0].refused, None);
    assert_eq!(h.cli_version.as_deref(), Some(VERSION));
    // A config file is kept by its content, the session copy by chat.
    assert!(w.root().join("blobs").join(sha256_hex(&fs[1].2)).is_file());
    assert!(w.kit_dir("a").join("session.jsonl").is_file());
}

#[test]
fn a_file_with_a_wrong_hash_or_an_undeclared_path_is_refused() {
    let r = Rig::new("put");
    let w = r.server();
    let fs = files("a");
    let kit = kit_of(&r, "a", SENT, &fs);
    w.accept(kit.clone(), false).unwrap();
    let f = &kit.files[1];
    let bad = |e: Result<(), Refuse>| assert!(matches!(e, Err(Refuse::Bad(_))), "{e:?}");
    // Bytes that are not the named hash.
    bad(w.put("a", f.kind, &f.rel, &f.sha256, b"other bytes"));
    // A hash the kit does not name for that path.
    let other = sha256_hex(b"other bytes");
    bad(w.put("a", f.kind, &f.rel, &other, b"other bytes"));
    // A path the kit does not name, a kind it is not, a chat it is not.
    let sha = sha256_hex(b"x");
    bad(w.put("a", FileKind::Home, ".claude/other.json", &sha, b"x"));
    bad(w.put("a", FileKind::Work, &f.rel, &f.sha256, &fs[1].2));
    bad(w.put("b", f.kind, &f.rel, &f.sha256, &fs[1].2));
    bad(w.put("../a", f.kind, &f.rel, &f.sha256, &fs[1].2));
    assert!(!w.root().join("blobs").join(&other).exists());
    assert!(
        !w.kit_dir("b").exists(),
        "no folder made for an unknown chat"
    );
    assert_eq!(w.put("a", f.kind, &f.rel, &f.sha256, &fs[1].2), Ok(()));
}

#[test]
fn kit_paths_stay_relative_and_under_their_folder() {
    assert!(kit_rel(".claude/settings.json"));
    assert!(kit_rel(".claude/skills/s/SKILL.md"));
    assert!(kit_rel(".claude.json"));
    for bad in [
        "",
        "/etc/passwd",
        "../x",
        "a/../b",
        "a/./b",
        "./a",
        "a//b",
        "a/",
        "a\\b",
        "..\\x",
        "a\0b",
    ] {
        assert!(!kit_rel(bad), "{bad:?}");
    }
    assert!(!kit_rel(&"a/".repeat(600)), "too long");
    // A stub is one `<hex>.jsonl` segment.
    assert!(stub_rel("ab12.jsonl") && stub_rel(&format!("{}.jsonl", "f".repeat(64))));
    for bad in [
        "x.jsonl",
        "../ab.jsonl",
        "ab/cd.jsonl",
        ".jsonl",
        "ab12.json",
    ] {
        assert!(!stub_rel(bad), "{bad:?}");
    }
}

#[test]
fn home_allowed_refuses_tokens_credentials_and_paths_outside_claude() {
    for ok in [
        ".claude/settings.json",
        ".claude/CLAUDE.md",
        ".claude/skills/s/SKILL.md",
        ".claude/projects/-Users-him-p/memory/MEMORY.md",
        ".claude.json",
        "CLAUDE.md",
        "proj/CLAUDE.md",
        "proj/CLAUDE.local.md",
        ".nightloom/knowledge/note.md",
    ] {
        assert!(home_allowed(ok), "{ok}");
    }
    for bad in [
        ".claude/.credentials.json",
        ".claude/oauth-token",
        ".claude/my-token.txt",
        ".claude/secrets/x.md",
        ".claude/.env",
        ".claude/.env.local",
        ".claude/prod.env",
        ".claude/server.pem",
        ".claude/id.key",
        ".ssh/id_ed25519",
        ".zshrc",
        "notes.md",
        ".nightloom/remote/serve-token",
        ".nightloom/config.json",
        "../.claude/settings.json",
        "/Users/him/.claude/settings.json",
        ".claude\\settings.json",
    ] {
        assert!(!home_allowed(bad), "{bad}");
    }
}

#[test]
fn folder_files_are_never_secrets_and_when_the_folder_is_home_never_beyond_the_home_rule() {
    for ok in [
        "CLAUDE.md",
        "CONTRACT.md",
        ".mcp.json",
        ".claude/settings.local.json",
    ] {
        assert!(work_allowed(ok, false), "{ok}");
        assert!(work_allowed(ok, true), "{ok} at home");
    }
    assert!(work_allowed("docs/CLAUDE.md", true));
    assert!(work_allowed("sub/notes.md", false));
    // The folder is his home: a nested file the home rule would refuse is
    // refused here too.
    assert!(!work_allowed("sub/notes.md", true));
    assert!(!work_allowed(".ssh/authorized_keys", true));
    assert!(!work_allowed(".nightloom/remote/x.json", true));
    for bad in [
        ".env",
        "sub/.credentials.json",
        "api-token",
        "../x",
        "/x",
        "a\\b",
    ] {
        assert!(!work_allowed(bad, false), "{bad}");
    }
}

#[test]
fn a_kit_with_an_unsafe_name_or_path_is_refused_whole() {
    let r = Rig::new("check");
    let w = r.server();
    let fs = files("a");
    let base = kit_of(&r, "a", SENT, &fs);
    let refused = |k: Kit| {
        let e = w.accept(k, false);
        assert!(matches!(e, Err(Refuse::Bad(_))), "{e:?}");
    };
    // `.claude/…` paths are taken.
    assert!(w.accept(base.clone(), false).is_ok());
    let with = |kind: FileKind, rel: &str| {
        let mut k = base.clone();
        k.files.push(KitFile {
            kind,
            rel: rel.into(),
            sha256: sha256_hex(b"x"),
            len: 1,
        });
        k
    };
    for rel in [
        "../.ssh/id",
        "/etc/passwd",
        ".claude\\settings.json",
        "a/../../b",
    ] {
        refused(with(FileKind::Home, rel));
        refused(with(FileKind::Work, rel));
    }
    refused(with(FileKind::Home, ".claude/.credentials.json"));
    refused(with(FileKind::Work, ".env"));
    refused(with(FileKind::Stub, "../x.jsonl"));
    refused(with(FileKind::Session, "other.jsonl"));
    // One path named twice.
    refused(with(FileKind::Home, ".claude/settings.json"));
    let mut k = base.clone();
    k.files[1].sha256 = "zz".into();
    refused(k);
    for chat in ["", "../a", "a/b", "a.b", &"c".repeat(129)] {
        let mut k = base.clone();
        k.chat = chat.into();
        refused(k);
    }
    for (sid, dir) in [("..", "-d"), ("a/b", "-d"), (SID, ".."), (SID, "a/b")] {
        let mut k = base.clone();
        k.session_id = sid.into();
        k.session_dir = dir.into();
        if sid != SID {
            k.files[0].rel = format!("{sid}.jsonl");
        }
        refused(k);
    }
    let mut k = base.clone();
    k.files.remove(0);
    refused(k);
    for (home, work) in [
        ("Users/him", "Users/him/p"),
        ("/Users/him", "/Users/other/p"),
        ("/Users/him", "/Users/him/../other"),
        ("/Users/him/..", "/Users/him/../p"),
    ] {
        let mut k = base.clone();
        k.home = home.into();
        k.workspace = work.into();
        refused(k);
    }
    // The folder is his home: its files obey the home rule.
    let mut k = with(FileKind::Work, "sub/notes.md");
    assert!(w.accept(k.clone(), false).is_ok(), "fine under a folder");
    k.workspace = k.home.clone();
    refused(k);
}

#[tokio::test]
async fn an_earlier_kit_is_refused_and_the_same_reply_keeps_the_later_read() {
    let r = Rig::new("stale");
    let w = r.server();
    let fs = files("a");
    let kit = kit_of(&r, "a", SENT, &fs);
    hold(&w, &kit, &fs);
    let older = kit_of(&r, "a", SENT - MIN, &fs);
    assert!(matches!(w.accept(older, false), Err(Refuse::Bad(_))));
    assert_eq!(w.kit("a").as_ref(), Some(&kit));
    // The server pinged; the same kit comes again with an older read.
    assert_eq!(w.tick(DUE).await, vec!["a".to_string()]);
    let mut again = kit.clone();
    again.touched_ms = Some(SENT + 10 * MIN);
    again.pushed_ms += 1;
    w.accept(again, false).unwrap();
    assert_eq!(w.state("a").touched_ms, Some(DUE));
    // The Mac's own ping read it later: a touch moves it on.
    w.touch("a", SENT, DUE + 50 * MIN);
    assert_eq!(w.state("a").touched_ms, Some(DUE + 50 * MIN));
    w.touch("a", SENT - 1, DUE + 52 * MIN);
    assert_eq!(
        w.state("a").touched_ms,
        Some(DUE + 50 * MIN),
        "another reply's"
    );
    // A newer reply starts again.
    let newer = kit_of(&r, "a", SENT + 2 * HOUR, &fs);
    w.accept(newer, false).unwrap();
    assert_eq!(w.state("a"), KitState::default());
}

// ---- Pings ----

#[tokio::test]
async fn no_ping_while_the_mac_was_heard_lately_and_one_when_it_is_due_and_the_mac_is_silent() {
    let r = Rig::new("ping");
    let w = r.server();
    let kit = held(&r, &w, "a");
    assert!(w.tick(DUE - MIN).await.is_empty(), "not due yet");
    seen_at(&r.nl, DUE - MIN);
    assert!(
        w.tick(DUE).await.is_empty(),
        "the Mac was here a minute ago"
    );
    assert!(
        w.tick(DUE - MIN + AWAY_AFTER_MS - 1).await.is_empty(),
        "still under the silence"
    );
    assert_eq!(r.fake.calls(), 0);
    let at = DUE - MIN + AWAY_AFTER_MS;
    assert_eq!(w.tick(at).await, vec!["a".to_string()]);
    assert_eq!(r.fake.calls(), 1);
    let lines = w.pings("a");
    assert_eq!(lines.len(), 1);
    let l = &lines[0];
    assert!(l.by_fly() && l.hit && l.error.is_none());
    assert_eq!((l.sent_ms, l.cache_read, l.context), (at, CTX, CTX));
    let text = std::fs::read_to_string(w.kit_dir("a").join("pings.jsonl")).unwrap();
    assert!(text.contains("\"by\":\"fly\""), "{text}");
    // The next is 55 minutes on.
    let st = w.state("a");
    assert_eq!(st.touched_ms, Some(at));
    assert_eq!(w.step_of(&kit, &st, at + MIN), Step::Wait(at + 55 * MIN));
    assert!(w.tick(at + 10_000).await.is_empty());
    // What the ping ran: the kit's files at the Mac's paths, its stubs in
    // their folder, its `--add-dir` folder made.
    let s = r.fake.last();
    assert_eq!(s.cwd, r.work());
    assert_eq!(
        s.session_file,
        r.mac
            .join(".claude/projects/-Users-him-p")
            .join(format!("{SID}.jsonl"))
    );
    assert_eq!(std::fs::read(&s.session_file).unwrap(), session_text("a"));
    assert_eq!(
        std::fs::read(r.mac.join(".claude/settings.json")).unwrap(),
        files("a")[1].2
    );
    assert!(r.work().join("CLAUDE.md").is_file());
    let stubs = w.root().join("stubs").join("a");
    assert!(stubs.join("ab12.jsonl").is_file());
    assert_eq!(s.argv[3], format!("{}/ab12.jsonl", stubs.display()));
    assert!(r.mac.join("extra").is_dir());
    assert!(!s.argv.iter().any(|a| a.contains(STUBS_SLOT)));
}

#[test]
fn a_ping_takes_path_home_and_the_login_from_the_server_and_its_identity_from_the_mac() {
    let r = Rig::new("env");
    let w = r.server();
    let kit = held(&r, &w, "a");
    let s = w.stage(&kit).unwrap();
    let get = |k: &str| {
        s.env
            .iter()
            .filter(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
            .collect::<Vec<_>>()
    };
    assert!(
        get("PATH").is_empty(),
        "the Mac's PATH would hide `nightloom`"
    );
    assert!(
        get("NIGHTLOOM_HOME").is_empty(),
        "the stubs read the server's"
    );
    assert_eq!(get("NIGHTLOOM_MARK"), vec!["1"]);
    assert_eq!(get("HOME"), vec![kit.home.as_str()]);
    assert_eq!(get("USER"), vec!["him"]);
    assert_eq!(get("SHELL"), vec!["/bin/zsh"]);
    assert_eq!(s.env_remove, vec!["ANTHROPIC_API_KEY".to_string()]);
    assert_eq!(s.binary, "claude");
}

#[test]
fn nothing_is_staged_inside_the_servers_own_home() {
    let r = Rig::new("own");
    // A server whose Nightloom home is a folder under the Mac's home, and
    // a chat whose folder is that folder.
    let nl = r.mac.join("srv");
    let w = FlyWarm::new(&nl, config(&r.mac)).with_fakes(
        pinger(r.fake.clone()),
        Some(VERSION.into()),
        0,
    );
    let fs = files("a");
    let mut kit = kit_of(&r, "a", SENT, &fs);
    kit.workspace = nl.to_string_lossy().into_owned();
    hold(&w, &kit, &fs);
    let e = w.stage(&kit).unwrap_err();
    assert!(e.contains("own home"), "{e}");
    assert!(!nl.join("CLAUDE.md").exists());
}

type Edit = Box<dyn Fn(&mut Kit)>;

#[tokio::test]
async fn each_refusal_holds_back_the_ping_and_says_why() {
    let r = Rig::new("refuse");
    let w = r.server();
    let fs = files("x");
    let cases: Vec<(&str, Edit, &str)> = vec![
        (
            "v",
            Box::new(|k| k.cli_version = "2.0.9".into()),
            "Claude Code here is 2.1.0, the Mac's is 2.0.9",
        ),
        (
            "z",
            Box::new(|k| k.utc_offset_s = -8 * 3600),
            "another time zone",
        ),
        (
            "e",
            Box::new(|k| k.env_ready = false),
            "no config files or MCP stubs",
        ),
        (
            "f",
            Box::new(|k| k.fly_argv = None),
            "no config files or MCP stubs",
        ),
        (
            "h",
            Box::new(|k| {
                k.home = "/Users/other".into();
                k.workspace = "/Users/other/p".into();
            }),
            "the Mac's home is /Users/other",
        ),
    ];
    for (chat, edit, _) in &cases {
        let mut kit = kit_of(&r, chat, SENT, &fs);
        edit(&mut kit);
        hold(&w, &kit, &fs);
    }
    // A file that has not arrived.
    let fm = files("m");
    let missing = kit_of(&r, "m", SENT, &fm);
    let need = w.accept(missing.clone(), false).unwrap();
    let but_stub: Vec<KitFile> = need
        .into_iter()
        .filter(|f| f.kind != FileKind::Stub)
        .collect();
    send_all(&w, &missing, &fm, &but_stub);
    assert!(w.tick(DUE).await.is_empty());
    assert_eq!(r.fake.calls(), 0);
    for (chat, _, why) in &cases {
        let kit = w.kit(chat).unwrap();
        let said = w.refusal(&kit, DUE).unwrap();
        assert!(said.contains(why), "{chat}: {said}");
        assert_eq!(w.state(chat).refused.as_deref(), Some(said.as_str()));
    }
    let said = w.refusal(&missing, DUE).unwrap();
    assert!(said.contains("ab12.jsonl has not arrived"), "{said}");
    assert!(
        !w.keeps_up(DUE - MIN),
        "no refused kit keeps the machine up"
    );
    assert!(w.here().kits.iter().all(|k| k.refused.is_some()));
}

#[tokio::test]
async fn a_refusal_lifts_when_its_cause_goes() {
    let r = Rig::new("lift");
    let w = r.server();
    let fs = files("a");
    let kit = kit_of(&r, "a", SENT, &fs);
    let need = w.accept(kit.clone(), false).unwrap();
    send_all(&w, &kit, &fs, &need[..3]);
    let at = DUE - 10 * MIN;
    assert!(w.refusal(&kit, at).unwrap().contains("has not arrived"));
    send_all(&w, &kit, &fs, &need[3..]);
    assert_eq!(w.refusal(&kit, at), None, "the file came");
    // The server's clock moved to another zone, then back.
    r.offset.store(3600, Ordering::SeqCst);
    assert!(w.refusal(&kit, at).unwrap().contains("time zone"));
    assert!(!w.keeps_up(at));
    r.offset.store(0, Ordering::SeqCst);
    assert_eq!(w.refusal(&kit, at), None);
    assert!(w.keeps_up(at));
    // A CLI whose version could not be read is asked again.
    let r2 = Rig::new("lift-v");
    *lock(&r2.version) = None;
    let w2 = r2.server();
    let k2 = held(&r2, &w2, "a");
    assert!(w2.refusal(&k2, at).unwrap().contains("could not be read"));
    *lock(&r2.version) = Some(VERSION.into());
    assert_eq!(w2.refusal(&k2, at), None);
    // Servers deployed with another version or home refuse; one redeployed
    // with the Mac's remembers nothing of it.
    *lock(&r.version) = Some("2.0.9".into());
    let old = r.server();
    assert!(old.refusal(&kit, at).unwrap().contains("2.0.9"));
    *lock(&r.version) = Some(VERSION.into());
    let mut wrong = config(&r.mac);
    wrong.mac_home = Some("/Users/else".into());
    assert!(
        r.server_with(wrong)
            .refusal(&kit, at)
            .unwrap()
            .contains("/Users/else")
    );
    let mut none = config(&r.mac);
    none.mac_home = None;
    assert!(
        r.server_with(none)
            .refusal(&kit, at)
            .unwrap()
            .contains("not built for a Mac home")
    );
    let redeployed = r.server();
    assert_eq!(redeployed.refusal(&kit, at), None);
    assert_eq!(redeployed.tick(DUE).await, vec!["a".to_string()]);
}

#[tokio::test]
async fn a_miss_stops_every_kit_until_he_switches_it_on_again() {
    let r = Rig::new("miss");
    let w = r.server();
    let a = held(&r, &w, "a");
    held(&r, &w, "b");
    r.fake.answer(Answer::Read(10_000));
    assert_eq!(w.tick(DUE).await, vec!["a".to_string()]);
    let l = &w.pings("a")[0];
    assert!(!l.hit && l.error.is_none());
    let why = w.stopped().expect("stopped");
    assert!(
        why.contains("chat a") && why.contains("read 10000 of 200000"),
        "{why}"
    );
    assert!(w.state("a").missed);
    // Chat b is due too, and is not pinged.
    r.fake.answer(Answer::Read(CTX));
    assert!(w.tick(DUE + 10_000).await.is_empty());
    assert_eq!(r.fake.calls(), 1);
    assert!(!w.keeps_up(DUE));
    assert_eq!(w.here().stopped.as_deref(), Some(why.as_str()));
    // A kit sent again without `rearm` does not lift it.
    let mut again = a.clone();
    again.pushed_ms += 1;
    w.accept(again.clone(), false).unwrap();
    assert!(w.stopped().is_some() && w.state("a").missed);
    assert!(w.tick(DUE + 20_000).await.is_empty());
    // His switch on again: `rearm` lifts the stop and the miss; the
    // session copy pruned when the run ended is asked for again.
    again.pushed_ms += 1;
    let need = w.accept(again.clone(), true).unwrap();
    assert_eq!(need, vec![a.files[0].clone()]);
    send_all(&w, &again, &files("a"), &need);
    assert_eq!(w.stopped(), None);
    assert!(!w.state("a").missed);
    assert!(w.keeps_up(DUE));
    assert_eq!(w.tick(DUE + 30_000).await, vec!["a".to_string()]);
    assert_eq!(w.tick(DUE + 40_000).await, vec!["b".to_string()]);
}

#[tokio::test]
async fn a_failed_ping_stops_with_its_failure_named() {
    let r = Rig::new("fail");
    let w = r.server();
    held(&r, &w, "a");
    r.fake.answer(Answer::Fail("Not logged in".into()));
    assert_eq!(w.tick(DUE).await, vec!["a".to_string()]);
    let why = w.stopped().expect("stopped");
    assert!(why.contains("chat a failed (Not logged in)"), "{why}");
    assert_eq!(w.pings("a")[0].error.as_deref(), Some("Not logged in"));
}

#[tokio::test]
async fn a_repaired_last_turn_is_skipped_and_is_not_a_stop() {
    let r = Rig::new("repaired");
    let w = r.server();
    let scratch = r.root.join("fixture.jsonl");
    crate::cache_miss::repaired_session_fixture(&scratch);
    let mut fs = files("a");
    fs[0].2 = std::fs::read(&scratch).unwrap();
    let kit = kit_of(&r, "a", SENT, &fs);
    hold(&w, &kit, &fs);
    held(&r, &w, "b");
    assert_eq!(w.tick(DUE).await, vec!["a".to_string()]);
    assert_eq!(r.fake.calls(), 0, "no process for a repaired turn");
    let l = &w.pings("a")[0];
    assert_eq!(l.error.as_deref(), Some(SKIPPED_REPAIRED));
    assert!(!l.hit && l.by_fly());
    assert_eq!(w.stopped(), None, "not a stop");
    assert!(w.state("a").missed, "this reply's run is over");
    assert_eq!(w.tick(DUE + 10_000).await, vec!["b".to_string()]);
}

/// The double ping of 2026-12-02: the Mac pinged at its due in a dark
/// wake, its touch was lost when it slept, and this server pinged the
/// same chat 3 minutes later. Now the Mac claims first: a yes moves the
/// schedule here to that moment, so the server sends nothing in the cache
/// window it opens however silent the Mac goes after.
#[tokio::test]
async fn a_claimed_mac_ping_holds_the_server_back_until_its_touch_or_the_hours_last_call() {
    let r = Rig::new("claim");
    let w = r.server();
    let kit = held(&r, &w, "a");
    // The Mac, awake at its due, claims (the route stamps it as seen).
    let claim_at = DUE + 13_000;
    seen_at(&r.nl, claim_at);
    assert!(w.claim("a", claim_at), "due here too: the Mac may ping");
    let st = w.state("a");
    assert_eq!((st.touched_ms, st.claimed_ms), (None, Some(claim_at)));
    // A second claim in the hold is refused: one yes, one ping.
    assert!(!w.claim("a", claim_at + 20_000));
    // Its touch never comes (item 1196: it slept, or its ping failed).
    // Past the silence the server still waits for it — but only until
    // the hour's last call, never into a cold cache.
    let last_call = SENT + LAST_CALL_MS;
    for t in [claim_at + AWAY_AFTER_MS, last_call - 1] {
        assert!(
            w.tick(t).await.is_empty(),
            "no server ping at +{} ms",
            t - claim_at
        );
    }
    assert_eq!(r.fake.calls(), 0);
    assert_eq!(
        w.step_of(&kit, &w.state("a"), claim_at + MIN),
        Step::Wait(last_call)
    );
    assert_eq!(w.tick(last_call).await, vec!["a".to_string()]);
    assert!(last_call < SENT + keep_warm::TTL_MS, "inside the hour");
    // The Mac, back before pulling the line, claims again: refused — the
    // server has this round.
    assert!(!w.claim("a", last_call + 3 * MIN));
    assert_eq!(w.state("a").touched_ms, Some(last_call));
    // A chat this server does not hold is the Mac's.
    assert!(w.claim("other", claim_at));
}

/// The 12-02 double ping stays fixed: a claimed Mac ping whose touch
/// comes moves the schedule to it, and the server sends nothing in that
/// cache window.
#[tokio::test]
async fn a_claimed_mac_ping_that_touched_is_never_followed_by_a_server_ping_in_its_window() {
    let r = Rig::new("claimtouch");
    let w = r.server();
    let kit = held(&r, &w, "a");
    let claim_at = DUE + 13_000;
    seen_at(&r.nl, claim_at);
    assert!(w.claim("a", claim_at));
    let read_at = claim_at + 10_000;
    w.touch("a", kit.reply.sent_ms, read_at);
    for t in [
        read_at + AWAY_AFTER_MS,
        read_at + 30 * MIN,
        read_at + 55 * MIN - 1,
    ] {
        assert!(w.tick(t).await.is_empty(), "no server ping at {t}");
    }
    assert_eq!(r.fake.calls(), 0);
    assert_eq!(w.tick(read_at + 55 * MIN).await, vec!["a".to_string()]);
}

/// Item 1196, the 12-05 hand-over's timing as the item gives it: the last
/// ping at T, the Mac heard until T+58.7 min and never pinging (nor
/// claiming), then gone. The server's ping must land before T+60 — it
/// used to wait for 150 s of silence and land at ~T+61.
#[tokio::test]
async fn the_12_05_hand_over_gets_a_ping_before_the_hour() {
    let r = Rig::new("1196");
    let w = r.server();
    let kit = held(&r, &w, "a");
    let t = SENT + 5 * MIN;
    w.touch("a", kit.reply.sent_ms, t);
    let away_at = t + 58 * MIN + 42_000;
    // Tick every 10 s, the Mac heard every 45 s until it goes.
    let mut now = t;
    let mut seen = t;
    let mut pinged_at = None;
    while now < t + 61 * MIN {
        if now - seen >= crate::fly_warm::HEARTBEAT_MS && now <= away_at {
            seen = now;
            seen_at(&r.nl, seen);
            // Its heartbeat: the Mac is here.
            w.here();
        }
        if !w.tick(now).await.is_empty() {
            pinged_at = Some(now);
            break;
        }
        now += 10_000;
    }
    let at = pinged_at.expect("a ping");
    assert!(
        at < t + keep_warm::TTL_MS,
        "pinged at T+{:.1} min, after the hour",
        (at - t) as f64 / MIN as f64
    );
    assert!(at >= t + LAST_CALL_MS, "not before the Mac's own chance");
    let l = &w.pings("a")[0];
    assert!(l.hit && l.by_fly());
    assert_eq!(w.state("a").touched_ms, Some(at));
}

/// A ping sent at the hour's last call is not cancelled by the Mac's
/// heartbeat (an ordinary one is: see the next test).
#[tokio::test]
async fn the_macs_heartbeat_does_not_cancel_a_last_call_ping() {
    let r = Rig::new("lastcall");
    let w = Arc::new(r.server());
    held(&r, &w, "a");
    let at = SENT + LAST_CALL_MS;
    seen_at(&r.nl, at - 10_000);
    r.fake.answer(Answer::Hang);
    let ticking = {
        let w = w.clone();
        tokio::spawn(async move { w.tick(at).await })
    };
    r.fake.started.notified().await;
    w.here();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(!ticking.is_finished(), "the heartbeat left it running");
    // A claim while it runs is refused: one writer.
    assert!(!w.claim("a", at + 5_000));
    // The release (he sent, the chat closed) still stops it.
    w.release(&["a".to_string()]);
    assert!(ticking.await.unwrap().is_empty());
    assert!(w.pings("a").is_empty());
}

/// A claim that comes while this server is pinging the chat is refused
/// and moves nothing.
#[tokio::test]
async fn a_claim_during_a_server_ping_is_refused() {
    let r = Rig::new("claimfly");
    let w = Arc::new(r.server());
    held(&r, &w, "a");
    r.fake.answer(Answer::Hang);
    let ticking = {
        let w = w.clone();
        tokio::spawn(async move { w.tick(DUE).await })
    };
    r.fake.started.notified().await;
    assert!(!w.claim("a", DUE + 1_000));
    assert_eq!(
        w.state("a").touched_ms,
        None,
        "a refused claim moves nothing"
    );
    w.here();
    let _ = ticking.await;
}

#[tokio::test]
async fn the_macs_heartbeat_cancels_a_ping_in_flight_and_it_leaves_no_line() {
    let r = Rig::new("here");
    let w = Arc::new(r.server());
    held(&r, &w, "a");
    r.fake.answer(Answer::Hang);
    let ticking = {
        let w = w.clone();
        tokio::spawn(async move { w.tick(DUE).await })
    };
    r.fake.started.notified().await;
    let h = w.here();
    assert_eq!(h.kits.len(), 1);
    assert!(h.kits[0].pings.is_empty());
    assert!(ticking.await.unwrap().is_empty());
    assert!(w.pings("a").is_empty(), "no line");
    assert_eq!(w.stopped(), None, "a cancelled ping is not a miss");
    assert_eq!(w.state("a"), KitState::default());
}

#[tokio::test]
async fn a_newer_kit_or_a_release_mid_ping_leaves_no_line_and_no_old_state() {
    let r = Rig::new("mid");
    let w = Arc::new(r.server());
    held(&r, &w, "a");
    r.fake.answer(Answer::Hang);
    let t = {
        let w = w.clone();
        tokio::spawn(async move { w.tick(DUE).await })
    };
    r.fake.started.notified().await;
    let fs = files("a2");
    let mut newer = kit_of(&r, "a", SENT + 5 * MIN, &fs);
    newer.touched_ms = Some(SENT + 7 * MIN);
    hold(&w, &newer, &fs);
    assert!(t.await.unwrap().is_empty());
    assert!(w.pings("a").is_empty());
    assert_eq!(w.kit("a").as_ref(), Some(&newer));
    assert_eq!(
        w.state("a"),
        KitState {
            touched_ms: Some(SENT + 7 * MIN),
            ..KitState::default()
        }
    );
    // The new kit's blobs are kept, the old one's that it does not name go.
    assert!(w.root().join("blobs").join(sha256_hex(&fs[1].2)).is_file());
    assert!(
        !w.root()
            .join("blobs")
            .join(sha256_hex(&files("a")[1].2))
            .exists()
    );
    // A release mid-ping: the chat's folder is not made again.
    held(&r, &w, "b");
    let t = {
        let w = w.clone();
        tokio::spawn(async move { w.tick(DUE + 2 * MIN).await })
    };
    r.fake.started.notified().await;
    w.release(&["b".to_string()]);
    assert!(t.await.unwrap().is_empty());
    assert!(!w.kit_dir("b").exists());
}

#[tokio::test]
async fn release_removes_the_kit_its_files_and_its_stubs() {
    let r = Rig::new("release");
    let w = r.server();
    held(&r, &w, "a");
    assert_eq!(w.tick(DUE).await, vec!["a".to_string()]);
    assert!(w.root().join("stubs/a/ab12.jsonl").is_file());
    w.release(&["a".to_string(), "../x".to_string()]);
    assert!(w.kit("a").is_none());
    assert!(!w.kit_dir("a").exists());
    assert!(!w.root().join("stubs/a").exists());
    assert_eq!(
        std::fs::read_dir(w.root().join("blobs")).unwrap().count(),
        0
    );
    assert!(w.here().kits.is_empty());
    assert!(!w.keeps_up(DUE));
}

#[test]
fn the_machine_stays_up_only_while_a_ping_is_to_come() {
    let r = Rig::new("up");
    let w = r.server();
    assert!(!w.keeps_up(SENT), "no kit");
    let kit = held(&r, &w, "a");
    assert!(w.keeps_up(SENT + MIN), "a ping is to come");
    assert!(w.keeps_up(DUE), "one is due");
    assert!(!w.keeps_up(SENT + HOUR), "the cache went cold");
    // A kit whose run is over (read at the last ping the cap allows).
    let mut over = kit.clone();
    over.touched_ms = Some(SENT + 330 * MIN);
    over.pushed_ms += 1;
    w.accept(over.clone(), false).unwrap();
    assert_eq!(
        w.step_of(&over, &w.state("a"), SENT + 331 * MIN),
        Step::Idle(Why::Cap)
    );
    assert!(!w.keeps_up(SENT + 331 * MIN));
    w.release(&["a".to_string()]);
    let kit = held(&r, &w, "a");
    // Off, small, not the hour-long cache: nothing to come.
    let edits: [fn(&mut Kit); 3] = [
        |k| k.mode = Mode::Off,
        |k| k.reply.context = 1_000,
        |k| k.reply.one_hour = false,
    ];
    for (i, edit) in edits.iter().enumerate() {
        let mut k = kit.clone();
        edit(&mut k);
        k.pushed_ms += 7 + i as i64;
        w.accept(k, false).unwrap();
        assert!(!w.keeps_up(SENT + MIN), "edit {i}");
    }
    // Refused, stopped, or the switch off: never.
    let mut k = kit.clone();
    k.pushed_ms += 20;
    w.accept(k, false).unwrap();
    assert!(w.keeps_up(SENT + MIN));
    r.offset.store(60, Ordering::SeqCst);
    assert!(!w.keeps_up(SENT + MIN), "refused");
    r.offset.store(0, Ordering::SeqCst);
    w.write_stop("test", SENT);
    assert!(!w.keeps_up(SENT + MIN), "stopped");
    let _ = std::fs::remove_file(w.root().join("stopped.json"));
    assert!(w.keeps_up(SENT + MIN));
    let mut off = config(&r.mac);
    off.enabled = false;
    assert!(!r.server_with(off).keeps_up(SENT + MIN), "switch off");
}

/// The cap and a hold end the run here as on the Mac: the same
/// [`keep_warm::step`], so six pings 55 minutes apart by default and
/// thirteen under a 12-hour hold.
#[tokio::test]
async fn the_cap_and_a_hold_end_the_run_as_on_the_mac() {
    async fn run(r: &Rig, w: &FlyWarm, kit: &Kit) -> Vec<i64> {
        let mut now = SENT;
        let mut pings = Vec::new();
        loop {
            match w.step_of(kit, &w.state(&kit.chat), now) {
                Step::Wait(at) => now = at,
                Step::Ping => {
                    assert_eq!(w.tick(now).await, vec![kit.chat.clone()]);
                    pings.push((now - SENT) / MIN);
                }
                Step::Idle(why) => {
                    assert_eq!(why, Why::Cap);
                    break;
                }
            }
        }
        assert!(w.tick(now + HOUR).await.is_empty());
        assert_eq!(r.fake.calls(), w.pings(&kit.chat).len());
        pings
    }
    let r = Rig::new("cap");
    let w = r.server();
    let kit = held(&r, &w, "a");
    assert_eq!(run(&r, &w, &kit).await, vec![55, 110, 165, 220, 275, 330]);
    // The run is over: the big session copy goes, the kit and lines stay.
    assert!(!w.kit_dir("a").join("session.jsonl").exists());
    assert!(w.kit("a").is_some());
    assert_eq!(w.pings("a").len(), 6);
    let r = Rig::new("cap-hold");
    let w = r.server();
    let fs = files("a");
    let mut kit = kit_of(&r, "a", SENT, &fs);
    kit.hold = Some(Hold {
        hours: 12,
        until_ms: SENT + 12 * HOUR,
    });
    hold(&w, &kit, &fs);
    let got = run(&r, &w, &kit).await;
    assert_eq!(got, (1..=13).map(|i| i * 55).collect::<Vec<_>>());
}

// ---- What is kept ----

#[tokio::test]
async fn two_kits_naming_different_bytes_for_one_path_each_stage_their_own() {
    let r = Rig::new("bytes");
    let w = r.server();
    let a = held(&r, &w, "a");
    let b = held(&r, &w, "b");
    let settings = r.mac.join(".claude/settings.json");
    w.stage(&a).unwrap();
    assert_eq!(std::fs::read(&settings).unwrap(), files("a")[1].2);
    w.stage(&b).unwrap();
    assert_eq!(std::fs::read(&settings).unwrap(), files("b")[1].2);
    w.stage(&a).unwrap();
    assert_eq!(std::fs::read(&settings).unwrap(), files("a")[1].2);
    // And through a ping each.
    assert_eq!(w.tick(DUE).await, vec!["a".to_string()]);
    assert_eq!(std::fs::read(&settings).unwrap(), files("a")[1].2);
    assert_eq!(w.tick(DUE + 10_000).await, vec!["b".to_string()]);
    assert_eq!(std::fs::read(&settings).unwrap(), files("b")[1].2);
}

#[tokio::test]
async fn a_file_a_kit_no_longer_names_is_gone_from_the_staged_home_at_the_next_ping() {
    let r = Rig::new("gone");
    let w = r.server();
    let mut fs = files("a");
    fs.push((
        FileKind::Home,
        ".claude/agents/old.md".into(),
        b"old agent".to_vec(),
    ));
    let kit = kit_of(&r, "a", SENT, &fs);
    hold(&w, &kit, &fs);
    assert_eq!(w.tick(DUE).await, vec!["a".to_string()]);
    let old = r.mac.join(".claude/agents/old.md");
    assert!(old.is_file());
    // His next reply's kit: the agent was removed.
    let sent = SENT + 2 * HOUR;
    let fs = files("a");
    let kit = kit_of(&r, "a", sent, &fs);
    hold(&w, &kit, &fs);
    assert!(old.is_file(), "staged files change only at a ping");
    assert_eq!(w.tick(sent + 55 * MIN).await, vec!["a".to_string()]);
    assert!(!old.exists());
    assert!(r.mac.join(".claude/settings.json").is_file());
}

#[test]
fn a_blob_no_kit_names_is_swept_and_one_a_kit_names_is_kept() {
    let r = Rig::new("sweep");
    let w = r.server();
    held(&r, &w, "a");
    // Chat b names a's settings bytes and a folder file of its own.
    let mut fs = files("b");
    fs[1].2 = files("a")[1].2.clone();
    fs[2].2 = b"# b's folder\n".to_vec();
    let b = kit_of(&r, "b", SENT, &fs);
    let need = w.accept(b.clone(), false).unwrap();
    assert!(!need.contains(&b.files[1]), "already held by content");
    // A stray blob (of a kit replaced long ago) goes at the next change.
    let blob = |bytes: &[u8]| w.root().join("blobs").join(sha256_hex(bytes));
    std::fs::write(blob(b"stray"), b"stray").unwrap();
    w.release(&["a".to_string()]);
    assert!(!blob(b"stray").exists());
    assert!(blob(&files("a")[1].2).is_file(), "b names it");
    assert!(!blob(&files("a")[2].2).exists(), "only a named it");
    // A file sent for b, accepted before another chat's sweep, is kept.
    send_all(&w, &b, &fs, &need);
    w.release(&["nobody".to_string()]);
    assert!(blob(&fs[2].2).is_file());
    assert_eq!(w.refusal(&b, DUE), None);
}

/// Review fix 6: a blob another chat's release sweeps while a kit is
/// being taken is either kept (the kit was written first) or asked for —
/// never assumed present and gone.
#[test]
fn a_blob_swept_while_a_kit_is_taken_is_kept_or_asked_for() {
    let r = Rig::new("race");
    let w = r.server();
    for i in 0..60 {
        held(&r, &w, "b");
        let mut fs = files(&format!("a{i}"));
        // Chat a names b's settings bytes: today only b's kit holds them.
        fs[1].2 = files("b")[1].2.clone();
        let a = kit_of(&r, "a", SENT + i, &fs);
        let need = std::thread::scope(|s| {
            s.spawn(|| w.release(&["b".to_string()]));
            w.accept(a.clone(), false).unwrap()
        });
        assert!(
            w.stored("a", &a.files[1]).is_file() || need.contains(&a.files[1]),
            "round {i}: the settings blob is gone and was not asked for"
        );
        w.release(&["a".to_string()]);
    }
}

#[test]
fn the_size_cap_holds_for_kits_and_for_what_arrives() {
    let r = Rig::new("cap-size");
    let mut w = r.server();
    let big = |tag: &str, byte: u8| {
        let mut fs = files(tag);
        fs[0].2 = vec![byte; 40_000];
        fs
    };
    let (fa, fb, fc) = (big("a", b'a'), big("b", b'b'), big("c", b'c'));
    let a = kit_of(&r, "a", SENT, &fa);
    let b = kit_of(&r, "b", SENT, &fb);
    w.cfg.max_bytes = 70_000;
    let na = w.accept(a.clone(), false).unwrap();
    w.accept(b.clone(), false).unwrap();
    // Each fit alone; both do not.
    send_all(&w, &a, &fa, &na);
    let e = w.put(
        "b",
        FileKind::Session,
        &b.files[0].rel,
        &b.files[0].sha256,
        &fb[0].2,
    );
    assert!(matches!(e, Err(Refuse::Full(_))), "{e:?}");
    assert!(e.unwrap_err().to_string().contains("no room"));
    let c = kit_of(&r, "c", SENT, &fc);
    assert!(matches!(w.accept(c, false), Err(Refuse::Full(_))));
    // A new session copy for a replaces a's own: it is not counted twice.
    let fa2 = big("a", b'z');
    let a2 = kit_of(&r, "a", SENT + HOUR, &fa2);
    let need = w.accept(a2.clone(), false).unwrap();
    send_all(&w, &a2, &fa2, &need);
}

#[tokio::test]
async fn with_the_switch_off_nothing_is_taken_and_nothing_runs() {
    let r = Rig::new("off");
    let on = r.server();
    let kit = held(&r, &on, "a");
    let mut cfg = config(&r.mac);
    cfg.enabled = false;
    let w = r.server_with(cfg);
    assert_eq!(w.accept(kit.clone(), false), Err(Refuse::Off));
    let f = &kit.files[1];
    assert_eq!(
        w.put("a", f.kind, &f.rel, &f.sha256, &files("a")[1].2),
        Err(Refuse::Off)
    );
    assert!(w.tick(DUE).await.is_empty());
    assert_eq!(r.fake.calls(), 0);
    assert!(!w.keeps_up(DUE));
    let h = w.here();
    assert!(!h.enabled && h.cli_version.is_none());
    assert!(Refuse::Off.to_string().contains(ENABLE_ENV));
}

// ---- The CLI ----

#[test]
fn a_result_line_reads_as_a_pings_figures() {
    let v = serde_json::json!({
        "type": "result", "is_error": false, "result": "ok",
        "total_cost_usd": 0.0512,
        "usage": {"cache_read_input_tokens": 199_000, "cache_creation_input_tokens": 300,
                  "input_tokens": 3, "output_tokens": 2},
        "modelUsage": {"claude-opus-4": {}}
    });
    let p = parse_result(&v);
    assert_eq!(
        (p.cache_read, p.cache_write, p.input, p.output),
        (199_000, 300, 3, 2)
    );
    assert_eq!(p.cost_usd, Some(0.0512));
    assert_eq!(p.model.as_deref(), Some("claude-opus-4"));
    assert_eq!(p.error, None);
    let e = parse_result(&serde_json::json!({"type": "result", "is_error": true, "result": ""}));
    assert_eq!(e.error.as_deref(), Some("the ping ended in an error"));
}

#[cfg(unix)]
fn sh(cwd: &Path, script: &str, env: Vec<(String, String)>) -> Staged {
    Staged {
        binary: "/bin/sh".into(),
        cwd: cwd.to_path_buf(),
        argv: vec!["-c".into(), script.into()],
        env,
        env_remove: vec!["NIGHTLOOM_TEST_GONE".into()],
        session_file: cwd.join("s.jsonl"),
    }
}

/// The CLI runs with the staged environment over the server's own:
/// `HOME` the Mac's, `PATH` inherited.
#[cfg(unix)]
#[tokio::test]
async fn run_cli_reads_the_result_with_the_staged_environment() {
    let r = Rig::new("cli");
    let script = r#"printf '{"type":"result","is_error":true,"result":"%s|%s|%s","usage":{"cache_read_input_tokens":7}}\n' "$HOME" "$KEEP" "${PATH:+path}""#;
    let env = vec![
        ("HOME".to_string(), r.mac.to_string_lossy().into_owned()),
        ("KEEP".to_string(), "yes".to_string()),
    ];
    let got = run_cli(sh(&r.root, script, env), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(got.cache_read, 7);
    assert_eq!(
        got.error.as_deref(),
        Some(format!("{}|yes|path", r.mac.display()).as_str())
    );
    let none = run_cli(
        sh(&r.root, "echo not json", vec![]),
        CancellationToken::new(),
    )
    .await;
    assert_eq!(none.unwrap_err(), "the CLI ended without a result");
}

/// Item 1112: a fork's `total_cost_usd` starts from the session's running
/// cost, so the server's ping line shows the cost the Mac's shows for the
/// same 159,013-token cache read (both: total less the restored cost,
/// `session_figures::own_cost`), not the whole session's $1.30.
#[cfg(unix)]
#[tokio::test]
async fn a_ping_costs_what_it_added_not_the_sessions_running_total() {
    let r = Rig::new("cost");
    let staged = sh(
        &r.root,
        r#"printf '{"type":"result","is_error":false,"result":"ok","total_cost_usd":1.3027,"usage":{"cache_read_input_tokens":159013,"cache_creation_input_tokens":0,"input_tokens":3,"output_tokens":2}}\n'"#,
        vec![],
    );
    std::fs::write(
        &staged.session_file,
        "{\"type\":\"user\"}\n{\"type\":\"cost-state\",\"totalCostUSD\":1.2724}\n",
    )
    .unwrap();
    let got = run_cli(staged, CancellationToken::new()).await.unwrap();
    assert_eq!(got.cache_read, 159_013);
    let cost = got.cost_usd.unwrap();
    assert!((cost - 0.0303).abs() < 1e-9, "{cost}");
    // The Mac's path, over the same two figures.
    let mac = crate::session_figures::own_cost(Some(1.3027), Some(1.2724)).unwrap();
    assert!((mac - cost).abs() < 1e-12);
    // No cost-state in the copy: the total stands, as on the Mac.
    std::fs::write(r.root.join("s.jsonl"), "{\"type\":\"user\"}\n").unwrap();
    let again = run_cli(
        sh(
            &r.root,
            r#"printf '{"type":"result","total_cost_usd":0.5}\n'"#,
            vec![],
        ),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(again.cost_usd, Some(0.5));
}

/// A cancelled ping's process is killed, not left running.
#[cfg(unix)]
#[tokio::test]
async fn run_cli_kills_the_process_when_cancelled() {
    let r = Rig::new("kill");
    let pid_file = r.root.join("pid");
    let script = format!("echo $$ > '{}'; exec sleep 30", pid_file.display());
    let cancel = CancellationToken::new();
    let run = tokio::spawn(run_cli(sh(&r.root, &script, vec![]), cancel.clone()));
    let mut pid = String::new();
    for _ in 0..100 {
        pid = std::fs::read_to_string(&pid_file).unwrap_or_default();
        if !pid.trim().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!pid.trim().is_empty(), "the process started");
    let started = std::time::Instant::now();
    cancel.cancel();
    let e = run.await.unwrap().unwrap_err();
    assert!(e.contains("cancelled"), "{e}");
    assert!(started.elapsed() < Duration::from_secs(5));
    // Gone (or a zombie waiting to be reaped), never still sleeping.
    let mut alive = true;
    for _ in 0..40 {
        let out = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", pid.trim()])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if stat.is_empty() || stat.starts_with('Z') {
            alive = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!alive, "the CLI was killed");
}

// ---- The routes, over a real listener on 127.0.0.1 ----

pub(crate) mod routes {
    use super::*;
    use crate::fly_warm::Touch;
    use crate::remote::{
        ApproveRequest, Asset, ChatRow, Event, Handed, Host, ProjectRow, RemoteState, Server,
    };
    use crate::sync::{Client, SyncServer};
    use nightloom_core::SessionEvent;
    use tokio::sync::broadcast;

    const TOKEN: &str = "test-token-not-a-secret";

    /// A host that serves nothing but its sync home (as `sync/tests.rs`').
    struct SyncOnly(Arc<SyncServer>, broadcast::Sender<Event>);

    #[async_trait::async_trait]
    impl Host for SyncOnly {
        async fn state(&self) -> RemoteState {
            RemoteState::default()
        }
        async fn chats(&self, _: Option<&str>) -> Result<Vec<ChatRow>, String> {
            Ok(Vec::new())
        }
        async fn projects(&self) -> Result<Vec<ProjectRow>, String> {
            Ok(Vec::new())
        }
        async fn transcript(&self, _: Option<&str>, _: &str) -> Result<Vec<SessionEvent>, String> {
            Err("no".into())
        }
        async fn send(&self, _: Option<&str>, _: &str) -> Result<Handed, String> {
            Err("no".into())
        }
        async fn new_chat(&self, _: Option<&str>, _: &str) -> Result<Handed, String> {
            Err("no".into())
        }
        async fn rename(&self, _: &str, _: &str) -> Result<(), String> {
            Err("no".into())
        }
        async fn open(&self, _: &str) -> Result<(), String> {
            Err("no".into())
        }
        async fn approve(&self, _: ApproveRequest) -> Result<(), String> {
            Err("no".into())
        }
        async fn cancel(&self, _: Option<&str>) -> Result<(), String> {
            Err("no".into())
        }
        fn events(&self) -> broadcast::Receiver<Event> {
            self.1.subscribe()
        }
        fn asset(&self, _: &str) -> Option<Asset> {
            None
        }
        fn sync(&self) -> Option<Arc<SyncServer>> {
            Some(self.0.clone())
        }
    }

    async fn listen(r: &Rig) -> (Server, Client) {
        listen_home(&r.nl, &r.root).await
    }

    /// Item 1063 (2026-12-08): the routes over Nightloom home `nl` (scratch
    /// under `root`), with `w` the server they use — for the compaction's
    /// sync tests in `fly_compact_tests`.
    pub(crate) async fn listen_with(w: Arc<FlyWarm>, nl: &Path, root: &Path) -> (Server, Client) {
        lock(&SERVERS).push(w);
        listen_home(nl, root).await
    }

    async fn listen_home(nl: &Path, root: &Path) -> (Server, Client) {
        let sync = Arc::new(SyncServer::new(nl, root.join("server-claude")));
        let (tx, _) = broadcast::channel(4);
        let server = Server::start_for_test(
            "127.0.0.1:0".parse().unwrap(),
            TOKEN.into(),
            Arc::new(SyncOnly(sync, tx)),
        )
        .await
        .unwrap();
        let client = Client::new(&format!("http://{}", server.addr()), TOKEN).unwrap();
        (server, client)
    }

    /// The Mac's whole conversation with an enabled server: the kit, its
    /// files (a `.claude/…` path through the wildcard), a touch, the
    /// heartbeat, a release — each marking the Mac as heard.
    #[tokio::test]
    async fn the_warm_routes_take_a_kit_its_files_a_touch_a_heartbeat_and_a_release() {
        let r = Rig::new("routes");
        // The routes use the first server made over the home (`of`).
        let w = Arc::new(r.server());
        lock(&SERVERS).push(w.clone());
        let (server, client) = listen(&r).await;
        let fs = files("a");
        let kit = kit_of(&r, "a", SENT, &fs);
        let sources: Vec<PathBuf> = fs
            .iter()
            .enumerate()
            .map(|(i, (_, _, bytes))| {
                let p = r.root.join(format!("src-{i}"));
                std::fs::write(&p, bytes).unwrap();
                p
            })
            .collect();
        let sent = crate::fly_warm::push(&client, &kit, &sources, false)
            .await
            .unwrap();
        assert_eq!(sent, 4);
        assert!(crate::sync::lease::mac_last_seen(&r.nl).is_some(), "heard");
        assert_eq!(w.refusal(&kit, DUE), None, "every file arrived");
        assert_eq!(
            crate::fly_warm::push(&client, &kit, &sources, false).await,
            Ok(0)
        );
        // A file the kit does not name.
        let mut odd = kit.files[1].clone();
        odd.rel = ".claude/other.json".into();
        let e = client
            .warm_file("a", &odd, fs[1].2.clone())
            .await
            .unwrap_err();
        assert!(e.contains("names no such file"), "{e}");
        client
            .warm_touch(&Touch {
                chat: "a".into(),
                reply_sent_ms: SENT,
                touched_ms: SENT + 30 * MIN,
            })
            .await
            .unwrap();
        assert_eq!(w.state("a").touched_ms, Some(SENT + 30 * MIN));
        let h = client.warm_here().await.unwrap();
        assert!(h.enabled);
        assert_eq!(h.cli_version.as_deref(), Some(VERSION));
        assert_eq!(h.kits.len(), 1);
        assert!(h.kits[0].armed);
        assert_eq!(h.kits[0].ask_dir, "/Users/him/ask/a");
        client.warm_release(&["a".to_string()]).await.unwrap();
        assert!(w.kit("a").is_none());
        assert!(client.warm_here().await.unwrap().kits.is_empty());
        server.stop().await;
    }

    /// The server's switch off: the kit, file and touch routes refuse
    /// with its reason, the heartbeat says so, and a release is taken.
    #[tokio::test]
    async fn with_the_switch_off_the_routes_say_so() {
        let r = Rig::new("routes-off");
        let mut cfg = config(&r.mac);
        cfg.enabled = false;
        let w = Arc::new(r.server_with(cfg));
        lock(&SERVERS).push(w.clone());
        let (server, client) = listen(&r).await;
        let fs = files("a");
        let kit = kit_of(&r, "a", SENT, &fs);
        let off = |e: String| assert!(e.contains(ENABLE_ENV), "{e}");
        off(crate::fly_warm::push(&client, &kit, &[], false)
            .await
            .unwrap_err());
        off(client
            .warm_file("a", &kit.files[1], fs[1].2.clone())
            .await
            .unwrap_err());
        off(client
            .warm_touch(&Touch {
                chat: "a".into(),
                reply_sent_ms: SENT,
                touched_ms: SENT,
            })
            .await
            .unwrap_err());
        assert!(!client.warm_here().await.unwrap().enabled);
        client.warm_release(&["a".to_string()]).await.unwrap();
        server.stop().await;
    }
}

/// Item 1270: an aside restarted a run whose reply is older than the cap
/// (12-14: a 6.5-day-old reply, an aside at 2:25 PM). The kit's
/// `run_from_ms` moves the cap's start to the aside, so the server pings
/// it; without it the run is over before it starts.
#[test]
fn a_run_an_aside_restarted_counts_its_cap_from_the_aside() {
    let r = Rig::new("run-from");
    let w = r.server();
    let fs = files("a");
    let aside = SENT + 7 * 24 * HOUR;
    let mut kit = kit_of(&r, "a", SENT, &fs);
    kit.touched_ms = Some(aside);
    hold(&w, &kit, &fs);
    let st = KitState {
        touched_ms: Some(aside),
        ..KitState::default()
    };
    assert_eq!(
        w.step_of(&kit, &st, aside + MIN),
        Step::Idle(Why::Cap),
        "before 1270: the cap counted from the old reply"
    );
    kit.run_from_ms = Some(aside);
    assert_eq!(
        w.step_of(&kit, &st, aside + MIN),
        Step::Wait(aside + 55 * MIN)
    );
    // A kit from an older Mac (no field) reads as before.
    let json = serde_json::to_string(&kit_of(&r, "a", SENT, &fs)).unwrap();
    assert!(!json.contains("run_from_ms"), "{json}");
}
