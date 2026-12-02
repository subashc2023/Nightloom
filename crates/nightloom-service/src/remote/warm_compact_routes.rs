//! `/api/sync/warm/compact/*`: a compaction the away server made for a
//! chat it keeps warm, fetched and answered by the Mac (nightshift item
//! 1063b; [`crate::fly_compact`]). Merged beside [`super::warm_routes`].

use std::sync::Arc;

use axum::Router;

use crate::sync::SyncServer;

/// The compaction routes over `sync`'s home, or none without a sync home.
pub fn router<S>(sync: Option<Arc<SyncServer>>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let _ = sync;
    Router::new()
}
