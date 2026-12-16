//! Item 1305: his approval rules ([`crate::approval_rules`]) on every
//! engine's approval card, not only Claude Code's.
//!
//! A Claude Code chat's calls meet the rules in the Ask position's hook
//! ([`crate::agent::ask::decide_under`]). A ChatGPT (Codex) or Gemini
//! (Antigravity) chat asks through its own app-server request instead
//! (`codex/engine.rs` `ask` and `mcp_approval`, `gemini/engine.rs` `ask`),
//! and Nightloom's own API engine through [`crate::turn`]'s `decide` — and
//! none of them read a rule, so "block `git push --force`" held in Claude
//! chats only. Each of those now asks [`decide`] first, on the call named as
//! Claude Code names it ([`codex_calls`], [`gemini_calls`], [`api_calls`]):
//! a command is `Bash` with its `command`, a file change `Write` (a new
//! file) or `Edit` with its `file_path`, a fetch `WebFetch`, a search
//! `WebSearch`, a connector tool `mcp__server__tool` — the names a rule can
//! hold ([`crate::approval_rules::check`]).
//!
//! **What each answer does, as in the hook.** *Block* refuses the call
//! without a card, in [`crate::approval_rules::blocked_message`]'s words,
//! whoever the approver is (refusing is never the unsafe direction).
//! *Allow* runs it without a card — only where the approver is his own card
//! ([`crate::Approver::follows_rules`]): a job's hold, an incognito chat's
//! every-read card and a council's no-asks policy keep their own answer.
//! *Ask* shows the card even where an "always" answer stood
//! ([`crate::Approver::approve_asked`]), and his "always" is taken as once.
//!
//! **Several subjects, one call.** A Codex file change can touch several
//! files: a block or an ask on any one decides it; an allow needs every one
//! allowed.
//!
//! **Own gates first.** The tools with a gate of their own (a secret, a
//! saved login, the drive hand-back, a folder, the sends, Playwright) never
//! meet a rule, as in the hook: only his answer on their card runs them.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use crate::approval_rules::{self, Action, Places};

/// What the rules say about one call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ruled {
    /// No rule matched: the card, as before.
    Card,
    /// An ask rule matched: the card, and no standing "always" answers it.
    Ask,
    /// An allow rule matched every subject: run it unasked (where the
    /// approver follows rules).
    Allow,
    /// A block rule matched: refused, the model told why in these words.
    Block(String),
}

/// The rule files for a chat: its ask directory beside its log, and the
/// every-chat file in the config directory. A chat with no log has only the
/// every-chat rules. A test never reads his real `~/.nightloom` (item 1118):
/// only the test suite's own override.
pub fn places(log: Option<&Path>) -> Places {
    Places {
        all: home(),
        chat: log.and_then(|l| approval_rules::ask_dir_of_log(l).ok()),
    }
}

#[cfg(not(test))]
fn home() -> Option<PathBuf> {
    crate::project::config_dir()
}

#[cfg(test)]
fn home() -> Option<PathBuf> {
    crate::project::config_override()
}

/// Whether `tool` (as Claude Code names it) has a gate of its own that no
/// rule may answer — the same list [`crate::agent::ask::decide_under`]
/// checks before any rule.
pub fn has_own_gate(tool: &str) -> bool {
    use crate::mcp_server::mcp_name;
    tool == mcp_name(crate::tools::add_folder::NAME)
        || tool == mcp_name(crate::secret::TOOL_NAME)
        || tool == mcp_name(crate::home::drive::TOOL)
        || tool == mcp_name(crate::saved_login::TOOL_NAME)
        || super::own_browser::is_playwright(tool)
        || super::send_guard::sends(tool)
}

/// The rules' answer for one call, given as one or more (tool, input) pairs
/// in Claude Code's names.
pub fn decide(places: &Places, calls: &[(String, Value)]) -> Ruled {
    if calls.is_empty() || calls.iter().any(|(tool, _)| has_own_gate(tool)) {
        return Ruled::Card;
    }
    let verdicts: Vec<Option<approval_rules::Rule>> = calls
        .iter()
        .map(|(tool, input)| approval_rules::verdict(places, tool, input))
        .collect();
    let with = |action: Action| {
        verdicts
            .iter()
            .flatten()
            .find(|r| r.action == action)
            .cloned()
    };
    if let Some(rule) = with(Action::Block) {
        return Ruled::Block(approval_rules::blocked_message(&rule));
    }
    if with(Action::Ask).is_some() {
        return Ruled::Ask;
    }
    if verdicts
        .iter()
        .all(|v| v.as_ref().is_some_and(|r| r.action == Action::Allow))
    {
        return Ruled::Allow;
    }
    Ruled::Card
}

/// A Codex approval's call in Claude Code's names: `shell` → `Bash`,
/// `apply_patch` → `Write` (an added file) or `Edit` per changed path, a
/// connector tool (`mcp:server/tool`) → `mcp__server__tool`.
pub fn codex_calls(name: &str, input: &Value) -> Vec<(String, Value)> {
    match name {
        crate::codex::translate::SHELL => vec![("Bash".into(), command_of(input))],
        crate::codex::translate::APPLY_PATCH => {
            let mut calls: Vec<(String, Value)> = input
                .get("changes")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|c| {
                            let path = c.get("path").and_then(Value::as_str)?;
                            let tool = if c.get("kind").and_then(Value::as_str) == Some("add") {
                                "Write"
                            } else {
                                "Edit"
                            };
                            Some((tool.to_string(), json!({ "file_path": path })))
                        })
                        .collect()
                })
                .unwrap_or_default();
            // Gemini's rows name their files as `paths` or `file_path`.
            if calls.is_empty() {
                let paths = input
                    .get("paths")
                    .and_then(Value::as_array)
                    .map(|p| p.iter().filter_map(Value::as_str).collect::<Vec<_>>())
                    .unwrap_or_default();
                let one = input.get("file_path").and_then(Value::as_str);
                for path in paths.into_iter().chain(one) {
                    calls.push(("Edit".into(), json!({ "file_path": path })));
                }
            }
            if calls.is_empty() {
                // No path known: an empty subject, so a rule naming Edit
                // with no text still decides it.
                calls.push(("Edit".into(), json!({ "file_path": "" })));
            }
            calls
        }
        other => match other.strip_prefix("mcp:").and_then(|r| r.split_once('/')) {
            Some((server, tool)) => vec![(format!("mcp__{server}__{tool}"), input.clone())],
            None => vec![(other.to_string(), input.clone())],
        },
    }
}

/// A Gemini (Antigravity) permission request's call in Claude Code's names,
/// as the helper cards already draw it
/// ([`super::cross_drive_agy::card_call`]).
///
/// A request whose call carries no `kind` (only its id) is read from the
/// row already announced: `row` and `row_input`, named as Codex's are.
///
/// Item 1305b: a connector call (agy's `call_mcp_tool`, `rawInput
/// {ServerName, ToolName, Arguments}`) is `mcp__server__tool` with its
/// arguments; a web search (`search_web`, or a `search`/`fetch` call naming
/// a query) is `WebSearch`; a `fetch` naming an address is `WebFetch`.
pub fn gemini_calls(tool_call: &Value, row: &str, row_input: &Value) -> Vec<(String, Value)> {
    let raw = tool_call.get("rawInput").unwrap_or(&Value::Null);
    let field = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| raw.get(*k).and_then(Value::as_str))
            .map(String::from)
    };
    if let (Some(server), Some(tool)) = (field(&["ServerName"]), field(&["ToolName"])) {
        let args = raw.get("Arguments").cloned().unwrap_or_else(|| json!({}));
        return vec![(format!("mcp__{server}__{tool}"), args)];
    }
    let kind = tool_call.get("kind").and_then(Value::as_str);
    let name = tool_call.get("name").and_then(Value::as_str).unwrap_or("");
    let query = field(&["query", "Query"]);
    let url = field(&["url", "Url", "URL"]);
    if name == "search_web"
        || (matches!(kind, Some("search" | "fetch")) && url.is_none() && query.is_some())
    {
        return vec![(
            "WebSearch".into(),
            json!({ "query": query.unwrap_or_default() }),
        )];
    }
    if kind == Some("fetch") {
        let url = url.or_else(|| {
            tool_call
                .get("title")
                .and_then(Value::as_str)
                .map(String::from)
        });
        return vec![("WebFetch".into(), json!({ "url": url.unwrap_or_default() }))];
    }
    if kind.is_none() {
        return codex_calls(row, row_input);
    }
    let (name, input) = super::cross_drive_agy::card_call(tool_call);
    vec![(name, input)]
}

/// Item 1305b: the keys an "always" answer is kept under in Nightloom
/// (never in the CLI, whose session-wide "always" would stop asking — and
/// so stop any later block rule from reaching the call): one per subject,
/// within one thread (`scope`), so a command is remembered as that exact
/// command and a patch as its files.
pub fn always_keys(scope: &str, calls: &[(String, Value)]) -> Vec<String> {
    calls
        .iter()
        .map(|(tool, input)| {
            format!(
                "{scope}\u{1f}{tool}\u{1f}{}",
                approval_rules::subject(tool, input)
            )
        })
        .collect()
}

/// "Always" answers kept for a CLI process's life — as long as the CLI's
/// own session cache would have kept them.
pub type Always = std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>;

/// Whether he already said "always" to every subject of this call.
pub fn kept(always: &Always, keys: &[String]) -> bool {
    let set = always.lock().unwrap_or_else(|p| p.into_inner());
    !keys.is_empty() && keys.iter().all(|k| set.contains(k))
}

/// Keep his "always" for these subjects.
pub fn keep(always: &Always, keys: Vec<String>) {
    always
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .extend(keys);
}

/// Nightloom's own API engine's call ([`crate::turn`]) in Claude Code's
/// names: `bash` → `Bash`, `write_file` → `Write`, `edit_file` → `Edit`,
/// `web_fetch` → `WebFetch`, `web_search` → `WebSearch`; any other tool by
/// its own name.
pub fn api_calls(name: &str, input: &Value) -> Vec<(String, Value)> {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
    let call = match name {
        "bash" => ("Bash".to_string(), json!({ "command": s("command") })),
        "write_file" => ("Write".to_string(), json!({ "file_path": s("path") })),
        "edit_file" => ("Edit".to_string(), json!({ "file_path": s("path") })),
        "web_fetch" => ("WebFetch".to_string(), json!({ "url": s("url") })),
        "web_search" => ("WebSearch".to_string(), json!({ "query": s("query") })),
        other => (other.to_string(), input.clone()),
    };
    vec![call]
}

fn command_of(input: &Value) -> Value {
    json!({ "command": input.get("command").and_then(Value::as_str).unwrap_or("") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approval_rules::{Edit, edit};

    fn with_rules(rules: &[(&str, &str, &str)]) -> (std::path::PathBuf, Places) {
        let dir = std::env::temp_dir().join(format!("nightloom-1305-{}", uuid::Uuid::new_v4()));
        let places = Places {
            all: None,
            chat: Some(dir.clone()),
        };
        for (action, tool, text) in rules {
            edit(
                &places,
                Edit::Add {
                    scope: "chat".into(),
                    action: (*action).into(),
                    tool: (*tool).into(),
                    text: (*text).into(),
                },
            )
            .unwrap();
        }
        (dir, places)
    }

    #[test]
    fn a_block_rule_on_bash_blocks_a_codex_shell_call() {
        let (_d, places) = with_rules(&[("block", "Bash", "git push --force")]);
        let calls = codex_calls(
            "shell",
            &json!({ "command": "git push --force origin main" }),
        );
        assert!(
            matches!(decide(&places, &calls), Ruled::Block(m) if m.contains("git push --force"))
        );
        let calls = codex_calls("shell", &json!({ "command": "git status" }));
        assert_eq!(decide(&places, &calls), Ruled::Card);
    }

    #[test]
    fn a_patch_is_allowed_only_when_every_file_is() {
        let (_d, places) = with_rules(&[("allow", "Edit", "src/"), ("block", "Write", ".env")]);
        let one = json!({ "changes": [{ "path": "src/a.rs", "kind": "update" }] });
        assert_eq!(
            decide(&places, &codex_calls("apply_patch", &one)),
            Ruled::Allow
        );
        let two = json!({ "changes": [
            { "path": "src/a.rs", "kind": "update" },
            { "path": "docs/b.md", "kind": "update" }
        ] });
        assert_eq!(
            decide(&places, &codex_calls("apply_patch", &two)),
            Ruled::Card
        );
        let added = json!({ "changes": [
            { "path": "src/a.rs", "kind": "update" },
            { "path": ".env", "kind": "add" }
        ] });
        assert!(matches!(
            decide(&places, &codex_calls("apply_patch", &added)),
            Ruled::Block(_)
        ));
    }

    #[test]
    fn an_ask_rule_beats_an_allow_and_a_connector_is_named_as_claude_names_it() {
        let (_d, places) = with_rules(&[
            ("allow", "Bash", "git"),
            ("ask", "Bash", "git push"),
            ("block", "mcp__github__*", ""),
        ]);
        let push = codex_calls("shell", &json!({ "command": "git push" }));
        assert_eq!(decide(&places, &push), Ruled::Ask);
        let gh = codex_calls("mcp:github/create_issue", &json!({}));
        assert!(matches!(decide(&places, &gh), Ruled::Block(_)));
    }

    #[test]
    fn a_tool_with_its_own_gate_never_meets_a_rule() {
        let (_d, places) = with_rules(&[("allow", "mcp__nightloom__*", "")]);
        let secret = vec![(
            crate::mcp_server::mcp_name(crate::secret::TOOL_NAME),
            json!({}),
        )];
        assert_eq!(decide(&places, &secret), Ruled::Card);
    }

    #[test]
    fn gemini_connector_search_and_fetch_calls_meet_their_rules() {
        let mcp = json!({ "kind": "other", "name": "call_mcp_tool", "rawInput": {
            "ServerName": "github", "ToolName": "create_issue", "Arguments": { "title": "x" } } });
        assert_eq!(
            gemini_calls(&mcp, "tool", &json!({})),
            vec![(
                "mcp__github__create_issue".to_string(),
                json!({ "title": "x" })
            )]
        );
        let search =
            json!({ "kind": "search", "name": "search_web", "rawInput": { "query": "acp" } });
        assert_eq!(gemini_calls(&search, "tool", &json!({}))[0].0, "WebSearch");
        let fetch = json!({ "kind": "fetch", "rawInput": { "Url": "https://example.com/a" } });
        assert_eq!(
            gemini_calls(&fetch, "tool", &json!({})),
            vec![(
                "WebFetch".to_string(),
                json!({ "url": "https://example.com/a" })
            )]
        );
        let (_d, places) = with_rules(&[
            ("block", "mcp__github__*", ""),
            ("block", "WebFetch", "example.com"),
        ]);
        assert!(matches!(
            decide(&places, &gemini_calls(&mcp, "tool", &json!({}))),
            Ruled::Block(_)
        ));
        assert!(matches!(
            decide(&places, &gemini_calls(&fetch, "tool", &json!({}))),
            Ruled::Block(_)
        ));
        // A secret asked for through agy's connector call keeps its own gate.
        let secret = json!({ "kind": "other", "rawInput": {
            "ServerName": "nightloom", "ToolName": crate::secret::TOOL_NAME } });
        let (_d2, all) = with_rules(&[("allow", "mcp__nightloom__*", "")]);
        assert_eq!(
            decide(&all, &gemini_calls(&secret, "tool", &json!({}))),
            Ruled::Card
        );
    }

    #[test]
    fn an_always_is_kept_per_exact_subject_and_thread() {
        let always = Always::default();
        let push = codex_calls("shell", &json!({ "command": "git push" }));
        keep(&always, always_keys("t1", &push));
        assert!(kept(&always, &always_keys("t1", &push)));
        assert!(!kept(&always, &always_keys("t2", &push)));
        let force = codex_calls("shell", &json!({ "command": "git push --force" }));
        assert!(!kept(&always, &always_keys("t1", &force)));
    }

    #[test]
    fn gemini_and_api_calls_are_named_as_claude_names_them() {
        let call = json!({ "kind": "execute", "title": "rm -rf build", "rawInput": {} });
        let calls = gemini_calls(&call, "tool", &json!({}));
        assert_eq!(calls[0].0, "Bash");
        assert_eq!(calls[0].1["command"], "rm -rf build");
        // Only the id in the request: the announced row decides.
        let bare = json!({ "toolCallId": "t1" });
        let calls = gemini_calls(&bare, "shell", &json!({ "command": "ls" }));
        assert_eq!(calls[0], ("Bash".into(), json!({ "command": "ls" })));
        let api = api_calls("write_file", &json!({ "path": "a.txt", "content": "x" }));
        assert_eq!(api[0], ("Write".into(), json!({ "file_path": "a.txt" })));
    }
}
