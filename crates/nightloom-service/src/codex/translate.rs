//! Codex's items, usage and errors in Nightloom's terms (item 1120).
//!
//! Pure functions over the JSON the app-server sends, so the mapping is
//! tested without a process. Every field is read leniently — absent reads as
//! absent — because part of the shape is `inferred` (the docs page names the
//! notifications and not all of their params; see the module doc in
//! [`super`] and `docs/service-agent.md` "Codex").

use nightloom_core::Usage;
use serde_json::{Value, json};

/// The names a Codex item's row carries in the transcript.
pub const SHELL: &str = "shell";
pub const APPLY_PATCH: &str = "apply_patch";
pub const WEB_SEARCH: &str = "web_search";

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// The tool row an item is, or `None` for an item that is not a tool call
/// (a message, reasoning, a compaction…). An MCP call is
/// `mcp__<server>__<tool>`, Claude Code's name for it, so the window draws
/// the same row a Claude chat does (item 1329; it was `mcp:<server>/<tool>`,
/// which no row reads).
pub fn tool_name(item: &Value) -> Option<String> {
    match item.get("type").and_then(Value::as_str)? {
        "commandExecution" => Some(SHELL.into()),
        "fileChange" => Some(APPLY_PATCH.into()),
        "webSearch" => Some(WEB_SEARCH.into()),
        // A helper on another engine (item 1216 slice 2): an Agent row.
        "mcpToolCall"
            if crate::agent::ask_engine::is_ask_engine(
                text(item, "server"),
                text(item, "tool"),
            ) =>
        {
            Some(crate::codex::helpers::AGENT_TOOL.into())
        }
        "mcpToolCall" => Some(format!(
            "mcp__{}__{}",
            text(item, "server").unwrap_or("?"),
            text(item, "tool").unwrap_or("?")
        )),
        _ => None,
    }
}

/// What the row shows as the call's input.
pub fn tool_input(item: &Value) -> Value {
    match item.get("type").and_then(Value::as_str) {
        Some("commandExecution") => {
            let mut input = json!({ "command": command_text(item.get("command")) });
            if let Some(cwd) = text(item, "cwd") {
                input["cwd"] = json!(cwd);
            }
            input
        }
        Some("fileChange") => json!({ "changes": changes(item) }),
        Some("webSearch") => json!({ "query": search_query(item) }),
        Some("mcpToolCall")
            if crate::agent::ask_engine::is_ask_engine(
                text(item, "server"),
                text(item, "tool"),
            ) =>
        {
            crate::agent::ask_engine::agent_row_input(item.get("arguments").unwrap_or(&Value::Null))
        }
        Some("mcpToolCall") => item
            .get("arguments")
            .filter(|a| !a.is_null())
            .cloned()
            .unwrap_or_else(|| json!({})),
        _ => json!({}),
    }
}

/// A command as one line: the docs show a string; an argv list is joined.
pub fn command_text(command: Option<&Value>) -> String {
    match command {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

/// A file change's `changes`, each `{path, kind, diff}` (kind as a word).
pub fn changes(item: &Value) -> Value {
    let list = item
        .get("changes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Value::Array(
        list.iter()
            .map(|c| {
                json!({
                    "path": text(c, "path").unwrap_or(""),
                    "kind": kind_word(c.get("kind")),
                    "diff": text(c, "diff").unwrap_or(""),
                })
            })
            .collect(),
    )
}

/// `kind` is a word on the docs page; a tagged object (`{type: "add"}`) is
/// read too.
fn kind_word(kind: Option<&Value>) -> String {
    match kind {
        Some(Value::String(s)) => s.clone(),
        Some(v) => text(v, "type").unwrap_or("change").to_string(),
        None => "change".into(),
    }
}

fn search_query(item: &Value) -> String {
    if let Some(q) = text(item, "query") {
        return q.to_string();
    }
    let action = item.get("action").cloned().unwrap_or(Value::Null);
    text(&action, "query")
        .or_else(|| text(&action, "url"))
        .unwrap_or("")
        .to_string()
}

/// A finished item's result as the row shows it, and whether it failed.
/// `declined` is a failure here; the engine has already said who declined.
pub fn tool_result(item: &Value) -> (String, bool) {
    let status = text(item, "status").unwrap_or("completed");
    let failed = matches!(status, "failed" | "declined");
    match item.get("type").and_then(Value::as_str) {
        Some("commandExecution") => {
            let mut out = text(item, "aggregatedOutput").unwrap_or("").to_string();
            let code = item.get("exitCode").and_then(Value::as_i64);
            if let Some(code) = code.filter(|c| *c != 0) {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&format!("[exit code {code}]"));
            }
            if out.is_empty() && status == "declined" {
                out = "[declined: the command did not run]".into();
            }
            (out, failed || code.is_some_and(|c| c != 0))
        }
        Some("fileChange") => {
            let list = changes(item);
            let files: Vec<String> = list
                .as_array()
                .map(|l| {
                    l.iter()
                        .map(|c| {
                            format!(
                                "{} {}",
                                c["kind"].as_str().unwrap_or("change"),
                                c["path"].as_str().unwrap_or("")
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let head = match status {
                "declined" => "[declined: nothing was changed]",
                "failed" => "[the change failed]",
                _ => "[applied]",
            };
            let mut out = head.to_string();
            for f in files {
                out.push('\n');
                out.push_str(&f);
            }
            (out, failed)
        }
        Some("mcpToolCall") => {
            if let Some(e) = item.get("error").filter(|e| !e.is_null()) {
                let said = text(e, "message")
                    .map(String::from)
                    .unwrap_or_else(|| e.to_string());
                return (said, true);
            }
            let out = match item.get("result").filter(|r| !r.is_null()) {
                Some(r) => mcp_text(r).unwrap_or_else(|| r.to_string()),
                None => String::new(),
            };
            (out, failed)
        }
        Some("webSearch") => (String::new(), failed),
        _ => (String::new(), failed),
    }
}

/// An MCP result's text blocks joined, when it is the usual
/// `{content: [{type: "text", text}]}`.
fn mcp_text(result: &Value) -> Option<String> {
    let parts: Vec<&str> = result
        .get("content")?
        .as_array()?
        .iter()
        .filter_map(|c| c.get("text").and_then(Value::as_str))
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// A reasoning item's summary as text, for a reply whose summary arrived
/// only on the completed item.
pub fn reasoning_summary(item: &Value) -> String {
    item.get("summary")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|p| p.as_str().or_else(|| p.get("text").and_then(Value::as_str)))
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default()
}

/// One `thread/tokenUsage/updated`: the last request's usage and the
/// model's window, when the server said. `inferred` shape:
/// `{tokenUsage: {last: {inputTokens, cachedInputTokens, outputTokens,
/// reasoningOutputTokens}, modelContextWindow}}`; `total` is the fallback
/// when there is no `last`. Cached input is a subset of input, as
/// [`Usage`] counts it.
pub fn usage_of(params: &Value) -> (Option<Usage>, Option<u64>) {
    let usage = params.get("tokenUsage").unwrap_or(params);
    let window = usage
        .get("modelContextWindow")
        .or_else(|| params.get("modelContextWindow"))
        .and_then(Value::as_u64);
    let Some(part) = usage
        .get("last")
        .filter(|l| l.is_object())
        .or_else(|| usage.get("total").filter(|t| t.is_object()))
    else {
        return (None, window);
    };
    let n = |key: &str| part.get(key).and_then(Value::as_u64);
    let (Some(input), Some(output)) = (n("inputTokens"), n("outputTokens")) else {
        return (None, window);
    };
    (
        Some(Usage {
            input_tokens: input,
            output_tokens: output,
            reasoning_tokens: n("reasoningOutputTokens"),
            cache_read_tokens: n("cachedInputTokens"),
            ..Usage::default()
        }),
        window,
    )
}

/// What kind of failure a turn's `error` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The plan's usage limit (`usageLimitExceeded`).
    UsageLimit,
    /// Signed out (`unauthorized`).
    Unauthorized,
    Other,
}

/// A failed turn's `error` object: its message and its kind.
/// `codexErrorInfo` is a word or a tagged object
/// (`{"httpConnectionFailed": {"httpStatusCode": 503}}`).
pub fn turn_error(error: &Value) -> (String, ErrorKind) {
    let message = text(error, "message")
        .unwrap_or("Codex reported a failure without saying why")
        .to_string();
    let info = error.get("codexErrorInfo").unwrap_or(&Value::Null);
    let word = match info {
        Value::String(s) => s.clone(),
        Value::Object(o) => o.keys().next().cloned().unwrap_or_default(),
        _ => String::new(),
    };
    let status = info
        .as_object()
        .and_then(|o| o.values().next())
        .and_then(|v| v.get("httpStatusCode"))
        .and_then(Value::as_u64);
    let kind = if word.eq_ignore_ascii_case("usageLimitExceeded") {
        ErrorKind::UsageLimit
    } else if word.eq_ignore_ascii_case("unauthorized") || status == Some(401) {
        ErrorKind::Unauthorized
    } else {
        ErrorKind::Other
    };
    (message, kind)
}

/// Item 1318: whether a failed turn's `error` is its stream or connection
/// dropping (the network, a server's 5xx, retries run out) rather than a
/// refusal of the request — what, after part of a reply, is a cut-off.
/// The words are `codexErrorInfo`'s (the app-server's v2 protocol); a 401
/// is signed out, sorted before this is asked.
pub fn stream_cut(error: &Value) -> bool {
    let info = error.get("codexErrorInfo").unwrap_or(&Value::Null);
    let word = match info {
        Value::String(s) => s.clone(),
        Value::Object(o) => o.keys().next().cloned().unwrap_or_default(),
        _ => String::new(),
    };
    let dropped = [
        "responseStreamDisconnected",
        "responseStreamConnectionFailed",
        "responseTooManyFailedAttempts",
        "httpConnectionFailed",
    ]
    .iter()
    .any(|w| word.eq_ignore_ascii_case(w));
    dropped
        || text(error, "message")
            .is_some_and(|m| m.to_ascii_lowercase().contains("stream disconnected"))
}

/// Item 1320: a failed turn's `error` that says the model's output cap ended
/// the reply, in his words; `None` for any other failure. Read from the
/// openai/codex source at the installed version's tag, rust-v0.173.0
/// (external): a Responses `response.incomplete` whose
/// `incomplete_details.reason` is not `content_filter` or `interrupted`
/// becomes `ResponseIncompleteError` (`codex-api/src/sse/responses.rs`),
/// displayed "Incomplete response returned, reason: <reason>"
/// (`protocol/src/error.rs`), never retried, and sent as the turn's error
/// with `codexErrorInfo` `other` (`to_codex_protocol_error`'s fallback).
/// The binary carries the same words (`strings` on 0.173.0). Only
/// `max_output_tokens` is a cap; any other reason stays an error.
pub fn cap_cut(error: &Value) -> Option<String> {
    let message = text(error, "message")?;
    let reason = message
        .split("Incomplete response returned, reason: ")
        .nth(1)?
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .next()?;
    (reason == "max_output_tokens")
        .then(|| "the reply reached the model's output limit (max_output_tokens)".to_string())
}

/// When the limit that was hit resets (Unix seconds), from
/// `account/rateLimits/read`'s answer or an `account/rateLimits/updated`:
/// the window that is used up if one says so, else the primary one's.
pub fn reset_time(params: &Value) -> Option<i64> {
    let limits = params.get("rateLimits").unwrap_or(params);
    let window = |key: &str| limits.get(key).filter(|w| w.is_object());
    let resets = |w: &Value| w.get("resetsAt").and_then(Value::as_i64);
    let full = |w: &Value| {
        w.get("usedPercent")
            .and_then(Value::as_f64)
            .is_some_and(|p| p >= 100.0)
    };
    let (primary, secondary) = (window("primary"), window("secondary"));
    // Both used up: the later reset is when a turn can run again.
    match (primary.filter(|w| full(w)), secondary.filter(|w| full(w))) {
        (Some(p), Some(s)) => resets(p).max(resets(s)),
        (Some(p), None) => resets(p),
        (None, Some(s)) => resets(s),
        (None, None) => primary.and_then(resets),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tool_item_has_its_row_name_and_input() {
        let cmd = json!({"type": "commandExecution", "id": "c", "command": "ls -la", "cwd": "/w"});
        assert_eq!(tool_name(&cmd).as_deref(), Some("shell"));
        assert_eq!(tool_input(&cmd), json!({"command": "ls -la", "cwd": "/w"}));
        let argv = json!({"type": "commandExecution", "command": ["git", "status"]});
        assert_eq!(tool_input(&argv), json!({"command": "git status"}));

        let patch = json!({"type": "fileChange", "changes": [
            {"path": "a.rs", "kind": "update", "diff": "-a\n+b\n"},
            {"path": "b.rs", "kind": {"type": "add"}, "diff": "+x\n"}]});
        assert_eq!(tool_name(&patch).as_deref(), Some("apply_patch"));
        assert_eq!(tool_input(&patch)["changes"][1]["kind"], "add");

        let mcp = json!({"type": "mcpToolCall", "server": "docs", "tool": "search", "arguments": {"q": 1}});
        assert_eq!(tool_name(&mcp).as_deref(), Some("mcp__docs__search"));
        // Item 1329: Playwright's call (the recorded `mcpToolCall` shape,
        // 1120 verify report) is Playwright's row, its input the arguments.
        let nav = json!({"type": "mcpToolCall", "id": "m1", "server": "playwright",
            "tool": "browser_navigate", "status": "inProgress",
            "arguments": {"url": "https://example.com"}});
        assert_eq!(
            tool_name(&nav).as_deref(),
            Some("mcp__playwright__browser_navigate")
        );
        assert_eq!(tool_input(&nav), json!({"url": "https://example.com"}));
        assert_eq!(tool_input(&mcp), json!({"q": 1}));

        let web = json!({"type": "webSearch", "query": "", "action": {"type": "openPage", "url": "https://x"}});
        assert_eq!(tool_name(&web).as_deref(), Some("web_search"));
        assert_eq!(tool_input(&web), json!({"query": "https://x"}));

        for other in [
            "agentMessage",
            "reasoning",
            "contextCompaction",
            "userMessage",
        ] {
            assert_eq!(tool_name(&json!({"type": other})), None, "{other}");
        }
    }

    #[test]
    fn a_result_says_what_happened_and_whether_it_failed() {
        let ok = json!({"type": "commandExecution", "status": "completed", "aggregatedOutput": "hi\n", "exitCode": 0});
        assert_eq!(tool_result(&ok), ("hi\n".to_string(), false));
        let bad = json!({"type": "commandExecution", "status": "completed", "aggregatedOutput": "no", "exitCode": 2});
        assert_eq!(tool_result(&bad), ("no\n[exit code 2]".to_string(), true));
        let declined = json!({"type": "commandExecution", "status": "declined"});
        assert!(tool_result(&declined).1);
        assert!(tool_result(&declined).0.contains("did not run"));

        let patch = json!({"type": "fileChange", "status": "completed", "changes": [{"path": "a.rs", "kind": "add", "diff": ""}]});
        assert_eq!(
            tool_result(&patch),
            ("[applied]\nadd a.rs".to_string(), false)
        );

        let mcp = json!({"type": "mcpToolCall", "status": "completed", "result": {"content": [{"type": "text", "text": "found"}]}});
        assert_eq!(tool_result(&mcp), ("found".to_string(), false));
        let mcp_err =
            json!({"type": "mcpToolCall", "status": "failed", "error": {"message": "refused"}});
        assert_eq!(tool_result(&mcp_err), ("refused".to_string(), true));
    }

    #[test]
    fn a_dropped_stream_is_told_from_a_refused_request() {
        let dropped = json!({"message": "x", "codexErrorInfo": {"responseStreamDisconnected": {"httpStatusCode": 502}}});
        assert!(stream_cut(&dropped));
        let retries = json!({"message": "x", "codexErrorInfo": {"responseTooManyFailedAttempts": {"httpStatusCode": 500}}});
        assert!(stream_cut(&retries));
        let http503 = json!({"message": "x", "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 503}}});
        assert!(stream_cut(&http503));
        let worded =
            json!({"message": "stream disconnected before completion", "codexErrorInfo": null});
        assert!(stream_cut(&worded));
        for word in [
            "contextWindowExceeded",
            "badRequest",
            "sandboxError",
            "usageLimitExceeded",
        ] {
            assert!(
                !stream_cut(&json!({"message": "x", "codexErrorInfo": word})),
                "{word}"
            );
        }
    }

    /// Item 1320: the words Codex 0.173.0 sends for a token-capped reply.
    #[test]
    fn an_output_capped_reply_is_told_from_other_incomplete_ones() {
        let capped = json!({"message": "Incomplete response returned, reason: max_output_tokens",
            "codexErrorInfo": "other", "additionalDetails": null});
        assert!(cap_cut(&capped).unwrap().contains("max_output_tokens"));
        let other = json!({"message": "Incomplete response returned, reason: invalid_recipient",
            "codexErrorInfo": "other"});
        assert_eq!(cap_cut(&other), None);
        let filter = json!({"message": "stream disconnected before completion: Incomplete response returned, reason: content_filter",
            "codexErrorInfo": "other"});
        assert_eq!(cap_cut(&filter), None);
        assert_eq!(cap_cut(&json!({"message": "x"})), None);
    }

    #[test]
    fn usage_is_the_last_requests_with_cached_input_inside_input() {
        let (usage, window) = usage_of(&json!({"tokenUsage": {
            "total": {"inputTokens": 9000, "outputTokens": 900},
            "last": {"inputTokens": 1200, "cachedInputTokens": 1000, "outputTokens": 30, "reasoningOutputTokens": 10},
            "modelContextWindow": 272000}}));
        let usage = usage.expect("usage");
        assert_eq!((usage.input_tokens, usage.output_tokens), (1200, 30));
        assert_eq!(usage.cache_read_tokens, Some(1000));
        assert_eq!(usage.reasoning_tokens, Some(10));
        assert_eq!(usage.cache_write_tokens, None);
        assert_eq!(window, Some(272000));
        // Nothing usable is nothing, not zeros.
        assert_eq!(usage_of(&json!({})), (None, None));
        assert_eq!(usage_of(&json!({"tokenUsage": {"last": {}}})).0, None);
    }

    #[test]
    fn a_turn_error_is_sorted_by_its_info() {
        let limit = json!({"message": "limit", "codexErrorInfo": "usageLimitExceeded"});
        assert_eq!(turn_error(&limit), ("limit".into(), ErrorKind::UsageLimit));
        let out = json!({"message": "401", "codexErrorInfo": "unauthorized"});
        assert_eq!(turn_error(&out).1, ErrorKind::Unauthorized);
        let http401 = json!({"message": "x", "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 401}}});
        assert_eq!(turn_error(&http401).1, ErrorKind::Unauthorized);
        let http503 = json!({"message": "x", "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 503}}});
        assert_eq!(turn_error(&http503).1, ErrorKind::Other);
        assert_eq!(turn_error(&json!({})).1, ErrorKind::Other);
        assert!(!turn_error(&json!({"codexErrorInfo": null})).0.is_empty());
    }

    #[test]
    fn the_reset_is_the_used_up_windows() {
        let primary_full = json!({"rateLimits": {
            "primary": {"usedPercent": 100, "resetsAt": 10},
            "secondary": {"usedPercent": 40, "resetsAt": 99}}});
        assert_eq!(reset_time(&primary_full), Some(10));
        let weekly_full = json!({"rateLimits": {
            "primary": {"usedPercent": 20, "resetsAt": 10},
            "secondary": {"usedPercent": 100, "resetsAt": 99}}});
        assert_eq!(reset_time(&weekly_full), Some(99));
        let neither = json!({"rateLimits": {"primary": {"usedPercent": 25, "resetsAt": 10}, "secondary": null}});
        assert_eq!(reset_time(&neither), Some(10));
        assert_eq!(reset_time(&json!({})), None);
    }

    #[test]
    fn a_reasoning_summary_reads_strings_or_text_parts() {
        assert_eq!(
            reasoning_summary(&json!({"summary": ["a", {"type": "summary_text", "text": "b"}]})),
            "a\n\nb"
        );
        assert_eq!(reasoning_summary(&json!({})), "");
    }
}
