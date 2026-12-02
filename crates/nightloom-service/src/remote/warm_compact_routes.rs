//! `/api/sync/warm/compact/*`: a compaction the away server made for a
//! chat it keeps warm, fetched and answered by the Mac (nightshift item
//! 1063b; [`crate::fly_compact`]). Merged beside [`super::warm_routes`].
//!
//! | Route | What |
//! |---|---|
//! | `GET /sync/warm/compact/{chat}` | the held kit's [`crate::fly_compact::FlyResult`], until taken; 404 with none |
//! | `POST /sync/warm/compact/{chat}/taken` | [`crate::fly_compact::Taken`]: applied or discarded, offered no more |
//!
//! The server's switch off → 503; a `taken` for another compaction → 400.
//! Every request marks the Mac as heard from, as the warm routes do.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};

use crate::fly_compact::{self, Taken};
use crate::fly_warm_server::{FlyWarm, Refuse};
use crate::sync::SyncServer;

/// The compaction routes over `sync`'s home, or none without a sync home.
pub fn router<S>(sync: Option<Arc<SyncServer>>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let Some(sync) = sync else {
        return Router::new();
    };
    Router::new()
        .route("/sync/warm/compact/{chat}", get(offer))
        .route("/sync/warm/compact/{chat}/taken", post(taken))
        .route_layer(axum::middleware::from_fn_with_state(sync.clone(), heard))
        .with_state(sync)
}

/// Item 781: any sync request is the Mac awake (as `warm_routes`' own).
async fn heard(
    State(sync): State<Arc<SyncServer>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    crate::sync::lease::mac_seen(sync.layout().home(), chrono::Utc::now());
    next.run(req).await
}

fn warm(sync: &SyncServer) -> Arc<FlyWarm> {
    crate::fly_warm_server::of(sync.layout().home(), "claude")
}

fn off() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, Refuse::Off.to_string()).into_response()
}

fn failed(e: impl std::fmt::Display) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("the task failed: {e}"),
    )
        .into_response()
}

async fn offer(State(sync): State<Arc<SyncServer>>, Path(chat): Path<String>) -> Response {
    let w = warm(&sync);
    if !w.enabled() {
        return off();
    }
    let now = chrono::Utc::now().timestamp_millis();
    match tokio::task::spawn_blocking(move || fly_compact::offer(&w, &chat, now)).await {
        Ok(Some(r)) => Json(r).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "no compaction waiting for this chat").into_response(),
        Err(e) => failed(e),
    }
}

async fn taken(
    State(sync): State<Arc<SyncServer>>,
    Path(chat): Path<String>,
    Json(t): Json<Taken>,
) -> Response {
    let w = warm(&sync);
    if !w.enabled() {
        return off();
    }
    match tokio::task::spawn_blocking(move || fly_compact::take(&w, &chat, t)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, e).into_response(),
        Err(e) => failed(e),
    }
}
