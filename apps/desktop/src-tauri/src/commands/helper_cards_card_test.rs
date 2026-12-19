//! Item 1216d's card test (2026-12-18): a write-mode helper's request on
//! each engine driven through the gate to the chat's card and back — his
//! Allow lets it run, Always is this one call, Deny and no answer run
//! nothing. The helper side is the real code each engine's helper runs (the
//! Claude-shaped helper's `PreToolUse` hook, the ChatGPT and Gemini
//! drivers); the window side is the real card ([`settle`] on the
//! `CodexApprover` card) with his click resolved as `approve_call` resolves
//! a Codex-shaped card. The engines themselves are stand-ins: the CLI's
//! part after the hook, and the service's fake `codex app-server` and fake
//! `agy acp` (live engine runs: the report).

use super::*;
use nightloom_service::agent::{cross_drive_agy, cross_drive_codex};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

/// His click on the card, or none (he never answers).
#[derive(Clone, Copy, Debug)]
enum Click {
    Allow,
    Always,
    Deny,
    Nothing,
}

/// A card as drawn, and how it ended.
struct Seen {
    name: String,
    input: Value,
    settled: Settled,
}

type Drawn = Mutex<Vec<(String, String, Value)>>;

/// The window's half: the chat's helper folder watched as [`watch`] does,
/// each call on the real card, `click` answered until `want` cards ended.
async fn window(chat: PathBuf, click: Click, want: usize) -> Vec<Seen> {
    let pending: Mutex<HashMap<String, tokio::sync::oneshot::Sender<Decision>>> =
        Mutex::new(HashMap::new());
    let calls = Mutex::new(HashSet::new());
    let answers = Mutex::new(HashMap::new());
    let drawn: Drawn = Mutex::new(Vec::new());
    let cancel = CancellationToken::new();
    let approver = super::super::codex::CodexApprover {
        pending: &pending,
        calls: &calls,
        answers: &answers,
        chat: "c1",
        cancel: &cancel,
        show: |r: ApprovalRequest<'_>| {
            drawn
                .lock()
                .unwrap()
                .push((r.id.to_string(), r.name.to_string(), r.input.clone()));
            true
        },
    };
    let clicker = async {
        loop {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let up: Vec<String> = drawn.lock().unwrap().iter().map(|d| d.0.clone()).collect();
            for id in up {
                let d = match click {
                    Click::Allow => Decision::Allow,
                    Click::Always => Decision::AllowAlways,
                    Click::Deny => Decision::Deny("the user declined this call".into()),
                    Click::Nothing => continue,
                };
                // `approve_call`: a card whose id is a Codex-shaped call
                // sets no standing rule on "always"; then `gate.resolve`.
                if calls.lock().unwrap().contains(&id)
                    && let Some(tx) = pending.lock().unwrap().remove(&id)
                {
                    let _ = tx.send(d);
                }
            }
        }
    };
    let cards = async {
        let mut out = Vec::new();
        let mut shown = HashSet::new();
        for _ in 0..1500 {
            for p in cross_gate::pending_in(&chat, Scope::CHAT) {
                if shown.insert(p.card_id()) {
                    let settled = settle(&approver, &p, &cancel, Duration::from_millis(20)).await;
                    let (_, name, input) = drawn.lock().unwrap().last().cloned().unwrap();
                    out.push(Seen {
                        name,
                        input,
                        settled,
                    });
                }
            }
            if out.len() >= want {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        out
    };
    let out = tokio::select! {
        o = cards => o,
        _ = clicker => unreachable!(),
    };
    assert_eq!(out.len(), want, "every call reached the card");
    assert!(pending.lock().unwrap().is_empty(), "no card left waiting");
    assert!(calls.lock().unwrap().is_empty(), "no card left drawn");
    out
}

fn chat_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "nightloom-1216d-card-{tag}-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(d.join("forks")).unwrap();
    d
}

/// A stand-in engine CLI: the service's fake app-server or ACP server.
fn fake(script: &str, name: &str, env: &str, scenario: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nightloom-1216d-fake-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = format!(
        "{}/../../../crates/nightloom-service/src/{script}",
        env!("CARGO_MANIFEST_DIR")
    );
    let bin = dir.join(name);
    std::fs::write(
        &bin,
        format!(
            "#!/bin/sh\n{env}='{}' exec python3 '{script}' \"$@\"\n",
            dir.display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("scenario"), scenario).unwrap();
    bin
}

/// The answers the stand-in engine was sent.
fn told(bin: &Path) -> Vec<Value> {
    std::fs::read_to_string(bin.parent().unwrap().join("calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|c| c.get("decision").cloned())
        .collect()
}

const LONG: Duration = Duration::from_secs(30);
const SHORT: Duration = Duration::from_millis(600);

/// The Claude-shaped helper's hook (Claude's own, OpenRouter's) on the
/// CLI's `PreToolUse` input (the shape measured 2026-12-14); the CLI's part
/// — the Write runs only on the hook's allow — stood in for.
fn claude_helper(chat: &Path, wait: Duration) -> (bool, Option<String>) {
    let gate = cross_gate::gate_for(&chat.join("forks/r-claude.jsonl"));
    let target = chat.join("a.txt");
    let stdin = json!({
        "session_id": "s1", "hook_event_name": "PreToolUse", "permission_mode": "default",
        "tool_name": "Write", "tool_use_id": "toolu_01",
        "tool_input": {"file_path": target, "content": "hi"},
    })
    .to_string();
    let args: Vec<String> = ["--permission-hook", "g", cross_gate::HOOK_ARG, "openrouter"]
        .map(String::from)
        .to_vec();
    let reply = cross_gate::decide_hook_within(&gate, &args, &stdin, wait);
    let out = reply.hook_specific_output.expect("a decision");
    let allowed = out.permission_decision == "allow";
    if allowed {
        std::fs::write(&target, "hi").unwrap();
    }
    (allowed, out.permission_decision_reason)
}

async fn claude_case(click: Click, wait: Duration) -> (Seen, bool, Option<String>, bool) {
    let chat = chat_dir("claude");
    let c = chat.clone();
    let helper = std::thread::spawn(move || claude_helper(&c, wait));
    let seen = window(chat.clone(), click, 1).await.remove(0);
    let (allowed, why) = helper.join().unwrap();
    let wrote = chat.join("a.txt").exists();
    let _ = std::fs::remove_dir_all(&chat);
    (seen, allowed, why, wrote)
}

#[tokio::test]
async fn a_claude_helpers_write_goes_through_his_card() {
    let (seen, allowed, _, wrote) = claude_case(Click::Allow, LONG).await;
    assert_eq!(
        (seen.name.as_str(), &seen.settled),
        ("Write", &Settled::Answered(true))
    );
    assert_eq!(seen.input["helper"], "openrouter");
    assert!(seen.input["file_path"].as_str().unwrap().ends_with("a.txt"));
    assert!(allowed && wrote, "allowed: the write happens");

    let (seen, allowed, _, wrote) = claude_case(Click::Always, LONG).await;
    assert_eq!(seen.settled, Settled::Answered(true));
    assert!(allowed && wrote, "always: this one call");

    let (seen, allowed, why, wrote) = claude_case(Click::Deny, LONG).await;
    assert_eq!(seen.settled, Settled::Answered(false));
    assert!(!allowed && !wrote, "denied: no write");
    assert_eq!(why.as_deref(), Some(cross_gate::DECLINED));

    let (seen, allowed, why, wrote) = claude_case(Click::Nothing, SHORT).await;
    assert_eq!(seen.settled, Settled::Withdrawn, "the card comes down");
    assert!(!allowed && !wrote, "no answer: no write");
    assert_eq!(why.as_deref(), Some(cross_gate::UNANSWERED));
}

async fn codex_case(
    scenario: &str,
    click: Click,
    wait: Duration,
) -> (Seen, Vec<Value>, Vec<Value>) {
    let chat = chat_dir("codex");
    let bin = fake(
        "codex/fake_app_server.py",
        "codex",
        "FAKE_CODEX_DIR",
        scenario,
    );
    let gate = cross_gate::gate_for(&chat.join("forks/r-chatgpt.jsonl"));
    let a = cross_drive_codex::DriveArgs {
        binary: bin.clone(),
        cwd: chat.clone(),
        prompt: "make a.txt".into(),
        model: None,
    };
    let helper = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut lines = Vec::new();
        rt.block_on(cross_drive_codex::drive_within(
            &a,
            &gate,
            std::sync::Arc::new(|| true),
            &mut |v| lines.push(v),
            wait,
        ));
        lines
    });
    let seen = window(chat.clone(), click, 1).await.remove(0);
    let lines = helper.join().unwrap();
    let _ = std::fs::remove_dir_all(&chat);
    (seen, lines, told(&bin))
}

fn item_status(lines: &[Value], kind: &str) -> String {
    lines
        .iter()
        .find(|l| l["type"] == "item.completed" && l["item"]["type"] == kind)
        .and_then(|l| l["item"]["status"].as_str())
        .unwrap_or("none")
        .to_string()
}

#[tokio::test]
async fn a_chatgpt_helpers_command_and_patch_go_through_his_card() {
    for (scenario, name, kind) in [
        ("approval", "Bash", "command_execution"),
        ("patch", "Edit", "file_change"),
    ] {
        let (seen, lines, d) = codex_case(scenario, Click::Allow, LONG).await;
        assert_eq!(
            (seen.name.as_str(), &seen.settled),
            (name, &Settled::Answered(true))
        );
        assert_eq!(seen.input["helper"], "chatgpt");
        assert_eq!(d, vec![json!("accept")], "{scenario}: allowed, it runs");
        assert_eq!(item_status(&lines, kind), "completed");

        let (seen, lines, d) = codex_case(scenario, Click::Deny, LONG).await;
        assert_eq!(seen.settled, Settled::Answered(false));
        assert_eq!(d, vec![json!("decline")], "{scenario}: denied, not run");
        assert_eq!(item_status(&lines, kind), "failed");

        let (seen, lines, d) = codex_case(scenario, Click::Nothing, SHORT).await;
        assert_eq!(seen.settled, Settled::Withdrawn);
        assert_eq!(d, vec![json!("decline")], "{scenario}: unanswered, not run");
        assert_eq!(item_status(&lines, kind), "failed");
    }
    let (seen, _, d) = codex_case("approval", Click::Always, LONG).await;
    assert_eq!(seen.settled, Settled::Answered(true));
    assert_eq!(
        d,
        vec![json!("accept")],
        "always is once, never acceptForSession"
    );
}

async fn agy_case(click: Click, wait: Duration) -> (Seen, String, Vec<Value>) {
    let chat = chat_dir("agy");
    let bin = fake(
        "gemini/fake_acp_server.py",
        "agy",
        "FAKE_GEMINI_DIR",
        "approve",
    );
    let gate = cross_gate::gate_for(&chat.join("forks/r-gemini.jsonl"));
    let a = cross_drive_agy::DriveArgs {
        prompt: "remove build.log".into(),
        cwd: chat.clone(),
        agy: bin.clone(),
        effort: "low".into(),
    };
    let helper = std::thread::spawn(move || {
        let mut buf = Vec::new();
        cross_drive_agy::drive(
            &a,
            Some(&gate),
            &mut buf,
            &|| true,
            Duration::from_millis(20),
            wait,
        )
        .unwrap();
        String::from_utf8(buf).unwrap()
    });
    let seen = window(chat.clone(), click, 1).await.remove(0);
    let stream = helper.join().unwrap();
    let _ = std::fs::remove_dir_all(&chat);
    (seen, stream, told(&bin))
}

#[tokio::test]
async fn a_gemini_helpers_command_goes_through_his_card() {
    let allow = json!({"outcome": "selected", "optionId": "allow"});
    let reject = json!({"outcome": "selected", "optionId": "deny"});
    let (seen, stream, d) = agy_case(Click::Allow, LONG).await;
    assert_eq!(
        (seen.name.as_str(), &seen.settled),
        ("Bash", &Settled::Answered(true))
    );
    assert_eq!(seen.input["command"], "rm build.log");
    assert_eq!(seen.input["helper"], "gemini");
    assert_eq!(d, vec![allow.clone()]);
    assert!(stream.contains("Removed it."), "allowed: it ran");

    let (seen, stream, d) = agy_case(Click::Deny, LONG).await;
    assert_eq!(seen.settled, Settled::Answered(false));
    assert_eq!(d, vec![reject.clone()]);
    assert!(!stream.contains("Removed it."), "denied: not run");

    let (seen, stream, d) = agy_case(Click::Nothing, SHORT).await;
    assert_eq!(seen.settled, Settled::Withdrawn);
    assert_eq!(d, vec![reject]);
    assert!(!stream.contains("Removed it."), "unanswered: not run");

    let (seen, _, d) = agy_case(Click::Always, LONG).await;
    assert_eq!(seen.settled, Settled::Answered(true));
    assert_eq!(d, vec![allow], "always is once, never allow_always");
}

/// Item 1216d review: only his own words are called his.
#[test]
fn a_refusal_names_his_words_only_when_they_are_his() {
    use nightloom_service::agent::ask::LATER_REASON;
    use nightloom_service::approval::CARD_NOT_SHOWN;
    assert_eq!(
        refusal("the user declined this call", false),
        cross_gate::DECLINED
    );
    assert_eq!(refusal("", false), cross_gate::DECLINED);
    assert_eq!(refusal(CARD_NOT_SHOWN, false), cross_gate::UNANSWERED);
    assert_eq!(
        refusal("the approval prompt was dismissed", false),
        cross_gate::UNANSWERED
    );
    assert_eq!(refusal(LATER_REASON, false), LATER_REASON);
    assert_eq!(refusal("anything", true), cross_gate::STOPPED);
    assert!(refusal("not that file", false).ends_with("(the user's words: not that file)"));
}
