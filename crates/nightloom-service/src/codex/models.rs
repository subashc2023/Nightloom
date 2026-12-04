//! The ChatGPT models the picker offers (item 1120): the app-server's own
//! `model/list`, asked through a short-lived [`Client`] and cached in
//! memory and in `~/.nightloom/codex-models.json`, so the picker opens
//! without starting a process and still has a list while Codex is signed
//! out.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::client::{Client, ClientError, ClientInfo};
use super::status;

/// The cache's name under the Nightloom home.
pub const FILE: &str = "codex-models.json";

/// How long the file is believed before the list is asked for again.
const FRESH_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// How long `model/list` may take.
const LIST_LIMIT: Duration = Duration::from_secs(30);

/// One model as the picker shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodexModel {
    pub id: String,
    pub display_name: String,
    pub default_effort: Option<String>,
    pub efforts: Vec<String>,
    pub is_default: bool,
}

/// `model/list`'s `data`, hidden models left out. An entry without an id
/// is dropped; a missing display name is the id.
pub fn parse_models(result: &Value) -> Vec<CodexModel> {
    let text = |v: &Value, key: &str| {
        v.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    result
        .get("data")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter(|m| m.get("hidden").and_then(Value::as_bool) != Some(true))
                .filter_map(|m| {
                    let id = text(m, "id").or_else(|| text(m, "model"))?;
                    Some(CodexModel {
                        display_name: text(m, "displayName").unwrap_or_else(|| id.clone()),
                        id,
                        default_effort: text(m, "defaultReasoningEffort"),
                        efforts: m
                            .get("supportedReasoningEfforts")
                            .and_then(Value::as_array)
                            .map(|e| {
                                e.iter()
                                    .filter_map(|x| {
                                        x.as_str()
                                            .map(String::from)
                                            .or_else(|| text(x, "reasoningEffort"))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                        is_default: m.get("isDefault").and_then(Value::as_bool) == Some(true),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Ask a fresh app-server for its models and let it go.
pub async fn fetch(binary: &Path) -> Result<Vec<CodexModel>, ClientError> {
    let client = Client::spawn(binary, &["app-server"], None, &ClientInfo::nightloom()).await?;
    let mut all = Vec::new();
    let mut cursor: Option<String> = None;
    // A handful of pages at most: the list is a picker's.
    for _ in 0..10 {
        let mut params = json!({ "limit": 100, "includeHidden": false });
        if let Some(c) = &cursor {
            params["cursor"] = json!(c);
        }
        let page = client
            .request_within("model/list", params, LIST_LIMIT)
            .await?;
        all.extend(parse_models(&page));
        cursor = page
            .get("nextCursor")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
            .map(String::from);
        if cursor.is_none() {
            break;
        }
    }
    Ok(all)
}

/// The cache file: `<Nightloom home>/codex-models.json`.
pub fn cache_path() -> Option<PathBuf> {
    crate::project::config_dir().map(|d| d.join(FILE))
}

fn read_cache(path: &Path) -> Option<Vec<CodexModel>> {
    let text = std::fs::read_to_string(path).ok()?;
    let list: Vec<CodexModel> = serde_json::from_str(&text).ok()?;
    (!list.is_empty()).then_some(list)
}

fn write_cache(path: &Path, models: &[CodexModel]) {
    let Ok(text) = serde_json::to_string_pretty(models) else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Whole or not at all: a reader never sees half a list.
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn is_fresh(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| SystemTime::now().duration_since(at).ok())
        .is_some_and(|age| age < FRESH_FOR)
}

/// The list held in memory, with the cache file it belongs to.
static MEMORY: Mutex<Option<(PathBuf, Vec<CodexModel>)>> = Mutex::new(None);

fn remembered(path: &Path) -> Option<Vec<CodexModel>> {
    let held = MEMORY.lock().unwrap_or_else(|p| p.into_inner());
    held.as_ref()
        .filter(|(p, _)| p == path)
        .map(|(_, m)| m.clone())
}

fn remember(path: &Path, models: &[CodexModel]) {
    *MEMORY.lock().unwrap_or_else(|p| p.into_inner()) = Some((path.to_path_buf(), models.to_vec()));
}

/// The models to offer. Without `force`: the list in memory, else a fresh
/// file's; otherwise (or with `force`) the app-server is asked and the
/// answer cached. When asking fails, the last list known is the answer;
/// with none, the error is a sentence — not installed (with the install
/// hint), signed out, or what the server said.
pub async fn models(
    configured: &str,
    force: bool,
    cache: Option<&Path>,
) -> Result<Vec<CodexModel>, String> {
    if !force && let Some(path) = cache {
        if let Some(list) = remembered(path) {
            return Ok(list);
        }
        if is_fresh(path)
            && let Some(list) = read_cache(path)
        {
            remember(path, &list);
            return Ok(list);
        }
    }
    let stale = || cache.and_then(|p| remembered(p).or_else(|| read_cache(p)));
    let Some(binary) = status::find_binary(configured) else {
        return stale().ok_or_else(|| status::not_installed(configured));
    };
    match fetch(&binary).await {
        Ok(list) if !list.is_empty() => {
            if let Some(path) = cache {
                write_cache(path, &list);
                remember(path, &list);
            }
            Ok(list)
        }
        Ok(_) => stale().ok_or_else(|| "Codex listed no models for this account.".to_string()),
        Err(e) => {
            if let Some(list) = stale() {
                return Ok(list);
            }
            Err(match e {
                ClientError::NotFound(_) => status::not_installed(configured),
                // Signed out is the usual reason a list is refused: ask the
                // CLI (its exit code) before repeating the server's words.
                _ if status::signed_in(&binary).await == Some(false) => {
                    status::SIGNED_OUT.to_string()
                }
                other => format!("Codex could not list its models: {other}"),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_parses_and_leaves_hidden_models_out() {
        let list = parse_models(&json!({"data": [
            {"id": "gpt-a", "model": "gpt-a", "displayName": "GPT A", "hidden": false,
             "defaultReasoningEffort": "medium",
             "supportedReasoningEfforts": [{"reasoningEffort": "low", "description": "d"}, {"reasoningEffort": "medium"}],
             "isDefault": true},
            {"id": "gpt-b"},
            {"id": "gpt-hidden", "hidden": true},
            {"displayName": "no id"}],
            "nextCursor": null}));
        assert_eq!(
            list,
            vec![
                CodexModel {
                    id: "gpt-a".into(),
                    display_name: "GPT A".into(),
                    default_effort: Some("medium".into()),
                    efforts: vec!["low".into(), "medium".into()],
                    is_default: true,
                },
                CodexModel {
                    id: "gpt-b".into(),
                    display_name: "gpt-b".into(),
                    default_effort: None,
                    efforts: vec![],
                    is_default: false,
                },
            ]
        );
        assert!(parse_models(&json!({})).is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_model_list_is_asked_once_then_read_from_its_cache() {
        let fake = super::super::testkit::Fake::new("plain");
        let binary = fake.binary.display().to_string();
        let cache = fake.dir.join("codex-models.json");
        let list = models(&binary, false, Some(&cache)).await.expect("a list");
        assert_eq!(
            list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["gpt-fake-large", "gpt-fake-mini"]
        );
        assert!(list[0].is_default);
        assert_eq!(list[0].efforts, ["low", "medium", "high"]);
        assert_eq!(read_cache(&cache).as_deref(), Some(list.as_slice()));
        let asked = |f: &super::super::testkit::Fake| {
            f.calls()
                .iter()
                .filter(|c| c["method"] == "model/list")
                .count()
        };
        assert_eq!(asked(&fake), 1);

        // Again: from memory, no process. With memory gone: from the file.
        assert_eq!(models(&binary, false, Some(&cache)).await.unwrap(), list);
        *MEMORY.lock().unwrap() = None;
        assert_eq!(models(&binary, false, Some(&cache)).await.unwrap(), list);
        assert_eq!(asked(&fake), 1);

        // Forced: asked again.
        assert_eq!(models(&binary, true, Some(&cache)).await.unwrap(), list);
        assert_eq!(asked(&fake), 2);

        // A refused list with a cache: the last list known, even when forced.
        fake.set("list_refused");
        assert_eq!(models(&binary, true, Some(&cache)).await.unwrap(), list);
        // The real server (0.173.0) lists its models signed out.
        fake.set("signed_out");
        assert_eq!(models(&binary, true, Some(&cache)).await.unwrap(), list);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn with_nothing_cached_the_failure_is_a_sentence() {
        let fake = super::super::testkit::Fake::new("list_refused");
        let cache = fake.dir.join("codex-models.json");
        let err = models(&fake.binary.display().to_string(), false, Some(&cache))
            .await
            .unwrap_err();
        assert_eq!(err, status::SIGNED_OUT);
        assert!(!cache.exists());

        let missing = fake.dir.join("no-codex").display().to_string();
        let err = models(&missing, false, Some(&cache)).await.unwrap_err();
        assert!(err.contains("is not installed"), "{err}");
        assert!(err.contains("npm install -g @openai/codex"), "{err}");
    }
}
