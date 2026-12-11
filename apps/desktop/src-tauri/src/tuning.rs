//! Settings → Tuning (nightshift item 1246): his tuning values, their
//! defaults, and how fresh OpenRouter's fetched prices are. The values
//! live in `nightloom_service::tuning`; every user reads them at use time,
//! so a save here takes effect with no build and no restart.

use nightloom_service::openrouter_prices;
use nightloom_service::tuning::{self, Tuning};
use std::path::PathBuf;

fn config_dir() -> Option<PathBuf> {
    nightloom_service::project::config_dir()
}

#[derive(serde::Serialize)]
pub struct TuningReply {
    values: Tuning,
    defaults: Tuning,
    prices: openrouter_prices::Status,
    /// Words when `tuning.json` exists but cannot be read (his values are not in use).
    error: Option<String>,
}

fn reply() -> TuningReply {
    let dir = config_dir();
    TuningReply {
        values: tuning::load(dir.as_deref()),
        defaults: Tuning::default(),
        prices: dir
            .as_deref()
            .map(openrouter_prices::status)
            .unwrap_or_default(),
        error: tuning::read_error(dir.as_deref()),
    }
}

#[tauri::command]
pub async fn tuning_get() -> Result<TuningReply, String> {
    Ok(reply())
}

/// Save his values; refused in words (nothing written) when one is out of
/// range.
#[tauri::command]
pub async fn tuning_set(values: Tuning) -> Result<TuningReply, String> {
    let dir = config_dir().ok_or("no config folder")?;
    tuning::save(&dir, &values)?;
    Ok(reply())
}

/// Fetch OpenRouter's prices now, whatever their age.
#[tauri::command]
pub async fn tuning_refresh_prices() -> Result<TuningReply, String> {
    let dir = config_dir().ok_or("no config folder")?;
    let s = openrouter_prices::refresh(&dir, true).await;
    let mut r = reply();
    r.prices.error = s.error;
    Ok(r)
}

/// From app start, for the app's life: OpenRouter's prices from the file at
/// once, fetched again when a day old.
pub fn watch() {
    if let Some(dir) = config_dir() {
        tauri::async_runtime::spawn(openrouter_prices::keep_fresh(dir, |line| {
            crate::wake::log("openrouter-prices", line)
        }));
    }
}
