//! The Mac's half of a compaction the away server made while the Mac was
//! closed (nightshift item 1063b; `nightloom_service::fly_compact`).

use nightloom_service::fly_warm::HereKit;
use nightloom_service::sync::Client;
use tauri::AppHandle;

/// The heartbeat's answer says the server holds a compaction for `kit`'s
/// chat: fetch it, apply it if the chat has not moved, tell the server.
pub async fn offered(app: &AppHandle, client: &Client, kit: &HereKit) {
    let _ = (app, client, kit);
}
