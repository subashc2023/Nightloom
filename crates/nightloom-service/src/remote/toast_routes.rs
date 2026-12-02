//! `POST /api/toast-log` (nightshift item 1075): the phone page's toasts,
//! written to the same two files as the Mac's ([`crate::toast_log`]) with
//! `source: "phone"`, so a toast that vanished on the phone can be read
//! back on the Mac (the bell's Toasts tab, or the files). Behind the bearer
//! check like every `/api` route; the text is cut to the log's limit.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::http::StatusCode;
use axum::routing::post;
use serde::Deserialize;

use super::Shared;
use crate::toast_log::{self, Kind};

pub(super) fn router() -> Router<Arc<Shared>> {
    Router::new().route("/toast-log", post(log))
}

#[derive(Debug, Deserialize)]
struct PhoneToast {
    text: String,
    /// `error` or `info`; absent, the words decide.
    #[serde(default)]
    kind: Option<String>,
}

async fn log(Json(t): Json<PhoneToast>) -> StatusCode {
    let kind = match t.kind.as_deref() {
        Some("error") => Some(Kind::Error),
        Some("info") => Some(Kind::Info),
        _ => None,
    };
    let _ = tokio::task::spawn_blocking(move || toast_log::log(&t.text, kind, "phone", None)).await;
    StatusCode::NO_CONTENT
}
