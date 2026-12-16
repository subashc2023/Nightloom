//! Item 1322: Send now interrupts the running Bash command — only it.

use super::*;
use crate::agent::inbox::{Inbox, SendNow};
use std::time::Instant;

fn row(pid: i32, ppid: i32, pgid: i32, args: &str) -> Proc {
    Proc {
        pid,
        ppid,
        pgid,
        args: args.to_string(),
    }
}

/// A Bash call's shell as Claude Code 2.1.349 writes it (measured).
fn shell(snap_dir: &str, command: &str) -> String {
    format!(
        "/bin/zsh -c source {snap_dir}/shell-snapshots/snapshot-zsh-1-x.sh 2>/dev/null || true && {} < /dev/null && pwd -P >| /tmp/claude-1-cwd",
        eval_form(command)
    )
}

fn fake_tree() -> Vec<Proc> {
    vec![
        row(1, 0, 1, "/sbin/launchd"),
        row(50, 1, 50, "nightloom"),
        row(100, 50, 100, "claude -p --input-format stream-json"),
        row(101, 100, 100, "node openalex-mcp"),
        row(102, 100, 100, "npx @playwright/mcp"),
        row(103, 100, 100, "claude-browser helper"),
        row(110, 100, 110, &shell("/h/.claude", "sleep 30 && echo one")),
        row(111, 110, 110, "sleep 30"),
        row(120, 100, 120, &shell("/h/.claude", "npm run build")),
        row(121, 120, 120, "node build.js"),
        // The same foreground text in another chat's tree: never touched.
        row(200, 50, 200, "claude -p other chat"),
        row(210, 200, 210, &shell("/h/.claude", "sleep 30 && echo one")),
    ]
}

#[test]
fn only_the_foreground_calls_shell_group_is_picked() {
    let t = pick(
        &fake_tree(),
        100,
        50,
        &["sleep 30 && echo one".into()],
        &["npm run build".into()],
    );
    assert_eq!(t.len(), 1, "{t:?}");
    assert_eq!((t[0].pid, t[0].pgid, t[0].group), (110, 110, true));
}

#[test]
fn nothing_running_or_unmatched_picks_nothing() {
    assert!(pick(&fake_tree(), 100, 50, &[], &[]).is_empty());
    assert!(pick(&fake_tree(), 100, 50, &["make".into()], &[]).is_empty());
    // An unknown root: nothing.
    assert!(pick(&fake_tree(), 999, 50, &["npm run build".into()], &[]).is_empty());
}

#[test]
fn a_text_both_foreground_and_background_is_left_alone() {
    let fg = ["npm run build".to_string()];
    assert!(pick(&fake_tree(), 100, 50, &fg, &fg).is_empty());
}

#[test]
fn a_shell_in_claudes_group_gets_the_signal_alone() {
    let mut rows = fake_tree();
    rows.push(row(130, 100, 100, &shell("/h/.claude", "ls")));
    let t = pick(&rows, 100, 50, &["ls".into()], &[]);
    assert_eq!(t.len(), 1);
    assert!(!t[0].group, "never killpg claude's own group");
}

#[test]
fn quotes_in_a_command_match_its_shell_quoting() {
    let cmd = r#"echo 'a b' && grep -n "x" f"#;
    let rows = vec![
        row(100, 1, 100, "claude"),
        row(140, 100, 140, &shell("/h/.claude", cmd)),
    ];
    assert_eq!(pick(&rows, 100, 1, &[cmd.into()], &[]).len(), 1);
}

#[test]
fn a_nested_claudes_shells_are_not_searched() {
    let rows = vec![
        row(100, 1, 100, "claude"),
        row(150, 100, 150, &shell("/h/.claude", "claude -p hi")),
        row(151, 150, 150, "claude -p hi"),
        row(152, 151, 152, &shell("/h/.claude", "sleep 5")),
    ];
    let t = pick(&rows, 100, 1, &["sleep 5".into()], &[]);
    assert!(t.is_empty(), "{t:?}");
}

// --- the stream: which Bash call is open ---------------------------------

const ID: &str = "95578ec2-fd7c-49e0-b639-00e0298e2b87";

fn bash_use(id: &str, cmd: &str, background: bool, parent: Option<&str>) -> String {
    let parent = parent.map_or("null".to_string(), |p| format!("\"{p}\""));
    let input = serde_json::json!({"command": cmd, "run_in_background": background});
    format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"Bash","input":{input}}}]}},"parent_tool_use_id":{parent}}}"#
    )
}

fn bash_result(id: &str) -> String {
    format!(
        r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","content":"one"}}]}},"parent_tool_use_id":null}}"#
    )
}

#[test]
fn the_target_is_the_open_main_thread_foreground_call() {
    let inbox = Inbox::default();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    inbox.open(tx);
    // No Bash call open: nothing.
    inbox.set_pid(Some(4242));
    assert_eq!(inbox.interrupt_target(), None);
    inbox.on_line(&bash_use("bg", "npm run dev", true, None));
    inbox.on_line(&bash_use("sub", "cargo test", false, Some("toolu_agent")));
    assert_eq!(inbox.interrupt_target(), None, "no main foreground call");
    inbox.on_line(&bash_use("fg", "sleep 30", false, None));
    let (pid, fg, ex) = inbox.interrupt_target().unwrap();
    assert_eq!(pid, 4242);
    assert_eq!(fg, vec!["sleep 30".to_string()]);
    assert_eq!(
        ex,
        vec!["npm run dev".to_string(), "cargo test".to_string()]
    );
    // Its result closes it.
    inbox.on_line(&bash_result("fg"));
    assert_eq!(inbox.interrupt_target(), None);
    // No pid known: nothing.
    inbox.on_line(&bash_use("fg2", "sleep 31", false, None));
    inbox.set_pid(None);
    assert_eq!(inbox.interrupt_target(), None);
}

// --- a real tree ---------------------------------------------------------

/// A `claude` stand-in: a job-control bash whose children each lead their
/// own group, as Claude Code's Bash shells do — a foreground call's shell
/// running `fg`, a background call's shell running `bg`, and an "MCP
/// server" (`mcp`, no shell snapshot).
struct Tree {
    root: std::process::Child,
    dir: std::path::PathBuf,
}

impl Tree {
    fn start(fg: &str, bg: &str, mcp: &str) -> Tree {
        let dir = std::env::temp_dir().join(format!(
            "nl-1322-{}-{}",
            std::process::id(),
            fg.replace(|c: char| !c.is_ascii_alphanumeric(), "")
        ));
        let snaps = dir.join("shell-snapshots");
        std::fs::create_dir_all(&snaps).unwrap();
        let snap = snaps.join("snapshot-zsh-1-test.sh");
        std::fs::write(&snap, "").unwrap();
        // The zsh argument single-quoted for the stand-in bash, so a
        // command's own quotes reach zsh's argv as Claude Code writes them.
        let sh = |cmd: &str| {
            let arg = format!(
                "source {} 2>/dev/null || true && {} < /dev/null && pwd -P >/dev/null",
                snap.display(),
                eval_form(cmd)
            );
            format!("/bin/zsh -c '{}'", arg.replace('\'', r"'\''"))
        };
        let script = format!("set -m; {} & {} & {mcp} & wait", sh(fg), sh(bg));
        let root = std::process::Command::new("/bin/bash")
            .args(["-c", &script])
            .spawn()
            .unwrap();
        Tree { root, dir }
    }

    fn pid(&self) -> i32 {
        self.root.id() as i32
    }

    /// The live descendants' argv.
    fn alive(&self) -> Vec<String> {
        let rows = table();
        let mut out = Vec::new();
        let mut stack = vec![self.pid()];
        while let Some(p) = stack.pop() {
            for r in rows.iter().filter(|r| r.ppid == p) {
                stack.push(r.pid);
                out.push(r.args.clone());
            }
        }
        out
    }

    fn wait_for(&self, want: &[&str]) {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(5) {
            let a = self.alive();
            if want.iter().all(|w| a.iter().any(|x| x.contains(w))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the stand-in tree never started: {:?}", self.alive());
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let rows = table();
        let root = self.pid();
        for r in rows.iter().filter(|r| r.ppid == root) {
            unsafe {
                libc::killpg(r.pgid, libc::SIGKILL);
            }
        }
        let _ = self.root.kill();
        let _ = self.root.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn only_the_foreground_command_dies_in_a_real_tree() {
    let tree = Tree::start("sleep 41.1", "sleep 41.2", "sleep 41.3");
    tree.wait_for(&["sleep 41.1", "sleep 41.2", "sleep 41.3"]);
    let t0 = Instant::now();
    let r = interrupt_blocking(
        tree.pid(),
        &["sleep 41.1".into()],
        &["sleep 41.2".into()],
        Duration::from_millis(500),
    );
    assert_eq!(r.interrupted.len(), 1, "{r:?}");
    assert!(r.terminated.is_empty(), "SIGINT was enough: {r:?}");
    assert!(t0.elapsed() < Duration::from_secs(2));
    let a = tree.alive();
    assert!(!a.iter().any(|x| x.contains("41.1")), "{a:?}");
    assert!(
        a.iter().any(|x| x.contains("eval 'sleep 41.2'")),
        "background kept: {a:?}"
    );
    assert!(
        a.iter().any(|x| x == "sleep 41.3"),
        "MCP stand-in kept: {a:?}"
    );
    assert!(
        rows_has(tree.pid()),
        "the claude stand-in itself is never signalled"
    );
}

fn rows_has(pid: i32) -> bool {
    table().iter().any(|r| r.pid == pid)
}

#[test]
fn a_command_that_ignores_sigint_gets_sigterm() {
    let tree = Tree::start("trap '' INT; sleep 42.1", "sleep 42.2", "sleep 42.3");
    tree.wait_for(&["sleep 42.1", "sleep 42.2"]);
    let r = interrupt_blocking(
        tree.pid(),
        &["trap '' INT; sleep 42.1".into()],
        &[],
        Duration::from_millis(300),
    );
    assert_eq!(r.interrupted.len(), 1, "{r:?}");
    assert_eq!(r.terminated.len(), 1, "{r:?}");
    std::thread::sleep(Duration::from_millis(200));
    let a = tree.alive();
    assert!(!a.iter().any(|x| x.contains("42.1")), "{a:?}");
    assert!(a.iter().any(|x| x.contains("sleep 42.2")), "{a:?}");
}

#[test]
fn nothing_found_is_a_no_op() {
    let tree = Tree::start("sleep 43.1", "sleep 43.2", "sleep 43.3");
    tree.wait_for(&["sleep 43.1"]);
    let r = interrupt_blocking(
        tree.pid(),
        &["sleep 99.9".into()],
        &[],
        Duration::from_millis(100),
    );
    assert_eq!(r, Report::default());
    let a = tree.alive();
    assert!(a.iter().any(|x| x.contains("eval 'sleep 43.1'")), "{a:?}");
}

/// The whole path: a Send now whose cancel the CLI answers `cancelled`
/// re-sends the row and interrupts the open main-thread Bash call's shell.
#[tokio::test]
async fn send_now_interrupts_the_running_bash_call() {
    let tree = Tree::start("sleep 44.1", "sleep 44.2", "sleep 44.3");
    tree.wait_for(&["sleep 44.1", "sleep 44.2", "sleep 44.3"]);
    let inbox = Inbox::default();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    inbox.open(tx);
    inbox.set_pid(Some(tree.pid() as u32));
    inbox.on_line(&bash_use("bg", "sleep 44.2", true, None));
    inbox.on_line(&bash_use("fg", "sleep 44.1", false, None));
    inbox.send(ID, "change of plan").unwrap();
    let _ = rx.recv().await;
    let i2 = inbox.clone();
    let answer = tokio::spawn(async move { i2.send_now(ID).await });
    let req = rx.recv().await.unwrap();
    let v: serde_json::Value = serde_json::from_str(&req).unwrap();
    let rid = v["request_id"].as_str().unwrap();
    inbox.on_line(&format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{rid}","response":{{"cancelled":true}}}}}}"#
    ));
    assert_eq!(answer.await.unwrap(), SendNow::Sent);
    assert!(inbox.interrupted("fg"), "the row's stopped evidence");
    assert!(!inbox.interrupted("bg"));
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(3) {
        if !tree.alive().iter().any(|x| x.contains("44.1")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let a = tree.alive();
    assert!(!a.iter().any(|x| x.contains("44.1")), "{a:?}");
    assert!(a.iter().any(|x| x.contains("sleep 44.2")), "{a:?}");
    assert!(a.iter().any(|x| x == "sleep 44.3"), "{a:?}");
}

/// A Send now the CLI did not cancel interrupts nothing.
#[tokio::test]
async fn a_send_now_not_cancelled_interrupts_nothing() {
    let tree = Tree::start("sleep 45.1", "sleep 45.2", "sleep 45.3");
    tree.wait_for(&["sleep 45.1"]);
    let inbox = Inbox::default();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    inbox.open(tx);
    inbox.set_pid(Some(tree.pid() as u32));
    inbox.on_line(&bash_use("fg", "sleep 45.1", false, None));
    inbox.send(ID, "change of plan").unwrap();
    let _ = rx.recv().await;
    let i2 = inbox.clone();
    let answer = tokio::spawn(async move { i2.send_now(ID).await });
    let req = rx.recv().await.unwrap();
    let v: serde_json::Value = serde_json::from_str(&req).unwrap();
    let rid = v["request_id"].as_str().unwrap();
    inbox.on_line(&format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{rid}","response":{{"cancelled":false}}}}}}"#
    ));
    assert_eq!(answer.await.unwrap(), SendNow::NotHurried);
    assert!(!inbox.interrupted("fg"));
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(tree.alive().iter().any(|x| x.contains("eval 'sleep 45.1'")));
}

/// Item 1322's live measure (2 Haiku turns, run by hand with
/// `--ignored live_send_now_cuts_a_running_bash`): 2725's run C with
/// Nightloom's own inbox and interrupt in place of the script's kill.
#[tokio::test]
#[ignore = "real CLI and model: 2 Haiku turns"]
async fn live_send_now_cuts_a_running_bash() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let dir = std::env::temp_dir().join(format!("nl-1322-live-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = tokio::process::Command::new("claude")
        .args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--model",
            "haiku",
            "--allowedTools",
            "Bash(sleep:*)",
            "Bash(echo:*)",
            "--permission-mode",
            "default",
            "--strict-mcp-config",
            "--setting-sources",
            "",
            "--replay-user-messages",
        ])
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let inbox = Inbox::default();
    inbox.open(tx.clone());
    inbox.set_pid(child.id());
    tokio::spawn(async move {
        while let Some(l) = rx.recv().await {
            if stdin.write_all(l.as_bytes()).await.is_err() {
                break;
            }
            let _ = stdin.flush().await;
        }
    });
    let first = serde_json::json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":"Run exactly one shell command as a Bash tool call: `sleep 30 && echo one`. When it finishes, reply DONE and nothing else."}]},"parent_tool_use_id":null,"uuid":uuid::Uuid::new_v4().to_string()});
    tx.send(format!("{first}\n")).unwrap();
    let t0 = Instant::now();
    let at = |s: &str| eprintln!("{:7.2} {s}", t0.elapsed().as_secs_f64());
    let mut lines = tokio::io::BufReader::new(child.stdout.take().unwrap()).lines();
    let mut pressed = false;
    let mut results = 0;
    let mut step_end = None;
    let mut reply = String::new();
    while let Ok(Ok(Some(line))) =
        tokio::time::timeout(Duration::from_secs(60), lines.next_line()).await
    {
        let _ = inbox.on_line(&line);
        let v: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        let ty = v["type"].as_str().unwrap_or_default();
        if ty == "assistant" && line.contains(r#""name":"Bash""#) && !pressed {
            at("Bash tool_use");
            pressed = true;
            let i = inbox.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(12)).await;
                i.send(ID, "Change of plan from me: reply with the single word PINEAPPLE now, and run no more commands.").unwrap();
                tokio::time::sleep(Duration::from_secs(1)).await;
                eprintln!("send now pressed");
                let r = i.send_now(ID).await;
                eprintln!("send now -> {r:?}");
            });
        }
        if ty == "user" && line.contains("tool_result") {
            at(&format!("tool_result {}", &line[..line.len().min(400)]));
            step_end = Some(t0.elapsed());
        }
        if ty == "control_response" {
            at(&format!("control_response {line}"));
        }
        if ty == "result" {
            results += 1;
            reply = v["result"].as_str().unwrap_or_default().to_string();
            at(&format!("result {results}: {reply:?}"));
            if results >= 2 {
                break;
            }
        }
    }
    drop(tx);
    inbox.close();
    let _ = child.kill().await;
    let _ = std::fs::remove_dir_all(&dir);
    let end = step_end.expect("the Bash step ended").as_secs_f64();
    eprintln!("step ended at {end:.2} s; reply {reply:?}");
    // The Send now was pressed ~13 s into a 30 s sleep: the step must end
    // long before the sleep would (old behaviour: ~30 s).
    assert!(end < 25.0, "step ended at {end:.2} s");
    assert!(reply.contains("PINEAPPLE"), "{reply:?}");
}
