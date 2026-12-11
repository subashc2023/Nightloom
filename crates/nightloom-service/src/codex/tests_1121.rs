//! Item 1121 against the fake app-server: the thread follows the log
//! (rewind, its undo, a forked chat), send-now, compaction and its undo,
//! and asides.

use std::time::Duration;

use nightloom_core::{Session, SessionEvent};
use tokio_util::sync::CancellationToken;

use super::aside::AsideAsk;
use super::attach::CodexInput;
use super::engine::{CodexEngine, CodexOutcome, CodexSpec};
use super::testkit::Fake;
use super::thread_sync::{self, Mark};
use super::{compact, steer};
use crate::{Approver, Decision, PendingCall, TurnEvent};

struct Allow;

#[async_trait::async_trait]
impl Approver for Allow {
    async fn approve(&self, _call: &PendingCall<'_>) -> Decision {
        Decision::Allow
    }
}

fn engine(fake: &Fake) -> CodexEngine {
    CodexEngine::new(CodexSpec {
        read_only: None,
        binary: fake.binary.display().to_string(),
        model: Some("gpt-fake-large".into()),
        effort: None,
        workspace: fake.dir.clone(),
        approval: false,
        auto_compact: true,
        ask_engine: None,
    })
}

async fn send(engine: &CodexEngine, session: &mut Session, text: &str) -> CodexOutcome {
    let cancel = CancellationToken::new();
    let mut on_event = |_e: TurnEvent| {};
    tokio::time::timeout(
        Duration::from_secs(60),
        engine.run_turn(session, text, &cancel, &Allow, &mut on_event),
    )
    .await
    .expect("the turn ended")
    .expect("the turn may run")
}

fn at(session: &Session) -> Mark {
    thread_sync::mark(session).expect("a mark")
}

/// The log index of his message `text`.
fn message(session: &Session, text: &str) -> usize {
    session
        .events()
        .iter()
        .position(|e| matches!(e, SessionEvent::UserMessage { text: t, .. } if t == text))
        .expect("the message")
}

fn forks(fake: &Fake) -> Vec<(String, String)> {
    fake.requests("thread/fork")
        .iter()
        .map(|c| {
            (
                c["params"]["threadId"].as_str().unwrap_or("").to_string(),
                c["params"]["lastTurnId"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

fn turn_threads(fake: &Fake) -> Vec<String> {
    fake.requests("turn/start")
        .iter()
        .map(|c| c["params"]["threadId"].as_str().unwrap_or("").to_string())
        .collect()
}

#[tokio::test]
async fn a_rewind_forks_the_thread_at_the_next_turn_and_its_undo_goes_back() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    send(&engine, &mut s, "two").await;
    send(&engine, &mut s, "three").await;
    let main = at(&s).thread;
    assert_eq!(at(&s).turn.as_deref(), Some("turn_3"));
    // No fork while the log and the thread agree.
    assert!(forks(&fake).is_empty());

    // Rewind to "two": nothing is asked of Codex.
    let before = fake.calls().len();
    s.rewind(message(&s, "two")).unwrap();
    let rewind_at = s.events().len() - 1;
    assert_eq!(fake.calls().len(), before);
    assert_eq!(at(&s).id(), format!("{main}#turn_1"));

    // The next turn forks at turn_1 and runs in the fork.
    send(&engine, &mut s, "two again").await;
    assert_eq!(forks(&fake), [(main.clone(), "turn_1".to_string())]);
    // The chat's own fork stays saved: it is the chat.
    assert!(
        fake.requests("thread/fork")[0]["params"]
            .get("ephemeral")
            .is_none()
    );
    let fork = at(&s).thread;
    assert_ne!(fork, main);
    assert_eq!(turn_threads(&fake).last().unwrap(), &fork);
    // And the turn after it carries on there without another fork.
    send(&engine, &mut s, "more").await;
    assert_eq!(forks(&fake).len(), 1);

    // Undo of the rewind: back on the old thread at turn_3, which is its
    // end — the next turn runs there, unforked.
    s.unrewind(rewind_at).unwrap();
    thread_sync::after_unrewind(&mut s, rewind_at);
    assert_eq!(at(&s).id(), format!("{main}#turn_3"));
    send(&engine, &mut s, "after undo").await;
    assert_eq!(forks(&fake).len(), 1);
    assert_eq!(turn_threads(&fake).last().unwrap(), &main);
}

#[tokio::test]
async fn a_rewind_survives_a_restart_and_a_forked_chat_never_writes_its_parents_thread() {
    let fake = Fake::new("plain");
    let first = engine(&fake);
    let mut parent = Session::new();
    send(&first, &mut parent, "one").await;
    send(&first, &mut parent, "two").await;
    let main = at(&parent).thread;
    parent.rewind(message(&parent, "two")).unwrap();
    // The app restarts between the rewind and the next message.
    first.shutdown().await;
    let second = engine(&fake);
    send(&second, &mut parent, "two again").await;
    assert_eq!(fake.processes(), 2);
    assert_eq!(forks(&fake), [(main.clone(), "turn_1".to_string())]);

    // A chat forked at the parent's newest turn: its first turn forks the
    // thread even though the thread has no later turn.
    let tip = at(&parent);
    let mut child = Session::new();
    let end = parent.events().len();
    thread_sync::carry_to_fork(&parent, end, &mut child);
    assert!(at(&child).must_fork);
    let other = engine(&fake);
    send(&other, &mut child, "in the fork").await;
    let made = forks(&fake);
    assert_eq!(made.len(), 2);
    assert_eq!(made[1], (tip.thread.clone(), tip.turn.clone().unwrap()));
    assert_ne!(at(&child).thread, tip.thread);
    assert!(!at(&child).must_fork);
    // The parent's next turn stays on its own thread.
    send(&second, &mut parent, "parent goes on").await;
    assert_eq!(at(&parent).thread, tip.thread);
    assert_eq!(forks(&fake).len(), 2);
}

#[tokio::test]
async fn send_now_goes_into_the_running_turn_and_is_refused_when_none_runs() {
    let fake = Fake::new("slow");
    let engine = std::sync::Arc::new(engine(&fake));
    assert_eq!(
        engine.steer("q0", CodexInput::text("too early")).await,
        Err(steer::NOT_RUNNING.to_string())
    );
    let mut s = Session::new();
    let cancel = CancellationToken::new();
    let runner = engine.clone();
    let stop = cancel.clone();
    let turn = tokio::spawn(async move {
        let mut events = Vec::new();
        let mut on_event = |e: TurnEvent| events.push(e);
        let out = runner
            .run_turn(&mut s, "count", &stop, &Allow, &mut on_event)
            .await
            .unwrap();
        (s, out, events)
    });
    // Once the turn streams, steer into it.
    let mut steered = Err(String::new());
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if !fake.requests("turn/start").is_empty() {
            steered = engine.steer("q1", CodexInput::text("also this")).await;
            if steered.is_ok() {
                break;
            }
        }
    }
    assert_eq!(steered, Ok(()));
    cancel.cancel();
    let (s, out, events) = tokio::time::timeout(Duration::from_secs(60), turn)
        .await
        .expect("the turn ended")
        .unwrap();
    assert!(out.interrupted);
    let sent = fake.requests("turn/steer");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["params"]["expectedTurnId"], "turn_1");
    assert_eq!(sent[0]["params"]["input"][0]["text"], "also this");
    assert!(events.iter().any(
        |e| matches!(e, TurnEvent::MessageDelivered { id, text, .. } if id == "q1" && text == "also this")
    ));
    // The log: his message, the reply so far, his steer, the rest.
    let kinds: Vec<&str> = s
        .events()
        .iter()
        .filter_map(|e| match e {
            SessionEvent::UserMessage { .. } => Some("user"),
            SessionEvent::AssistantMessage { .. } => Some("assistant"),
            _ => None,
        })
        .collect();
    assert_eq!(&kinds[..3], ["user", "assistant", "user"], "{kinds:?}");
    // The turn is over: a steer now is the window's cue to send normally.
    assert_eq!(
        engine.steer("q2", CodexInput::text("late")).await,
        Err(steer::NOT_RUNNING.to_string())
    );
}

/// Item 1121's finish: the real server (0.173.0, `1121r-live/chat.jsonl`)
/// took a steer as a long list began and read it only after the whole list.
/// The log puts his message where Codex put it into the thread — after the
/// list, before the answer to it — so a reload draws it there; the window
/// is told at once.
#[tokio::test]
async fn a_steer_is_logged_where_codex_put_it_into_the_thread() {
    let fake = Fake::new("steered");
    let engine = std::sync::Arc::new(engine(&fake));
    let mut s = Session::new();
    let cancel = CancellationToken::new();
    let runner = engine.clone();
    let turn = tokio::spawn(async move {
        let mut events = Vec::new();
        let mut on_event = |e: TurnEvent| events.push(e);
        let out = runner
            .run_turn(&mut s, "list", &cancel, &Allow, &mut on_event)
            .await
            .unwrap();
        (s, out, events)
    });
    let mut steered = Err(String::new());
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if !fake.requests("turn/start").is_empty() {
            steered = engine.steer("q1", CodexInput::text("stop now")).await;
            if steered.is_ok() {
                break;
            }
        }
    }
    assert_eq!(steered, Ok(()));
    let (s, out, events) = tokio::time::timeout(Duration::from_secs(60), turn)
        .await
        .expect("the turn ended")
        .unwrap();
    assert!(!out.interrupted);
    // The window heard of it before the list ended.
    let told = events
        .iter()
        .position(|e| matches!(e, TurnEvent::MessageDelivered { id, .. } if id == "q1"))
        .expect("the window is told");
    let last_tick = events
        .iter()
        .rposition(|e| matches!(e, TurnEvent::TextDelta { text } if text == "20\n"))
        .expect("the list streamed");
    assert!(
        told < last_tick,
        "told at {told}, list ended at {last_tick}"
    );
    // The log: his message, the whole list, his steer, the answer to it.
    let rows: Vec<(String, String)> = s
        .events()
        .iter()
        .filter_map(|e| match e {
            SessionEvent::UserMessage { text, .. } => Some(("user".into(), text.clone())),
            SessionEvent::AssistantMessage { blocks, .. } => Some((
                "assistant".into(),
                blocks
                    .iter()
                    .filter_map(|b| match b {
                        nightloom_core::ContentBlock::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<String>(),
            )),
            _ => None,
        })
        .collect();
    let kinds: Vec<&str> = rows.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(
        kinds,
        ["user", "assistant", "user", "assistant"],
        "{rows:?}"
    );
    assert!(
        rows[1].1.starts_with("1\n") && rows[1].1.ends_with("20\n"),
        "{rows:?}"
    );
    assert_eq!(rows[2].1, "stop now");
    assert_eq!(rows[3].1, "STEERED");
    // His message is logged once.
    assert_eq!(rows.iter().filter(|(_, t)| t == "stop now").count(), 1);
    // 1121 review, finding 1: the steer cannot be cut to; the turn's
    // opening message can.
    assert!(thread_sync::sent_mid_turn(&s, message(&s, "stop now")));
    assert_eq!(
        thread_sync::refuse_cut(&s, message(&s, "stop now")).unwrap_err(),
        thread_sync::MID_TURN_REFUSAL
    );
    assert!(!thread_sync::sent_mid_turn(&s, message(&s, "list")));
    assert_eq!(thread_sync::refuse_cut(&s, message(&s, "list")), Ok(()));
}

/// 1121 review, finding 4: a mark naming a turn Codex never kept. The next
/// turn's fork there is refused; the chat goes on from the turn before it,
/// says so, and is not stuck.
#[tokio::test]
async fn a_turn_codex_never_kept_falls_back_to_the_turn_before_it() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    let main = at(&s).thread;
    fake.set("unkept");
    let failed = send(&engine, &mut s, "two").await;
    assert!(failed.is_error);
    assert_eq!(at(&s).id(), format!("{main}#turn_2"));

    fake.set("plain");
    let out = send(&engine, &mut s, "three").await;
    assert!(!out.is_error, "{:?}", out.stop_reason);
    assert!(
        out.notices.iter().any(|n| n == thread_sync::FELL_BACK),
        "{:?}",
        out.notices
    );
    // The one fork asked for was the refused one; the turn ran on the
    // thread itself, from turn_1.
    assert_eq!(forks(&fake), [(main.clone(), "turn_2".to_string())]);
    assert_eq!(turn_threads(&fake).last().unwrap(), &main);
    assert_eq!(at(&s).id(), format!("{main}#turn_3"));
    // And the next one carries on there, asking nothing more.
    let out = send(&engine, &mut s, "four").await;
    assert!(out.notices.is_empty(), "{:?}", out.notices);
    assert_eq!(forks(&fake).len(), 1);
    assert_eq!(turn_threads(&fake).last().unwrap(), &main);
}

/// 1121 review, finding 3: a server that refuses `thread/turns/list` gets
/// the fork at the mark, never a turn at the thread's end.
#[tokio::test]
async fn a_refused_turn_list_forks_at_the_mark() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    send(&engine, &mut s, "two").await;
    let main = at(&s).thread;
    s.rewind(message(&s, "two")).unwrap();
    fake.set("turns_refused");
    send(&engine, &mut s, "two again").await;
    assert!(!fake.requests("thread/turns/list").is_empty());
    assert_eq!(forks(&fake), [(main.clone(), "turn_1".to_string())]);
    assert_ne!(turn_threads(&fake).last().unwrap(), &main);
}

#[tokio::test]
async fn compact_leaves_its_line_and_mark_and_its_undo_forks_before_it() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    let cancel = CancellationToken::new();
    assert!(engine.compact(&mut s, &cancel).await.is_err());
    send(&engine, &mut s, "one").await;
    let main = at(&s).thread;
    assert!(!compact::on_compaction(&s));
    engine.compact(&mut s, &cancel).await.expect("it compacts");
    assert_eq!(
        fake.requests("thread/compact/start")[0]["params"]["threadId"],
        main.as_str()
    );
    // The seam with the window (item 1121): the divider and its Undo are
    // drawn from a `compact` hand-off naming the mark before it, exactly as
    // on a Claude Code chat — not from a `Compaction` line.
    let compact_mark = s.active_compact().cloned().expect("a compact hand-off");
    assert_eq!(compact_mark.from_session, format!("{main}#turn_1"));
    assert_eq!(compact_mark.turn, "T0001");
    assert!(compact_mark.record.is_empty() && compact_mark.trigger.is_none());
    assert!(s.events().iter().any(|e| matches!(
        e,
        SessionEvent::HandOff { reason, brief, .. } if reason == "compact" && brief.is_empty()
    )));
    assert!(
        !s.events()
            .iter()
            .any(|e| matches!(e, SessionEvent::Compaction { .. }))
    );
    assert_eq!(
        s.pending_hand_off(),
        None,
        "the compaction turn's mark follows it"
    );
    assert_eq!(at(&s).id(), format!("{main}#turn_2"));
    assert!(compact::on_compaction(&s));
    // A turn on the compacted thread: no fork.
    send(&engine, &mut s, "two").await;
    assert!(forks(&fake).is_empty());
    assert!(compact::on_compaction(&s));

    // Undo: the log goes back to turn_1; the next turn forks there.
    let back = compact::undo(&mut s).expect("an undo");
    assert_eq!(back.id(), format!("{main}#turn_1"));
    assert!(!compact::on_compaction(&s));
    assert!(
        s.active_compact().is_none(),
        "the window's Undo goes away too"
    );
    assert_eq!(
        compact::undo(&mut s),
        Err(compact::NOT_COMPACTED.to_string())
    );
    send(&engine, &mut s, "two, from the full chat").await;
    assert_eq!(forks(&fake), [(main.clone(), "turn_1".to_string())]);
    assert!(!compact::on_compaction(&s));
}

#[tokio::test]
async fn a_failed_or_stopped_compaction_says_why_and_leaves_no_line() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    let cancel = CancellationToken::new();
    fake.set("signed_out");
    let why = engine.compact(&mut s, &cancel).await.unwrap_err();
    assert_eq!(why, super::status::SIGNED_OUT);
    fake.set("failed");
    let why = engine.compact(&mut s, &cancel).await.unwrap_err();
    assert!(
        why.starts_with("Codex could not compact this chat: Error running remote compact task"),
        "{why}"
    );
    // Stop reaches it.
    fake.set("slow");
    let stop = CancellationToken::new();
    let later = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        later.cancel();
    });
    let why = engine.compact(&mut s, &stop).await.unwrap_err();
    assert!(why.starts_with("Compaction stopped"), "{why}");
    assert_eq!(fake.requests("turn/interrupt").len(), 1);
    assert!(!s.events().iter().any(|e| matches!(
        e,
        SessionEvent::Compaction { .. } | SessionEvent::HandOff { .. }
    )));
    assert!(!compact::on_compaction(&s));
    // The chat still stands at the thread's end: the next turn forks nothing.
    fake.set("plain");
    send(&engine, &mut s, "two").await;
    assert!(forks(&fake).is_empty());
}

#[tokio::test]
async fn codex_compacting_mid_reply_leaves_the_line_and_says_so() {
    let fake = Fake::new("compacts");
    let engine = engine(&fake);
    let mut s = Session::new();
    let out = send(&engine, &mut s, "one").await;
    assert!(out.compacted);
    assert!(s.events().iter().any(
        |e| matches!(e, SessionEvent::Compaction { summary, .. } if summary == compact::NO_SUMMARY)
    ));
    // Wave 2, review finding 10: the line sits where Codex compacted — after
    // his message, before the reply — once, and the reply's usage follows it,
    // so the context dial reads at once (it read nothing until the next reply).
    let at = |pred: &dyn Fn(&SessionEvent) -> bool| s.events().iter().position(pred);
    let line = at(&|e| matches!(e, SessionEvent::Compaction { .. })).unwrap();
    let user = at(&|e| matches!(e, SessionEvent::UserMessage { .. })).unwrap();
    let reply = at(&|e| matches!(e, SessionEvent::AssistantMessage { .. })).unwrap();
    assert!(
        user < line && line < reply,
        "user {user}, line {line}, reply {reply}"
    );
    assert_eq!(
        s.events()
            .iter()
            .filter(|e| matches!(e, SessionEvent::Compaction { .. }))
            .count(),
        1
    );
    assert!(
        s.context_usage().is_some(),
        "the dial has the reply's reading"
    );
    // Not his Compact: nothing to undo, and no divider with an Undo.
    assert!(!compact::on_compaction(&s));
    assert!(s.active_compact().is_none());
    fake.set("plain");
    assert!(!send(&engine, &mut s, "two").await.compacted);
}

#[tokio::test]
async fn an_aside_runs_in_a_fork_and_never_touches_the_chat() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    let main = at(&s);
    let log_before = s.events().len();
    let cancel = CancellationToken::new();
    let mut said = String::new();
    let mut on_event = |e: TurnEvent| {
        if let TurnEvent::TextDelta { text } = e {
            said.push_str(&text);
        }
    };
    let ask = |text: &str| AsideAsk {
        key: Some("aside-1".into()),
        at: main.clone(),
        input: CodexInput::text(text),
        model: Some("gpt-fake-mini".into()),
        effort: Some("low".into()),
    };
    let out = engine
        .run_aside(ask("what was that?"), &cancel, &Allow, &mut on_event)
        .await
        .expect("the aside ran");
    assert!(!out.is_error);
    assert_eq!(out.model.as_deref(), Some("gpt-fake-mini"));
    // A follow-up continues the same fork.
    engine
        .run_aside(ask("and then?"), &cancel, &Allow, &mut on_event)
        .await
        .expect("the follow-up ran");
    assert_eq!(said, "Hello from Codex.Hello from Codex.");
    assert_eq!(
        forks(&fake),
        [(main.thread.clone(), main.turn.clone().unwrap())]
    );
    // 1121 review, finding 9: an aside's fork is not saved to his history.
    assert_eq!(fake.requests("thread/fork")[0]["params"]["ephemeral"], true);
    let turns = fake.requests("turn/start");
    assert_eq!(turns.len(), 3);
    let fork = turns[1]["params"]["threadId"].as_str().unwrap().to_string();
    assert_ne!(fork, main.thread);
    assert_eq!(turns[2]["params"]["threadId"], fork.as_str());
    assert_eq!(turns[1]["params"]["model"], "gpt-fake-mini");
    assert_eq!(turns[1]["params"]["effort"], "low");
    // The chat: its log and its mark are as they were, and its next turn
    // runs on its own thread, unforked.
    assert_eq!(s.events().len(), log_before);
    assert_eq!(at(&s), main);
    send(&engine, &mut s, "two").await;
    assert_eq!(forks(&fake).len(), 1);
    assert_eq!(turn_threads(&fake).last().unwrap(), &main.thread);
}

/// The seam with the window (item 1121): the line his Compact leaves is the
/// JSON the window's `activeCompact` / `handOffsOf` read
/// (`codexParity1121.state.test.ts`, "the seam").
#[tokio::test]
async fn the_compact_line_is_the_json_the_window_reads() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    let main = at(&s).thread;
    engine
        .compact(&mut s, &CancellationToken::new())
        .await
        .expect("it compacts");
    let line = s
        .events()
        .iter()
        .find(|e| matches!(e, SessionEvent::HandOff { .. }))
        .expect("the compact line");
    let json = serde_json::to_value(line).unwrap();
    assert_eq!(json["event"], "hand_off");
    assert_eq!(json["reason"], "compact");
    assert_eq!(json["brief"], "");
    assert_eq!(
        json["compact"]["from_session"],
        format!("{main}#turn_1").as_str()
    );
    assert_eq!(json["compact"]["turn"], "T0001");
    assert_eq!(json["compact"]["record"], "");
    assert!(json["compact"].get("trigger").is_none(), "his click");
}

/// The auto-compact setting (item 1121): off, every thread this process
/// starts or forks asks Codex for no automatic compaction
/// (`model_auto_compact_token_limit` past any context); on, Codex's own
/// limit is left alone. The window is asked for either way.
#[tokio::test]
async fn the_auto_compact_setting_reaches_codex_on_start_and_fork() {
    for on in [true, false] {
        let fake = Fake::new("plain");
        let engine = engine(&fake);
        let mut spec = engine.spec();
        spec.auto_compact = on;
        engine.set_spec(spec);
        let mut s = Session::new();
        send(&engine, &mut s, "one").await;
        let ask = AsideAsk {
            key: Some("aside-1".into()),
            at: at(&s),
            input: CodexInput::text("a side question"),
            model: None,
            effort: None,
        };
        engine
            .run_aside(
                ask,
                &CancellationToken::new(),
                &Allow,
                &mut |_e: TurnEvent| {},
            )
            .await
            .expect("the aside ran");
        for method in ["thread/start", "thread/fork"] {
            let config = &fake.requests(method)[0]["params"]["config"];
            assert_eq!(
                config["model_context_window"],
                super::engine::CONTEXT_CEILING,
                "{method}"
            );
            let limit = &config["model_auto_compact_token_limit"];
            if on {
                assert!(limit.is_null(), "{method}: Codex's own limit stays");
            } else {
                assert_eq!(*limit, super::engine::NEVER_AUTO_COMPACT, "{method}");
            }
        }
    }
}

/// Wave 2 (f): a deleted chat's app-server goes at once — `shutdown` kills
/// it even while another holder (an aside, a council seat) keeps the engine.
#[tokio::test]
async fn shutdown_kills_the_server_while_another_holder_keeps_the_engine() {
    let fake = Fake::new("plain");
    let engine = std::sync::Arc::new(engine(&fake));
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    let pid = fake
        .calls()
        .iter()
        .find_map(|c| c.get("pid").and_then(serde_json::Value::as_i64))
        .expect("the server's pid");
    let alive = |pid: i64| {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    assert!(alive(pid));
    let held = engine.clone();
    engine.shutdown().await;
    drop(engine);
    let mut gone = false;
    for _ in 0..50 {
        if !alive(pid) {
            gone = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(gone, "the app-server outlived shutdown");
    drop(held);
}

/// Item 1199: a follow-up in an aside opened before a Rewind (Edit and
/// Remove cut the log the same way) forks the chat again where it stands
/// now: the dropped exchange never reaches Codex. A turn in the chat since
/// the fork forks it again too, as a Claude Code aside reads the chat as
/// it stands; while the chat stays put, the follow-up continues its fork.
#[tokio::test]
async fn an_asides_follow_up_after_a_rewind_forks_the_chat_where_it_stands_now() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    send(&engine, &mut s, "two").await;
    let main = at(&s).thread;
    let cancel = CancellationToken::new();
    let ask = |s: &Session, text: &str| AsideAsk {
        key: Some("aside-1".into()),
        at: at(s),
        input: CodexInput::text(text),
        model: None,
        effort: None,
    };
    let aside = |a: AsideAsk| {
        let engine = &engine;
        let cancel = &cancel;
        async move {
            engine
                .run_aside(a, cancel, &Allow, &mut |_e: TurnEvent| {})
                .await
                .expect("the aside ran")
        }
    };
    aside(ask(&s, "what was that?")).await;
    assert_eq!(forks(&fake), [(main.clone(), "turn_2".to_string())]);
    let first = turn_threads(&fake).last().unwrap().clone();

    // The chat stands still: the follow-up continues the same fork.
    aside(ask(&s, "and then?")).await;
    assert_eq!(forks(&fake).len(), 1);
    assert_eq!(turn_threads(&fake).last().unwrap(), &first);

    // Rewind "two": the follow-up forks at turn_1, a new fork — the one
    // holding "two" is not continued.
    s.rewind(message(&s, "two")).unwrap();
    aside(ask(&s, "and now?")).await;
    assert_eq!(
        forks(&fake),
        [
            (main.clone(), "turn_2".to_string()),
            (main.clone(), "turn_1".to_string())
        ]
    );
    assert_eq!(fake.requests("thread/fork")[1]["params"]["ephemeral"], true);
    let second = turn_threads(&fake).last().unwrap().clone();
    assert_ne!(second, first, "the old fork still holds \"two\"");
    assert_ne!(second, main);
    // Its next follow-up, the chat still where it was, stays on it.
    aside(ask(&s, "go on")).await;
    assert_eq!(forks(&fake).len(), 2);
    assert_eq!(turn_threads(&fake).last().unwrap(), &second);

    // A turn in the chat since: the next follow-up forks where it stands.
    send(&engine, &mut s, "two again").await;
    let now = at(&s);
    aside(ask(&s, "and after that?")).await;
    let all = forks(&fake);
    assert_eq!(
        all.last().unwrap(),
        &(now.thread.clone(), now.turn.clone().unwrap())
    );
    assert_ne!(turn_threads(&fake).last().unwrap(), &second);
}
