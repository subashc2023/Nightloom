//! The ChatGPT plan's usage windows (item 1121 wave 2): what the top bar's
//! plan chip and the right rail's "Plan use" show on a ChatGPT chat, as
//! they show Claude's five hours and week on a Claude chat.
//!
//! `account/rateLimits/read` on a short-lived app-server — a read, no turn,
//! nothing spent. `external`: the Codex 0.173.0 schema
//! (`GetAccountRateLimitsResponse`). Measured live 2026-12-04 1:14 AM:
//! signed out it is refused ("codex account authentication required to read
//! rate limits"); signed in on a **free** plan it holds **one** window,
//! `primary {usedPercent, windowDurationMins: 43200, resetsAt}`, and
//! `secondary: null` — so each window is labelled by its own length here,
//! never assumed to be five hours or a week.
//!
//! Never read or kept: the account id, the email, credits' balance.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use super::client::{Client, ClientInfo};

/// How long the read may take.
const READ_LIMIT: Duration = Duration::from_secs(20);

/// One window of the plan.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanWindow {
    /// Its length in words: "5 hours", "week", "30 days"; "window" when
    /// Codex does not say.
    pub label: String,
    /// Its length in minutes, when Codex says.
    pub minutes: Option<i64>,
    /// Percent used, 0–100 as Codex reports it.
    pub used_percent: u8,
    /// When it rolls over, RFC 3339.
    pub resets_at: Option<String>,
    /// Item 1182: this window's pace from the engine's reading log
    /// ([`crate::engine_plan`]); absent until attached.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pace: Option<crate::pace::WindowPace>,
}

/// The ChatGPT plan's reading.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CodexPlan {
    /// Shortest window first.
    pub windows: Vec<PlanWindow>,
    /// The plan's name as Codex gives it ("free", "plus", "pro"), for the
    /// tip; `None` when absent.
    pub plan: Option<String>,
    /// A window is used up, or Codex says the limit is reached or ordinary
    /// use is not allowed now.
    pub limit_reached: bool,
    /// When this reading was taken, Unix milliseconds.
    pub sampled_at_ms: i64,
}

/// A window's length in words.
pub fn label(minutes: Option<i64>) -> String {
    let Some(m) = minutes.filter(|m| *m > 0) else {
        return "window".to_string();
    };
    match m {
        10_080 => "week".to_string(),
        m if m % 1_440 == 0 => {
            let d = m / 1_440;
            if d == 1 {
                "day".to_string()
            } else {
                format!("{d} days")
            }
        }
        m if m % 60 == 0 => {
            let h = m / 60;
            if h == 1 {
                "hour".to_string()
            } else {
                format!("{h} hours")
            }
        }
        m => format!("{m} minutes"),
    }
}

pub(crate) fn rfc3339(secs: i64) -> Option<String> {
    chrono::DateTime::<chrono::Utc>::from_timestamp(secs, 0).map(|t| t.to_rfc3339())
}

/// The reading from `account/rateLimits/read`'s answer (or an
/// `account/rateLimits/updated`'s params, the same snapshot).
pub fn parse(answer: &Value, now_ms: i64) -> CodexPlan {
    let snap = answer.get("rateLimits").unwrap_or(answer);
    let mut windows: Vec<PlanWindow> = ["primary", "secondary"]
        .iter()
        .filter_map(|k| snap.get(*k).filter(|w| w.is_object()))
        .filter_map(|w| {
            let used = w.get("usedPercent").and_then(Value::as_f64)?;
            let minutes = w.get("windowDurationMins").and_then(Value::as_i64);
            Some(PlanWindow {
                label: label(minutes),
                minutes,
                used_percent: used.clamp(0.0, 100.0).round() as u8,
                resets_at: w.get("resetsAt").and_then(Value::as_i64).and_then(rfc3339),
                pace: None,
            })
        })
        .collect();
    windows.sort_by_key(|w| w.minutes.unwrap_or(i64::MAX));
    let reached_type = snap
        .get("rateLimitReachedType")
        .is_some_and(|t| !t.is_null());
    let not_allowed = answer.get("ordinaryUsageAllowed").and_then(Value::as_bool) == Some(false);
    CodexPlan {
        limit_reached: reached_type || not_allowed || windows.iter().any(|w| w.used_percent >= 100),
        windows,
        plan: snap
            .get("planType")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty() && *p != "unknown")
            .map(String::from),
        sampled_at_ms: now_ms,
    }
}

/// Read the plan from a fresh app-server and let it go. `Err` is a
/// sentence (signed out, not installed, no answer).
pub async fn read(binary: &Path) -> Result<CodexPlan, String> {
    let client = Client::spawn(binary, &["app-server"], None, &ClientInfo::nightloom())
        .await
        .map_err(|e| format!("could not start Codex: {e}"))?;
    let answer = client
        .request_within("account/rateLimits/read", json!({}), READ_LIMIT)
        .await
        .map_err(|e| format!("ChatGPT's plan usage could not be read: {e}"))?;
    let now = chrono::Utc::now().timestamp_millis();
    Ok(parse(&answer, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_named_by_their_length() {
        assert_eq!(label(Some(300)), "5 hours");
        assert_eq!(label(Some(10_080)), "week");
        assert_eq!(label(Some(43_200)), "30 days");
        assert_eq!(label(Some(1_440)), "day");
        assert_eq!(label(Some(60)), "hour");
        assert_eq!(label(Some(90)), "90 minutes");
        assert_eq!(label(None), "window");
    }

    #[test]
    fn the_free_plan_measured_live_reads_as_one_30_day_window() {
        // The shape read live 2026-12-04 1:14 AM (account fields left out).
        let live = json!({"rateLimits": {
            "primary": {"usedPercent": 1, "windowDurationMins": 43200, "resetsAt": 1798946224},
            "secondary": null, "planType": "free", "limitId": "codex", "limitName": null,
            "rateLimitReachedType": null,
            "credits": {"hasCredits": false, "unlimited": false, "balance": null}},
            "ordinaryUsageAllowed": true});
        let p = parse(&live, 7);
        assert_eq!(p.windows.len(), 1);
        assert_eq!(p.windows[0].label, "30 days");
        assert_eq!(p.windows[0].used_percent, 1);
        assert!(
            p.windows[0]
                .resets_at
                .as_deref()
                .unwrap()
                .starts_with("2027-")
        );
        assert_eq!(p.plan.as_deref(), Some("free"));
        assert!(!p.limit_reached);
        assert_eq!(p.sampled_at_ms, 7);
    }

    #[test]
    fn two_windows_come_shortest_first_and_a_full_one_is_the_limit() {
        let v = json!({"rateLimits": {
            "primary": {"usedPercent": 100, "windowDurationMins": 300, "resetsAt": 1790000000},
            "secondary": {"usedPercent": 40, "windowDurationMins": 10080, "resetsAt": 1790500000}}});
        let p = parse(&v, 0);
        assert_eq!(
            p.windows
                .iter()
                .map(|w| w.label.as_str())
                .collect::<Vec<_>>(),
            ["5 hours", "week"]
        );
        assert!(p.limit_reached);
        // Codex's own "reached" flag, or ordinary use refused, is the limit too.
        let flagged = json!({"rateLimits": {"primary": {"usedPercent": 60},
            "rateLimitReachedType": "rate_limit_reached"}});
        assert!(parse(&flagged, 0).limit_reached);
        let refused = json!({"rateLimits": {"primary": {"usedPercent": 60}},
            "ordinaryUsageAllowed": false});
        assert!(parse(&refused, 0).limit_reached);
    }

    #[test]
    fn nothing_of_the_account_is_kept() {
        let v = json!({"accountId": "acct-secret", "rateLimits": {"primary": {"usedPercent": 3},
            "credits": {"balance": "12.00", "hasCredits": true, "unlimited": false}}});
        let shown = serde_json::to_string(&parse(&v, 0)).unwrap();
        assert!(
            !shown.contains("acct-secret") && !shown.contains("12.00"),
            "{shown}"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_fake_server_reading_and_a_signed_out_refusal() {
        let fake = super::super::testkit::Fake::new("plain");
        let p = read(&fake.binary).await.expect("read");
        assert_eq!(p.windows.len(), 2);
        assert!(p.limit_reached, "the fake's 5-hour window is full");
        fake.set("limit_noreset");
        let err = read(&fake.binary).await.unwrap_err();
        assert!(
            err.starts_with("ChatGPT's plan usage could not be read"),
            "{err}"
        );
    }
}
