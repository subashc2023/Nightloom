//! `/api/sync/warm/*`: the away server's half of keeping Mac chats warm
//! while the Mac is closed (nightshift item 1063b; [`crate::fly_warm`],
//! [`crate::fly_warm_server`]).
//!
//! Merged beside [`super::sync_routes`] inside the bearer layer, on a host
//! with a sync home only (`serve`); on the desktop the router is empty and
//! every path is the API's 404 — which the Mac reads as "an older server"
//! ([`crate::fly_warm::server_is_old`]).
//!
//! | Route | What |
//! |---|---|
//! | `POST /sync/warm/kit` | [`crate::fly_warm::KitPut`] → [`crate::fly_warm::KitNeed`] |
//! | `PUT /sync/warm/files/{chat}/{kind}/{*rel}` | one kit file, its SHA-256 in `x-nightloom-sha256` |
//! | `POST /sync/warm/touch` | [`crate::fly_warm::Touch`]: the Mac's own ping read the cache |
//! | `POST /sync/warm/claim` | [`crate::fly_warm::Claim`] → [`crate::fly_warm::Claimed`]: may the Mac ping this chat now |
//! | `POST /sync/warm/release` | [`crate::fly_warm::Release`]: these chats are the Mac's alone |
//! | `POST /sync/warm/here` | the Mac's heartbeat → [`crate::fly_warm::Here`] |
//!
//! A refusal: the server's switch off → 503, a wrong request → 400, no
//! room → 507. Every request marks the Mac as heard from
//! ([`crate::sync::lease::mac_seen`]), as the sync routes do: that is what
//! keeps the server from pinging while the Mac is here.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{post, put};

use super::sync_routes::{FILE_LIMIT, MANIFEST_LIMIT};
use crate::fly_warm::{FileKind, KitNeed, KitPut, Release, Touch};
use crate::fly_warm_server::{FlyWarm, Refuse};
use crate::sync::{SHA_HEADER, SyncServer};

/// The `claude` binary the routes' server is made with when `serve` has
/// not made it first ([`crate::fly_warm_server::of`] keeps the first).
const DEFAULT_BINARY: &str = "claude";

/// The warm routes over `sync`'s home, or none without a sync home.
pub fn router<S>(sync: Option<Arc<SyncServer>>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let Some(sync) = sync else {
        return Router::new();
    };
    Router::new()
        .route(
            "/sync/warm/kit",
            post(kit).layer(DefaultBodyLimit::max(MANIFEST_LIMIT)),
        )
        .route(
            "/sync/warm/files/{chat}/{kind}/{*rel}",
            put(file).layer(DefaultBodyLimit::max(FILE_LIMIT)),
        )
        .route("/sync/warm/touch", post(touch))
        .route("/sync/warm/claim", post(claim))
        .route("/sync/warm/release", post(release))
        .route("/sync/warm/here", post(here))
        .route_layer(axum::middleware::from_fn_with_state(sync.clone(), heard))
        .with_state(sync)
}

/// Item 781: any sync request is the Mac awake (as `sync_routes`' own).
async fn heard(
    State(sync): State<Arc<SyncServer>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    crate::sync::lease::mac_seen(sync.layout().home(), chrono::Utc::now());
    next.run(req).await
}

fn warm(sync: &SyncServer) -> Arc<FlyWarm> {
    crate::fly_warm_server::of(sync.layout().home(), DEFAULT_BINARY)
}

fn refused(r: &Refuse) -> Response {
    let status = match r {
        Refuse::Off => StatusCode::SERVICE_UNAVAILABLE,
        Refuse::Bad(_) => StatusCode::BAD_REQUEST,
        Refuse::Full(_) => StatusCode::INSUFFICIENT_STORAGE,
    };
    (status, r.to_string()).into_response()
}

/// Run the file work off the runtime.
async fn blocking<T, F>(f: F) -> Result<T, Box<Response>>
where
    F: FnOnce() -> Result<T, Refuse> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(r)) => Err(Box::new(refused(&r))),
        Err(e) => Err(Box::new(
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("the task failed: {e}"),
            )
                .into_response(),
        )),
    }
}

async fn kit(State(sync): State<Arc<SyncServer>>, Json(put): Json<KitPut>) -> Response {
    let w = warm(&sync);
    match blocking(move || w.accept(put.kit, put.rearm)).await {
        Ok(need) => Json(KitNeed { need }).into_response(),
        Err(r) => *r,
    }
}

async fn file(
    State(sync): State<Arc<SyncServer>>,
    Path((chat, kind, rel)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(sha) = headers
        .get(SHA_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
    else {
        return (StatusCode::BAD_REQUEST, format!("{SHA_HEADER} is missing")).into_response();
    };
    let Some(kind) = FileKind::parse(&kind) else {
        return (StatusCode::BAD_REQUEST, "not a kit file's kind").into_response();
    };
    let w = warm(&sync);
    match blocking(move || w.put(&chat, kind, &rel, &sha, &body)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(r) => *r,
    }
}

async fn touch(State(sync): State<Arc<SyncServer>>, Json(t): Json<Touch>) -> Response {
    let w = warm(&sync);
    if !w.enabled() {
        return refused(&Refuse::Off);
    }
    match blocking(move || {
        w.touch(&t.chat, t.reply_sent_ms, t.touched_ms);
        Ok(())
    })
    .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(r) => *r,
    }
}

async fn claim(
    State(sync): State<Arc<SyncServer>>,
    Json(c): Json<crate::fly_warm::Claim>,
) -> Response {
    let w = warm(&sync);
    if !w.enabled() {
        return refused(&Refuse::Off);
    }
    let now = chrono::Utc::now().timestamp_millis();
    match blocking(move || Ok(w.claim(&c.chat, now))).await {
        Ok(ok) => Json(crate::fly_warm::Claimed { ok }).into_response(),
        Err(r) => *r,
    }
}

async fn release(State(sync): State<Arc<SyncServer>>, Json(r): Json<Release>) -> Response {
    let w = warm(&sync);
    // A release is always taken, switch or not: it only removes.
    match blocking(move || {
        w.release(&r.chats);
        Ok(())
    })
    .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(r) => *r,
    }
}

async fn here(State(sync): State<Arc<SyncServer>>) -> Response {
    let w = warm(&sync);
    match blocking(move || Ok(w.here())).await {
        Ok(h) => Json(h).into_response(),
        Err(r) => *r,
    }
}
