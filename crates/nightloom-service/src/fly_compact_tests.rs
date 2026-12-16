//! Tests of the away server compaction (item 1063b). No model or network
//! request: the ledger comes from a fake [`Asker`], pings from a fake
//! pinger that is never called.

use super::*;
use crate::auto_compact::{LEAD_MS, TRIGGER_FLY};
use crate::fly_warm::{KitCompact, KitFile, KitFloors, KitPolicy, KitReply};
use crate::fly_warm_server::Config;
use crate::keep_warm::{Mode, Policy, TTL_MS};
use crate::sync::manifest::sha256_hex;
use nightloom_core::{ChatKind, ChatMode, CompactMark, Usage};
use std::sync::atomic::{AtomicUsize, Ordering};

const WHOLE: &str = "## 1. Now\nstate\n\n## 2. His standing instructions from this chat\nnone\n\n## 3. Topics\n- **a: b**\n\n## 4. Things said once\nnone\n\n## 5. Open questions\nnone\n";
const HALF_A: &str = "## 1. Now\nstate\n\n## 2. His standing instructions from this chat\nnone\n\n## 5. Open questions\nnone\n";
const HALF_B: &str = "## 3. Topics\n- **a: b**\n\n## 4. Things said once\nnone\n";
const CUT: &str = "## 1. Now\nstate\n\n## 2. His standing instructions from this chat\nnone\n\n## 3. Topics\n- cut off by a safety classi";

const CHAT: &str = "chat-1";
const SID: &str = "sess-1";
const SENT: i64 = 1_764_000_000_000;
/// When the rule compacts a chat nothing keeps warm.
const AT: i64 = SENT + TTL_MS - LEAD_MS;
const COLD: i64 = SENT + TTL_MS;

fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("nightloom-flyc-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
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

fn server(root: &Path) -> FlyWarm {
    let pinger: crate::fly_warm_server::Pinger =
        Arc::new(|_, _| Box::pin(async { Err("no ping in a test".to_string()) }));
    FlyWarm::new(
        root.join("home"),
        Config {
            enabled: true,
            mac_home: Some(PathBuf::from("/Users/him")),
            binary: "claude".into(),
            max_bytes: 1 << 30,
        },
    )
    .with_fakes(pinger, Some("2.1.0".into()), 0)
}

/// The Mac's chat: his message, one reply, on CLI session [`SID`].
fn mac_chat(root: &Path) -> Session {
    std::fs::create_dir_all(root).unwrap();
    let mut s = Session::start(root.join("log"), ChatMode::Normal, ChatKind::Build).unwrap();
    s.record_user_message(
        "Fix the parser and tell me what changed",
        vec![],
        vec![],
        false,
    );
    s.record_assistant("claude-opus", vec![], None, Usage::default());
    s.record_agent_session("claude-code", SID);
    s
}

fn kit(text: &str, mode: Mode, extra: serde_json::Value, (replies, his): (usize, usize)) -> Kit {
    Kit {
        chat: CHAT.into(),
        ask_dir: "/Users/him/ask/chat-1".into(),
        session_id: SID.into(),
        session_dir: "-Users-him-p".into(),
        home: "/Users/him".into(),
        user: "him".into(),
        shell: None,
        workspace: "/Users/him/p".into(),
        argv: vec!["-p".into()],
        fly_argv: Some(vec!["-p".into()]),
        env: vec![],
        env_remove: vec![],
        model: Some("claude-opus".into()),
        reply: KitReply {
            sent_ms: SENT,
            context: 250_000,
            one_hour: true,
        },
        touched_ms: None,
        run_from_ms: None,
        mode,
        hold: None,
        policy: KitPolicy::of(&Policy::default()),
        utc_offset_s: 0,
        cli_version: "2.1.0".into(),
        env_ready: true,
        compact: KitCompact {
            on: true,
            floor: auto_compact::FLOOR,
            floors: None,
            replies,
            his_messages: his,
            extra,
        },
        files: vec![KitFile {
            kind: FileKind::Session,
            rel: format!("{SID}.jsonl"),
            sha256: sha256_hex(text.as_bytes()),
            len: text.len() as u64,
        }],
        pushed_ms: SENT,
    }
}

/// Hand `kit` and its session copy to `server`.
fn hold(server: &FlyWarm, kit: &Kit, text: &str) {
    server.accept(kit.clone(), false).unwrap();
    server
        .put(
            CHAT,
            FileKind::Session,
            &format!("{SID}.jsonl"),
            &kit.files[0].sha256,
            text.as_bytes(),
        )
        .unwrap();
}

/// A ledger that answers each request with the next of `replies` (the
/// last repeated), counting the requests.
fn asker(replies: Vec<&'static str>, calls: Arc<AtomicUsize>) -> Asker {
    Arc::new(move |_job: LedgerJob| {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        let text = replies[n.min(replies.len() - 1)].to_string();
        Box::pin(async move {
            Ok(LedgerAnswer {
                text,
                is_error: false,
                figures: Request {
                    cost_usd: Some(0.01),
                    ..Request::default()
                },
            })
        })
    })
}

/// Every file under `dir`, by path, with its bytes.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

struct Setup {
    root: PathBuf,
    server: FlyWarm,
    kit: Kit,
    text: String,
    mac: Session,
    mac_ws: PathBuf,
}

fn setup(mode: Mode) -> Setup {
    let root = tmp();
    let text = cli_session();
    let mac = mac_chat(&root);
    let mac_ws = root.join("mac-ws");
    let extra = kit_extra(&mac_ws, CHAT, false, true);
    let kit = kit(&text, mode, extra, counts(&mac));
    let server = server(&root);
    hold(&server, &kit, &text);
    Setup {
        root,
        server,
        kit,
        text,
        mac,
        mac_ws,
    }
}

/// Item 1246: the server judges a kit by the floors it carries (his
/// Settings → Tuning on the Mac when the kit was made); a kit with none (a
/// Mac build before 1246) by the built-in floors.
#[tokio::test]
async fn the_server_uses_the_floors_the_kit_carries() {
    let s = setup(Mode::Off);
    let st = s.server.state(CHAT);
    // The kit's reply left 250k: over the built-in Opus floor (175k).
    assert_ne!(decide(&s.server, &s.kit, &st, AT), Decision::No(Why::Small));
    let mut tuned = s.kit.clone();
    tuned.compact.floors = Some(KitFloors {
        opus: 300_000,
        fable: 125_000,
        sonnet_never: true,
    });
    assert_eq!(decide(&s.server, &tuned, &st, AT), Decision::No(Why::Small));
    tuned.compact.floors = Some(KitFloors {
        opus: 200_000,
        fable: 125_000,
        sonnet_never: true,
    });
    assert_ne!(decide(&s.server, &tuned, &st, AT), Decision::No(Why::Small));
    // The field survives the wire, and a kit without it reads as `None`.
    let back: Kit = serde_json::from_str(&serde_json::to_string(&tuned).unwrap()).unwrap();
    assert_eq!(back.compact.floors, tuned.compact.floors);
    let mut old = serde_json::to_value(&s.kit).unwrap();
    old["compact"].as_object_mut().unwrap().remove("floors");
    let old: Kit = serde_json::from_value(old).unwrap();
    assert_eq!(old.compact.floors, None);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// 12-01 spec (c): the server's rule — not while kept warm, not under the
/// floor, not with `compact.on` false, not when refused, waits for its
/// moment, then once per reply.
#[tokio::test]
async fn the_server_compacts_once_per_reply_only_when_the_rule_says_so() {
    let calls = Arc::new(AtomicUsize::new(0));
    let ask = asker(vec![WHOLE], calls.clone());

    // Kept warm: keep-warm is on and its run has pings to come.
    let s = setup(Mode::On);
    let st = s.server.state(CHAT);
    assert_eq!(
        decide(&s.server, &s.kit, &st, AT),
        Decision::No(Why::KeptWarm)
    );
    assert!(tick_with(&s.server, &s.kit, &st, AT, &ask).await.is_none());
    let _ = std::fs::remove_dir_all(&s.root);

    // Under the floor.
    let s = setup(Mode::Off);
    let mut small = s.kit.clone();
    small.reply.context = 100_000;
    hold(&s.server, &small, &s.text);
    let st = s.server.state(CHAT);
    assert!(tick_with(&s.server, &small, &st, AT, &ask).await.is_none());
    assert!(!to_come(&s.server, &small, &st, AT - 1));

    // His switch off.
    let mut off = s.kit.clone();
    off.compact.on = false;
    hold(&s.server, &off, &s.text);
    assert!(tick_with(&s.server, &off, &st, AT, &ask).await.is_none());
    assert!(!to_come(&s.server, &off, &st, AT - 1));

    // (A kit refused for pings is still compacted: item 1063, 2026-12-08,
    // `a_kit_the_server_will_not_ping_is_still_compacted_before_cold`.)
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no ledger asked yet");

    // The kit as it is: waits for its moment, keeping the machine up and
    // the session copy.
    hold(&s.server, &s.kit, &s.text);
    let st = s.server.state(CHAT);
    assert_eq!(decide(&s.server, &s.kit, &st, AT - 1), Decision::Wait(AT));
    assert!(
        tick_with(&s.server, &s.kit, &st, AT - 1, &ask)
            .await
            .is_none()
    );
    assert!(to_come(&s.server, &s.kit, &st, AT - 1));
    assert!(needs_session_at(&s.server, &s.kit, AT - 1));

    // Its moment: compacted, into the kit's folder only.
    let r = tick_with(&s.server, &s.kit, &st, AT, &ask).await.unwrap();
    assert!(r.ok && r.finished, "{:?}", r.reason);
    assert_eq!(r.reply.as_deref(), Some(WHOLE));
    assert_eq!((r.replies, r.his_messages), counts(&s.mac));
    assert_eq!(r.retries, 0);
    assert!(r.sections_ok);
    assert_eq!(r.cost_usd, Some(0.01));
    assert_eq!(r.working.len(), 1, "the file it read and edited");
    let folder = s.server.kit_dir(CHAT).join(DIR).join(FOLDER);
    assert!(folder.join("record.txt").is_file() && folder.join("ledger.md").is_file());
    assert_eq!(result(&s.server, CHAT), Some(r.clone()));
    assert!(
        !s.mac_ws.exists(),
        "nothing written on the Mac's side by the server"
    );

    // Not twice for one reply; and nothing more to come.
    assert_eq!(
        decide(&s.server, &s.kit, &st, AT + 1),
        Decision::No(Why::Tried)
    );
    assert!(
        tick_with(&s.server, &s.kit, &st, AT + 1, &ask)
            .await
            .is_none()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!to_come(&s.server, &s.kit, &st, AT + 1));
    assert!(!needs_session_at(&s.server, &s.kit, AT + 1));
    let _ = std::fs::remove_dir_all(&s.root);
}

/// Item 1063 (2026-12-08): the pings' guards are not the compaction's. A
/// kit the server will not ping — another CLI version here, no config
/// files from the Mac (an MCP server that did not answer), or every ping
/// stopped after a miss — is not kept warm by this server, so it is
/// compacted 5 minutes before its reply's hour ends, the machine staying up
/// for it. Before, each of these left the chat to go cold uncompacted.
#[tokio::test]
async fn a_kit_the_server_will_not_ping_is_still_compacted_before_cold() {
    let calls = Arc::new(AtomicUsize::new(0));
    let ask = asker(vec![WHOLE], calls.clone());

    type Refusal = (&'static str, fn(&mut Kit));
    let refusals: [Refusal; 2] = [
        ("another CLI version", |k| k.cli_version = "2.0.9".into()),
        ("no config files", |k| {
            k.env_ready = false;
            k.fly_argv = None;
        }),
    ];
    for (what, change) in refusals {
        // Keep-warm is on: its schedule has pings to come, none will go.
        let s = setup(Mode::On);
        let mut k = s.kit.clone();
        change(&mut k);
        hold(&s.server, &k, &s.text);
        let st = s.server.state(CHAT);
        assert!(s.server.refusal(&k, AT).is_some(), "{what}: refused");
        assert!(!s.server.would_ping(&k, AT), "{what}");
        assert_eq!(
            decide(&s.server, &k, &st, AT - 1),
            Decision::Wait(AT),
            "{what}"
        );
        assert!(to_come(&s.server, &k, &st, AT - 1), "{what}");
        assert!(s.server.keeps_up(AT - 1), "{what}: up for the compaction");
        let r = tick_with(&s.server, &k, &st, AT, &ask).await;
        let r = r.unwrap_or_else(|| panic!("{what}: compacted"));
        assert!(r.ok && r.finished, "{what}: {:?}", r.reason);
        assert!(offer(&s.server, CHAT, AT + 1).is_some(), "{what}: offered");
        let _ = std::fs::remove_dir_all(&s.root);
    }

    // Every ping stopped after a miss (the server's `stopped.json`).
    let s = setup(Mode::On);
    let stop = s.server.kit_dir(CHAT).join("../../stopped.json");
    std::fs::write(&stop, r#"{"why":"a ping missed the cache","at_ms":0}"#).unwrap();
    assert!(s.server.stopped().is_some());
    let st = s.server.state(CHAT);
    assert!(!s.server.would_ping(&s.kit, AT));
    assert_eq!(decide(&s.server, &s.kit, &st, AT - 1), Decision::Wait(AT));
    assert!(s.server.keeps_up(AT - 1), "up for the compaction");
    // The server's own look reaches it (a look before its moment does
    // nothing; the look at its moment starts it).
    let r = tick_with(&s.server, &s.kit, &st, AT, &ask).await.unwrap();
    assert!(r.ok, "{:?}", r.reason);
    assert_eq!(calls.load(Ordering::SeqCst), 3, "one ledger per kit");

    // Still never once the cache is cold, and never with his switch off.
    let s2 = setup(Mode::On);
    let mut off = s2.kit.clone();
    off.cli_version = "2.0.9".into();
    off.compact.on = false;
    hold(&s2.server, &off, &s2.text);
    let st2 = s2.server.state(CHAT);
    assert!(!to_come(&s2.server, &off, &st2, AT - 1));
    let mut late = s2.kit.clone();
    late.cli_version = "2.0.9".into();
    hold(&s2.server, &late, &s2.text);
    assert_eq!(
        decide(&s2.server, &late, &st2, COLD),
        Decision::No(Why::Cold)
    );
    let _ = std::fs::remove_dir_all(&s.root);
    let _ = std::fs::remove_dir_all(&s2.root);
}

/// Spec change 2 (d), (e): once the cache is cold the server neither
/// compacts nor keeps the machine up or the session copy for it.
#[tokio::test]
async fn nothing_is_to_come_once_the_cache_is_cold() {
    let calls = Arc::new(AtomicUsize::new(0));
    let ask = asker(vec![WHOLE], calls.clone());
    let s = setup(Mode::Off);
    let st = s.server.state(CHAT);
    assert!(to_come(&s.server, &s.kit, &st, COLD - 1));
    assert_eq!(
        decide(&s.server, &s.kit, &st, COLD),
        Decision::No(Why::Cold)
    );
    assert!(!to_come(&s.server, &s.kit, &st, COLD));
    assert!(!needs_session_at(&s.server, &s.kit, COLD));
    assert!(
        tick_with(&s.server, &s.kit, &st, COLD, &ask)
            .await
            .is_none()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    // A ping or the Mac's read moves the hour.
    let touched = KitState {
        touched_ms: Some(SENT + 30 * 60_000),
        ..st
    };
    assert!(to_come(&s.server, &s.kit, &touched, COLD));
    let _ = std::fs::remove_dir_all(&s.root);
}

/// 12-01 spec (c), the last clause: a strict ledger missing a section is
/// retried once, then rejected; the kit is unchanged and the failure is in
/// `result.json`, offered to the Mac as failed.
#[tokio::test]
async fn a_cut_ledger_is_retried_once_then_rejected_and_the_kit_is_unchanged() {
    // Cut, then whole: kept on the retry.
    let calls = Arc::new(AtomicUsize::new(0));
    let s = setup(Mode::Off);
    let st = s.server.state(CHAT);
    let r = tick_with(
        &s.server,
        &s.kit,
        &st,
        AT,
        &asker(vec![CUT, WHOLE], calls.clone()),
    )
    .await
    .unwrap();
    assert!(r.ok);
    assert_eq!((r.retries, calls.load(Ordering::SeqCst)), (1, 2));
    assert!(r.attempts[0].refused.is_some() && r.attempts[1].refused.is_none());
    assert_eq!(r.cost_usd, Some(0.02), "both requests' cost");
    let _ = std::fs::remove_dir_all(&s.root);

    // Item 1111: cut twice, then the two halves: kept, joined.
    let calls = Arc::new(AtomicUsize::new(0));
    let s = setup(Mode::Off);
    let st = s.server.state(CHAT);
    let r = tick_with(
        &s.server,
        &s.kit,
        &st,
        AT,
        &asker(vec![CUT, CUT, HALF_A, HALF_B], calls.clone()),
    )
    .await
    .unwrap();
    assert!(r.ok, "{:?}", r.reason);
    assert_eq!((r.retries, calls.load(Ordering::SeqCst)), (3, 4));
    assert!(r.sections_ok);
    assert!(
        r.reply
            .as_deref()
            .is_some_and(|t| t.contains("- **a: b**") && t.contains("## 5. Open questions"))
    );
    let _ = std::fs::remove_dir_all(&s.root);

    // Cut twice, and cut in halves too: rejected.
    let calls = Arc::new(AtomicUsize::new(0));
    let s = setup(Mode::Off);
    let st = s.server.state(CHAT);
    let before = snapshot(&s.server.kit_dir(CHAT));
    let r = tick_with(&s.server, &s.kit, &st, AT, &asker(vec![CUT], calls.clone()))
        .await
        .unwrap();
    // Item 1111: cut twice starts the two halves; the first half comes
    // back cut too, so the second is never asked.
    assert_eq!(
        calls.load(Ordering::SeqCst),
        3,
        "twice whole, then one half"
    );
    assert!(!r.ok && r.finished && r.reply.is_none());
    assert!(
        r.reason
            .as_deref()
            .is_some_and(|w| w.contains("asked twice")),
        "{:?}",
        r.reason
    );
    let compact_dir = s.server.kit_dir(CHAT).join(DIR);
    assert!(!compact_dir.join(FOLDER).exists(), "no half folder left");
    let after: Vec<_> = snapshot(&s.server.kit_dir(CHAT))
        .into_iter()
        .filter(|(p, _)| !p.starts_with(&compact_dir))
        .collect();
    assert_eq!(after, before, "the kit's own files are as they were");
    let offered = offer(&s.server, CHAT, AT + 1).unwrap();
    assert!(!offered.ok);
    assert!(asked(&offered).is_none(), "nothing for the Mac to apply");
    assert_eq!(pending_at(&s.server, &s.kit, AT + 1)["ok"], false);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// Spec change 4: a result is offered once, and not after `take`; a stale
/// unfinished one is offered as failed; a running one is not offered and
/// keeps the machine up.
#[tokio::test]
async fn a_result_is_offered_until_taken_and_a_stopped_one_as_failed() {
    let calls = Arc::new(AtomicUsize::new(0));
    let s = setup(Mode::Off);
    let st = s.server.state(CHAT);
    assert!(pending_at(&s.server, &s.kit, AT).is_null());
    assert!(offer(&s.server, CHAT, AT).is_none());
    let r = tick_with(&s.server, &s.kit, &st, AT, &asker(vec![WHOLE], calls))
        .await
        .unwrap();
    let p = pending_at(&s.server, &s.kit, AT + 1);
    assert_eq!(p["made_ms"], AT);
    assert_eq!(p["ok"], true);
    assert_eq!(offer(&s.server, CHAT, AT + 1), Some(r.clone()));
    // Another compaction's answer is refused; this one's is kept.
    let t = Taken {
        made_ms: AT,
        at_ms: AT + 2,
        applied: true,
        why: None,
    };
    assert!(
        take(
            &s.server,
            CHAT,
            Taken {
                made_ms: AT - 1,
                ..t.clone()
            }
        )
        .is_err()
    );
    assert!(take(&s.server, "../x", t.clone()).is_err());
    take(&s.server, CHAT, t.clone()).unwrap();
    assert!(pending_at(&s.server, &s.kit, AT + 3).is_null());
    assert!(offer(&s.server, CHAT, AT + 3).is_none());
    assert_eq!(result(&s.server, CHAT).unwrap().taken, Some(t));

    // A kit for a newer reply: the old result is not offered for it.
    let mut newer = s.kit.clone();
    newer.reply.sent_ms = SENT + 1;
    hold(&s.server, &newer, &s.text);
    assert!(pending_at(&s.server, &newer, AT + 3).is_null());

    // A compaction the server started and never finished.
    hold(&s.server, &s.kit, &s.text);
    let dir = s.server.kit_dir(CHAT).join(DIR);
    let unfinished = FlyResult {
        chat: CHAT.into(),
        made_ms: AT,
        reply_sent_ms: SENT,
        session_id: SID.into(),
        ..FlyResult::default()
    };
    save_in(&dir, &unfinished).unwrap();
    // Running: not offered; the machine stays up for it.
    assert!(pending_at(&s.server, &s.kit, AT + 60_000).is_null());
    assert!(offer(&s.server, CHAT, AT + 60_000).is_none());
    assert!(to_come(&s.server, &s.kit, &st, AT + 60_000));
    // Stale: offered as failed, and no longer keeps anything up.
    let late = AT + STALE_MS;
    assert_eq!(pending_at(&s.server, &s.kit, late)["ok"], false);
    let o = offer(&s.server, CHAT, late).unwrap();
    assert!(!o.ok && o.reply.is_none());
    assert!(o.reason.as_deref().unwrap().contains("stopped"));
    assert!(!to_come(&s.server, &s.kit, &st, late));
    let _ = std::fs::remove_dir_all(&s.root);
}

/// The kit's `extra` carries the Mac's folder, and a folder over the limit
/// refuses the compaction (the Mac's own rule still runs).
#[test]
fn the_kit_carries_the_folder_and_refuses_an_oversized_one() {
    let root = tmp();
    let ws = root.join("ws");
    let x: Extra = serde_json::from_value(kit_extra(&ws, CHAT, false, true)).unwrap();
    assert_eq!(x.refused, None);
    assert_eq!((x.state, x.ids, x.ledger), (None, None, None));
    let folder = compact_ledger::compact_dir(&ws, CHAT);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("ledger.md"), WHOLE).unwrap();
    let x: Extra = serde_json::from_value(kit_extra(&ws, CHAT, false, true)).unwrap();
    assert_eq!(x.ledger.as_deref(), Some(WHOLE));
    // Item 1101: helpers over the cap are left out, the folder still goes.
    let call = serde_json::json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "name": "Read", "input": {"file_path": "x".repeat(EXTRA_MAX)}}]}})
    .to_string();
    let x: Extra = serde_json::from_value(kit_extra_with(&ws, CHAT, &[call], false, true)).unwrap();
    assert_eq!((x.refused, x.helpers), (None, None));
    assert_eq!(x.ledger.as_deref(), Some(WHOLE));
    std::fs::write(folder.join("record-ids.txt"), "x".repeat(EXTRA_MAX + 1)).unwrap();
    let x: Extra = serde_json::from_value(kit_extra(&ws, CHAT, false, true)).unwrap();
    assert!(x.refused.is_some() && x.ids.is_none());
    let _ = std::fs::remove_dir_all(root);
}

/// 12-01 spec (a): a Fly compaction applied to the Mac's session and then
/// undone leaves the CLI session file byte for byte as before. The Mac
/// re-plans from its own file and folder (the same request as the
/// server's), finishes with the server's ledger, and records trigger `fly`.
#[tokio::test]
async fn a_fly_compaction_applied_then_undone_leaves_the_session_byte_for_byte() {
    let mut s = setup(Mode::Off);
    let st = s.server.state(CHAT);
    let r = tick_with(
        &s.server,
        &s.kit,
        &st,
        AT,
        &asker(vec![WHOLE], Arc::new(AtomicUsize::new(0))),
    )
    .await
    .unwrap();
    let offered = offer(&s.server, CHAT, AT + 1).unwrap();

    // The Mac's CLI session file: the same bytes the kit carried.
    let cli = s.root.join(format!("{SID}.jsonl"));
    std::fs::write(&cli, &s.text).unwrap();
    let before = std::fs::read(&cli).unwrap();

    let sid = s.mac.agent_session().map(|(_, id)| id.to_string());
    unmoved(&offered, sid.as_deref(), counts(&s.mac)).unwrap();
    let folder = compact_ledger::compact_dir(&s.mac_ws, CHAT);
    let plan = replan(&offered, Folder::new(&folder), &s.text, &[]).unwrap();
    let reply = asked(&offered).unwrap().reply.unwrap();
    let done = plan.finish_with(&reply, SID, CHAT, true).unwrap();
    // The Mac's record and ledger are the server's.
    let server_folder = s.server.kit_dir(CHAT).join(DIR).join(FOLDER);
    for f in ["record.txt", "ledger.md", "his-messages.txt"] {
        assert_eq!(
            std::fs::read(folder.join(f)).unwrap(),
            std::fs::read(server_folder.join(f)).unwrap(),
            "{f}"
        );
    }
    assert_eq!(Some(done.turn.clone()), r.turn);
    s.mac.record_compact(
        done.seed.clone(),
        r.context,
        CompactMark {
            from_session: SID.into(),
            record: done.record.to_string_lossy().into_owned(),
            turn: done.turn.clone(),
            trigger: Some(TRIGGER_FLY.into()),
        },
    );
    assert_eq!(
        s.mac.agent_session(),
        None,
        "the next message starts from the ledger"
    );
    assert_eq!(
        s.mac.active_compact().and_then(|m| m.trigger.as_deref()),
        Some(TRIGGER_FLY)
    );
    assert_eq!(std::fs::read(&cli).unwrap(), before);

    // A turn on the ledger, then his Undo.
    s.mac.record_agent_session("claude-code", "ledger-session");
    assert_eq!(s.mac.undo_compact().as_deref(), Some(SID));
    assert_eq!(s.mac.agent_session().map(|(_, id)| id), Some(SID));
    assert_eq!(
        std::fs::read(&cli).unwrap(),
        before,
        "the full chat's session is byte for byte what it was"
    );
    let _ = std::fs::remove_dir_all(&s.root);
}

/// 12-01 spec (b): a moved chat — one more reply, one more of his
/// messages, another session id, or a record or ledger that changed —
/// discards the compaction and changes nothing.
#[tokio::test]
async fn a_moved_chat_discards_it_and_changes_nothing() {
    let s = setup(Mode::Off);
    let st = s.server.state(CHAT);
    tick_with(
        &s.server,
        &s.kit,
        &st,
        AT,
        &asker(vec![WHOLE], Arc::new(AtomicUsize::new(0))),
    )
    .await
    .unwrap();
    let r = offer(&s.server, CHAT, AT + 1).unwrap();
    let (replies, his) = counts(&s.mac);

    assert!(unmoved(&r, Some(SID), (replies + 1, his)).is_err_and(|e| e.contains("replies")));
    assert!(unmoved(&r, Some(SID), (replies, his + 1)).is_err_and(|e| e.contains("his messages")));
    assert!(unmoved(&r, Some("other"), (replies, his)).is_err_and(|e| e.contains("session")));
    assert!(unmoved(&r, None, (replies, his)).is_err());

    // A message that went in on the Mac moves its counts.
    let mut mac = mac_chat(&s.root.join("again"));
    mac.record_user_message("one more thing", vec![], vec![], false);
    assert!(unmoved(&r, Some(SID), counts(&mac)).is_err());

    // The Mac's folder changed (a compaction of its own since the kit):
    // the request differs, nothing is written.
    let folder = compact_ledger::compact_dir(&s.mac_ws, CHAT);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("ledger.md"), WHOLE).unwrap();
    let before = snapshot(&s.mac_ws);
    assert!(
        replan(&r, Folder::new(&folder), &s.text, &[]).is_err_and(|e| e.starts_with("discarded"))
    );
    assert_eq!(snapshot(&s.mac_ws), before, "the folder is as it was");

    // The session file grew: the request differs too.
    let _ = std::fs::remove_dir_all(&s.mac_ws);
    let grown = format!(
        "{}{}\n",
        s.text,
        serde_json::json!({"type": "user", "uuid": "u2", "timestamp": "2026-12-01T21:00:00Z",
            "message": {"role": "user", "content": "and the lexer?"}})
    );
    assert!(replan(&r, Folder::new(&folder), &grown, &[]).is_err());
    assert!(!s.mac_ws.exists(), "planning wrote nothing");
    let _ = std::fs::remove_dir_all(&s.root);
}

/// Review fix 7: the Mac's heartbeat cancels a ledger in flight; the
/// compaction ends failed (finished, nothing offered as a ledger) instead
/// of running on.
#[tokio::test]
async fn the_macs_heartbeat_cancels_a_ledger_in_flight() {
    let s = setup(Mode::Off);
    let st = s.server.state(CHAT);
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let ask: Asker = Arc::new(move |job: LedgerJob| {
        c.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            job.cancel.cancelled().await;
            Err("cancelled".to_string())
        })
    });
    let (r, ()) = tokio::join!(tick_with(&s.server, &s.kit, &st, AT, &ask), async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let _ = s.server.here();
    });
    let r = r.expect("the kit is still held");
    assert!(r.finished && !r.ok, "{r:?}");
    assert!(r.reply.is_none());
    assert!(calls.load(Ordering::SeqCst) >= 1);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// Item 1101: a chat whose turn ran a helper is counted the same — the
/// helper's file calls included — by the Mac's own compaction, the
/// server's (from the cut the kit carries) and the Mac's re-plan of the
/// server's result. A kit without the helpers (an older Mac) leaves the
/// server counting the chat alone; the re-plan still counts them.
#[tokio::test]
async fn a_chat_with_helpers_is_counted_the_same_on_the_mac_the_server_and_the_replan() {
    let root = tmp();
    let helper_turn = [
        serde_json::json!({"type": "user", "uuid": "u2", "timestamp": "2026-12-01T20:00:05Z",
            "toolUseResult": {"agentId": "h1", "status": "completed"},
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "done"}]}})
        .to_string(),
    ]
    .join("\n");
    let text = cli_session() + &helper_turn + "\n";
    // The Mac's CLI session file and its helper's log beside it.
    let cli = root.join(format!("{SID}.jsonl"));
    std::fs::write(&cli, &text).unwrap();
    let subagents = root.join(SID).join("subagents");
    std::fs::create_dir_all(&subagents).unwrap();
    let call = |name: &str, path: &str| {
        serde_json::json!({"type": "assistant", "isSidechain": true, "timestamp": "2026-12-01T20:00:03Z",
            "message": {"role": "assistant", "content": [
                {"type": "text", "text": "looking"},
                {"type": "tool_use", "name": name, "input": {"file_path": path}}]}})
        .to_string()
    };
    std::fs::write(
        subagents.join("agent-h1.jsonl"),
        [
            call("Read", "/p/src/lexer.rs"),
            call("Write", "/p/src/token.rs"),
        ]
        .join("\n"),
    )
    .unwrap();
    let helpers = compact_ledger::helper_logs(&cli, &text);
    assert_eq!(helpers.len(), 1);

    let mac = mac_chat(&root);
    let mac_ws = root.join("mac-ws");
    let folder = compact_ledger::compact_dir(&mac_ws, CHAT);
    let paths = |w: &[compact_ledger::WorkFile]| -> Vec<(String, bool)> {
        w.iter().map(|w| (w.path.clone(), w.edited)).collect()
    };

    // The Mac's own compaction (compact_cc.rs: plan_with its helper logs).
    let own = compact_ledger::plan_with(Folder::new(&folder), &text, &helpers, &chrono::Utc)
        .unwrap()
        .working;
    let own = paths(&own);
    assert_eq!(own.len(), 3, "parser.rs and the helper's two: {own:?}");
    assert!(own.contains(&("/p/src/lexer.rs".into(), false)));
    assert!(own.contains(&("/p/src/token.rs".into(), true)));

    // The server's, from the kit the Mac made.
    let server = server(&root);
    let extra = kit_extra_with(&mac_ws, CHAT, &helpers, false, true);
    let x: Extra = serde_json::from_value(extra.clone()).unwrap();
    assert!(!x.helpers.as_ref().unwrap().concat().contains("looking"));
    let k = kit(&text, Mode::Off, extra, counts(&mac));
    hold(&server, &k, &text);
    let st = server.state(CHAT);
    let ask = asker(vec![WHOLE], Arc::new(AtomicUsize::new(0)));
    let r = tick_with(&server, &k, &st, AT, &ask).await.unwrap();
    assert!(r.ok, "{:?}", r.reason);
    let on_server: Vec<(String, bool)> = r
        .working
        .iter()
        .map(|w| {
            (
                w["path"].as_str().unwrap().to_string(),
                w["edited"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(on_server, own, "the server counts the helpers as the Mac");

    // The Mac's re-plan of the server's result.
    let offered = offer(&server, CHAT, AT + 1).unwrap();
    let again = replan(&offered, Folder::new(&folder), &text, &helpers).unwrap();
    assert_eq!(paths(&again.working), own, "the re-plan counts them too");

    // An older Mac's kit (no helpers): the server counts the chat alone;
    // the request — so the ledger — is the same, and the re-plan, whose
    // working set is the one kept, still counts the helpers.
    let _ = std::fs::remove_dir_all(server.kit_dir(CHAT));
    let old = kit(
        &text,
        Mode::Off,
        kit_extra(&mac_ws, CHAT, false, true),
        counts(&mac),
    );
    hold(&server, &old, &text);
    let r = tick_with(&server, &old, &server.state(CHAT), AT, &ask)
        .await
        .unwrap();
    assert_eq!(r.working.len(), 1);
    let offered = offer(&server, CHAT, AT + 1).unwrap();
    let again = replan(&offered, Folder::new(&folder), &text, &helpers).unwrap();
    assert_eq!(paths(&again.working), own);
    let _ = std::fs::remove_dir_all(&root);
}

/// Item 1063 (2026-12-08): the sync, over a real listener on 127.0.0.1 —
/// the heartbeat names the compaction, the Mac fetches it whole, re-plans
/// and finishes it into its own folder byte for byte as the server's, a
/// `taken` for another compaction is refused, the right one is taken once
/// and nothing is offered after; with the server's switch off the route
/// says so.
#[tokio::test]
async fn the_mac_fetches_the_compaction_over_the_sync_routes_applies_it_and_it_is_taken_once() {
    use crate::fly_warm_server::tests::routes::listen_with;

    let s = setup(Mode::On);
    let nl = s.root.join("home");
    let w = Arc::new(server(&s.root));
    hold(&w, &s.kit, &s.text);
    // The Mac's lid closed: keep-warm's run is over (a missed run, sent up
    // to be compacted only — `Registry::compact_facts`).
    let mut k = s.kit.clone();
    k.mode = Mode::Off;
    hold(&w, &k, &s.text);
    let st = w.state(CHAT);
    let ask = asker(vec![WHOLE], Arc::new(AtomicUsize::new(0)));
    let made = tick_with(&w, &k, &st, AT, &ask).await.unwrap();
    assert!(made.ok, "{:?}", made.reason);
    let (http, client) = listen_with(w.clone(), &nl, &s.root).await;

    // The heartbeat names it.
    let here = client.warm_here().await.unwrap();
    assert_eq!(here.kits.len(), 1);
    assert_eq!(here.kits[0].compaction["made_ms"], made.made_ms);
    // Fetched whole.
    let r = client.warm_compaction(CHAT).await.unwrap();
    assert_eq!(r, made);

    // The Mac's half: unmoved, the same request, finished into its folder.
    let sid = s.mac.agent_session().map(|(_, id)| id.to_string());
    unmoved(&r, sid.as_deref(), counts(&s.mac)).unwrap();
    let folder = compact_ledger::compact_dir(&s.mac_ws, CHAT);
    let plan = replan(&r, Folder::new(&folder), &s.text, &[]).unwrap();
    let reply = asked(&r).unwrap().reply.unwrap();
    let done = plan.finish_with(&reply, SID, CHAT, true).unwrap();
    assert_eq!(Some(done.turn.clone()), r.turn);
    let server_folder = w.kit_dir(CHAT).join(DIR).join(FOLDER);
    for f in ["record.txt", "ledger.md", "his-messages.txt"] {
        assert_eq!(
            std::fs::read(folder.join(f)).unwrap(),
            std::fs::read(server_folder.join(f)).unwrap(),
            "{f}"
        );
    }

    // Another compaction's answer: refused, still offered.
    let wrong = Taken {
        made_ms: r.made_ms + 1,
        at_ms: AT + 2,
        applied: true,
        why: None,
    };
    assert!(client.warm_compaction_taken(CHAT, &wrong).await.is_err());
    assert!(client.warm_compaction(CHAT).await.is_ok());
    // This one's: taken, then offered no more.
    let t = Taken {
        made_ms: r.made_ms,
        ..wrong
    };
    client.warm_compaction_taken(CHAT, &t).await.unwrap();
    // Worded by what it is: the route is there, the compaction is not.
    let e = client.warm_compaction(CHAT).await.unwrap_err();
    assert!(e.contains("no compaction waiting for this chat"), "{e}");
    assert!(!e.contains("no sync routes"), "{e}");
    assert!(!crate::fly_warm::server_is_old(&e), "{e}");
    let here = client.warm_here().await.unwrap();
    assert!(here.kits[0].compaction.is_null(), "nothing named any more");
    http.stop().await;
    let _ = std::fs::remove_dir_all(&s.root);

    // The server's switch off: the route says so.
    let root = tmp();
    let nl = root.join("home");
    let pinger: crate::fly_warm_server::Pinger =
        Arc::new(|_, _| Box::pin(async { Err("no ping in a test".to_string()) }));
    let off = FlyWarm::new(
        &nl,
        Config {
            enabled: false,
            mac_home: Some(PathBuf::from("/Users/him")),
            binary: "claude".into(),
            max_bytes: 1 << 30,
        },
    )
    .with_fakes(pinger, Some("2.1.0".into()), 0);
    let (http, client) = listen_with(Arc::new(off), &nl, &root).await;
    let e = client.warm_compaction(CHAT).await.unwrap_err();
    assert!(e.contains(crate::fly_warm_server::ENABLE_ENV), "{e}");
    http.stop().await;
    let _ = std::fs::remove_dir_all(&root);
}

/// A longer made-up chat (no real data): his asks, reads, edits, replies
/// over a few turns, so the real ledger has something to keep.
fn long_cli_session() -> String {
    let at = |n: usize| format!("2026-12-01T20:{:02}:00Z", n);
    let line = |kind: &str, n: usize, content: serde_json::Value| {
        serde_json::json!({"type": kind, "uuid": format!("{kind}-{n}"), "timestamp": at(n),
            "message": {"role": kind, "content": content}})
        .to_string()
    };
    let mut out = Vec::new();
    let turns = [
        (
            "The CSV importer drops rows with a quoted comma. Fix it, and from now on always add a test for every bug you fix.",
            "src/csv.rs",
            "Fixed: quoted fields are read with the quote state kept across commas; added a test `quoted_comma_stays_in_one_field`.",
        ),
        (
            "Also the dates: my bank exports 07/12/2026 meaning 7 December. Day first, always.",
            "src/dates.rs",
            "Dates now parse day-first (DD/MM/YYYY); a test covers 07/12/2026 = 7 December 2026.",
        ),
        (
            "What's left before I can import last year's statements?",
            "TODO.md",
            "Two things are open: the currency column (EUR rows are read as USD) and duplicate rows when two exports overlap. Which first?",
        ),
        (
            "Currency first. Keep the totals in cents, never floats.",
            "src/money.rs",
            "Currency is read per row now and totals are i64 cents; the EUR rows sum to 123456 cents in the sample. Duplicates are still open.",
        ),
    ];
    for (i, (ask, file, reply)) in turns.iter().enumerate() {
        let n = i * 4;
        out.push(line("user", n, serde_json::json!(ask)));
        out.push(line("assistant", n + 1, serde_json::json!([{"type": "tool_use", "id": format!("t{n}"), "name": "Read", "input": {"file_path": format!("/Users/him/p/{file}")}}])));
        out.push(line("user", n + 2, serde_json::json!([{"type": "tool_result", "tool_use_id": format!("t{n}"), "content": format!("// {file}\nfn parse() {{ /* … */ }}\n")}])));
        out.push(line(
            "assistant",
            n + 3,
            serde_json::json!([{"type": "text", "text": reply}]),
        ));
    }
    out.join("\n") + "\n"
}

/// Item 1063 (2026-12-08), **by hand only** (one real Sonnet ledger
/// request through `claude` on this machine's login, ~$0.05):
/// `cargo test -p nightloom-service --lib real_ledger_end_to_end -- --ignored --nocapture`.
/// The server's look compacts a chat it holds with the very request the
/// server sends; the Mac fetches it over the sync routes on 127.0.0.1,
/// re-plans from its own copy, finishes it and tells the server.
#[tokio::test]
#[ignore = "sends one real model request"]
async fn real_ledger_end_to_end() {
    use crate::fly_warm_server::tests::routes::listen_with;

    let root = tmp();
    let text = long_cli_session();
    let mut mac = mac_chat(&root);
    for _ in 0..3 {
        mac.record_user_message("next", vec![], vec![], false);
        mac.record_assistant("claude-opus", vec![], None, Usage::default());
    }
    let mac_ws = root.join("mac-ws");
    let extra = kit_extra(&mac_ws, CHAT, false, true);
    let k = kit(&text, Mode::Off, extra, counts(&mac));
    let w = Arc::new(server(&root));
    hold(&w, &k, &text);
    let st = w.state(CHAT);
    let real: Asker = Arc::new(|job: LedgerJob| Box::pin(ask_cli("claude".into(), job)));
    let started = std::time::Instant::now();
    let made = tick_with(&w, &k, &st, AT, &real).await.unwrap();
    println!(
        "server: ok {} sections_ok {} retries {} cost ${:?} in {:.1}s; reason {:?}",
        made.ok,
        made.sections_ok,
        made.retries,
        made.cost_usd,
        started.elapsed().as_secs_f64(),
        made.reason
    );
    assert!(made.ok && made.sections_ok, "{:?}", made.reason);
    let ledger = made.reply.clone().unwrap();
    println!("--- ledger ---\n{ledger}\n--------------");

    let (http, client) = listen_with(w.clone(), &root.join("home"), &root).await;
    let here = client.warm_here().await.unwrap();
    assert_eq!(here.kits[0].compaction["made_ms"], made.made_ms);
    let r = client.warm_compaction(CHAT).await.unwrap();
    let sid = mac.agent_session().map(|(_, id)| id.to_string());
    unmoved(&r, sid.as_deref(), counts(&mac)).unwrap();
    let folder = compact_ledger::compact_dir(&mac_ws, CHAT);
    let plan = replan(&r, Folder::new(&folder), &text, &[]).unwrap();
    let done = plan
        .finish_with(&asked(&r).unwrap().reply.unwrap(), SID, CHAT, true)
        .unwrap();
    mac.record_compact(
        done.seed.clone(),
        r.context,
        CompactMark {
            from_session: SID.into(),
            record: done.record.to_string_lossy().into_owned(),
            turn: done.turn.clone(),
            trigger: Some(TRIGGER_FLY.into()),
        },
    );
    assert_eq!(
        mac.agent_session(),
        None,
        "the next message starts from the ledger"
    );
    client
        .warm_compaction_taken(
            CHAT,
            &Taken {
                made_ms: r.made_ms,
                at_ms: AT + 1,
                applied: true,
                why: None,
            },
        )
        .await
        .unwrap();
    assert!(client.warm_compaction(CHAT).await.is_err(), "taken once");
    println!(
        "mac: applied; seed {} chars; record {}",
        done.seed.len(),
        done.record.display()
    );
    http.stop().await;
    let _ = std::fs::remove_dir_all(&root);
}
