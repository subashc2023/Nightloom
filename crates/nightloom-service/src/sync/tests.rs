//! The sync over loopback: a real listener (`Server::start_for_test`) with
//! a sync home, the Mac's push and pull through [`Client`], and scratch
//! folders for both machines. No network beyond 127.0.0.1; no real model.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use nightloom_core::{ChatKind, ChatMode, Session, SessionEvent};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::fork::{self, rewrite_cli};
use super::pull::{self, MacSide};
use super::push::{self, MacSnapshot, PushCache};
use super::*;
use crate::agent::cli_session::{self, MEASURED_VERSION};
use crate::agent_turn::AGENT;
use crate::project::Project;
use crate::remote::{
    ApproveRequest, Asset, ChatRow, Event, Handed, Host, ProjectRow, RemoteState, Server,
};

const TOKEN: &str = "test-token-not-a-secret";

fn scratch(name: &str) -> PathBuf {
    crate::project::set_config_dir(
        std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
    );
    let dir = std::env::temp_dir().join(format!("nl-sync-{name}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A Claude Code session file of the measured shape, dummy content: two
/// nodes and a bookkeeping line, every node in `cwd`, plus a sidechain
/// node in a subfolder and one elsewhere.
fn cli_fixture(sid: &str, cwd: &str) -> String {
    let node = |uuid: &str, parent: Option<&str>, kind: &str, at: &str, text: &str| {
        json!({
            "parentUuid": parent, "isSidechain": false, "type": kind, "uuid": uuid,
            "timestamp": "2026-09-30T10:00:00.000Z", "userType": "external",
            "cwd": at, "sessionId": sid, "version": MEASURED_VERSION,
            "message": { "role": kind, "content": text },
        })
        .to_string()
    };
    [
        node("u1", None, "user", cwd, "hello"),
        node("a1", Some("u1"), "assistant", cwd, "hi"),
        node(
            "a2",
            Some("a1"),
            "assistant",
            &format!("{cwd}/sub"),
            "in a subfolder",
        ),
        node("a3", Some("a2"), "assistant", "/elsewhere", "elsewhere"),
        json!({"type": "last-prompt", "lastPrompt": "hello", "sessionId": sid}).to_string(),
    ]
    .join("\n")
        + "\n"
}

/// A Nightloom log in `dir` naming CLI session `sid`.
fn chat_with_cli(dir: &Path, sid: &str) -> Session {
    let mut s = Session::start(dir, ChatMode::Normal, ChatKind::Build).unwrap();
    s.record_user("hello from a test");
    s.record_agent_session(AGENT, sid);
    s
}

fn project(id: &str, name: &str, workspace: &Path, away: bool) -> Project {
    Project {
        id: id.into(),
        name: name.into(),
        workspace: Some(workspace.to_path_buf()),
        source: None,
        extra_folders: Vec::new(),
        available_away: away,
        created: Utc::now(),
        last_opened: Utc::now(),
    }
}

/// Every file under `root`, relative.
fn tree(root: &Path) -> BTreeSet<PathBuf> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| e.path().strip_prefix(root).unwrap().to_path_buf())
        .collect()
}

/// A host that serves nothing but its sync home.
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

async fn listen(sync: Arc<SyncServer>) -> (Server, Client) {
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

/// The Mac's side for a test: a config, a vault, a CLI folder, projects.
struct Mac {
    root: PathBuf,
    snap: MacSnapshot,
}

fn mac(root: &Path, projects: Vec<Project>) -> Mac {
    let config = root.join("config");
    let vault = config.join("knowledge");
    fs::create_dir_all(vault.join("topic")).unwrap();
    fs::write(config.join("AGENTS.md"), "user memory").unwrap();
    fs::write(vault.join("topic").join("note.md"), "a vault note").unwrap();
    fs::write(vault.join(".hidden"), "never sent").unwrap();
    Mac {
        root: root.to_path_buf(),
        snap: MacSnapshot {
            config,
            vault,
            projects,
            claude_projects: root.join("claude-projects"),
            unfiled: None,
            pending: true,
        },
    }
}

/// Push into a loopback listener: only `mirror/` changes on the server,
/// the second push of an unchanged snapshot sends nothing, a changed log is
/// the one file sent, and a project outside the snapshot (since item 1351
/// that is only one the Mac no longer has) sends nothing at all.
#[tokio::test]
async fn a_push_writes_only_under_mirror_sends_only_changes_and_nothing_unmarked() {
    let root = scratch("push");
    let ws_marked = root.join("ws-marked");
    let ws_unmarked = root.join("ws-unmarked");
    fs::create_dir_all(&ws_marked).unwrap();
    fs::create_dir_all(&ws_unmarked).unwrap();
    fs::write(ws_marked.join("AGENTS.md"), "project memory").unwrap();
    fs::write(ws_unmarked.join("AGENTS.md"), "SECRET-PROJECT memory").unwrap();
    let marked = project(
        &uuid::Uuid::new_v4().to_string(),
        "Marked",
        &ws_marked,
        true,
    );
    let unmarked_id = uuid::Uuid::new_v4().to_string();
    let unmarked = project(&unmarked_id, "SECRET-PROJECT", &ws_unmarked, false);
    // Item 1351: the Mac sends every project it has; "unmarked" here is one
    // it no longer lists (forgotten), so not in the snapshot.
    let m = mac(&root, vec![marked.clone()]);

    // A chat in each, each with a CLI file; an incognito chat in the marked one.
    let sid = uuid::Uuid::new_v4().to_string();
    let chat = chat_with_cli(&marked.session_dir(), &sid);
    let slug = cli_session::project_folder(&ws_marked);
    fs::create_dir_all(m.snap.claude_projects.join(&slug)).unwrap();
    fs::write(
        m.snap
            .claude_projects
            .join(&slug)
            .join(format!("{sid}.jsonl")),
        cli_fixture(&sid, &ws_marked.to_string_lossy()),
    )
    .unwrap();
    let secret_sid = uuid::Uuid::new_v4().to_string();
    let secret_chat = chat_with_cli(&unmarked.session_dir(), &secret_sid);
    let mut incognito =
        Session::start(marked.session_dir(), ChatMode::Incognito, ChatKind::Build).unwrap();
    incognito.record_user("incognito words");

    let home = root.join("server-home");
    fs::create_dir_all(home.join("projects")).unwrap();
    fs::write(home.join("holder.lock"), "serve").unwrap();
    let before = tree(&home);
    let sync = Arc::new(SyncServer::new(&home, root.join("server-claude")));
    let (server, client) = listen(sync.clone()).await;

    // Items 1044 + 1057: each chat's asides and aside records, beside its
    // log; only the marked, normal chat's go.
    let asides_doc = json!({"v": 1, "open": [{"quote": null, "turns": [{"question": "why", "answer": "because", "error": null, "cancelled": false}]}], "past": []});
    for s in [&chat, &secret_chat, &incognito] {
        let Some(log) = s.log_path() else { continue };
        let ask = crate::approval_rules::ask_dir_of_log(log).unwrap();
        crate::aside_store::write_asides(&ask, &asides_doc).unwrap();
        crate::aside_store::append_request(&ask, &crate::aside_store::RequestRecord::default())
            .unwrap();
    }

    let mut cache = PushCache::default();
    let mut skipped = Vec::new();
    let out = push::collect(&m.snap, &mut cache, &mut skipped);
    assert!(skipped.is_empty(), "{skipped:?}");
    let paths: Vec<&str> = out.iter().map(|o| o.entry.path.as_str()).collect();
    for p in &paths {
        assert!(!p.contains(&unmarked_id), "an unmarked project's file: {p}");
        assert!(
            !p.contains(&secret_chat.id),
            "an unmarked project's chat: {p}"
        );
        assert!(!p.contains(&incognito.id), "an incognito chat: {p}");
        assert!(
            !p.contains(&secret_sid),
            "an unmarked project's CLI file: {p}"
        );
    }
    let report = push::send(&client, out, skipped).await.unwrap();
    assert_eq!(report.sent, report.files);
    assert_eq!(report.removed, 0);

    // Only `mirror/` changed.
    let after = tree(&home);
    let new: Vec<&PathBuf> = after.difference(&before).collect();
    assert!(!new.is_empty());
    for p in &new {
        assert!(
            // Item 781: the server's own note of when the Mac last spoke.
            p.starts_with(MIRROR_DIR) || p.as_path() == std::path::Path::new("sync/mac-seen.json"),
            "written outside mirror/: {}",
            p.display()
        );
    }
    let mirror = home.join(MIRROR_DIR);
    let base = format!("projects/{}", marked.id);
    for want in [
        "AGENTS.md".to_string(),
        "knowledge/topic/note.md".into(),
        "projects.json".into(),
        format!("{base}/AGENTS.md"),
        format!("{base}/sessions/{}.jsonl", chat.id),
        format!("claude/{slug}/{sid}.jsonl"),
        format!("{base}/sessions/ask/{}/asides.json", chat.id),
        format!("{base}/sessions/ask/{}/aside-requests.jsonl", chat.id),
    ] {
        assert!(mirror.join(&want).is_file(), "missing {want}");
    }
    assert!(!mirror.join("knowledge/.hidden").exists());
    // Item 1044: the away server reads the mirrored asides beside the
    // mirrored log, as its host's `asides` does.
    let mirrored_log = mirror.join(format!("{base}/sessions/{}.jsonl", chat.id));
    let ask = crate::approval_rules::ask_dir_of_log(&mirrored_log).unwrap();
    assert_eq!(
        crate::aside_store::read_asides(&ask),
        Some(asides_doc.clone())
    );
    assert!(
        !mirror
            .join(format!("{base}/sessions/ask/{}/asides.json", incognito.id))
            .exists()
    );
    // Byte for byte, and read-only.
    assert_eq!(
        fs::read(mirror.join(format!("{base}/sessions/{}.jsonl", chat.id))).unwrap(),
        fs::read(chat.log_path().unwrap()).unwrap()
    );
    assert!(
        fs::metadata(mirror.join("AGENTS.md"))
            .unwrap()
            .permissions()
            .readonly()
    );
    // Nothing of the unmarked project anywhere on the server.
    for p in tree(&home) {
        let text = fs::read_to_string(home.join(&p)).unwrap_or_default();
        assert!(!text.contains("SECRET-PROJECT"), "{}", p.display());
        assert!(!p.to_string_lossy().contains(&unmarked_id));
    }
    assert_eq!(
        Layout::new(&home).projects(),
        vec![MirrorProject {
            id: marked.id.clone(),
            name: "Marked".into(),
            source: None,
        }]
    );

    // Unchanged: the manifest goes, no file follows.
    let mut skipped = Vec::new();
    let again = push::collect(&m.snap, &mut cache, &mut skipped);
    let report = push::send(&client, again, skipped).await.unwrap();
    assert_eq!(report.sent, 0);

    // One chat grows: it alone is sent.
    let mut chat = Session::load(chat.log_path().unwrap()).unwrap();
    chat.record_user("a second message");
    let mut skipped = Vec::new();
    let third = push::collect(&m.snap, &mut cache, &mut skipped);
    let report = push::send(&client, third, skipped).await.unwrap();
    assert_eq!(report.sent, 1);
    assert_eq!(
        fs::read(mirror.join(format!("{base}/sessions/{}.jsonl", chat.id))).unwrap(),
        fs::read(chat.log_path().unwrap()).unwrap()
    );

    // He forgets the project on the Mac: its copies leave the server at
    // the next push.
    let mut unmarked_now = m.snap.clone();
    unmarked_now.projects.clear();
    let mut skipped = Vec::new();
    let fourth = push::collect(&unmarked_now, &mut cache, &mut skipped);
    let report = push::send(&client, fourth, skipped).await.unwrap();
    assert!(report.removed >= 3, "{report:?}");
    assert!(!mirror.join(&base).exists());
    assert!(mirror.join("AGENTS.md").is_file());

    // A wrong token is refused before anything is read.
    let bad = Client::new(&format!("http://{}", server.addr()), "wrong").unwrap();
    let err = push::send(&bad, Vec::new(), Vec::new()).await.unwrap_err();
    assert!(err.contains("refused the token"), "{err}");
    server.stop().await;
    let _ = m.root;
    fs::remove_dir_all(&root).ok();
}

/// The Mac's model list (item 272) goes up as `mirror/model-list.json`,
/// byte for byte, even with no project marked; a change is sent again; a
/// list deleted on the Mac leaves the server at the next push.
#[tokio::test]
async fn the_model_list_goes_up_as_is_and_leaves_when_the_mac_drops_it() {
    let root = scratch("models");
    let m = mac(&root, Vec::new());
    let list = m.snap.config.join(MODEL_LIST_FILE);
    fs::write(&list, r#"{"models": ["opus", "a-fake-model"]}"#).unwrap();

    let home = root.join("server-home");
    fs::create_dir_all(&home).unwrap();
    let sync = Arc::new(SyncServer::new(&home, root.join("server-claude")));
    let (server, client) = listen(sync).await;
    let mirrored = home.join(MIRROR_DIR).join("model-list.json");

    let mut cache = PushCache::default();
    let mut skipped = Vec::new();
    let out = push::collect(&m.snap, &mut cache, &mut skipped);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(out.iter().any(|o| o.entry.path == "model-list.json"));
    push::send(&client, out, skipped).await.unwrap();
    assert_eq!(fs::read(&mirrored).unwrap(), fs::read(&list).unwrap());

    // Changed on the Mac: it alone is sent.
    fs::write(&list, r#"{"models": ["sonnet"], "away_default": "sonnet"}"#).unwrap();
    let mut skipped = Vec::new();
    let out = push::collect(&m.snap, &mut cache, &mut skipped);
    let report = push::send(&client, out, skipped).await.unwrap();
    assert_eq!(report.sent, 1);
    assert_eq!(fs::read(&mirrored).unwrap(), fs::read(&list).unwrap());

    // Gone from the Mac: gone from the server.
    fs::remove_file(&list).unwrap();
    let mut skipped = Vec::new();
    let out = push::collect(&m.snap, &mut cache, &mut skipped);
    let report = push::send(&client, out, skipped).await.unwrap();
    assert_eq!(report.removed, 1, "{report:?}");
    assert!(!mirrored.exists());

    server.stop().await;
    fs::remove_dir_all(&root).ok();
}

/// Item 275: "No project" marked, the Mac's no-project chats go up as a
/// marked project's do — the log under `mirror/unfiled/sessions/`, its CLI
/// file under `mirror/claude/`, an incognito one not at all — and a
/// no-project chat started on the server still comes down into the Mac's
/// no-project folder. Unmarked, the copies leave at the next push.
#[tokio::test]
async fn no_project_marked_sends_the_macs_no_project_chats_and_server_ones_come_down() {
    let root = scratch("unfiled");
    let mut m = mac(&root, Vec::new());
    let mac_unfiled = m.snap.config.join(UNFILED_DIR).join("sessions");
    m.snap.unfiled = Some(mac_unfiled.clone());

    // On the Mac: a no-project chat with a CLI file, and an incognito one.
    let sid = uuid::Uuid::new_v4().to_string();
    let chat = chat_with_cli(&mac_unfiled, &sid);
    let mac_home = root.join("mac-home");
    let slug = cli_session::project_folder(&mac_home);
    fs::create_dir_all(m.snap.claude_projects.join(&slug)).unwrap();
    let mac_cli = m
        .snap
        .claude_projects
        .join(&slug)
        .join(format!("{sid}.jsonl"));
    fs::write(&mac_cli, cli_fixture(&sid, &mac_home.to_string_lossy())).unwrap();
    let mut incognito = Session::start(&mac_unfiled, ChatMode::Incognito, ChatKind::Build).unwrap();
    incognito.record_user("incognito words");

    // On the server: a no-project chat of its own, for the Mac to take down.
    let home = root.join("server-home");
    let server_claude = root.join("server-claude");
    let server_chat = chat_with_cli(
        &home.join(UNFILED_DIR).join("sessions"),
        &uuid::Uuid::new_v4().to_string(),
    );
    let sync = Arc::new(SyncServer::new(&home, &server_claude));
    let (server, client) = listen(sync.clone()).await;

    // Up.
    let mut cache = PushCache::default();
    let mut skipped = Vec::new();
    let out = push::collect(&m.snap, &mut cache, &mut skipped);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(
        out.iter().all(|o| !o.entry.path.contains(&incognito.id)),
        "an incognito chat is never sent"
    );
    push::send(&client, out, skipped).await.unwrap();
    let layout = Layout::new(&home);
    let mirrored = layout.unfiled_sessions().join(format!("{}.jsonl", chat.id));
    assert_eq!(
        fs::read(&mirrored).unwrap(),
        fs::read(chat.log_path().unwrap()).unwrap()
    );
    assert_eq!(
        fs::read(layout.claude().join(&slug).join(format!("{sid}.jsonl"))).unwrap(),
        fs::read(&mac_cli).unwrap()
    );
    assert!(
        layout.needs_fork(&mirrored),
        "the Mac's copy is read-only on the server"
    );
    // The server's own chat is not the mirror's, and stays in the outbox.
    assert!(
        sync.outbox()
            .unwrap()
            .iter()
            .any(|e| e.chat == server_chat.id && e.project.is_none())
    );

    // Down: the server's no-project chat lands in the Mac's no-project folder.
    let side = pull::mac_side(&m.snap.config, Vec::new());
    assert_eq!(side.unfiled_sessions, mac_unfiled);
    let report = pull::run(&client, &side).await.unwrap();
    assert_eq!(report.placed.len(), 1, "{report:?}");
    assert_eq!(
        report.placed[0].log,
        mac_unfiled.join(format!("{}.jsonl", server_chat.id))
    );

    // Unmarked: the mirrored no-project chats leave the server.
    m.snap.unfiled = None;
    let mut skipped = Vec::new();
    let out = push::collect(&m.snap, &mut cache, &mut skipped);
    let report = push::send(&client, out, skipped).await.unwrap();
    assert!(report.removed >= 1, "{report:?}");
    assert!(!mirrored.exists());

    server.stop().await;
    fs::remove_dir_all(&root).ok();
}

/// The server refuses a path outside the mirror's shapes and a body whose
/// hash does not match.
#[test]
fn the_server_refuses_odd_paths_and_bad_hashes() {
    let root = scratch("refuse");
    let sync = SyncServer::new(root.join("home"), root.join("claude"));
    for bad in [
        "../escape",
        "projects/p/sessions/../../x.jsonl",
        "holder.lock",
        "projects/p/notes.md",
        "projects/p/sessions/.listing.json",
        "claude/x/y/z.jsonl",
    ] {
        assert!(
            sync.put(bad, &manifest::sha256_hex(b"x"), b"x").is_err(),
            "{bad}"
        );
    }
    assert!(matches!(
        sync.put("AGENTS.md", &manifest::sha256_hex(b"other"), b"x"),
        Err(mirror::PutError::Hash)
    ));
    assert!(
        sync.put("AGENTS.md", &manifest::sha256_hex(b"x"), b"x")
            .is_ok()
    );
    assert_eq!(tree(&root.join("home")).len(), 2); // the file and the index
    fs::remove_dir_all(&root).ok();
}

/// Outbox → pull → took: a chat started on the server comes to the Mac's
/// project with its CLI file under the Mac's folder and its `cwd` fields
/// rewritten; ~~the server's copy goes read-only and leaves the outbox~~
/// (item 1174b: it is taken — writable, listed with the version the Mac
/// has); a Mac file in the way is never overwritten; a running chat waits.
#[tokio::test]
async fn outbox_pull_took_round_trip_never_overwrites_and_keeps_the_taken_copy_writable() {
    let root = scratch("pull");
    let home = root.join("server-home");
    let server_claude = root.join("server-claude");
    let pid = uuid::Uuid::new_v4().to_string();
    let server_ws = PathBuf::from("/srv/nightloom/ws").join(&pid);

    // On the server: a chat in project `pid`, its CLI file in the server's folder.
    let sessions = home.join("projects").join(&pid).join("sessions");
    let sid = uuid::Uuid::new_v4().to_string();
    let chat = chat_with_cli(&sessions, &sid);
    let slug = cli_session::project_folder(&server_ws);
    fs::create_dir_all(server_claude.join(&slug)).unwrap();
    let server_cli = server_claude.join(&slug).join(format!("{sid}.jsonl"));
    fs::write(&server_cli, cli_fixture(&sid, &server_ws.to_string_lossy())).unwrap();
    // A second chat whose id the Mac already has (with other contents).
    let clash = chat_with_cli(&sessions, &uuid::Uuid::new_v4().to_string());
    // A third chat, running a turn now.
    let running = chat_with_cli(&home.join("unfiled").join("sessions"), "run-1");

    let busy_id = running.id.clone();
    let busy: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(Some(busy_id.clone())));
    let b = busy.clone();
    let sync = Arc::new(SyncServer::new(&home, &server_claude).with_busy(Arc::new(
        move |c: &str| b.lock().unwrap().as_deref() == Some(c),
    )));
    let (server, client) = listen(sync.clone()).await;

    let outbox = sync.outbox().unwrap();
    let ids: Vec<&str> = outbox.iter().map(|e| e.chat.as_str()).collect();
    assert!(ids.contains(&chat.id.as_str()) && ids.contains(&clash.id.as_str()));
    assert!(!ids.contains(&busy_id.as_str()), "a running chat waits");

    // On the Mac: the same project, in its own folder; the clash in the way.
    let mac_ws = root.join("mac-ws");
    fs::create_dir_all(&mac_ws).unwrap();
    let mac_project = project(&pid, "Shared", &mac_ws, true);
    fs::create_dir_all(mac_project.session_dir()).unwrap();
    let in_the_way = mac_project
        .session_dir()
        .join(format!("{}.jsonl", clash.id));
    fs::write(&in_the_way, "the Mac's own file\n").unwrap();
    let side = MacSide {
        projects: vec![mac_project.clone()],
        unfiled_sessions: root.join("mac-unfiled"),
        claude_projects: root.join("mac-claude"),
        chat_dir: Some(root.join("mac-chat")),
        unfiled_cwd: root.join("mac-home"),
    };
    let report = pull::run(&client, &side).await.unwrap();
    assert_eq!(report.placed.len(), 1, "{report:?}");
    assert_eq!(report.skipped.len(), 1, "{report:?}");
    assert!(report.skipped[0].contains("left as it is"), "{report:?}");
    assert_eq!(fs::read(&in_the_way).unwrap(), b"the Mac's own file\n");

    // The log, byte for byte, in the Mac's project.
    let placed = &report.placed[0];
    assert_eq!(
        placed.log,
        mac_project.session_dir().join(format!("{}.jsonl", chat.id))
    );
    assert_eq!(
        fs::read(&placed.log).unwrap(),
        fs::read(chat.log_path().unwrap()).unwrap()
    );
    // The CLI file under the Mac folder's slug, its cwd fields moved.
    let mac_cli = side
        .claude_projects
        .join(cli_session::project_folder(&mac_ws))
        .join(format!("{sid}.jsonl"));
    assert_eq!(placed.cli.as_deref(), Some(mac_cli.as_path()));
    let text = fs::read_to_string(&mac_cli).unwrap();
    let cwds: Vec<String> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v.get("cwd").and_then(Value::as_str).map(str::to_string))
        .collect();
    let mac = mac_ws.to_string_lossy().to_string();
    assert_eq!(
        cwds,
        vec![
            mac.clone(),
            mac.clone(),
            format!("{mac}/sub"),
            "/elsewhere".to_string()
        ]
    );
    assert!(!text.contains("/srv/nightloom"));
    assert!(cli_session::CliSession::parse(&text).is_ok());

    // The server (item 1174b): the taken chat stays writable, listed with
    // the version the Mac has; the clash stays untaken.
    for c in [&chat, &clash] {
        assert!(
            !fs::metadata(c.log_path().unwrap())
                .unwrap()
                .permissions()
                .readonly()
        );
        assert!(!Layout::new(&home).needs_fork(c.log_path().unwrap()));
    }
    let left = sync.outbox().unwrap();
    let taken = left.iter().find(|e| e.chat == chat.id).unwrap();
    assert_eq!(taken.taken_sha256.as_ref(), Some(&taken.log_sha256));
    let untaken = left.iter().find(|e| e.chat == clash.id).unwrap();
    assert_eq!(untaken.taken_sha256, None);
    assert_eq!(left.len(), 2);

    // The running chat's turn ends: it comes down on the next pass.
    *busy.lock().unwrap() = None;
    let report = pull::run(&client, &side).await.unwrap();
    assert!(
        report.placed.iter().any(|p| p.chat == busy_id),
        "{report:?}"
    );
    assert!(
        side.unfiled_sessions
            .join(format!("{busy_id}.jsonl"))
            .is_file()
    );

    // A pass cut off before its ack places nothing twice and acks again.
    let again = pull::place(
        &side,
        &mirror::OutboxEntry {
            chat: chat.id.clone(),
            project: Some(pid.clone()),
            log_size: 0,
            log_sha256: manifest::sha256_hex(&fs::read(chat.log_path().unwrap()).unwrap()),
            cli: None,
            taken_sha256: None,
        },
        &fs::read(chat.log_path().unwrap()).unwrap(),
        None,
    );
    assert!(again.is_ok(), "{again:?}");
    server.stop().await;
    fs::remove_dir_all(&root).ok();
}

/// A send to a mirrored chat forks it: a new server-owned chat whose log
/// names the original and whose CLI copy has a new id and the server's
/// folder; the mirrored log and CLI file stay byte-identical.
#[test]
fn a_fork_leaves_the_original_byte_identical() {
    let root = scratch("fork");
    let home = root.join("server-home");
    let layout = Layout::new(&home);
    let pid = uuid::Uuid::new_v4().to_string();
    let mac_ws = "/Users/someone/Documents/Nightloom/projects/x";
    let sid = uuid::Uuid::new_v4().to_string();
    // As a push leaves it.
    let original = chat_with_cli(&layout.sessions(&pid), &sid);
    let original_log = original.log_path().unwrap().to_path_buf();
    let mac_slug = cli_session::project_folder(Path::new(mac_ws));
    let mirrored_cli = layout.claude().join(&mac_slug).join(format!("{sid}.jsonl"));
    fs::create_dir_all(mirrored_cli.parent().unwrap()).unwrap();
    fs::write(&mirrored_cli, cli_fixture(&sid, mac_ws)).unwrap();
    let log_before = fs::read(&original_log).unwrap();
    let cli_before = fs::read(&mirrored_cli).unwrap();
    // Read-only (0444), as `mirror::write_whole` leaves every mirrored
    // file (item 692: forking opened the original for appending, and every
    // phone send to a Mac chat failed "Permission denied (os error 13)").
    for f in [&original_log, &mirrored_cli] {
        let mut perms = fs::metadata(f).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(f, perms).unwrap();
    }
    assert!(layout.needs_fork(&original_log));

    let server_claude = root.join("server-claude");
    let server_ws = root.join("server-ws");
    let sync = SyncServer::new(&home, &server_claude);
    let forked = sync.fork(Some(&pid), &original_log, &server_ws).unwrap();
    assert!(forked.warning.is_none(), "{:?}", forked.warning);

    assert_eq!(fs::read(&original_log).unwrap(), log_before);
    assert_eq!(fs::read(&mirrored_cli).unwrap(), cli_before);

    // The fork: in the server's own project folder, so it comes down.
    assert_eq!(
        forked.log,
        home.join("projects")
            .join(&pid)
            .join("sessions")
            .join(format!("{}.jsonl", forked.chat))
    );
    let session = Session::load(&forked.log).unwrap();
    assert_eq!(session.id, forked.chat);
    let from = session.forked_from().unwrap();
    assert_eq!(from.session, original.id);
    assert_eq!(from.reason.as_deref(), Some(FORK_REASON));
    let new_sid = forked.cli_session.clone().unwrap();
    assert_ne!(new_sid, sid);
    assert_eq!(session.agent_session(), Some((AGENT, new_sid.as_str())));
    assert!(!session.messages().is_empty());
    // Its CLI copy: under the server folder's slug, new id, server cwd.
    let copy = forked.cli_file.clone().unwrap();
    assert_eq!(
        copy,
        server_claude
            .join(cli_session::project_folder(&server_ws))
            .join(format!("{new_sid}.jsonl"))
    );
    let parsed = cli_session::CliSession::parse(&fs::read_to_string(&copy).unwrap()).unwrap();
    assert_eq!(parsed.id(), new_sid);
    let text = fs::read_to_string(&copy).unwrap();
    // The copy is JSON: the folder is there as a JSON string, which on
    // Windows doubles its backslashes (item 864).
    let ws_json = serde_json::to_string(&*server_ws.to_string_lossy()).unwrap();
    assert!(text.contains(ws_json.trim_matches('"')), "{text}");
    assert!(!text.contains(mac_ws));
    // It is in the outbox, so it comes home beside the original.
    let outbox = sync.outbox().unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].chat, forked.chat);
    assert_eq!(outbox[0].project.as_deref(), Some(pid.as_str()));
    assert_eq!(outbox[0].cli.as_ref().unwrap().session_id, new_sid);

    // A mirrored chat whose CLI file never came still forks, with a warning.
    let lone = chat_with_cli(&layout.sessions(&pid), "missing-sid");
    let forked = sync
        .fork(Some(&pid), lone.log_path().unwrap(), &server_ws)
        .unwrap();
    assert!(forked.cli_session.is_none());
    assert!(forked.warning.unwrap().contains("did not come with it"));
    fs::remove_dir_all(&root).ok();
}

/// The path rewrite on its own: the file's own `cwd` and what is under it
/// move; anything else stays; ids change only when asked; the shape guard
/// refuses a file of another major version; untouched lines stay as bytes.
#[test]
fn the_cli_path_rewrite_moves_only_the_session_folder() {
    let text = cli_fixture("s-1", "/srv/ws");
    let moved = rewrite_cli(&text, Path::new("/Users/me/proj"), None).unwrap();
    let lines: Vec<Value> = moved
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["cwd"], "/Users/me/proj");
    assert_eq!(lines[1]["cwd"], "/Users/me/proj");
    assert_eq!(lines[2]["cwd"], "/Users/me/proj/sub");
    assert_eq!(lines[3]["cwd"], "/elsewhere");
    assert!(lines.iter().all(|l| l["sessionId"] == "s-1"));
    // The bookkeeping line had nothing to change: the same bytes.
    assert_eq!(moved.lines().nth(4), text.lines().nth(4));
    // A prefix that is not a folder boundary is not moved.
    let tricky = cli_fixture("s-1", "/srv/ws").replace("/elsewhere", "/srv/wsX");
    let moved = rewrite_cli(&tricky, Path::new("/m"), None).unwrap();
    assert!(moved.contains("\"/srv/wsX\""));
    // A new id, everywhere it is named.
    let renamed = rewrite_cli(&text, Path::new("/m"), Some("s-2")).unwrap();
    assert!(!renamed.contains("\"s-1\""));
    assert_eq!(renamed.matches("\"s-2\"").count(), 5);
    // Another major version is refused, not copied.
    let future = text.replace(MEASURED_VERSION, "3.0.0");
    assert!(rewrite_cli(&future, Path::new("/m"), None).is_err());
}

/// `place_new` never replaces: an existing different file is an error and
/// stays; the same bytes are "already there".
#[test]
fn placing_never_overwrites() {
    let root = scratch("place");
    let f = root.join("a").join("x.jsonl");
    assert_eq!(
        fork::place_new(&f, b"one").unwrap(),
        fork::Placement::Written
    );
    assert_eq!(
        fork::place_new(&f, b"one").unwrap(),
        fork::Placement::AlreadyThere
    );
    assert!(fork::place_new(&f, b"two").is_err());
    assert_eq!(fs::read(&f).unwrap(), b"one");
    // No temp file left beside it.
    assert_eq!(fs::read_dir(root.join("a")).unwrap().count(), 1);
    fs::remove_dir_all(&root).ok();
}

#[test]
fn the_layout_allows_only_its_shapes() {
    for ok in [
        "AGENTS.md",
        "projects.json",
        "model-list.json",
        "knowledge/a.md",
        "knowledge/x/y/z.md",
        "projects/p1/AGENTS.md",
        "projects/p1/sessions/0b6e-a.jsonl",
        "unfiled/sessions/0b6e-a.jsonl",
        "claude/-Users-me-x/abc.jsonl",
        "projects/p1/sessions/ask/0b6e-a/asides.json",
        "projects/p1/sessions/ask/0b6e-a/aside-requests.jsonl",
        "unfiled/sessions/ask/0b6e-a/asides.json",
    ] {
        assert!(Layout::allowed(ok), "{ok}");
    }
    for bad in [
        "knowledge",
        "projects/p1/sessions/a.txt",
        "projects/p1/notes/a.md",
        "unfiled/AGENTS.md",
        "unfiled/sessions/a.txt",
        "claude/abc.jsonl",
        "holder.lock",
        "remote/serve-token",
        "knowledge/../model-list.json",
        "projects/p1/model-list.json",
        "projects/p1/sessions/ask/0b6e-a/rules.json",
        "projects/p1/sessions/ask/0b6e-a/prefix-print.jsonl",
        "projects/p1/sessions/ask/../asides.json",
        "unfiled/sessions/ask/.x/asides.json",
    ] {
        assert!(!Layout::allowed(bad), "{bad}");
    }
    assert_eq!(encode_segment("a b#c.jsonl"), "a%20b%23c.jsonl");
}

/// The Remote card's self-test: an answer is timed; nothing listening is
/// a sentence, not a hang.
#[tokio::test]
async fn the_probe_times_an_answer_and_names_a_refusal() {
    let root = scratch("probe");
    let sync = Arc::new(SyncServer::new(root.join("home"), root.join("claude")));
    let (server, _client) = listen(sync).await;
    let url = format!("http://{}/api/state", server.addr());
    assert!(probe(&url, Some(TOKEN)).await.is_ok());
    let refused = probe(&url, Some("wrong")).await.unwrap_err();
    assert!(refused.contains("refused"), "{refused}");
    server.stop().await;
    // Nothing listening (item 1313): a port held bound but never listened
    // on, so connecting is refused at once. The stopped server's own port
    // could be taken by another test's listener in the meantime under load
    // ("the test failed: error sending request", 4 logs Nov 18 to Dec 9).
    let held = tokio::net::TcpSocket::new_v4().unwrap();
    held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = held.local_addr().unwrap();
    let none = probe(&format!("http://{addr}/api/state"), Some(TOKEN))
        .await
        .unwrap_err();
    drop(held);
    assert!(
        none.contains("nothing answers") || none.contains("no answer"),
        "{none}"
    );
    fs::remove_dir_all(&root).ok();
}

/// Item 1050: Home marked "available away" reaches the server as Home —
/// its source rides on its mirror row — and no other project's source
/// does; a row from an older Mac (no source) still reads.
#[test]
fn homes_mirror_row_carries_its_source_and_no_other_does() {
    let dir = std::env::temp_dir().join(format!("mirror-home-{}", uuid::Uuid::new_v4()));
    let mut reg = crate::project::Registry::load_in(&dir);
    let home = reg
        .create(
            "Home".to_string(),
            Some(dir.join("home")),
            Some(crate::home::SOURCE.into()),
        )
        .unwrap();
    let other = reg
        .create(
            "Other".to_string(),
            Some(dir.join("o")),
            Some("github:x/y".into()),
        )
        .unwrap();
    assert_eq!(
        MirrorProject::of(&home).source.as_deref(),
        Some(crate::home::SOURCE)
    );
    assert_eq!(MirrorProject::of(&other).source, None);
    let json = serde_json::to_string(&MirrorProject::of(&other)).unwrap();
    assert!(!json.contains("source"), "{json}");
    let old: MirrorProject = serde_json::from_str(r#"{"id":"a","name":"b"}"#).unwrap();
    assert_eq!(old.source, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Item 1174b: what the pass does with each outbox chat, from the version
/// the Mac took, the server's, and the Mac's own.
#[test]
fn the_pass_step_follows_who_changed_the_chat() {
    let entry = |server: &str, taken: Option<&str>| mirror::OutboxEntry {
        chat: "c".into(),
        project: None,
        log_size: 0,
        log_sha256: server.into(),
        cli: None,
        taken_sha256: taken.map(str::to_string),
    };
    use pull::Step;
    // Never taken.
    assert_eq!(pull::step(&entry("s", None), None), Step::Place);
    assert_eq!(pull::step(&entry("s", None), Some("s")), Step::Took);
    assert_eq!(pull::step(&entry("s", None), Some("x")), Step::Place);
    // Taken, nothing changed anywhere.
    assert_eq!(pull::step(&entry("t", Some("t")), Some("t")), Step::Nothing);
    // The phone moved it on; the Mac's copy untouched → swap in.
    assert_eq!(pull::step(&entry("s", Some("t")), Some("t")), Step::Replace);
    // The Mac already holds the newer one (a pass cut off before `took`).
    assert_eq!(pull::step(&entry("s", Some("t")), Some("s")), Step::Took);
    // He changed it on the Mac: claimed back, phone moved on or not.
    assert_eq!(pull::step(&entry("t", Some("t")), Some("m")), Step::Claim);
    assert_eq!(pull::step(&entry("s", Some("t")), Some("m")), Step::Claim);
    // Deleted on the Mac: newer phone turns come back; else it stays away.
    assert_eq!(pull::step(&entry("s", Some("t")), None), Step::Place);
    assert_eq!(pull::step(&entry("t", Some("t")), None), Step::Nothing);
}

/// Item 1174b (blocker 2475): one Away copy ever. The Mac takes X; the
/// phone's sends 2 and 3 go on in X (no new copy); each pass swaps the
/// newer X in over the Mac's untouched one; when both the phone and the
/// Mac changed X, the server forks its version exactly once and neither
/// side's turns are lost; the fork comes down next pass.
#[tokio::test]
async fn a_taken_copy_is_swapped_in_while_untouched_and_forked_once_when_both_changed() {
    let root = scratch("one-copy");
    let home = root.join("server-home");
    let server_claude = root.join("server-claude");
    let pid = uuid::Uuid::new_v4().to_string();
    let sessions = home.join("projects").join(&pid).join("sessions");
    let sid = uuid::Uuid::new_v4().to_string();
    let x = chat_with_cli(&sessions, &sid);
    let server_ws = home.join("workspaces").join(&pid);
    let slug = cli_session::project_folder(&server_ws);
    fs::create_dir_all(server_claude.join(&slug)).unwrap();
    let server_cli = server_claude.join(&slug).join(format!("{sid}.jsonl"));
    fs::write(&server_cli, cli_fixture(&sid, &server_ws.to_string_lossy())).unwrap();
    let x_log = x.log_path().unwrap().to_path_buf();
    drop(x);
    let sync = Arc::new(SyncServer::new(&home, &server_claude));
    let (server, client) = listen(sync.clone()).await;

    let mac_ws = root.join("mac-ws");
    fs::create_dir_all(&mac_ws).unwrap();
    let mac_project = project(&pid, "Shared", &mac_ws, true);
    fs::create_dir_all(mac_project.session_dir()).unwrap();
    let side = MacSide {
        projects: vec![mac_project.clone()],
        unfiled_sessions: root.join("mac-unfiled"),
        claude_projects: root.join("mac-claude"),
        chat_dir: Some(root.join("mac-chat")),
        unfiled_cwd: root.join("mac-home"),
    };
    let x_id = x_log.file_stem().unwrap().to_string_lossy().into_owned();
    let mac_log = mac_project.session_dir().join(format!("{x_id}.jsonl"));
    let logs = || {
        fs::read_dir(&sessions)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
            .count()
    };
    let phone_send = |text: &str| {
        let mut s = Session::load(&x_log).unwrap();
        s.record_user(text);
    };

    // The Mac's pass takes X (the Mac awake, as on 12-04).
    let report = pull::run(&client, &side).await.unwrap();
    assert_eq!(report.placed.len(), 1, "{report:?}");
    assert_eq!(fs::read(&mac_log).unwrap(), fs::read(&x_log).unwrap());
    assert!(!Layout::new(&home).needs_fork(&x_log), "X stays writable");

    // Phone sends 2 and 3 land in X; each pass swaps the newer X in.
    for text in ["phone two", "phone three"] {
        phone_send(text);
        let report = pull::run(&client, &side).await.unwrap();
        assert_eq!(report.replaced, vec![x_id.clone()], "{report:?}");
        assert!(report.placed.is_empty() && report.claimed.is_empty());
        assert_eq!(fs::read(&mac_log).unwrap(), fs::read(&x_log).unwrap());
    }
    assert_eq!(logs(), 1, "one copy, not a chain");
    assert!(
        fs::read_to_string(&mac_log)
            .unwrap()
            .contains("phone three")
    );
    // Nothing changed since: the next pass does nothing.
    let report = pull::run(&client, &side).await.unwrap();
    assert!(
        report.replaced.is_empty() && report.claimed.is_empty(),
        "{report:?}"
    );

    // Both change it: a phone send and a Mac turn between two passes.
    phone_send("phone four");
    let mut on_mac = Session::load(&mac_log).unwrap();
    on_mac.record_user("mac five");
    drop(on_mac);
    let report = pull::run(&client, &side).await.unwrap();
    assert!(report.replaced.is_empty(), "{report:?}");
    assert_eq!(report.claimed.len(), 1, "{report:?}");
    let fork_id = report.claimed[0].fork.clone().expect("one fork");
    let mac_text = fs::read_to_string(&mac_log).unwrap();
    assert!(mac_text.contains("mac five") && !mac_text.contains("phone four"));
    assert!(
        Layout::new(&home).needs_fork(&x_log),
        "X is the Mac's again"
    );
    assert!(fs::read_to_string(&x_log).unwrap().contains("phone four"));
    assert_eq!(logs(), 2, "exactly one fork");
    // A send to X on the phone now follows into the fork.
    let dirs = [sessions.as_path()];
    let followed = crate::serve::follow_copies(&Layout::new(&home), &dirs, x_log.clone());
    assert_eq!(
        followed.file_stem().unwrap().to_string_lossy(),
        fork_id.as_str()
    );
    // The fork comes down next pass, holding the phone's turn.
    let report = pull::run(&client, &side).await.unwrap();
    assert_eq!(report.placed.len(), 1, "{report:?}");
    assert_eq!(report.placed[0].chat, fork_id);
    let fork_text = fs::read_to_string(&report.placed[0].log).unwrap();
    assert!(fork_text.contains("phone four") && fork_text.contains("phone three"));
    assert_eq!(logs(), 2);

    server.stop().await;
    fs::remove_dir_all(&root).ok();
}

/// Item 1174b: he changed a taken copy on the Mac while the phone left it
/// alone — the pass claims it back without a fork, and a later phone send
/// goes from the Mac's version (the mirror's) when the Mac sent one.
#[tokio::test]
async fn a_copy_changed_only_on_the_mac_is_claimed_back_without_a_fork() {
    let root = scratch("claim-only");
    let home = root.join("server-home");
    let server_claude = root.join("server-claude");
    let pid = uuid::Uuid::new_v4().to_string();
    let sessions = home.join("projects").join(&pid).join("sessions");
    let x = chat_with_cli(&sessions, &uuid::Uuid::new_v4().to_string());
    let x_log = x.log_path().unwrap().to_path_buf();
    let x_id = x.id.clone();
    drop(x);
    let sync = Arc::new(SyncServer::new(&home, &server_claude));
    let (server, client) = listen(sync.clone()).await;
    let mac_ws = root.join("mac-ws");
    fs::create_dir_all(&mac_ws).unwrap();
    let mac_project = project(&pid, "Shared", &mac_ws, true);
    fs::create_dir_all(mac_project.session_dir()).unwrap();
    let side = MacSide {
        projects: vec![mac_project.clone()],
        unfiled_sessions: root.join("mac-unfiled"),
        claude_projects: root.join("mac-claude"),
        chat_dir: Some(root.join("mac-chat")),
        unfiled_cwd: root.join("mac-home"),
    };
    pull::run(&client, &side).await.unwrap();
    let mac_log = mac_project.session_dir().join(format!("{x_id}.jsonl"));
    let mut on_mac = Session::load(&mac_log).unwrap();
    on_mac.record_user("typed on the mac");
    drop(on_mac);

    let report = pull::run(&client, &side).await.unwrap();
    assert_eq!(report.claimed.len(), 1, "{report:?}");
    assert_eq!(report.claimed[0].fork, None);
    assert!(Layout::new(&home).needs_fork(&x_log));
    assert!(
        fs::read_to_string(&mac_log)
            .unwrap()
            .contains("typed on the mac")
    );
    // The Mac's push of the project mirrors its version: a phone send to X
    // goes from there.
    let layout = Layout::new(&home);
    let mirrored = layout.sessions(&pid).join(format!("{x_id}.jsonl"));
    fs::create_dir_all(mirrored.parent().unwrap()).unwrap();
    fs::copy(&mac_log, &mirrored).unwrap();
    let mirror_sessions = layout.sessions(&pid);
    let dirs = [sessions.as_path(), mirror_sessions.as_path()];
    let followed = crate::serve::follow_copies(&layout, &dirs, x_log.clone());
    assert_eq!(followed, mirrored);

    server.stop().await;
    fs::remove_dir_all(&root).ok();
}

/// Item 1174b review fixes 1 and 2: a claim freezes the chat before it
/// forks, and a turn that starts in between wins (the chat is let go,
/// writable, not acked, no fork); a chat that fails is put back and
/// reported in its row while the others are saved claimed.
#[cfg(unix)]
#[test]
fn a_claim_lets_a_starting_turn_win_and_saves_each_chat_on_its_own() {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let root = scratch("claim-race");
    let home = root.join("server-home");
    let sessions = home.join("unfiled").join("sessions");
    let a = chat_with_cli(&sessions, &uuid::Uuid::new_v4().to_string());
    let b = chat_with_cli(&sessions, &uuid::Uuid::new_v4().to_string());
    let (a_log, b_log) = (
        a.log_path().unwrap().to_path_buf(),
        b.log_path().unwrap().to_path_buf(),
    );
    let (a_id, b_id) = (a.id.clone(), b.id.clone());
    drop((a, b));

    // Fix 1: the busy check says no, then a turn starts in A.
    let asks = Arc::new(AtomicUsize::new(0));
    let n = asks.clone();
    let racing = SyncServer::new(&home, root.join("claude")).with_busy(Arc::new(move |_: &str| {
        n.fetch_add(1, Ordering::SeqCst) > 0
    }));
    let rows = racing.claim(std::slice::from_ref(&a_id)).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0].error.is_some() && rows[0].fork.is_none(),
        "{rows:?}"
    );
    let layout = Layout::new(&home);
    assert!(!layout.needs_fork(&a_log), "not acked");
    assert!(!fs::metadata(&a_log).unwrap().permissions().readonly());
    assert_eq!(fs::read_dir(&sessions).unwrap().count(), 2, "no fork made");
    // The same for an older Mac's ack.
    asks.store(0, Ordering::SeqCst);
    assert_eq!(racing.ack(std::slice::from_ref(&a_id)).unwrap(), 0);
    assert!(!layout.needs_fork(&a_log));
    assert!(!fs::metadata(&a_log).unwrap().permissions().readonly());

    // Fix 2: B cannot be read; A (first) is claimed and saved, B is put back.
    fs::set_permissions(&b_log, fs::Permissions::from_mode(0o000)).unwrap();
    let sync = SyncServer::new(&home, root.join("claude"));
    let rows = sync.claim(&[a_id.clone(), b_id.clone()]).unwrap();
    fs::set_permissions(&b_log, fs::Permissions::from_mode(0o644)).unwrap();
    let row_a = rows.iter().find(|r| r.chat == a_id).unwrap();
    let row_b = rows.iter().find(|r| r.chat == b_id).unwrap();
    assert!(row_a.error.is_none(), "{rows:?}");
    assert!(
        row_a.fork.is_some(),
        "never taken, so the server's version is forked"
    );
    assert!(row_b.error.is_some(), "{rows:?}");
    assert!(layout.needs_fork(&a_log), "A's claim was saved");
    assert!(!layout.needs_fork(&b_log), "B is as it was");
    assert!(!fs::metadata(&b_log).unwrap().permissions().readonly());

    fs::remove_dir_all(&root).ok();
}

/// Item 1179: Home's scan pages flow both ways on the pass. A page only one
/// machine has reaches the other; when both wrote the same day, neither is
/// lost — each Home shows its own page and keeps the other's beside it
/// (`<date>.away.md` / `<date>.mac.md`), except that a real scan wins over
/// the guard's skipped page; a second pass changes nothing.
#[tokio::test]
async fn home_pages_flow_both_ways_and_a_day_both_wrote_keeps_both() {
    use super::home_pages::{self, is_day_page};
    let root = scratch("home-pages");
    let home = root.join("server-home");
    let mac_config = root.join("mac-config");
    let (mac_dir, away_dir) = (
        home_pages::scans_dir(&mac_config),
        home_pages::scans_dir(&home),
    );
    fs::create_dir_all(&mac_dir).unwrap();
    fs::create_dir_all(&away_dir).unwrap();
    let page = |d: &str, body: &str| format!("# Morning scan — {d}\n\n{body}\n");
    fs::write(
        mac_dir.join("2026-12-01.md"),
        page("2026-12-01", "mac only"),
    )
    .unwrap();
    fs::write(
        away_dir.join("2026-12-03.md"),
        page("2026-12-03", "away only"),
    )
    .unwrap();
    fs::write(mac_dir.join("2026-12-04.md"), page("2026-12-04", "mac ran")).unwrap();
    fs::write(
        away_dir.join("2026-12-04.md"),
        page("2026-12-04", "away ran"),
    )
    .unwrap();
    fs::write(
        mac_dir.join("2026-12-05.md"),
        page("2026-12-05", "Skipped: asleep"),
    )
    .unwrap();
    fs::write(
        away_dir.join("2026-12-05.md"),
        page("2026-12-05", "away real"),
    )
    .unwrap();
    let sync = Arc::new(SyncServer::new(&home, root.join("claude")));
    let (server, client) = listen(sync.clone()).await;

    let report = home_pages::exchange(&client, &mac_config).await.unwrap();
    assert_eq!(report.down.len(), 3, "{report:?}");
    let read = |p: PathBuf| fs::read_to_string(p).unwrap();
    // One side only: copied.
    assert!(read(mac_dir.join("2026-12-03.md")).contains("away only"));
    assert!(read(away_dir.join("2026-12-01.md")).contains("mac only"));
    // Both ran: each keeps its own, the other's beside it.
    assert!(read(mac_dir.join("2026-12-04.md")).contains("mac ran"));
    assert!(read(mac_dir.join("2026-12-04.away.md")).contains("away ran"));
    assert!(read(away_dir.join("2026-12-04.md")).contains("away ran"));
    assert!(read(away_dir.join("2026-12-04.mac.md")).contains("mac ran"));
    // The Mac's skipped page gives way to the real scan, kept beside.
    assert!(read(mac_dir.join("2026-12-05.md")).contains("away real"));
    assert!(read(mac_dir.join("2026-12-05.mac.md")).contains("Skipped"));
    assert!(!away_dir.join("2026-12-05.mac.md").exists());
    // Home reads day pages only: the side copies are not "the newest page".
    assert!(!is_day_page("2026-12-05.mac.md") && is_day_page("2026-12-05.md"));
    let shown = crate::remote::home_phone_routes::scan_page(
        &mac_config,
        chrono::NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
    )
    .unwrap();
    assert_eq!(shown.date, "2026-12-05");
    assert!(shown.text.contains("away real"));

    // A second pass changes nothing.
    let count = |d: &Path| fs::read_dir(d).unwrap().count();
    let (m, a) = (count(&mac_dir), count(&away_dir));
    let again = home_pages::exchange(&client, &mac_config).await.unwrap();
    assert!(again.down.is_empty(), "{again:?}");
    assert_eq!((count(&mac_dir), count(&away_dir)), (m, a));

    server.stop().await;
    fs::remove_dir_all(&root).ok();
}

/// Item 1179f: Home's feed rows on the real sync routes — the away
/// server's rows reach the Mac, the Mac's reach the server, each once.
#[tokio::test]
async fn home_feed_rows_flow_both_ways_once() {
    use crate::home::{self, FeedRow};
    let root = scratch("home-feed");
    let home_dir = root.join("server-home");
    let mac_config = root.join("mac-config");
    let row = |at: &str, kind: &str, line: &str| FeedRow {
        at: chrono::DateTime::parse_from_rfc3339(at)
            .unwrap()
            .with_timezone(&chrono::Utc),
        kind: kind.into(),
        label: Some("Home".into()),
        chat: None,
        project: None,
        line: line.into(),
    };
    let shared = row("2026-12-04T15:00:00Z", "done", "Done");
    let mac_scan = row("2026-12-05T16:00:00Z", "scan", "Mac scan");
    let away_scan = row("2026-12-05T16:00:05Z", "scan", "Away scan");
    let away_q = row("2026-12-05T17:00:00Z", "question", "A question waits");
    for r in [&shared, &mac_scan] {
        home::append(&mac_config, r);
    }
    for r in [&shared, &away_scan, &away_q] {
        home::append(&home_dir, r);
    }
    let sync = Arc::new(SyncServer::new(&home_dir, root.join("claude")));
    let (server, client) = listen(sync.clone()).await;

    let report = super::home_feed::exchange(&client, &mac_config)
        .await
        .unwrap();
    assert_eq!((report.down, report.up), (2, 1), "{report:?}");
    let want = vec![
        shared.clone(),
        mac_scan.clone(),
        away_scan.clone(),
        away_q.clone(),
    ];
    assert_eq!(home::read_feed(&mac_config), want);
    assert_eq!(home::read_feed(&home_dir), want);

    // A second pass changes nothing on either side.
    let again = super::home_feed::exchange(&client, &mac_config)
        .await
        .unwrap();
    assert_eq!((again.down, again.up), (0, 0));
    assert_eq!(home::read_feed(&mac_config).len(), 4);
    assert_eq!(home::read_feed(&home_dir).len(), 4);

    server.stop().await;
    fs::remove_dir_all(&root).ok();
}

/// Item 1063 (2026-12-08): a 404 is worded by what it is — an empty body
/// (no such route: an older server) keeps the "no sync routes" sentence the
/// Mac reads as an old server; a body (the route found no such thing) is
/// passed on and never read as an old server.
#[test]
fn a_404_says_a_missing_route_only_when_the_route_is_missing() {
    let old = super::not_found("http://x", "");
    assert!(old.contains("has no sync routes"), "{old}");
    assert!(crate::fly_warm::server_is_old(&old));
    assert_eq!(super::not_found("http://x", " \n"), old);
    let gone = super::not_found("http://x", "no compaction waiting for this chat");
    assert_eq!(
        gone,
        "the away server found no such thing: no compaction waiting for this chat"
    );
    assert!(!crate::fly_warm::server_is_old(&gone));
}

/// Item 1315f (review finding 1): a new Mac against an OLD away server.
/// The old server's allow-list (this build's without the change strip's
/// file) refuses a whole manifest that names it — so until the server
/// proves it knows the file (`pending::exchange` answered 200), the Mac's
/// manifest leaves it out and every entry passes the old list. A new
/// server answers the events route, and then the store goes.
#[tokio::test]
async fn an_old_away_still_takes_the_macs_manifest_and_a_new_one_gets_the_store() {
    let old_allowed = |p: &str| Layout::allowed(p) && p != pending::MIRROR_FILE;
    let root = scratch("pending-old-away");
    let ws = root.join("ws");
    fs::create_dir_all(&ws).unwrap();
    let marked = project(&uuid::Uuid::new_v4().to_string(), "Marked", &ws, true);
    let mut m = mac(&root, vec![marked.clone()]);
    let sid = uuid::Uuid::new_v4().to_string();
    let _chat = chat_with_cli(&marked.session_dir(), &sid);
    let store = json!({"shared": [{"id": "n", "project": marked.id, "source": sid,
        "changes": [{"path": "a.rs", "how": "edited"}], "at": 1}], "prefs": {}, "own": {}});
    pending::write_mac_file(&m.snap.config, &store).unwrap();

    // The probe against an old server: an empty 404.
    let old = pending::classify(Err(not_found("http://old", "")), &m.snap.config, 1);
    m.snap.pending = old.store_known();
    let mut skipped = Vec::new();
    let out = push::collect(&m.snap, &mut PushCache::default(), &mut skipped);
    assert!(!out.is_empty());
    for o in &out {
        assert!(
            old_allowed(&o.entry.path),
            "an old server refuses {}",
            o.entry.path
        );
    }

    // A new server: the events route answers, the store goes up.
    let home = root.join("server-home");
    fs::create_dir_all(home.join("projects")).unwrap();
    let sync = Arc::new(SyncServer::new(&home, root.join("server-claude")));
    let (_server, client) = listen(sync.clone()).await;
    let new = pending::exchange(&client, &m.snap.config).await;
    assert_eq!(new, pending::Exchange::Taken(pending::Taken { new: 0 }));
    m.snap.pending = new.store_known();
    let out = push::collect(&m.snap, &mut PushCache::default(), &mut skipped);
    assert!(out.iter().any(|o| o.entry.path == pending::MIRROR_FILE));
    push::send(&client, out, Vec::new()).await.unwrap();
    assert!(sync.layout().root().join(pending::MIRROR_FILE).is_file());
    let _ = fs::remove_dir_all(root);
}

/// Item 1351: a project never marked "available away" (the retired mark is
/// false, as in every registry since) goes up with its chats, and the
/// mirror lists it — the phone on Away sees every Mac project.
#[tokio::test]
async fn a_project_never_marked_available_away_is_sent_and_listed() {
    let root = scratch("never-marked");
    let ws = root.join("ws");
    fs::create_dir_all(&ws).unwrap();
    fs::write(ws.join("AGENTS.md"), "project memory").unwrap();
    let p = project(&uuid::Uuid::new_v4().to_string(), "Philosophy", &ws, false);
    assert!(!p.available_away);
    let m = mac(&root, vec![p.clone()]);
    let sid = uuid::Uuid::new_v4().to_string();
    let chat = chat_with_cli(&p.session_dir(), &sid);

    let home = root.join("server-home");
    fs::create_dir_all(&home).unwrap();
    let sync = Arc::new(SyncServer::new(&home, root.join("server-claude")));
    let (server, client) = listen(sync).await;
    let mut cache = PushCache::default();
    let mut skipped = Vec::new();
    let out = push::collect(&m.snap, &mut cache, &mut skipped);
    push::send(&client, out, skipped).await.unwrap();

    let mirror = home.join(MIRROR_DIR);
    let base = format!("projects/{}", p.id);
    assert!(mirror.join(format!("{base}/AGENTS.md")).is_file());
    assert!(
        mirror
            .join(format!("{base}/sessions/{}.jsonl", chat.id))
            .is_file()
    );
    assert_eq!(
        Layout::new(&home).projects(),
        vec![MirrorProject {
            id: p.id.clone(),
            name: "Philosophy".into(),
            source: None,
        }]
    );
    server.stop().await;
    fs::remove_dir_all(&root).ok();
}
