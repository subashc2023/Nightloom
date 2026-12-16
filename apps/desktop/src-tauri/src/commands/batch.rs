//! The batches a chat started (nightshift item 1278b): the rows the chat
//! and its asides show, Stop, and "its end was told". The registry is the
//! service's (`nightloom_service::batch::runs`); these only read and write
//! it, off the main thread.

use nightloom_service::batch::runs;

fn dir() -> Result<std::path::PathBuf, String> {
    nightloom_service::project::config_dir()
        .map(|c| c.join(runs::DIR))
        .ok_or_else(|| "no config folder".to_string())
}

/// Every registered batch, oldest first — every chat's: the one app-wide
/// watch (`batchRuns.svelte.ts`) tells each chat's end, open or not, and each
/// transcript line shows only its own. Stop is scoped ([`batch_stop`]).
#[tauri::command]
pub(crate) async fn batch_runs() -> Result<Vec<runs::Row>, String> {
    let dir = dir()?;
    tokio::task::spawn_blocking(move || runs::list(&dir))
        .await
        .map_err(|e| e.to_string())
}

/// Ask a batch to send no more rows; rows in flight finish. Only a run of
/// the asking chat (`chat`, and with `aside` only that aside's) is stopped;
/// another chat's reads as no such batch (1278c).
#[tauri::command]
pub(crate) async fn batch_stop(
    id: String,
    chat: String,
    aside: Option<String>,
) -> Result<String, String> {
    let dir = dir()?;
    tokio::task::spawn_blocking(move || {
        runs::stop_for(
            &dir,
            &id,
            runs::Scope {
                chat: &chat,
                aside: aside.as_deref(),
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A batch's end was told (banner and push): never again for this run.
#[tauri::command]
pub(crate) async fn batch_notified(id: String) -> Result<(), String> {
    let dir = dir()?;
    tokio::task::spawn_blocking(move || runs::mark_notified(&dir, &id))
        .await
        .map_err(|e| e.to_string())?
}
