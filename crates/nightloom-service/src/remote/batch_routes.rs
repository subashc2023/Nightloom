//! `GET /api/batches?chat=<id>` and `POST /api/batches/{id}/stop?chat=<id>`
//! (nightshift item 1278b): the batches a chat started, for the phone's chat
//! and aside rows, and their Stop — the same registry the Mac reads
//! ([`crate::batch::runs`]), on the host's config folder. Behind the bearer
//! check like every `/api` route.
//!
//! **Scoped to the chat (1278c).** Both take the chat (and, optionally, one
//! of its asides' keys as `aside`): the list holds only that chat's runs and
//! its asides', and Stop refuses another chat's run as "no such batch". No
//! chat is a 400 — never every chat's runs.

use std::path::Path;
use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{Path as UrlPath, RawQuery};
use axum::http::StatusCode;
use axum::routing::{get, post};

use super::Shared;
use super::api::query_param;
use crate::batch::runs;

pub(super) fn router() -> Router<Arc<Shared>> {
    Router::new()
        .route("/batches", get(list))
        .route("/batches/{id}/stop", post(stop))
}

fn dir() -> Option<std::path::PathBuf> {
    crate::project::config_dir().map(|c| c.join(runs::DIR))
}

type Refusal = (StatusCode, String);

/// The caller's chat and aside from the query; no chat is refused.
fn place(query: Option<&str>) -> Result<(String, Option<String>), Refusal> {
    let ok = |v: Option<String>| v.filter(|v| crate::store::is_log_id(v));
    let chat = ok(query_param(query, "chat")).ok_or((
        StatusCode::BAD_REQUEST,
        "chat needed: a chat lists and stops only its own batches".to_string(),
    ))?;
    Ok((chat, ok(query_param(query, "aside"))))
}

/// The list for a query, on a registry folder (the route's body, testable).
fn list_in(dir: &Path, query: Option<&str>) -> Result<Vec<runs::Row>, Refusal> {
    let (chat, aside) = place(query)?;
    Ok(runs::list_for(
        dir,
        runs::Scope {
            chat: &chat,
            aside: aside.as_deref(),
        },
    ))
}

/// Stop for a query, on a registry folder (the route's body, testable).
fn stop_in(dir: &Path, id: &str, query: Option<&str>) -> Result<String, Refusal> {
    let (chat, aside) = place(query)?;
    runs::stop_for(
        dir,
        id,
        runs::Scope {
            chat: &chat,
            aside: aside.as_deref(),
        },
    )
    .map_err(|e| (StatusCode::NOT_FOUND, e))
}

async fn list(RawQuery(query): RawQuery) -> Result<Json<Vec<runs::Row>>, Refusal> {
    let Some(d) = dir() else {
        // No config folder, so no registry: no runs — but no chat is still refused.
        place(query.as_deref())?;
        return Ok(Json(Vec::new()));
    };
    tokio::task::spawn_blocking(move || list_in(&d, query.as_deref()))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(Json)
}

async fn stop(
    UrlPath(id): UrlPath<String>,
    RawQuery(query): RawQuery,
) -> Result<Json<String>, Refusal> {
    let d = dir().ok_or((StatusCode::NOT_FOUND, "no config folder".to_string()))?;
    tokio::task::spawn_blocking(move || stop_in(&d, &id, query.as_deref()))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(Json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::runs::{Place, id_of, register};
    use crate::batch::side_file;
    use std::path::PathBuf;

    /// A registry with one running run per place, each with a progress
    /// file whose pid is this test's own (alive). Returns (registry, outs).
    fn registry(places: &[(&str, Option<&str>)]) -> (PathBuf, Vec<PathBuf>) {
        let d = std::env::temp_dir().join(format!("nl-batch-r-{}", uuid::Uuid::new_v4().simple()));
        let reg = d.join("batches");
        let mut outs = Vec::new();
        for (i, (chat, aside)) in places.iter().enumerate() {
            let out = d.join(format!("rows{i}.out.jsonl"));
            register(&reg, &out, &Place::of(Some(chat), *aside)).unwrap();
            let progress = serde_json::json!({
                "state": "running", "pid": std::process::id(), "out": out,
                "model": "plan:fake", "rows": 2, "to_ask": 2, "asked": 0,
                "answered": 0, "errors": 0, "not_asked": 0, "spent_usd": 0.0,
                "file_spent_usd": 0.0, "estimate_usd": null, "max_usd": 1.0,
                "started": format!("2026-12-15T16:0{i}:00-08:00"),
                "updated": "2026-12-15T16:30:00-08:00",
                "stop_reason": null, "last_error": null
            });
            std::fs::write(
                side_file(&out, "progress.json"),
                serde_json::to_vec(&progress).unwrap(),
            )
            .unwrap();
            outs.push(out);
        }
        (reg, outs)
    }

    fn stopped(out: &Path) -> bool {
        side_file(out, "stop").exists()
    }

    #[test]
    fn a_chat_lists_only_its_own_runs_and_its_asides() {
        let (reg, _) = registry(&[("chat-a", None), ("chat-a", Some("u1")), ("chat-b", None)]);
        let rows = list_in(&reg, Some("chat=chat-a")).unwrap();
        let places: Vec<_> = rows
            .iter()
            .map(|r| (r.chat.as_str(), r.aside.as_deref()))
            .collect();
        assert_eq!(places, vec![("chat-a", None), ("chat-a", Some("u1"))]);
        let rows = list_in(&reg, Some("chat=chat-a&aside=u1")).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].aside.as_deref(), Some("u1"));
        let rows = list_in(&reg, Some("chat=chat-b")).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].chat, "chat-b");
    }

    #[test]
    fn no_chat_lists_nothing_and_stops_nothing() {
        let (reg, outs) = registry(&[("chat-a", None)]);
        assert_eq!(list_in(&reg, None).unwrap_err().0, StatusCode::BAD_REQUEST);
        assert_eq!(
            list_in(&reg, Some("chat=../x")).unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        let id = id_of(&outs[0]);
        assert_eq!(
            stop_in(&reg, &id, None).unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        assert!(!stopped(&outs[0]));
    }

    #[test]
    fn a_chat_cannot_stop_another_chats_run() {
        let (reg, outs) = registry(&[("chat-a", None), ("chat-a", Some("u1")), ("chat-b", None)]);
        let (a, a_aside, b) = (id_of(&outs[0]), id_of(&outs[1]), id_of(&outs[2]));
        // Chat A asks to stop B's run: no such batch, nothing written.
        let e = stop_in(&reg, &b, Some("chat=chat-a")).unwrap_err();
        assert_eq!(e.0, StatusCode::NOT_FOUND);
        assert!(!stopped(&outs[2]));
        // An aside can stop neither its chat's own run nor another aside's.
        assert!(stop_in(&reg, &a, Some("chat=chat-a&aside=u2")).is_err());
        assert!(stop_in(&reg, &a_aside, Some("chat=chat-a&aside=u2")).is_err());
        assert!(!stopped(&outs[0]) && !stopped(&outs[1]));
        // Its own: stopped. A chat may stop its asides' runs (the phone's aside sheet).
        stop_in(&reg, &b, Some("chat=chat-b")).unwrap();
        assert!(stopped(&outs[2]));
        stop_in(&reg, &a_aside, Some("chat=chat-a")).unwrap();
        assert!(stopped(&outs[1]));
        stop_in(&reg, &a, Some("chat=chat-a&aside=")).unwrap();
        assert!(stopped(&outs[0]));
    }
}
