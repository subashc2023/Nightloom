//! The Google AI Pro plan's quota (item 1182): what the top bar's plan chip,
//! the right rail's "Plan use", the new-chat dial and the Schedule menu show
//! on a Gemini chat, as they show Claude's windows on a Claude chat.
//!
//! `agy usage --json` — the Antigravity CLI's own "Show account quota usage"
//! (`agy help usage`, 1.5.25): a read, no turn, nothing spent. Measured live
//! 2026-12-05 9:14 AM on his account (`inferred` from that one answer; the
//! format is not documented): `status: "SUCCESS"`, `num_turns: 0`, and
//! `command.data.groups[] = {name: "Gemini Models", buckets: [{id,
//! name: "Weekly Limit Remaining", window: "weekly", remaining_fraction:
//! 0.908, reset_time: "2026-12-11T16:55:24Z"}]}` — one weekly window. Each
//! bucket becomes a window named by its own length, as ChatGPT's are.
//!
//! Never read or kept: anything of the account beyond the buckets.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::codex::limits::{CodexPlan, PlanWindow, label};

/// How long the read may take.
const READ_LIMIT: Duration = Duration::from_secs(30);

/// A bucket's `window` word as minutes; `None` for a word not seen yet.
fn window_minutes(word: &str) -> Option<i64> {
    match word.to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
        "weekly" | "week" | "seven_day" | "7_day" => Some(10_080),
        "daily" | "day" => Some(1_440),
        "monthly" | "month" | "30_day" => Some(43_200),
        "hourly" | "hour" => Some(60),
        "five_hour" | "5_hour" | "5h" => Some(300),
        _ => None,
    }
}

/// The reading from `agy usage --json`'s answer.
pub fn parse(answer: &Value, now_ms: i64) -> Result<CodexPlan, String> {
    let status = answer.get("status").and_then(Value::as_str).unwrap_or("");
    if !status.is_empty() && status != "SUCCESS" {
        return Err(format!("Gemini's plan usage could not be read ({status})"));
    }
    let groups = answer
        .pointer("/command/data/groups")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            "Gemini's plan usage could not be read (no quota in the answer)".to_string()
        })?;
    let many = groups.len() > 1;
    let mut windows: Vec<PlanWindow> = Vec::new();
    for g in groups {
        let group = g.get("name").and_then(Value::as_str).unwrap_or("");
        for b in g
            .get("buckets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(left) = b.get("remaining_fraction").and_then(Value::as_f64) else {
                continue;
            };
            let minutes = b
                .get("window")
                .and_then(Value::as_str)
                .and_then(window_minutes);
            let length = label(minutes);
            let used = ((1.0 - left) * 100.0).clamp(0.0, 100.0).round() as u8;
            let resets_at = b
                .get("reset_time")
                .and_then(Value::as_str)
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .and_then(|t| crate::codex::limits::rfc3339(t.timestamp()));
            windows.push(PlanWindow {
                label: if many && !group.is_empty() {
                    format!("{group} {length}")
                } else {
                    length
                },
                minutes,
                used_percent: used,
                resets_at,
                pace: None,
            });
        }
    }
    windows.sort_by_key(|w| w.minutes.unwrap_or(i64::MAX));
    Ok(CodexPlan {
        limit_reached: windows.iter().any(|w| w.used_percent >= 100),
        windows,
        plan: Some("Google AI Pro".to_string()),
        sampled_at_ms: now_ms,
    })
}

/// Run `agy usage --json` and read it. `Err` is a sentence.
pub async fn read(binary: &Path) -> Result<CodexPlan, String> {
    let run = tokio::process::Command::new(binary)
        .args(["usage", "--json"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(READ_LIMIT, run)
        .await
        .map_err(|_| "Gemini's plan usage did not answer in time".to_string())?
        .map_err(|e| format!("could not start the Antigravity CLI: {e}"))?;
    if !out.status.success() {
        return Err(
            "Gemini's plan usage could not be read (is the Antigravity CLI signed in?)".into(),
        );
    }
    let answer: Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| "Gemini's plan usage could not be read (not JSON)".to_string())?;
    parse(&answer, chrono::Utc::now().timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn live() -> Value {
        // The answer read live 2026-12-05 9:14 AM (descriptions shortened).
        json!({"conversation_id": "", "status": "SUCCESS", "num_turns": 0,
            "usage": {"input_tokens": 0, "output_tokens": 0},
            "command": {"name": "usage", "data": {"description": "…", "groups": [{
                "name": "Gemini Models", "description": "Models within this group: …",
                "buckets": [{"id": "gemini-weekly", "name": "Weekly Limit Remaining",
                    "description": "…", "window": "weekly",
                    "remaining_fraction": 0.9084951877593994,
                    "reset_time": "2026-12-11T16:55:24Z"}]}]}}})
    }

    #[test]
    fn the_live_answer_reads_as_one_week_window_9_percent_used() {
        let p = parse(&live(), 5).unwrap();
        assert_eq!(p.windows.len(), 1);
        let w = &p.windows[0];
        assert_eq!(w.label, "week");
        assert_eq!(w.minutes, Some(10_080));
        assert_eq!(w.used_percent, 9);
        assert!(
            w.resets_at
                .as_deref()
                .unwrap()
                .starts_with("2026-12-11T16:55:24"),
            "{:?}",
            w.resets_at
        );
        assert!(!p.limit_reached);
        assert_eq!(p.plan.as_deref(), Some("Google AI Pro"));
        assert_eq!(p.sampled_at_ms, 5);
    }

    #[test]
    fn several_groups_name_their_windows_and_an_empty_one_is_the_limit() {
        let v = json!({"status": "SUCCESS", "command": {"data": {"groups": [
            {"name": "Gemini Models", "buckets": [{"window": "weekly", "remaining_fraction": 0.0}]},
            {"name": "Other Models", "buckets": [{"window": "daily", "remaining_fraction": 0.5}]}]}}});
        let p = parse(&v, 0).unwrap();
        assert_eq!(
            p.windows
                .iter()
                .map(|w| w.label.as_str())
                .collect::<Vec<_>>(),
            ["Other Models day", "Gemini Models week"]
        );
        assert!(p.limit_reached);
    }

    #[test]
    fn a_failed_or_empty_answer_is_a_sentence() {
        assert!(
            parse(&json!({"status": "ERROR"}), 0)
                .unwrap_err()
                .contains("(ERROR)")
        );
        assert!(parse(&json!({"status": "SUCCESS"}), 0).is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn read_runs_the_cli_and_a_failing_cli_is_a_sentence() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nl-agy-usage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("agy-ok");
        let body = live().to_string().replace('\'', "");
        std::fs::write(&ok, format!("#!/bin/sh\necho '{body}'\n")).unwrap();
        std::fs::set_permissions(&ok, std::fs::Permissions::from_mode(0o755)).unwrap();
        let p = read(&ok).await.expect("read");
        assert_eq!(p.windows[0].used_percent, 9);
        let bad = dir.join("agy-bad");
        std::fs::write(&bad, "#!/bin/sh\nexit 3\n").unwrap();
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(read(&bad).await.unwrap_err().contains("signed in"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
