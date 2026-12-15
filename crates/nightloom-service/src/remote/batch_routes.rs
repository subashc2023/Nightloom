//! `GET /api/batches` and `POST /api/batches/{id}/stop` (nightshift item
//! 1278b): the batches a chat started, for the phone's chat and aside rows,
//! and their Stop — the same registry the Mac reads
//! ([`crate::batch::runs`]), on the host's config folder. Behind the bearer
//! check like every `/api` route.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::http::StatusCode;
use axum::routing::{get, post};

use super::Shared;
use crate::batch::runs;

pub(super) fn router() -> Router<Arc<Shared>> {
    Router::new()
        .route("/batches", get(list))
        .route("/batches/{id}/stop", post(stop))
}

fn dir() -> Option<std::path::PathBuf> {
    crate::project::config_dir().map(|c| c.join(runs::DIR))
}

async fn list() -> Json<Vec<runs::Row>> {
    let rows = match dir() {
        Some(d) => tokio::task::spawn_blocking(move || runs::list(&d))
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };
    Json(rows)
}

async fn stop(Path(id): Path<String>) -> Result<Json<String>, (StatusCode, String)> {
    let d = dir().ok_or((StatusCode::NOT_FOUND, "no config folder".to_string()))?;
    tokio::task::spawn_blocking(move || runs::stop(&d, &id))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(Json)
        .map_err(|e| (StatusCode::NOT_FOUND, e))
}
