//! The Agent Client Protocol's vocabulary in Nightloom's terms (item 1125),
//! as pure functions: tool calls → tool rows, config options → the picker,
//! errors → kinds.
//!
//! Shapes are `external`: agentclientprotocol.com/protocol/schema (fetched
//! 2026-12-04). What Antigravity puts in them (its tool kinds, its option
//! ids, its quota error's words) is not documented and read leniently.

use serde_json::{Value, json};

use crate::codex::translate::{APPLY_PATCH, SHELL, WEB_SEARCH};

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// A tool call's row name: ACP's `kind` on the names the window already
/// draws for Codex (a command, a file change, a web search); anything else
/// is its own `name`, else its kind, else `tool`.
pub fn tool_name(call: &Value) -> String {
    match text(call, "kind") {
        Some("execute") => SHELL.into(),
        Some("edit" | "delete" | "move") => APPLY_PATCH.into(),
        Some("fetch") => WEB_SEARCH.into(),
        kind => text(call, "name").or(kind).unwrap_or("tool").to_string(),
    }
}

/// What the row shows as the call's input: its raw input, with the title
/// beside it, and for a command the command line where the row looks.
pub fn tool_input(call: &Value) -> Value {
    let mut input = match call.get("rawInput") {
        Some(Value::Object(m)) => Value::Object(m.clone()),
        Some(v) if !v.is_null() => json!({ "input": v }),
        _ => json!({}),
    };
    if let Some(title) = text(call, "title") {
        input["title"] = json!(title);
        if text(call, "kind") == Some("execute") && input.get("command").is_none() {
            input["command"] = json!(title);
        }
    }
    if let Some(Value::Array(locations)) = call.get("locations")
        && !locations.is_empty()
        && input.get("paths").is_none()
    {
        let paths: Vec<&str> = locations.iter().filter_map(|l| text(l, "path")).collect();
        input["paths"] = json!(paths);
    }
    input
}

/// A tool call's content as text: text blocks as they are, a diff as its
/// path and new text, a terminal by id, then the raw output if nothing
/// else said anything.
pub fn content_text(update: &Value) -> String {
    let mut out = Vec::new();
    if let Some(Value::Array(items)) = update.get("content") {
        for item in items {
            match text(item, "type") {
                Some("content") => {
                    if let Some(t) = item.get("content").and_then(|c| text(c, "text")) {
                        out.push(t.to_string());
                    }
                }
                Some("diff") => {
                    let path = text(item, "path").unwrap_or("?");
                    let new = text(item, "newText").unwrap_or("");
                    out.push(format!("{path}\n{new}"));
                }
                Some("terminal") => {
                    out.push(format!(
                        "[terminal {}]",
                        text(item, "terminalId").unwrap_or("?")
                    ));
                }
                _ => {}
            }
        }
    }
    if out.is_empty()
        && let Some(raw) = update.get("rawOutput").filter(|v| !v.is_null())
    {
        out.push(match raw {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        });
    }
    out.join("\n")
}

/// The option to answer a permission request with, by the kind he chose:
/// the first option of that kind, else of its weaker sibling (an "always"
/// he chose where only "once" is offered is "once").
pub fn option_for<'a>(options: &'a Value, kinds: &[&str]) -> Option<&'a str> {
    let options = options.as_array()?;
    kinds.iter().find_map(|kind| {
        options
            .iter()
            .find(|o| text(o, "kind") == Some(kind))
            .and_then(|o| text(o, "optionId"))
    })
}

/// One picker entry from a `select` option's choices (flat or grouped).
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub value: String,
    pub name: String,
}

/// The `select` option of `category` in a `configOptions` list: its id, its
/// current value, its choices.
pub fn select_option(options: &Value, category: &str) -> Option<(String, String, Vec<Choice>)> {
    let option = options
        .as_array()?
        .iter()
        .find(|o| text(o, "category") == Some(category) && text(o, "type") == Some("select"))?;
    let mut choices = Vec::new();
    for entry in option.get("options").and_then(Value::as_array)? {
        let group = entry.get("options").and_then(Value::as_array);
        for o in group.map_or_else(|| std::slice::from_ref(entry), |g| g.as_slice()) {
            if let Some(value) = text(o, "value") {
                choices.push(Choice {
                    value: value.into(),
                    name: text(o, "name").unwrap_or(value).into(),
                });
            }
        }
    }
    Some((
        text(option, "id")?.to_string(),
        text(option, "currentValue").unwrap_or("").to_string(),
        choices,
    ))
}

/// What a failed request was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    SignedOut,
    /// The plan's quota.
    Limit,
    /// The session is gone (resume/load refused).
    NoSession,
    Other,
}

/// Classify a JSON-RPC error by its code and words. `-32000` is ACP's
/// "Authentication required" (antigravity.google/docs/ide/extensions/acp.md).
pub fn error_kind(code: i64, message: &str) -> ErrorKind {
    let m = message.to_ascii_lowercase();
    if code == -32000
        || [
            "authentication required",
            "not signed in",
            "unauthenticated",
            "401",
        ]
        .iter()
        .any(|p| m.contains(p))
    {
        ErrorKind::SignedOut
    } else if [
        "resource_exhausted",
        "quota",
        "rate limit",
        "429",
        "usage limit",
    ]
    .iter()
    .any(|p| m.contains(p))
    {
        ErrorKind::Limit
    } else if code == -32002 || (m.contains("session") && m.contains("not found")) {
        ErrorKind::NoSession
    } else {
        ErrorKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_map_onto_the_rows_the_window_draws() {
        assert_eq!(tool_name(&json!({"kind": "execute"})), SHELL);
        assert_eq!(tool_name(&json!({"kind": "edit"})), APPLY_PATCH);
        assert_eq!(tool_name(&json!({"kind": "fetch"})), WEB_SEARCH);
        assert_eq!(
            tool_name(&json!({"kind": "read", "name": "view_file"})),
            "view_file"
        );
        assert_eq!(tool_name(&json!({"kind": "think"})), "think");
        assert_eq!(tool_name(&json!({})), "tool");
        let input = tool_input(&json!({"kind": "execute", "title": "ls -la",
            "locations": [{"path": "/tmp/a"}]}));
        assert_eq!(input["command"], "ls -la");
        assert_eq!(input["paths"][0], "/tmp/a");
    }

    #[test]
    fn content_is_text_diffs_then_raw_output() {
        let u = json!({"content": [
            {"type": "content", "content": {"type": "text", "text": "hi"}},
            {"type": "diff", "path": "/a.rs", "oldText": "x", "newText": "y"}]});
        assert_eq!(content_text(&u), "hi\n/a.rs\ny");
        assert_eq!(content_text(&json!({"rawOutput": "out"})), "out");
        assert_eq!(content_text(&json!({})), "");
    }

    #[test]
    fn an_answer_picks_the_option_of_his_kind_or_the_weaker_one() {
        let opts = json!([
            {"optionId": "a", "kind": "allow_once"},
            {"optionId": "d", "kind": "reject_once"}]);
        assert_eq!(
            option_for(&opts, &["allow_always", "allow_once"]),
            Some("a")
        );
        assert_eq!(option_for(&opts, &["reject_once"]), Some("d"));
        assert_eq!(option_for(&json!([]), &["allow_once"]), None);
    }

    #[test]
    fn the_model_and_thinking_options_read_flat_or_grouped() {
        let opts = json!([
            {"id": "model", "category": "model", "type": "select", "currentValue": "n",
             "options": [{"group": "g", "name": "G", "options": [{"value": "n", "name": "Neon"}]},
                         {"value": "c", "name": "Carbon"}]},
            {"id": "t", "category": "thought_level", "type": "select", "currentValue": "low",
             "options": [{"value": "low", "name": "Low"}]}]);
        let (id, current, choices) = select_option(&opts, "model").unwrap();
        assert_eq!(
            (id.as_str(), current.as_str(), choices.len()),
            ("model", "n", 2)
        );
        assert_eq!(choices[0].name, "Neon");
        assert!(select_option(&opts, "mode").is_none());
    }

    #[test]
    fn errors_read_as_signed_out_quota_missing_or_other() {
        assert_eq!(
            error_kind(-32000, "Authentication required"),
            ErrorKind::SignedOut
        );
        assert_eq!(
            error_kind(-32603, "RESOURCE_EXHAUSTED: quota"),
            ErrorKind::Limit
        );
        assert_eq!(
            error_kind(-32002, "Session not found: x"),
            ErrorKind::NoSession
        );
        assert_eq!(error_kind(-32603, "boom"), ErrorKind::Other);
    }
}
