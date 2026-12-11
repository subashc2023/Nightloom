//! Item 1121 wave 2 (c) against the fake app-server: the council on a
//! ChatGPT chat — seats on ephemeral read-only forks of the chat's thread,
//! each on its own app-server; the chair as the chat's turn with the chair
//! prompt on the wire and his words in the log; the seat blocks and the
//! record in the chair's reply; refused before the first reply; stopped
//! during the seats; no seat answering.

use std::time::Duration;

use nightloom_core::{ContentBlock, Session, SessionEvent};
use tokio_util::sync::CancellationToken;

use super::attach::CodexInput;
use super::council::NOTHING_TO_FORK;
use super::engine::{CodexEngine, CodexOutcome, CodexSpec};
use super::testkit::Fake;
use super::thread_sync;
use crate::council::{CouncilMode, CouncilRequest, SEAT_CLOSE, SEAT_OPEN, Seat};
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

fn request(models: &[&str]) -> CouncilRequest {
    CouncilRequest {
        seats: models.iter().map(|m| Seat::subscription(*m)).collect(),
        mode: CouncilMode::Answer,
        areas: Vec::new(),
    }
}

async fn council(
    engine: &CodexEngine,
    session: &mut Session,
    text: &str,
    req: CouncilRequest,
    cancel: &CancellationToken,
    events: &mut Vec<TurnEvent>,
) -> Result<CodexOutcome, String> {
    let mut on_event = |e: TurnEvent| events.push(e);
    tokio::time::timeout(
        Duration::from_secs(90),
        engine.run_council(
            session,
            CodexInput::text(text),
            req,
            cancel,
            &Allow,
            &mut on_event,
        ),
    )
    .await
    .expect("the council ended")
}

fn last_reply_texts(session: &Session) -> Vec<String> {
    let Some(SessionEvent::AssistantMessage { blocks, .. }) = session
        .events()
        .iter()
        .rev()
        .find(|e| matches!(e, SessionEvent::AssistantMessage { .. }))
    else {
        panic!("a reply");
    };
    blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_council_forks_a_read_only_seat_each_and_the_chat_chairs() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    let main = thread_sync::mark(&s).expect("a mark");
    let processes_before = fake.processes();
    let cancel = CancellationToken::new();
    let mut events = Vec::new();
    let out = council(
        &engine,
        &mut s,
        "what now?",
        request(&["gpt-fake-mini", "gpt-fake-large"]),
        &cancel,
        &mut events,
    )
    .await
    .expect("the council ran");
    assert!(!out.is_error, "{out:?}");
    assert!(out.notices.is_empty(), "{:?}", out.notices);

    // Two seats: each an ephemeral, read-only fork of the chat's thread at
    // where it stands, on its own app-server, on its own model.
    let forks = fake.requests("thread/fork");
    assert_eq!(forks.len(), 2);
    for f in &forks {
        assert_eq!(f["params"]["threadId"], main.thread.as_str());
        assert_eq!(
            f["params"]["lastTurnId"],
            main.turn.clone().unwrap().as_str()
        );
        assert_eq!(f["params"]["ephemeral"], true);
        assert_eq!(f["params"]["sandbox"], "read-only");
        assert_eq!(f["params"]["approvalPolicy"], "never");
    }
    let mut seat_models: Vec<String> = forks
        .iter()
        .map(|f| f["params"]["model"].as_str().unwrap().to_string())
        .collect();
    seat_models.sort();
    assert_eq!(seat_models, ["gpt-fake-large", "gpt-fake-mini"]);
    assert_eq!(fake.processes(), processes_before + 2);

    // Four turns in all: the first, two seats, the chair — the chair on the
    // chat's own thread, with the chair prompt over the seats' answers.
    let turns = fake.requests("turn/start");
    assert_eq!(turns.len(), 4);
    let chair = &turns[3]["params"];
    assert_eq!(chair["threadId"], main.thread.as_str());
    let wire = chair["input"][0]["text"].as_str().unwrap();
    assert!(wire.contains("what now?"), "{wire}");
    assert!(
        wire.contains("Hello from Codex."),
        "the seats' answers: {wire}"
    );
    for seat in &turns[1..3] {
        let p = seat["params"]["input"][0]["text"].as_str().unwrap();
        assert!(p.contains("You are one member of a council"), "{p}");
        assert_ne!(seat["params"]["threadId"], main.thread.as_str());
    }

    // The log: his words as typed, and the chair's reply with each seat's
    // block and the record after its text.
    assert!(
        s.events()
            .iter()
            .any(|e| matches!(e, SessionEvent::UserMessage { text, .. } if text == "what now?"))
    );
    assert!(!s.events().iter().any(
        |e| matches!(e, SessionEvent::UserMessage { text, .. } if text.contains("one member of a council"))
    ));
    let texts = last_reply_texts(&s);
    assert_eq!(texts[0], "Hello from Codex.");
    let seats: Vec<&String> = texts.iter().filter(|t| t.starts_with(SEAT_OPEN)).collect();
    assert_eq!(seats.len(), 2);
    assert!(seats.iter().all(|t| t.trim_end().ends_with(SEAT_CLOSE)));
    let record = texts.last().unwrap();
    let parsed = crate::council::parse_council_block(record).expect("the record");
    assert_eq!(parsed.seats.len(), 2);

    // Each seat's Running-tasks row went running → completed.
    let done = events
        .iter()
        .filter(|e| matches!(e, TurnEvent::SubagentStatus { status, .. } if status == "completed"))
        .count();
    assert_eq!(done, 2);

    // The chat's next turn is an ordinary one on its own thread.
    send(&engine, &mut s, "thanks").await;
    assert_eq!(fake.requests("thread/fork").len(), 2);
    let last = fake.requests("turn/start");
    assert_eq!(
        last.last().unwrap()["params"]["threadId"],
        main.thread.as_str()
    );
}

#[tokio::test]
async fn before_the_first_reply_a_council_is_refused_and_nothing_is_recorded() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    let before = s.events().len();
    let cancel = CancellationToken::new();
    let mut events = Vec::new();
    let err = council(
        &engine,
        &mut s,
        "hi",
        request(&["gpt-fake-mini", "gpt-fake-mini"]),
        &cancel,
        &mut events,
    )
    .await
    .expect_err("refused");
    assert_eq!(err, NOTHING_TO_FORK);
    assert_eq!(s.events().len(), before);
    assert!(fake.requests("turn/start").is_empty());
}

#[tokio::test]
async fn stopped_during_the_seats_no_chair_runs_and_the_log_says_so() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    fake.set("slow");
    let cancel = CancellationToken::new();
    // 1121w2 review: Stop once both seats' turns have started, not at a
    // fixed 1.5 s — under load a seat's server had not reached `turn/start`
    // by then (2 of 45 runs at three copies at once), so it was stopped
    // before its turn and the count below read 2.
    let stopper = async {
        let until = std::time::Instant::now() + Duration::from_secs(30);
        while fake.requests("turn/start").len() < 3 && std::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.cancel();
    };
    let mut events = Vec::new();
    let (out, ()) = tokio::join!(
        council(
            &engine,
            &mut s,
            "what now?",
            request(&["gpt-fake-mini", "gpt-fake-large"]),
            &cancel,
            &mut events,
        ),
        stopper
    );
    let out = out.expect("ran");
    assert!(out.interrupted);
    assert_eq!(out.stop_reason.as_deref(), Some("stopped"));
    let texts = last_reply_texts(&s);
    assert_eq!(texts[0], crate::council::STOPPED_REPLY);
    assert_eq!(texts.iter().filter(|t| t.starts_with(SEAT_OPEN)).count(), 2);
    // No chair: the turns are the first and the two seats.
    assert_eq!(fake.requests("turn/start").len(), 3);
    assert!(
        s.events()
            .iter()
            .any(|e| matches!(e, SessionEvent::UserMessage { text, .. } if text == "what now?"))
    );
}

#[tokio::test]
async fn no_seat_answering_is_an_ordinary_turn_with_a_notice() {
    let fake = Fake::new("plain");
    let engine = engine(&fake);
    let mut s = Session::new();
    send(&engine, &mut s, "one").await;
    // Every turn from here fails as signed out-by-401 would: the seats, then the chair (an ordinary turn).
    fake.set("unauthorized");
    let cancel = CancellationToken::new();
    let mut events = Vec::new();
    let out = council(
        &engine,
        &mut s,
        "what now?",
        request(&["gpt-fake-mini", "gpt-fake-mini"]),
        &cancel,
        &mut events,
    )
    .await
    .expect("ran");
    assert!(
        out.notices
            .iter()
            .any(|n| n == "no council seat answered; answered as an ordinary turn"),
        "{:?}",
        out.notices
    );
    assert_eq!(
        out.notices
            .iter()
            .filter(|n| n.starts_with("council seat "))
            .count(),
        2
    );
    // The chair's turn went with his words alone.
    let turns = fake.requests("turn/start");
    assert_eq!(
        turns.last().unwrap()["params"]["input"][0]["text"],
        "what now?"
    );
    let texts = last_reply_texts(&s);
    assert!(!texts.iter().any(|t| t.starts_with(SEAT_OPEN)));
}
