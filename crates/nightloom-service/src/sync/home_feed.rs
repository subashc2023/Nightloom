//! Item 1179f: Home's feed rows (`home/feed.jsonl`) flow both ways on the
//! Mac's sync pass, beside the scan pages ([`super::home_pages`]). A row
//! the away server wrote (its scan, a job that failed there, a question a
//! phone chat asked) reached only the phone's Home; the Mac's rows never
//! reached the phone.
//!
//! Down: the server's rows the Mac lacks are appended to the Mac's feed.
//! Up: the Mac's rows the server lacks are sent and appended there. Rows
//! carry no id, so a row is its own id ([`crate::home::row_key`]): the
//! same row is never written twice, two machines' rows for one day (each
//! its own scan row) are both kept and read in time order. Nothing is
//! ever rewritten or dropped on either side ([`crate::home::merge_rows`]).

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Client;
use crate::home::{self, FeedRow};

/// The server's answer to a sent batch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub added: usize,
}

/// What a pass did with the feed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct FeedReport {
    /// Server rows added to the Mac's feed.
    pub down: usize,
    /// Mac rows the server added.
    pub up: usize,
}

/// The Mac's half: take the server's rows the Mac lacks, send the Mac's
/// rows the server lacks. `config` is the Mac's config folder.
pub async fn exchange(client: &Client, config: &Path) -> Result<FeedReport, String> {
    let theirs: Vec<FeedRow> = client.get_json("home/feed").await?;
    let down = home::merge_rows(config, &theirs).map_err(|e| e.to_string())?;
    let known: std::collections::HashSet<String> = theirs.iter().map(home::row_key).collect();
    let send: Vec<FeedRow> = home::read_feed(config)
        .into_iter()
        .filter(|r| !known.contains(&home::row_key(r)))
        .collect();
    let up = if send.is_empty() {
        0
    } else {
        client
            .post_json::<_, Added>("home/feed", &send)
            .await?
            .added
    };
    Ok(FeedReport { down, up })
}
