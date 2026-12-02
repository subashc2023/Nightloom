//! A helper's figures read from its own transcript (nightshift item 1077:
//! "why doesn't it show the amount of tokens?" over a row rebuilt from the
//! log that said `0s · – · 0`).
//!
//! **Why the log row had none.** A background helper's `Agent` result is
//! only "Async agent launched successfully … agentId: …"; its figures come
//! later, on the stream (`task_notification`) and in a `<task-notification>`
//! message to the main thread — neither of which Nightloom's log keeps. So
//! a chat reopened after a relaunch had nothing to read them from. (A
//! foreground helper's result does carry them, as `<usage>subagent_tokens: …`
//! since 2.1.33x — `total_tokens: …` before, which the window's reader
//! still looked for.)
//!
//! **The source.** Claude Code writes each helper's whole run to
//! `~/.claude/projects/<dir>/<session>/subagents/agent-<agentId>.jsonl`
//! (carried between a chat's sessions by item 710, so any of them has it).
//! Read from there, per **run** — the first, then one per time a message
//! (`SendMessage`) woke it after it had finished:
//!
//! - `tokens`: its last request's whole size at the run's end (prompt with
//!   cache reads and writes, plus output) — the figure the CLI's
//!   `subagent_tokens` reports, so the panel's number means the same thing
//!   live and rebuilt. For a continued helper it carries everything earlier
//!   runs read: it is the helper's size, not this run's spend.
//! - `tool_uses`: its calls in the run, `SubagentHandback` (the hand-back
//!   itself) not counted, as the CLI counts them.
//! - `duration_ms`: the run's first line to its last.
//!
//! Measured 2026-12-02 on his helper `a626208c…` (CLI 2.1.332): run 1 79.6k,
//! 21 calls, 4m 6s; run 2 87.1k, 1 call, 1m 49s — the row he asked about
//! showed run 2's 87k, 1m 49s, 1.
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::BufRead;
use std::path::{Path, PathBuf};

/// One run of a helper.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Run {
    pub tokens: u64,
    pub tool_uses: u64,
    pub duration_ms: u64,
    pub started_ms: i64,
    pub ended_ms: i64,
}

/// A helper's figures: its runs, oldest first, and their sums.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Figures {
    pub runs: Vec<Run>,
    /// The last run's `tokens`: its size now.
    pub tokens: u64,
    /// Calls over every run.
    pub tool_uses: u64,
    /// Time over every run (the gaps between them not counted).
    pub duration_ms: u64,
    pub model: Option<String>,
}

fn at_ms(o: &Value) -> Option<i64> {
    let t = o.get("timestamp")?.as_str()?;
    chrono::DateTime::parse_from_rfc3339(t)
        .ok()
        .map(|d| d.timestamp_millis())
}

fn u(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

/// The figures of one helper transcript's lines.
pub fn figures_of(lines: impl Iterator<Item = String>) -> Figures {
    let mut runs: Vec<Run> = Vec::new();
    // The tools the previous assistant message called (all its lines, one
    // per block, share its id); `None` before the first.
    let mut last_msg: Option<String> = None;
    let mut last_tools: Option<Vec<String>> = None;
    let mut calls: HashSet<String> = HashSet::new();
    let mut model = None;
    for line in lines {
        if !line.contains("\"user\"") && !line.contains("\"assistant\"") {
            continue;
        }
        let Ok(o) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let kind = o.get("type").and_then(Value::as_str).unwrap_or("");
        if kind != "user" && kind != "assistant" {
            continue;
        }
        let Some(at) = at_ms(&o) else { continue };
        let m = o.get("message").cloned().unwrap_or(Value::Null);
        let blocks: &[Value] = m
            .get("content")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice);
        if kind == "user" {
            let is_result = blocks
                .iter()
                .any(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"));
            // A run starts with the first prompt, and again with a message
            // that arrives after the helper stopped: its last message called
            // nothing, or handed back.
            let stopped = last_tools
                .as_ref()
                .is_some_and(|t| t.is_empty() || t.iter().any(|n| n == "SubagentHandback"));
            if !is_result && (runs.is_empty() || stopped) {
                runs.push(Run {
                    started_ms: at,
                    ended_ms: at,
                    ..Run::default()
                });
                last_tools = None;
                last_msg = None;
            }
            if let Some(r) = runs.last_mut() {
                r.ended_ms = r.ended_ms.max(at);
            }
            continue;
        }
        if runs.is_empty() {
            runs.push(Run {
                started_ms: at,
                ended_ms: at,
                ..Run::default()
            });
        }
        let run = runs.last_mut().expect("one run at least");
        run.ended_ms = run.ended_ms.max(at);
        let id = m.get("id").and_then(Value::as_str).map(str::to_string);
        if id.is_none() || id != last_msg {
            last_tools = Some(Vec::new());
            last_msg = id;
        }
        for b in blocks {
            if b.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            let name = b.get("name").and_then(Value::as_str).unwrap_or("");
            if let Some(t) = last_tools.as_mut() {
                t.push(name.to_string());
            }
            let call = b.get("id").and_then(Value::as_str).unwrap_or("");
            if name != "SubagentHandback" && calls.insert(call.to_string()) {
                run.tool_uses += 1;
            }
        }
        if let Some(usage) = m.get("usage") {
            let size = u(usage, "input_tokens")
                + u(usage, "cache_read_input_tokens")
                + u(usage, "cache_creation_input_tokens")
                + u(usage, "output_tokens");
            if size > 0 {
                run.tokens = size;
            }
        }
        if let Some(x) = m.get("model").and_then(Value::as_str) {
            model = Some(x.to_string());
        }
    }
    for r in &mut runs {
        r.duration_ms = u64::try_from(r.ended_ms - r.started_ms).unwrap_or(0);
    }
    Figures {
        tokens: runs.last().map_or(0, |r| r.tokens),
        tool_uses: runs.iter().map(|r| r.tool_uses).sum(),
        duration_ms: runs.iter().map(|r| r.duration_ms).sum(),
        runs,
        model,
    }
}

fn plain(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Helper `agent`'s transcript under any of `sessions` (CLI session ids),
/// the last listed first.
pub fn find_in(projects: &Path, sessions: &[String], agent: &str) -> Option<PathBuf> {
    if !plain(agent) {
        return None;
    }
    let name = format!("agent-{agent}.jsonl");
    sessions.iter().rev().filter(|s| plain(s)).find_map(|s| {
        let main = crate::session_figures::find_transcript(projects, s)?;
        let p = main.with_extension("").join("subagents").join(&name);
        p.is_file().then_some(p)
    })
}

/// The figures of each of `agents` found under the chat's CLI `sessions`;
/// a helper with no transcript is left out.
pub fn read_in(
    projects: &Path,
    sessions: &[String],
    agents: &[String],
) -> HashMap<String, Figures> {
    let mut out = HashMap::new();
    for a in agents {
        let Some(p) = find_in(projects, sessions, a) else {
            continue;
        };
        let Ok(f) = std::fs::File::open(&p) else {
            continue;
        };
        let fig = figures_of(std::io::BufReader::new(f).lines().map_while(Result::ok));
        if !fig.runs.is_empty() {
            out.insert(a.clone(), fig);
        }
    }
    out
}

/// [`read_in`] under `~/.claude/projects`.
pub fn read(sessions: &[String], agents: &[String]) -> HashMap<String, Figures> {
    crate::usage::claude_dir()
        .map(|d| read_in(&d.join("projects"), sessions, agents))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_text(at: &str, text: &str) -> String {
        serde_json::json!({"type":"user","timestamp":at,"message":{"role":"user","content":text}})
            .to_string()
    }
    fn result(at: &str, id: &str) -> String {
        serde_json::json!({"type":"user","timestamp":at,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":id,"content":"ok"}]}}).to_string()
    }
    fn call(at: &str, msg: &str, id: &str, name: &str, size: u64) -> String {
        serde_json::json!({"type":"assistant","timestamp":at,"message":{"id":msg,"model":"claude-opus-5-5","content":[{"type":"tool_use","id":id,"name":name,"input":{}}],"usage":{"input_tokens":2,"cache_read_input_tokens":size - 12,"cache_creation_input_tokens":0,"output_tokens":10}}}).to_string()
    }
    fn said(at: &str, msg: &str, size: u64) -> String {
        serde_json::json!({"type":"assistant","timestamp":at,"message":{"id":msg,"content":[{"type":"text","text":"done"}],"usage":{"input_tokens":2,"cache_read_input_tokens":size - 12,"output_tokens":10}}}).to_string()
    }

    /// His helper's shape: a run ending in a hand-back, then a message
    /// that woke it, a second short run.
    fn continued() -> Vec<String> {
        vec![
            user_text("2026-12-01T22:57:51.000Z", "the task"),
            user_text(
                "2026-12-01T22:57:51.050Z",
                "<system-reminder>hand back</system-reminder>",
            ),
            serde_json::json!({"type":"attachment","timestamp":"2026-12-01T22:57:51.060Z"})
                .to_string(),
            call("2026-12-01T22:57:57.000Z", "m1", "t1", "Bash", 30_000),
            call("2026-12-01T22:57:57.100Z", "m1", "t2", "Read", 30_000),
            result("2026-12-01T22:57:58.000Z", "t1"),
            result("2026-12-01T22:57:58.000Z", "t2"),
            call(
                "2026-12-01T23:01:56.000Z",
                "m2",
                "t3",
                "SubagentHandback",
                79_551,
            ),
            result("2026-12-01T23:01:57.000Z", "t3"),
            user_text("2026-12-02T00:07:48.000Z", "The coordinator sent a message"),
            call("2026-12-02T00:08:30.000Z", "m3", "t4", "Bash", 84_000),
            result("2026-12-02T00:08:31.000Z", "t4"),
            call(
                "2026-12-02T00:09:37.000Z",
                "m4",
                "t5",
                "SubagentHandback",
                87_078,
            ),
        ]
    }

    #[test]
    fn a_continued_helper_has_two_runs_and_its_size_is_the_last() {
        let f = figures_of(continued().into_iter());
        assert_eq!(f.runs.len(), 2);
        assert_eq!(
            (f.runs[0].tokens, f.runs[0].tool_uses, f.runs[0].duration_ms),
            (79_551, 2, 246_000)
        );
        assert_eq!(
            (f.runs[1].tokens, f.runs[1].tool_uses, f.runs[1].duration_ms),
            (87_078, 1, 109_000)
        );
        assert_eq!((f.tokens, f.tool_uses, f.duration_ms), (87_078, 3, 355_000));
        assert_eq!(f.model.as_deref(), Some("claude-opus-5-5"));
    }

    #[test]
    fn a_message_to_a_running_helper_is_the_same_run() {
        let lines = vec![
            user_text("2026-12-01T10:00:00.000Z", "the task"),
            call("2026-12-01T10:00:05.000Z", "m1", "t1", "Bash", 20_000),
            // Relayed mid-run, beside the call's result.
            user_text("2026-12-01T10:00:06.000Z", "also check X"),
            result("2026-12-01T10:00:06.000Z", "t1"),
            said("2026-12-01T10:01:00.000Z", "m2", 22_000),
        ];
        let f = figures_of(lines.into_iter());
        assert_eq!(f.runs.len(), 1);
        assert_eq!((f.tokens, f.tool_uses, f.duration_ms), (22_000, 1, 60_000));
    }

    #[test]
    fn a_helper_that_ended_with_words_is_woken_into_a_new_run() {
        let lines = vec![
            user_text("2026-12-01T10:00:00.000Z", "the task"),
            said("2026-12-01T10:00:30.000Z", "m1", 10_000),
            user_text("2026-12-01T11:00:00.000Z", "one more thing"),
            said("2026-12-01T11:00:10.000Z", "m2", 12_000),
        ];
        let f = figures_of(lines.into_iter());
        assert_eq!(f.runs.len(), 2);
        assert_eq!(f.duration_ms, 40_000);
    }

    #[test]
    fn the_transcript_is_found_under_any_session_of_the_chat() {
        let root = std::env::temp_dir().join(format!("nightloom-1077-{}", uuid::Uuid::new_v4()));
        let dir = root.join("-Users-x-proj");
        std::fs::create_dir_all(dir.join("s-new").join("subagents")).unwrap();
        std::fs::write(dir.join("s-old.jsonl"), "").unwrap();
        std::fs::write(dir.join("s-new.jsonl"), "").unwrap();
        std::fs::write(
            dir.join("s-new").join("subagents").join("agent-a1b2.jsonl"),
            continued().join("\n"),
        )
        .unwrap();
        let sessions = vec!["s-old".to_string(), "s-new".to_string()];
        let got = read_in(
            &root,
            &sessions,
            &[
                "a1b2".to_string(),
                "missing".to_string(),
                "../x".to_string(),
            ],
        );
        assert_eq!(got.len(), 1);
        assert_eq!(got["a1b2"].runs.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
