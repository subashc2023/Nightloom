//! OpenRouter's prices, fetched rather than typed (nightshift item 1246).
//!
//! The 2026-12-10 item 1242 report found OpenRouter's rows changing four
//! times in six days; each change was a hand edit of `pricing.rs` and a
//! build. Now the Mac and the away server read `GET /api/v1/models`
//! (public, no key) at most once a day, keep the reply's rows in
//! `<config dir>/openrouter-prices.json`, and hand them to
//! [`nightloom_providers::pricing::set_openrouter_live`]. With no network
//! and no file the built-in rows are used, as before.

use nightloom_providers::pricing::{self, Price};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The models list (public; no key, no account).
pub const URL: &str = "https://openrouter.ai/api/v1/models";
/// `<config dir>/openrouter-prices.json`.
pub const FILE: &str = "openrouter-prices.json";
/// A fetch at most this often.
pub const MAX_AGE_MS: i64 = 24 * 60 * 60 * 1000;
/// How often the loop looks at the file's age.
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);

/// The file: when the rows were read, and the rows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cache {
    pub fetched_ms: i64,
    pub rows: Vec<(String, Price)>,
}

/// What Settings shows: when, how many, and the last failure.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Status {
    pub fetched_ms: Option<i64>,
    pub rows: usize,
    pub error: Option<String>,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The rows on disk, or `None` (no file, or one that does not read).
pub fn load(config_dir: &Path) -> Option<Cache> {
    let text = std::fs::read_to_string(config_dir.join(FILE)).ok()?;
    serde_json::from_str::<Cache>(&text)
        .ok()
        .filter(|c| !c.rows.is_empty())
}

fn save(config_dir: &Path, c: &Cache) -> Result<(), String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let path = config_dir.join(FILE);
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "json.{}.{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::write(&tmp, serde_json::to_vec(c).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Whether a file fetched at `fetched_ms` is due a new fetch at `now`.
pub fn due(fetched_ms: Option<i64>, now: i64) -> bool {
    fetched_ms.is_none_or(|t| now - t >= MAX_AGE_MS || now < t)
}

/// Read the reply's rows; an error when it holds none (the file is kept).
pub fn rows_of(reply: &serde_json::Value) -> Result<Vec<(String, Price)>, String> {
    let rows = pricing::parse_openrouter_models(reply);
    if rows.is_empty() {
        Err("OpenRouter's models list came back with no prices".into())
    } else {
        Ok(rows)
    }
}

async fn fetch() -> Result<Vec<(String, Price)>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let r = client.get(URL).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("OpenRouter answered HTTP {}", r.status()));
    }
    let v: serde_json::Value = r.json().await.map_err(|e| e.to_string())?;
    rows_of(&v)
}

/// Use the file's rows now, then fetch when they are a day old (or
/// `force`). A failed fetch keeps whatever was in use.
pub async fn refresh(config_dir: &Path, force: bool) -> Status {
    let cached = load(config_dir);
    if let Some(c) = &cached {
        pricing::set_openrouter_live(c.rows.clone());
    }
    let fetched_ms = cached.as_ref().map(|c| c.fetched_ms);
    let rows = cached.as_ref().map_or(0, |c| c.rows.len());
    if !force && !due(fetched_ms, now_ms()) {
        return Status {
            fetched_ms,
            rows,
            error: None,
        };
    }
    match fetch().await {
        Ok(rows) => {
            let c = Cache {
                fetched_ms: now_ms(),
                rows,
            };
            pricing::set_openrouter_live(c.rows.clone());
            let error = save(config_dir, &c)
                .err()
                .map(|e| format!("could not keep the prices on disk: {e}"));
            Status {
                fetched_ms: Some(c.fetched_ms),
                rows: c.rows.len(),
                error,
            }
        }
        Err(e) => Status {
            fetched_ms,
            rows,
            error: Some(e),
        },
    }
}

/// What the file says now, for Settings.
pub fn status(config_dir: &Path) -> Status {
    let c = load(config_dir);
    Status {
        fetched_ms: c.as_ref().map(|c| c.fetched_ms),
        rows: c.as_ref().map_or(0, |c| c.rows.len()),
        error: None,
    }
}

/// For the life of the process: the file's rows at once, a fetch when they
/// are a day old, checked hourly. The desktop and `nightloom serve` (the
/// away server) each run one; `log` gets a line for each failure.
pub async fn keep_fresh(config_dir: PathBuf, log: impl Fn(&str)) {
    loop {
        let s = refresh(&config_dir, false).await;
        if let Some(e) = &s.error {
            log(&format!("OpenRouter prices not refreshed: {e}"));
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_old_file_is_due_and_a_fresh_one_is_not() {
        let now = 10 * MAX_AGE_MS;
        assert!(due(None, now));
        assert!(!due(Some(now - MAX_AGE_MS + 1), now));
        assert!(due(Some(now - MAX_AGE_MS), now));
        // A clock that went back: fetch rather than trust it.
        assert!(due(Some(now + 5), now));
    }

    #[test]
    fn the_file_round_trips_and_a_bad_one_is_none() {
        let d = std::env::temp_dir().join(format!("nightloom-orp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(load(&d), None);
        let reply: serde_json::Value = serde_json::from_str(
            r#"{"data":[{"id":"a/b","pricing":{"prompt":"0.000001","completion":"0.000002"}}]}"#,
        )
        .unwrap();
        let c = Cache {
            fetched_ms: 5,
            rows: rows_of(&reply).unwrap(),
        };
        save(&d, &c).unwrap();
        assert_eq!(load(&d), Some(c));
        assert_eq!(status(&d).rows, 1);
        std::fs::write(d.join(FILE), "{broken").unwrap();
        assert_eq!(load(&d), None);
        assert!(rows_of(&serde_json::json!({"data": []})).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
