//! Item 1125 wave 1: the Gemini engine against the fake `agy acp`
//! (`fake_acp_server.py`). No real CLI, no account.

use std::sync::Mutex;
use std::time::Duration;

use nightloom_core::{ContentBlock, Role, Session};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::engine::{GeminiEngine, GeminiSpec};
use super::seed;
use super::testkit::Fake;
use crate::{Approver, Decision, PendingCall, TurnEvent};

/// Answers every card the same way and keeps what it was asked.
struct Scripted {
    answer: Option<Decision>,
    asked: Mutex<Vec<(String, Value)>>,
}

impl Scripted {
    fn new(answer: Decision) -> Self {
        Self {
            answer: Some(answer),
            asked: Mutex::new(Vec::new()),
        }
    }
    /// Never answers: the card stands until Stop.
    fn never() -> Self {
        Self {
            answer: None,
            asked: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait::async_trait]
impl Approver for Scripted {
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        self.asked
            .lock()
            .unwrap()
            .push((call.name.to_string(), call.input.clone()));
        match &self.answer {
            Some(d) => d.clone(),
            None => std::future::pending().await,
        }
    }
}

fn spec(fake: &Fake) -> GeminiSpec {
    GeminiSpec {
        binary: fake.binary.display().to_string(),
        model: None,
        effort: None,
        workspace: fake.dir.clone(),
        approval: true,
        home: Some(fake.dir.join("home")),
        ask_engine: None,
    }
}

async fn run(
    engine: &GeminiEngine,
    session: &mut Session,
    text: &str,
    approver: &dyn Approver,
) -> (super::GeminiOutcome, Vec<TurnEvent>) {
    let cancel = CancellationToken::new();
    let mut events = Vec::new();
    let out = engine
        .run_turn(session, text, &cancel, approver, &mut |e| events.push(e))
        .await
        .unwrap();
    (out, events)
}

fn last_reply(session: &Session) -> String {
    session
        .messages()
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant)
        .map(|m| {
            m.content
                .iter()
                .filter_map(|b| match b {
                    ContentBlock::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<String>()
        })
        .unwrap_or_default()
}

/// The stop reason the log wrote on the newest reply.
fn last_stop(session: &Session) -> Option<String> {
    session.events().iter().rev().find_map(|e| match e {
        nightloom_core::SessionEvent::AssistantMessage { stop_reason, .. } => stop_reason.clone(),
        _ => None,
    })
}

fn prompt_text(call: &Value) -> String {
    call.pointer("/params/prompt/0/text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

#[tokio::test]
async fn a_turn_streams_thinking_and_text_writes_the_mark_and_caches_models() {
    let fake = Fake::new("text");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let ok = Scripted::new(Decision::Allow);
    let (out, events) = run(&engine, &mut s, "hi", &ok).await;
    assert!(!out.is_error, "{out:?}");
    assert_eq!(out.stop_reason.as_deref(), Some("end_turn"));
    // The real CLI's window and its answer's usage (1125 live check): the
    // context from `usage_update`, the output and thinking from the answer.
    assert_eq!(out.context_limit, Some(1_048_576));
    assert_eq!(out.usage.input_tokens, 1042);
    assert_eq!(out.usage.output_tokens, 42);
    assert_eq!(out.usage.reasoning_tokens, Some(21));
    assert_eq!(out.model.as_deref(), Some("gemini-4-neon"));
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, "Hello there.");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TurnEvent::ThinkingDelta { .. }))
    );
    assert_eq!(last_reply(&s), "Hello there.");
    let mark = seed::mark(&s).unwrap();
    assert_eq!(mark.turn, 1);
    assert!(super::is_gemini_chat(&s));
    // The handshake is ACP's, with "jsonrpc" on every line.
    let init = &fake.requests("initialize")[0];
    assert_eq!(init["params"]["protocolVersion"], 1);
    assert_eq!(init["jsonrpc"], "2.0");
    assert!(fake.requests("initialized").is_empty());
    assert_eq!(
        fake.requests("session/new")[0]["params"]["mcpServers"],
        serde_json::json!([])
    );
    // The picker's list came from the session.
    let models = super::models::load(&fake.dir.join("home"));
    assert_eq!(models.len(), 2);

    // A second turn continues the same session, on the same process.
    let (out2, _) = run(&engine, &mut s, "again", &ok).await;
    assert!(!out2.is_error && !out2.reseeded);
    assert_eq!(fake.requests("session/new").len(), 1);
    assert_eq!(fake.processes(), 1);
    assert_eq!(seed::mark(&s).unwrap().turn, 2);
    assert_eq!(prompt_text(&fake.requests("session/prompt")[1]), "again");
}

#[tokio::test]
async fn a_tool_call_is_a_row_with_its_result() {
    let fake = Fake::new("tool");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, events) = run(&engine, &mut s, "run it", &Scripted::new(Decision::Allow)).await;
    assert!(!out.is_error);
    assert!(events.iter().any(|e| matches!(e,
        TurnEvent::ToolCall { name, input, .. } if name == "shell" && input["command"] == "echo hi")));
    assert!(events.iter().any(|e| matches!(e,
        TurnEvent::ToolResult { content, is_error: false, .. } if content == "hi\n")));
    assert_eq!(last_reply(&s), "Done.");
}

/// Item 1305: a block rule refuses a Gemini chat's command without a card,
/// and the model reads the rule's words — before, the card went up (and an
/// allow ran it) whatever the rule said.
#[tokio::test]
async fn a_block_rule_refuses_a_gemini_command_without_a_card() {
    let fake = Fake::new("approve");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::with_log(fake.dir.join("sessions")).unwrap();
    let places = crate::approval_rules::Places {
        all: None,
        chat: Some(crate::approval_rules::ask_dir_of_log(s.log_path().unwrap()).unwrap()),
    };
    crate::approval_rules::edit(
        &places,
        crate::approval_rules::Edit::Add {
            scope: "chat".into(),
            action: "block".into(),
            tool: "Bash".into(),
            text: "rm build".into(),
        },
    )
    .unwrap();
    let approver = Scripted::new(Decision::Allow);
    let (out, events) = run(&engine, &mut s, "clean up", &approver).await;
    assert!(!out.is_error, "{out:?}");
    assert!(approver.asked.lock().unwrap().is_empty(), "no card");
    let decision = fake
        .calls()
        .into_iter()
        .find_map(|c| c.get("decision").cloned())
        .unwrap();
    assert_eq!(decision["optionId"], "deny");
    assert!(events.iter().any(|e| matches!(
        e,
        TurnEvent::ToolDenied { reason, .. } if reason.contains("A rule the user set blocks this call")
    )));
}

/// Item 1305b: his "always" is kept by Nightloom for the session — the
/// same command later runs without a card — and never handed to the CLI.
#[tokio::test]
async fn always_is_kept_by_nightloom_and_the_next_same_call_needs_no_card() {
    let fake = Fake::new("approve");
    fake.flag("offer-always");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let first = Scripted::new(Decision::AllowAlways);
    run(&engine, &mut s, "clean up", &first).await;
    assert_eq!(first.asked.lock().unwrap().len(), 1);
    let again = Scripted::new(Decision::Deny("should not be asked".into()));
    run(&engine, &mut s, "clean up", &again).await;
    assert!(again.asked.lock().unwrap().is_empty(), "kept always");
    let options: Vec<Value> = fake
        .calls()
        .into_iter()
        .filter_map(|c| c.get("decision").map(|d| d["optionId"].clone()))
        .collect();
    assert_eq!(options, vec![Value::from("allow"), Value::from("allow")]);
}

#[tokio::test]
async fn an_approval_is_his_card_and_each_answer_reaches_the_cli() {
    // The real CLI offers Allow and Deny only (1125 live check). Item
    // 1305b: an "always" is kept by Nightloom, so the CLI is told "allow"
    // even where it offers "always" — its own remembered choice would stop
    // asking, and no later rule would reach the call.
    for (answer, option, reply, offer_always) in [
        (Decision::Allow, "allow", "Removed it.", false),
        (Decision::AllowAlways, "allow", "Removed it.", false),
        (Decision::AllowAlways, "allow", "Removed it.", true),
        (
            Decision::Deny("not that".into()),
            "deny",
            "Left it alone.",
            false,
        ),
    ] {
        let fake = Fake::new("approve");
        if offer_always {
            fake.flag("offer-always");
        }
        let engine = GeminiEngine::new(spec(&fake));
        let mut s = Session::new();
        let approver = Scripted::new(answer.clone());
        let (out, events) = run(&engine, &mut s, "clean up", &approver).await;
        assert!(!out.is_error, "{out:?}");
        let asked = approver.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0, "shell");
        assert_eq!(asked[0].1["command"], "rm build.log");
        let decision = fake
            .calls()
            .into_iter()
            .find_map(|c| c.get("decision").cloned())
            .unwrap();
        assert_eq!(decision["optionId"], option);
        assert_eq!(last_reply(&s), reply);
        // No "allowed once" notice any more: the "always" is kept.
        let fell_back = out.notices.iter().any(|n| n.contains("no \"always\""));
        assert!(!fell_back, "{:?}", out.notices);
        if matches!(answer, Decision::Deny(_)) {
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, TurnEvent::ToolDenied { .. }))
            );
        }
    }
}

#[tokio::test]
async fn with_the_approval_switch_off_no_card_is_shown_and_the_call_runs() {
    let fake = Fake::new("approve");
    let mut sp = spec(&fake);
    sp.approval = false;
    let engine = GeminiEngine::new(sp);
    let mut s = Session::new();
    let approver = Scripted::new(Decision::Deny(String::new()));
    let (out, _) = run(&engine, &mut s, "clean up", &approver).await;
    assert!(!out.is_error);
    assert!(approver.asked.lock().unwrap().is_empty());
    assert_eq!(last_reply(&s), "Removed it.");
}

#[tokio::test]
async fn stop_cancels_the_turn_and_keeps_what_arrived() {
    let fake = Fake::new("hang");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let cancel = CancellationToken::new();
    let stopper = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(600)).await;
        stopper.cancel();
    });
    let ok = Scripted::new(Decision::Allow);
    let out = engine
        .run_turn(&mut s, "go", &cancel, &ok, &mut |_| {})
        .await
        .unwrap();
    assert!(out.interrupted);
    assert_eq!(out.stop_reason.as_deref(), Some("stopped"));
    assert_eq!(fake.requests("session/cancel").len(), 1);
    assert_eq!(last_reply(&s), "Working");
}

#[tokio::test]
async fn stop_with_the_card_up_answers_cancelled() {
    let fake = Fake::new("approve");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let cancel = CancellationToken::new();
    let stopper = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(600)).await;
        stopper.cancel();
    });
    let never = Scripted::never();
    let out = tokio::time::timeout(
        Duration::from_secs(20),
        engine.run_turn(&mut s, "clean up", &cancel, &never, &mut |_| {}),
    )
    .await
    .expect("the turn ended")
    .unwrap();
    assert!(out.interrupted);
    let decision = fake
        .calls()
        .into_iter()
        .find_map(|c| c.get("decision").cloned())
        .unwrap();
    assert_eq!(decision["outcome"], "cancelled");
}

#[tokio::test]
async fn a_rewind_reseeds_a_new_session_with_the_chat_so_far() {
    let fake = Fake::new("text");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let ok = Scripted::new(Decision::Allow);
    run(&engine, &mut s, "my name is Ada", &ok).await;
    let second = s.events().len();
    run(&engine, &mut s, "forget it", &ok).await;
    s.rewind(second).unwrap();
    let (out, _) = run(&engine, &mut s, "what is my name?", &ok).await;
    assert!(out.reseeded, "{out:?}");
    assert!(out.notices.iter().any(|n| n.contains("new one")));
    assert_eq!(fake.requests("session/new").len(), 2);
    let sent = prompt_text(fake.requests("session/prompt").last().unwrap());
    assert!(sent.contains("my name is Ada"), "{sent}");
    assert!(!sent.contains("forget it"), "{sent}");
    assert!(sent.trim_end().ends_with("what is my name?"));
    let mark = seed::mark(&s).unwrap();
    assert_eq!(mark.turn, 1);
    // The next turn continues the seeded session with his words alone.
    let (out2, _) = run(&engine, &mut s, "thanks", &ok).await;
    assert!(!out2.reseeded);
    assert_eq!(
        prompt_text(fake.requests("session/prompt").last().unwrap()),
        "thanks"
    );
}

#[tokio::test]
async fn a_restart_resumes_the_session_and_falls_back_to_load_then_to_a_seed() {
    let fake = Fake::new("text");
    let ok = Scripted::new(Decision::Allow);
    let mut s = Session::new();
    {
        let engine = GeminiEngine::new(spec(&fake));
        run(&engine, &mut s, "one", &ok).await;
    }
    // A new engine (an app restart): resume by id, no new session.
    let engine = GeminiEngine::new(spec(&fake));
    let (out, events) = run(&engine, &mut s, "two", &ok).await;
    assert!(!out.reseeded && !out.is_error, "{out:?}");
    assert_eq!(fake.requests("session/resume").len(), 1);
    assert_eq!(fake.requests("session/new").len(), 1);
    assert_eq!(fake.processes(), 2);
    assert!(!events.is_empty());

    // A CLI without resume: load, and its replay never reaches the chat.
    fake.flag("no-resume");
    let engine = GeminiEngine::new(spec(&fake));
    let (out, events) = run(&engine, &mut s, "three", &ok).await;
    assert!(!out.reseeded);
    assert_eq!(fake.requests("session/load").len(), 1);
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, "Hello there.");

    // The CLI lost the session: a new one, seeded, with a notice.
    std::fs::remove_file(fake.dir.join("sessions.txt")).unwrap();
    let engine = GeminiEngine::new(spec(&fake));
    let (out, _) = run(&engine, &mut s, "four", &ok).await;
    assert!(out.reseeded, "{out:?}");
    assert!(out.notices.iter().any(|n| n.contains("no longer has")));
    assert!(prompt_text(fake.requests("session/prompt").last().unwrap()).contains("three"));
}

#[tokio::test]
async fn the_model_and_thinking_level_are_set_on_the_session_and_a_refusal_is_a_notice() {
    let fake = Fake::new("text");
    let mut sp = spec(&fake);
    sp.model = Some("gemini-4-carbon".into());
    sp.effort = Some("low".into());
    let engine = GeminiEngine::new(sp.clone());
    let mut s = Session::new();
    let ok = Scripted::new(Decision::Allow);
    let (out, _) = run(&engine, &mut s, "hi", &ok).await;
    assert_eq!(out.model.as_deref(), Some("gemini-4-carbon"));
    let set = fake.requests("session/set_config_option");
    assert_eq!(set.len(), 2);
    assert_eq!(set[0]["params"]["configId"], "model");
    assert_eq!(set[1]["params"]["configId"], "thought_level");
    assert_eq!(set[1]["params"]["value"], "low");
    // Unchanged on the next turn: nothing is sent again.
    run(&engine, &mut s, "again", &ok).await;
    assert_eq!(fake.requests("session/set_config_option").len(), 2);
    // A model the CLI does not have: the turn runs on its own, with a notice.
    sp.model = Some("gemini-9".into());
    engine.set_spec(sp);
    let (out, _) = run(&engine, &mut s, "third", &ok).await;
    assert!(!out.is_error);
    assert!(out.notices.iter().any(|n| n.contains("kept its model")));
}

#[tokio::test]
async fn signed_out_quota_and_a_dying_server_each_say_why() {
    let ok = Scripted::new(Decision::Allow);

    let fake = Fake::new("signed-out");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, _) = run(&engine, &mut s, "hi", &ok).await;
    assert!(out.is_error);
    assert!(
        out.stop_reason
            .as_deref()
            .unwrap()
            .starts_with(nightloom_core::SIGNED_OUT_REASON)
    );

    let fake = Fake::new("quota");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, _) = run(&engine, &mut s, "hi", &ok).await;
    assert!(out.is_error && out.limit.is_some(), "{out:?}");

    let fake = Fake::new("exit");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, _) = run(&engine, &mut s, "hi", &ok).await;
    // Item 1318: killed mid-reply is cut off (the footer's note), not an error.
    assert!(!out.is_error, "{out:?}");
    let reason = out.stop_reason.unwrap();
    assert!(
        reason.starts_with("cut off: ") && reason.contains("exited mid-reply"),
        "{reason}"
    );
    assert_eq!(last_stop(&s).as_deref(), Some(reason.as_str()));
    assert_eq!(last_reply(&s), "Half a");
    // The next message starts a new server and resumes the session.
    fake.set("text");
    let (out, _) = run(&engine, &mut s, "again", &ok).await;
    assert!(!out.is_error && !out.reseeded, "{out:?}");
    assert_eq!(fake.processes(), 2);
}

#[tokio::test]
async fn not_installed_and_another_engines_chat_are_refused_in_words() {
    let fake = Fake::new("text");
    let mut sp = spec(&fake);
    sp.binary = "/nonexistent/agy-1125".into();
    let engine = GeminiEngine::new(sp);
    let mut s = Session::new();
    let (out, _) = run(&engine, &mut s, "hi", &Scripted::new(Decision::Allow)).await;
    assert!(out.is_error);
    // The turn's error line carries "error: " before the sentence.
    assert!(
        out.stop_reason
            .unwrap()
            .ends_with("Install the Antigravity CLI first")
    );

    let engine = GeminiEngine::new(spec(&fake));
    let mut c = Session::new();
    c.record_agent_session("codex", "T#u1");
    let cancel = CancellationToken::new();
    let err = engine
        .run_turn(
            &mut c,
            "hi",
            &cancel,
            &Scripted::new(Decision::Allow),
            &mut |_| {},
        )
        .await
        .unwrap_err();
    assert!(err.contains("new chat"));
}

#[tokio::test]
async fn an_aside_is_a_seeded_side_session_and_its_follow_up_continues_it() {
    let fake = Fake::new("text");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let ok = Scripted::new(Decision::Allow);
    let cancel = CancellationToken::new();
    let mut scratch = Session::new();
    let early = engine
        .ask_aside(&s, "a1", "why?", &mut scratch, &cancel, &ok, &mut |_| {})
        .await;
    assert!(early.is_err());
    run(&engine, &mut s, "the plan is X", &ok).await;
    let before = s.events().len();
    let out = engine
        .ask_aside(&s, "a1", "why X?", &mut scratch, &cancel, &ok, &mut |_| {})
        .await
        .unwrap();
    assert!(!out.is_error);
    assert_eq!(s.events().len(), before, "the chat's log is not written");
    assert_eq!(last_reply(&scratch), "Hello there.");
    let sent = prompt_text(fake.requests("session/prompt").last().unwrap());
    assert!(sent.contains("the plan is X") && sent.trim_end().ends_with("why X?"));
    engine
        .ask_aside(
            &s,
            "a1",
            "and then?",
            &mut scratch,
            &cancel,
            &ok,
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(fake.requests("session/new").len(), 2);
    assert_eq!(
        prompt_text(fake.requests("session/prompt").last().unwrap()),
        "and then?"
    );
    // The chat's own next turn is still its session, untouched.
    let (out, _) = run(&engine, &mut s, "go on", &ok).await;
    assert!(!out.reseeded);
    assert_eq!(seed::mark(&s).unwrap().turn, 2);
}

/// Item 1125 wave 2: a turn run in its own task, its events sent out, so a
/// test can steer it while it streams.
fn spawn_turn(
    engine: std::sync::Arc<GeminiEngine>,
    mut session: Session,
    text: &'static str,
) -> (
    tokio::task::JoinHandle<(super::GeminiOutcome, Session)>,
    tokio::sync::mpsc::UnboundedReceiver<TurnEvent>,
) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        let cancel = CancellationToken::new();
        let ok = Scripted::new(Decision::Allow);
        let out = engine
            .run_turn(&mut session, text, &cancel, &ok, &mut |e| {
                let _ = tx.send(e);
            })
            .await
            .unwrap();
        (out, session)
    });
    (task, rx)
}

async fn until_text(rx: &mut tokio::sync::mpsc::UnboundedReceiver<TurnEvent>) {
    let wait = async {
        while let Some(e) = rx.recv().await {
            if matches!(e, TurnEvent::TextDelta { .. }) {
                return;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .expect("the reply began");
}

#[tokio::test]
async fn send_now_goes_into_the_running_turn_and_is_logged_after_the_reply_so_far() {
    let fake = Fake::new("steer");
    let engine = std::sync::Arc::new(GeminiEngine::new(spec(&fake)));
    // Before any turn: refused in Codex's words, the window sends it normally.
    assert_eq!(
        engine
            .steer("m0", super::GeminiInput::text("early"))
            .await
            .unwrap_err(),
        super::steer::NOT_RUNNING
    );
    let (task, mut events) = spawn_turn(engine.clone(), Session::new(), "start");
    until_text(&mut events).await;
    assert!(engine.takes_steers());
    engine
        .steer("m1", super::GeminiInput::text("also this"))
        .await
        .unwrap();
    let (out, s) = task.await.unwrap();
    assert!(!out.is_error && !out.interrupted, "{out:?}");
    assert_eq!(out.stop_reason.as_deref(), Some("end_turn"));
    assert_eq!(out.steered, 1);
    // Two prompts on one session; the second is his Send-now.
    let prompts = fake.requests("session/prompt");
    assert_eq!(prompts.len(), 2);
    assert_eq!(
        prompts[0]["params"]["sessionId"],
        prompts[1]["params"]["sessionId"]
    );
    assert_eq!(prompt_text(&prompts[1]), "also this");
    let mut seen = Vec::new();
    while let Ok(e) = events.try_recv() {
        seen.push(e);
    }
    assert!(
        seen.iter()
            .any(|e| matches!(e, TurnEvent::MessageDelivered { id, .. } if id == "m1"))
    );
    // The log: his message, the reply so far, his Send-now, the rest.
    let texts: Vec<(Role, String)> = s
        .messages()
        .iter()
        .map(|m| {
            let t = m
                .content
                .iter()
                .filter_map(|b| match b {
                    ContentBlock::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<String>();
            (m.role, t)
        })
        .collect();
    let roles: Vec<Role> = texts.iter().map(|(r, _)| *r).collect();
    assert_eq!(
        roles,
        vec![Role::User, Role::Assistant, Role::User, Role::Assistant],
        "{texts:?}"
    );
    assert_eq!(texts[1].1, "Working");
    assert_eq!(texts[2].1, "also this");
    // The real CLI keeps streaming the first reply after it took the
    // Send-now (1125 live check), so that rest follows his message.
    assert_eq!(texts[3].1, " still goingHeard: also this");
    // The mark counts both prompts; a rewind to the Send-now re-seeds.
    let mark = seed::mark(&s).unwrap();
    assert_eq!(mark.turn, 2);
    assert!(!engine.takes_steers(), "the turn closed its inbox");
    assert_eq!(
        engine
            .steer("m2", super::GeminiInput::text("late"))
            .await
            .unwrap_err(),
        super::steer::NOT_RUNNING
    );
    let mut cut = s;
    let at = cut
        .events()
        .iter()
        .rposition(|e| matches!(e, nightloom_core::SessionEvent::UserMessage { .. }))
        .unwrap();
    cut.rewind(at).unwrap();
    assert_eq!(seed::plan(&cut), seed::Plan::Reseed);
}

#[tokio::test]
async fn a_send_now_the_cli_refuses_is_a_notice_and_the_turn_ends_as_its_own() {
    let fake = Fake::new("steer");
    fake.flag("refuse-steer");
    let engine = std::sync::Arc::new(GeminiEngine::new(spec(&fake)));
    let (task, mut events) = spawn_turn(engine.clone(), Session::new(), "start");
    until_text(&mut events).await;
    engine
        .steer("m1", super::GeminiInput::text("also this"))
        .await
        .unwrap();
    let (out, s) = task.await.unwrap();
    assert!(!out.is_error, "{out:?}");
    assert_eq!(out.stop_reason.as_deref(), Some("end_turn"));
    assert!(
        out.notices
            .iter()
            .any(|n| n.contains("did not take a message sent mid-reply")),
        "{:?}",
        out.notices
    );
    // His words are kept in the log either way.
    assert!(
        s.messages()
            .iter()
            .any(|m| m.role == Role::User && m.text().contains("also this"))
    );
}

fn picture() -> nightloom_core::ImageInput {
    nightloom_core::ImageInput {
        media_type: "image/png".into(),
        data: "aGVsbG8=".into(),
    }
}

#[tokio::test]
async fn an_image_is_an_image_block_when_taken_and_a_named_file_when_not() {
    let fake = Fake::new("text");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let input = super::GeminiInput::prepare(
        &fake.dir,
        "chat-1",
        "look".into(),
        vec![picture()],
        vec![nightloom_core::DocumentInput {
            media_type: "application/pdf".into(),
            name: "paper.pdf".into(),
            data: "aGVsbG8=".into(),
        }],
        &[],
    )
    .unwrap();
    let cancel = CancellationToken::new();
    let ok = Scripted::new(Decision::Allow);
    let out = engine
        .run_turn_with(&mut s, input.clone(), &cancel, &ok, &mut |_| {})
        .await
        .unwrap();
    assert!(!out.is_error, "{out:?}");
    let prompts = fake.requests("session/prompt");
    let sent = &prompts[0]["params"]["prompt"];
    assert_eq!(sent[1]["type"], "image");
    assert_eq!(sent[1]["mimeType"], "image/png");
    assert!(prompt_text(&fake.requests("session/prompt")[0]).contains("paper.pdf"));
    // The log has the chips and the named file.
    let messages = s.messages();
    let mine = messages.iter().find(|m| m.role == Role::User).unwrap();
    assert!(
        mine.content
            .iter()
            .any(|b| matches!(b, ContentBlock::Image { .. }))
    );

    // A server that takes no images: the saved image is named instead.
    let fake = Fake::new("text");
    fake.flag("no-image");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    engine
        .run_turn_with(&mut s, input, &cancel, &ok, &mut |_| {})
        .await
        .unwrap();
    let prompts = fake.requests("session/prompt");
    let sent = &prompts[0]["params"]["prompt"];
    assert_eq!(sent.as_array().unwrap().len(), 1);
    assert!(prompt_text(&fake.requests("session/prompt")[0]).contains("image-1.png"));
}

#[tokio::test]
async fn an_aside_takes_attachments_and_its_own_model() {
    let fake = Fake::new("text");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let ok = Scripted::new(Decision::Allow);
    run(&engine, &mut s, "hi", &ok).await;
    let mut scratch = Session::new();
    let cancel = CancellationToken::new();
    let ask = super::GeminiAsk {
        key: "a1".into(),
        input: super::GeminiInput {
            text: "what is this?".into(),
            images: vec![picture()],
            ..Default::default()
        },
        model: Some("gemini-4-carbon".into()),
        effort: None,
    };
    let before = s.events().len();
    let out = engine
        .ask_aside_with(&s, ask, &mut scratch, &cancel, &ok, &mut |_| {})
        .await
        .unwrap();
    assert!(!out.is_error, "{out:?}");
    assert_eq!(out.model.as_deref(), Some("gemini-4-carbon"));
    let prompts = fake.requests("session/prompt");
    let aside = prompts.last().unwrap();
    assert_eq!(aside["params"]["prompt"][1]["type"], "image");
    assert_eq!(s.events().len(), before, "the chat's log is untouched");
    assert!(
        fake.requests("session/set_config_option")
            .iter()
            .any(|c| c["params"]["value"] == "gemini-4-carbon")
    );
}

/// Answers the question card with a fixed map; keeps what it was shown.
struct Answers(Result<Value, String>, Mutex<Vec<(String, String, Value)>>);

#[async_trait::async_trait]
impl Approver for Answers {
    async fn approve(&self, _call: &PendingCall<'_>) -> Decision {
        Decision::Allow
    }
    async fn ask_user(&self, call: &PendingCall<'_>) -> Result<Value, String> {
        self.1.lock().unwrap().push((
            call.id.to_string(),
            call.name.to_string(),
            call.input.clone(),
        ));
        self.0.clone()
    }
}

/// Item 1176: Antigravity's `ask_question` is Claude Code's card; his
/// answer goes as the next prompt in the same turn, which goes on with it.
#[tokio::test]
async fn a_gemini_question_shows_the_card_and_the_turn_goes_on_with_his_answer() {
    let fake = Fake::new("ask");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let approver = Answers(
        Ok(serde_json::json!({"Which color do you prefer?": "Blue"})),
        Mutex::new(Vec::new()),
    );
    let (out, events) = run(&engine, &mut s, "ask me", &approver).await;
    assert!(!out.is_error);
    assert_eq!(out.stop_reason.as_deref(), Some("end_turn"));
    let shown = approver.1.lock().unwrap().clone();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].0, "call_q1");
    assert_eq!(shown[0].1, "AskUserQuestion");
    assert_eq!(
        shown[0].2["questions"][0]["question"],
        "Which color do you prefer?"
    );
    assert_eq!(shown[0].2["questions"][0]["options"][1]["label"], "Blue");
    // One row, the card's tool, answered in Claude's words — Antigravity's
    // own completion after it adds no second result.
    let calls: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, TurnEvent::ToolCall { .. }))
        .collect();
    assert_eq!(calls.len(), 1);
    assert!(matches!(calls[0],
        TurnEvent::ToolCall { id, name, .. } if id == "call_q1" && name == "AskUserQuestion"));
    let results: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::ToolResult {
                content, is_error, ..
            } => Some((content.clone(), *is_error)),
            _ => None,
        })
        .collect();
    assert_eq!(results.len(), 1, "{results:?}");
    assert!(
        results[0]
            .0
            .contains("\"Which color do you prefer?\"=\"Blue\"")
    );
    assert!(!results[0].1);
    assert!(
        fake.calls().iter().any(|c| c["answer"] == "Blue"),
        "his answer reached the CLI"
    );
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(text.ends_with("You chose Blue."), "{text}");
}

fn text_of(events: &[TurnEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// Item 1178: the question shows only as the card — Antigravity's copy of
/// it as text is not shown beside it.
#[tokio::test]
async fn a_gemini_question_shows_only_as_the_card() {
    let fake = Fake::new("ask");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let approver = Answers(
        Ok(serde_json::json!({"Which color do you prefer?": "Blue"})),
        Mutex::new(Vec::new()),
    );
    let (_, events) = run(&engine, &mut s, "ask me", &approver).await;
    let text = text_of(&events);
    assert!(!text.contains("Which color do you prefer?"), "{text}");
    assert!(!text.contains("[2] Blue"), "{text}");
    assert_eq!(text, "You chose Blue.");
}

/// Item 1178: no card could be shown — the question's text stays, so
/// nothing is lost.
#[tokio::test]
async fn a_gemini_question_no_card_could_show_keeps_its_text() {
    for why in [
        crate::approval::CARD_NOT_SHOWN,
        crate::approval::NO_ONE_TO_ASK,
    ] {
        let fake = Fake::new("ask");
        let engine = GeminiEngine::new(spec(&fake));
        let mut s = Session::new();
        let approver = Answers(Err(why.to_string()), Mutex::new(Vec::new()));
        let (_, events) = run(&engine, &mut s, "ask me", &approver).await;
        let text = text_of(&events);
        assert!(
            text.starts_with("Which color do you prefer?\n- [1] Red\n- [2] Blue"),
            "{why}: {text}"
        );
        // Before the row's result, where it was said.
        let shown = events
            .iter()
            .position(
                |e| matches!(e, TurnEvent::TextDelta { text } if text.contains("Which color")),
            )
            .unwrap();
        let result = events
            .iter()
            .position(|e| matches!(e, TurnEvent::ToolResult { .. }))
            .unwrap();
        assert!(shown < result);
    }
}

/// Item 1178: a message he sends while the question waits answers it, as
/// on Claude: the next prompt carries his words in Claude's refusal
/// wording, the row says so, and the message is reported delivered after
/// the row's result.
#[tokio::test]
async fn a_message_sent_while_the_gemini_question_waits_answers_it() {
    let fake = Fake::new("ask");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let approver = Answers(
        Ok(crate::question::reply_answers(
            Some("row-9"),
            "green, actually",
        )),
        Mutex::new(Vec::new()),
    );
    let (out, events) = run(&engine, &mut s, "ask me", &approver).await;
    assert!(!out.is_error);
    let words = crate::agent::ask::reply_reason("green, actually");
    assert!(
        fake.calls().iter().any(|c| c["answer"] == words.as_str()),
        "his words reached the CLI as the answer"
    );
    let result = events
        .iter()
        .position(|e| {
            matches!(e,
            TurnEvent::ToolResult { content, is_error: true, .. } if *content == words)
        })
        .expect("the row says he replied");
    let delivered = events
        .iter()
        .position(|e| {
            matches!(e,
            TurnEvent::MessageDelivered { id, text, .. }
                if id == "row-9" && text == "green, actually")
        })
        .expect("his message is reported delivered");
    assert!(result < delivered);
    // The question's copy as text went with the card here too.
    assert!(!text_of(&events).contains("[1] Red"));
}

/// Item 1176: Stop with the question up ends the turn; nothing is sent.
#[tokio::test]
async fn stop_with_the_question_up_sends_nothing() {
    let fake = Fake::new("ask");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    struct Never;
    #[async_trait::async_trait]
    impl Approver for Never {
        async fn approve(&self, _call: &PendingCall<'_>) -> Decision {
            Decision::Allow
        }
        async fn ask_user(&self, _call: &PendingCall<'_>) -> Result<Value, String> {
            std::future::pending().await
        }
    }
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(800)).await;
        stop.cancel();
    });
    let out = tokio::time::timeout(
        Duration::from_secs(30),
        engine.run_turn(&mut s, "ask me", &cancel, &Never, &mut |_| {}),
    )
    .await
    .expect("the turn ended")
    .unwrap();
    assert!(!out.is_error);
    assert!(!fake.calls().iter().any(|c| c.get("answer").is_some()));
}

/// Item 1199: a follow-up in an aside seeded before a Rewind (Edit and
/// Remove cut the log the same way) seeds a new session from the chat as
/// it stands: the dropped exchange never reaches Antigravity. While the
/// chat is unchanged the follow-up continues the aside's session with its
/// words alone; a turn in the chat since re-seeds too, as a Claude Code
/// aside reads the chat as it stands.
#[tokio::test]
async fn an_asides_follow_up_after_a_rewind_reseeds_from_the_chat_as_it_stands() {
    let fake = Fake::new("text");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let ok = Scripted::new(Decision::Allow);
    run(&engine, &mut s, "my name is Ada", &ok).await;
    let second = s.events().len();
    run(&engine, &mut s, "forget it", &ok).await;
    let cancel = CancellationToken::new();
    let ask = |s: &Session, text: &str| {
        let mut scratch = Session::new();
        // The window's copy of the chat (`ask_gemini`).
        let mut copy = Session::new();
        for e in s.events() {
            copy.record(e.clone());
        }
        let (engine, ok, cancel) = (&engine, &ok, &cancel);
        let text = text.to_string();
        async move {
            let out = engine
                .ask_aside(&copy, "a1", &text, &mut scratch, cancel, ok, &mut |_| {})
                .await
                .unwrap();
            assert!(!out.is_error, "{out:?}");
        }
    };
    let sessions = || fake.requests("session/new").len();
    let last = || prompt_text(fake.requests("session/prompt").last().unwrap());

    ask(&s, "what did I say?").await;
    let seeded = sessions();
    assert!(last().contains("forget it"), "{}", last());
    // Unchanged chat: the same session, his words alone.
    ask(&s, "and then?").await;
    assert_eq!(sessions(), seeded);
    assert_eq!(last(), "and then?");

    // Rewind "forget it": a new seed without it.
    s.rewind(second).unwrap();
    ask(&s, "and now?").await;
    assert_eq!(sessions(), seeded + 1);
    let sent = last();
    assert!(sent.contains("my name is Ada"), "{sent}");
    assert!(!sent.contains("forget it"), "{sent}");
    assert!(sent.trim_end().ends_with("and now?"), "{sent}");
    // Its next follow-up, the chat unchanged, continues the new session.
    ask(&s, "go on").await;
    assert_eq!(sessions(), seeded + 1);
    assert_eq!(last(), "go on");

    // A turn in the chat since: re-seeded with it.
    run(&engine, &mut s, "my name is Grace", &ok).await;
    let before = sessions();
    ask(&s, "who am I?").await;
    assert_eq!(sessions(), before + 1);
    assert!(last().contains("my name is Grace"), "{}", last());
    assert!(!last().contains("forget it"), "{}", last());
}

/// Item 1251: a poll-mode `ask_engine` is one Agent row across its start
/// and polls; the polls draw no rows and never ask him; the helper's own
/// steps (its stream in the chat's `forks/`) come under the row before the
/// report closes it.
#[tokio::test]
async fn a_polled_helper_is_one_agent_row_closed_by_its_report() {
    let fake = Fake::new("ask-poll");
    let ask_dir = fake.dir.join("ask");
    let forks = ask_dir.join(crate::agent::cross::CROSS_DIR);
    std::fs::create_dir_all(&forks).unwrap();
    std::fs::write(
        forks.join(format!(
            "20261211T000000.000-1-0-claude-{}.jsonl",
            crate::agent::cross::task_key("Read a.txt and report.")
        )),
        "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"Read\",\"input\":{}}]}}\n",
    )
    .unwrap();
    let mut sp = spec(&fake);
    sp.ask_engine = Some(crate::agent::ask_engine::Attach {
        command: "/nonexistent/nightloom".into(),
        serve: crate::agent::ask_engine::AskEngineServe {
            dir: ask_dir,
            cwd: fake.dir.clone(),
            wall_s: None,
            poll: false,
        },
        scrub: Default::default(),
        terminals: None,
        readers: None,
        browser: None,
    });
    let engine = GeminiEngine::new(sp);
    let mut s = Session::new();
    let asker = Scripted::new(Decision::Deny("no".into()));
    let (out, events) = run(&engine, &mut s, "ask a helper", &asker).await;
    assert!(!out.is_error, "{out:?}");
    let calls: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::ToolCall { id, name, .. } => Some(format!("{id} {name}")),
            _ => None,
        })
        .collect();
    assert_eq!(calls, ["a1 Agent"]);
    let results: Vec<(String, String)> = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::ToolResult {
                tool_use_id,
                content,
                ..
            } => Some((tool_use_id.clone(), content.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        results,
        [("a1".to_string(), "The code word is heliotrope.".to_string())]
    );
    let inner = events
        .iter()
        .position(|e| matches!(e, TurnEvent::Subagent { parent_tool_use_id, event }
            if parent_tool_use_id == "a1" && matches!(&**event, TurnEvent::ToolCall { name, .. } if name == "Read")))
        .expect("the helper's step under its row");
    let closed = events
        .iter()
        .position(|e| matches!(e, TurnEvent::ToolResult { .. }))
        .unwrap();
    assert!(inner < closed);
    // The poll was allowed without a card, though this chat asks.
    assert!(asker.asked.lock().unwrap().is_empty());
    let decided = std::fs::read_to_string(fake.dir.join("calls.jsonl")).unwrap();
    assert!(decided.contains(r#""optionId": "allow""#), "{decided}");
    assert_eq!(last_reply(&s), "Done.");
}

/// Item 1251: a reply that ends with its helper still running closes the
/// row saying where the helper is.
#[tokio::test]
async fn a_reply_ending_before_the_report_says_the_helper_runs_on() {
    let fake = Fake::new("ask-poll-unfinished");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, events) = run(&engine, &mut s, "ask", &Scripted::new(Decision::Allow)).await;
    assert!(!out.is_error, "{out:?}");
    let closed = events.iter().find_map(|e| match e {
        TurnEvent::ToolResult {
            tool_use_id,
            content,
            ..
        } if tool_use_id == "a1" => Some(content.clone()),
        _ => None,
    });
    let closed = closed.expect("the row closes");
    assert!(
        closed.contains("in the background as ticket h1"),
        "{closed}"
    );
}

/// Item 1251 review: a poll that fails (the helper's end: its ticket is
/// gone) closes the waiting row as an error with the poll's words, not
/// "runs on in the background".
#[tokio::test]
async fn a_failed_poll_closes_the_row_as_an_error() {
    let fake = Fake::new("ask-poll-failed");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (_out, events) = run(&engine, &mut s, "ask", &Scripted::new(Decision::Allow)).await;
    let closed: Vec<(String, bool)> = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
                ..
            } if tool_use_id == "a1" => Some((content.clone(), *is_error)),
            _ => None,
        })
        .collect();
    assert_eq!(
        closed,
        [("the helper's runner failed: boom".to_string(), true)]
    );
}

/// Item 1251 review: the helper's live rows are scrubbed of the secrets he
/// typed in this chat.
#[tokio::test]
async fn a_helpers_live_rows_are_scrubbed_of_typed_secrets() {
    let fake = Fake::new("ask-poll");
    let ask_dir = fake.dir.join("ask");
    let forks = ask_dir.join(crate::agent::cross::CROSS_DIR);
    std::fs::create_dir_all(&forks).unwrap();
    std::fs::write(
        forks.join(format!(
            "20261211T000000.000-1-0-claude-{}.jsonl",
            crate::agent::cross::task_key("Read a.txt and report.")
        )),
        "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"Bash\",\"input\":{\"command\":\"echo fake-secret-value-1251\"}}]}}\n{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"t1\",\"content\":\"fake-secret-value-1251\"}]}}\n",
    )
    .unwrap();
    let store = crate::secret::Store::at(fake.dir.join("secrets"));
    store.put("c", "TOKEN", "fake-secret-value-1251").unwrap();
    let scrub = crate::secret::Scrub::default();
    scrub.add(store.get("c", "TOKEN").unwrap());
    let mut sp = spec(&fake);
    sp.ask_engine = Some(crate::agent::ask_engine::Attach {
        command: "/nonexistent/nightloom".into(),
        serve: crate::agent::ask_engine::AskEngineServe {
            dir: ask_dir,
            cwd: fake.dir.clone(),
            wall_s: None,
            poll: false,
        },
        scrub,
        terminals: None,
        readers: None,
        browser: None,
    });
    let engine = GeminiEngine::new(sp);
    let mut s = Session::new();
    let (_out, events) = run(&engine, &mut s, "ask", &Scripted::new(Decision::Allow)).await;
    let shown: String = events
        .iter()
        .filter(|e| matches!(e, TurnEvent::Subagent { .. }))
        .map(|e| format!("{e:?}\n"))
        .collect();
    assert!(!shown.is_empty(), "the helper's steps show");
    assert!(!shown.contains("fake-secret"), "{shown}");
    assert!(shown.contains("[secret TOKEN]"), "{shown}");
}

/// Item 1318: a reply ACP's token cap or a dropped connection ended
/// part-way is cut off, as Claude Code's is (backlog 332): the words stay,
/// the log says `cut off: <why>` (the footer's note and the aside's
/// `cut_off`), and it is not an error. A cap before any word leaves the
/// stand-in saying why; a refusal after part of a reply stays an error.
#[tokio::test]
async fn a_capped_or_dropped_reply_says_cut_off() {
    let ok = Scripted::new(Decision::Allow);

    let fake = Fake::new("max_tokens");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, _) = run(&engine, &mut s, "hi", &ok).await;
    assert!(!out.is_error && !out.interrupted, "{out:?}");
    let reason = out.stop_reason.clone().unwrap();
    assert!(
        reason.starts_with("cut off: ") && reason.contains("max_tokens"),
        "{reason}"
    );
    assert_eq!(last_stop(&s).as_deref(), Some(reason.as_str()));
    assert_eq!(last_reply(&s), "Half a");
    assert!(
        out.notices.iter().any(|n| n.starts_with("cut off — ")),
        "{out:?}"
    );

    let fake = Fake::new("max_tokens_empty");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, _) = run(&engine, &mut s, "hi", &ok).await;
    assert!(!out.is_error, "{out:?}");
    assert!(out.stop_reason.unwrap().starts_with("cut off: "));
    // The stand-in under his message says why (item 896's, as Claude Code's).
    let stand_in = s.events().iter().rev().find_map(|e| match e {
        nightloom_core::SessionEvent::AssistantMessage { blocks, .. } => match blocks.first() {
            Some(ContentBlock::Text { text }) => Some(text.clone()),
            _ => None,
        },
        _ => None,
    });
    assert!(
        stand_in.as_deref().is_some_and(
            |t| t.starts_with(nightloom_core::NO_REPLY_PREFIX) && t.contains("max_tokens")
        ),
        "{stand_in:?}"
    );

    let fake = Fake::new("netdrop");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, _) = run(&engine, &mut s, "hi", &ok).await;
    assert!(!out.is_error, "{out:?}");
    assert_eq!(
        out.stop_reason.as_deref(),
        Some("cut off: Antigravity: TypeError: fetch failed")
    );
    assert_eq!(last_reply(&s), "Half a");

    let fake = Fake::new("badreq");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, _) = run(&engine, &mut s, "hi", &ok).await;
    assert!(out.is_error, "{out:?}");
    assert!(
        out.stop_reason
            .unwrap()
            .starts_with("error: Antigravity: Invalid argument")
    );
    assert_eq!(last_reply(&s), "Half a");
}

/// Item 1320: Antigravity gone while a command runs — the call gets its
/// supplied result, and the reply still ends "cut off", not `tool_use`.
#[tokio::test]
async fn a_reply_cut_during_a_command_still_says_cut_off() {
    let ok = Scripted::new(Decision::Allow);
    let fake = Fake::new("exit_in_tool");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let (out, _) = run(&engine, &mut s, "hi", &ok).await;
    assert!(!out.is_error && !out.interrupted, "{out:?}");
    let reason = out.stop_reason.clone().unwrap();
    assert!(reason.starts_with("cut off: "), "{reason}");
    assert_eq!(last_stop(&s).as_deref(), Some(reason.as_str()));
    assert!(s.events().iter().any(|e| matches!(
        e,
        nightloom_core::SessionEvent::ToolResult { is_error: true, .. }
    )));
}

/// Item 1323b: a Gemini chat's Playwright call shows Playwright's own card
/// even in Auto (agy asks for every MCP call), as a Claude chat's does in
/// every position; *Allow once* lets the reply's next call run unasked,
/// and agy is never told "always".
#[tokio::test]
async fn a_browser_call_is_carded_in_auto_too_and_once_covers_the_reply() {
    let fake = Fake::new("browser");
    let ask_dir = fake.dir.join("ask-c1");
    let mut sp = spec(&fake);
    sp.approval = false;
    sp.ask_engine = Some(crate::agent::ask_engine::Attach {
        command: "/nonexistent/nightloom".into(),
        serve: crate::agent::ask_engine::AskEngineServe {
            dir: ask_dir.clone(),
            cwd: fake.dir.clone(),
            wall_s: None,
            poll: false,
        },
        scrub: Default::default(),
        terminals: None,
        readers: None,
        browser: Some(crate::agent::engine_browser::EngineBrowser {
            install: crate::agent::own_browser::Install {
                node: "/opt/node".into(),
                cli: "/x/cli.js".into(),
            },
            ask_dir: ask_dir.clone(),
            endpoint: None,
            output_dir: "/o".into(),
            side: false,
        }),
    });
    let servers = sp.ask_engine.as_ref().unwrap().acp_servers();
    assert_eq!(servers[1]["name"], "playwright");
    assert_eq!(servers[1]["args"][2], "card");
    let engine = GeminiEngine::new(sp);
    let mut s = Session::new();
    let asker = Scripted::new(Decision::Allow);
    let (out, _) = run(&engine, &mut s, "browse", &asker).await;
    assert!(!out.is_error, "{out:?}");
    let asked = asker.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, "mcp__playwright__browser_navigate");
    assert_eq!(asked[0].1["url"], "https://example.com");
    let answers = fake
        .calls()
        .into_iter()
        .find_map(|c| c.get("browser_answers").cloned())
        .expect("the fake logged its answers");
    for a in answers.as_array().unwrap() {
        assert_eq!(a["optionId"], "once", "{a}");
    }
}

/// Item 1329: agy's MCP calls (kind `execute`, "MCP Tool …") draw as
/// Claude's rows for those tools, live and in the saved transcript —
/// never as shell rows; the card asking for one names it the same.
#[tokio::test]
async fn mcp_calls_are_claudes_rows_live_on_the_card_and_after_reload() {
    let fake = Fake::new("browser");
    let engine = GeminiEngine::new(spec(&fake));
    let mut s = Session::new();
    let asker = Scripted::new(Decision::Allow);
    let (out, events) = run(&engine, &mut s, "browse", &asker).await;
    assert!(!out.is_error, "{out:?}");
    let rows: Vec<(String, Value)> = events
        .iter()
        .filter_map(|e| match e {
            TurnEvent::ToolCall { name, input, .. } => Some((name.clone(), input.clone())),
            _ => None,
        })
        .collect();
    let names: Vec<&str> = rows.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "mcp__playwright__browser_navigate",
            "mcp__playwright__browser_snapshot"
        ]
    );
    assert_eq!(rows[0].1, serde_json::json!({"url": "https://example.com"}));
    let asked = asker.asked.lock().unwrap().clone();
    assert_eq!(asked[0].0, "mcp__playwright__browser_navigate");
    assert_eq!(asked[0].1["url"], "https://example.com");
    let saved: Vec<String> = s
        .messages()
        .iter()
        .flat_map(|m| m.content.iter())
        .filter_map(|b| match b {
            ContentBlock::ToolUse { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(saved, names);
}
