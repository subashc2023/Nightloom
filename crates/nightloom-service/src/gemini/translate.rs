//! The Agent Client Protocol's vocabulary in Nightloom's terms (item 1125),
//! as pure functions: tool calls → tool rows, config options → the picker,
//! errors → kinds.
//!
//! Shapes are `external`: agentclientprotocol.com/protocol/schema (fetched
//! 2026-12-04). What Antigravity puts in them (its tool kinds, its option
//! ids, its quota error's words) is not documented and read leniently.

use nightloom_core::Usage;
use serde_json::{Value, json};

use crate::codex::translate::{APPLY_PATCH, SHELL, WEB_SEARCH};

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// An `ask_engine` call's arguments (item 1216 slice 2): agy names an MCP
/// call `call_mcp_tool` with `rawInput {ServerName, ToolName, Arguments}`
/// (measured 2026-12-11, agy 1.5.27); a later update may carry `name` or
/// `rawInput` alone, so either is read.
pub fn ask_engine_args(call: &Value) -> Option<&Value> {
    let raw = call.get("rawInput").or_else(|| call.get("args"))?;
    crate::agent::ask_engine::is_ask_engine(text(raw, "ServerName"), text(raw, "ToolName"))
        .then(|| raw.get("Arguments").unwrap_or(&Value::Null))
}

/// An `ask_engine_result` call's arguments (item 1251), read as
/// [`ask_engine_args`] reads its start's.
pub fn ask_result_args(call: &Value) -> Option<&Value> {
    let raw = call.get("rawInput").or_else(|| call.get("args"))?;
    crate::agent::ask_engine::is_ask_result(text(raw, "ServerName"), text(raw, "ToolName"))
        .then(|| raw.get("Arguments").unwrap_or(&Value::Null))
}

/// Item 1323b: an MCP call's server, tool and arguments, read as
/// [`ask_engine_args`] reads a call (`call_mcp_tool`'s `rawInput`).
pub fn mcp_call(call: &Value) -> Option<(&str, &str, Value)> {
    let raw = call.get("rawInput").or_else(|| call.get("args"))?;
    Some((
        text(raw, "ServerName")?,
        text(raw, "ToolName")?,
        raw.get("Arguments").cloned().unwrap_or_else(|| json!({})),
    ))
}

/// Item 1275: whether a call agy asks about is one of Nightloom's own
/// read-only tools (the terminal readers, a poll), read as
/// [`ask_engine_args`] reads a call: it runs without a card.
pub fn own_read(call: &Value) -> bool {
    call.get("rawInput")
        .or_else(|| call.get("args"))
        .is_some_and(|raw| {
            crate::agent::ask_engine::is_own_read(text(raw, "ServerName"), text(raw, "ToolName"))
        })
}

/// Item 1329: an MCP call's row name as a Claude chat names it,
/// `mcp__<server>__<tool>` — agy sends every MCP call as kind `execute`
/// titled "MCP Tool <tool>" (measured: 1216b report, 2026-12-11; seen for
/// Playwright in 1323c's live turns), which drew as a shell row.
pub fn mcp_row_name(call: &Value) -> Option<String> {
    let (server, tool, _) = mcp_call(call)?;
    Some(format!("mcp__{server}__{tool}"))
}

/// A tool call's row name: an MCP call as Claude names it (item 1329);
/// else ACP's `kind` on the names the window already draws for Codex (a
/// command, a file change, a web search); anything else is its own `name`,
/// else its kind, else `tool`.
pub fn tool_name(call: &Value) -> String {
    if ask_engine_args(call).is_some() || ask_result_args(call).is_some() {
        return crate::codex::helpers::AGENT_TOOL.into();
    }
    if let Some(name) = mcp_row_name(call) {
        return name;
    }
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
    if let Some(args) = ask_engine_args(call) {
        return crate::agent::ask_engine::agent_row_input(args);
    }
    if let Some(args) = ask_result_args(call) {
        return crate::agent::ask_engine::result_row_input(args);
    }
    // Item 1329: an MCP call's input is its arguments, as a Claude chat's.
    if let Some((_, _, args)) = mcp_call(call) {
        return match args {
            Value::Object(_) => args,
            Value::Null => json!({}),
            other => json!({ "input": other }),
        };
    }
    let mut input = match call.get("rawInput") {
        Some(Value::Object(m)) => Value::Object(m.clone()),
        Some(v) if !v.is_null() => json!({ "input": v }),
        _ => json!({}),
    };
    // Antigravity 1.5.24's `run_command` names its command line
    // `CommandLine` (measured against the real `agy acp`, 2026-12-04).
    if input.get("command").is_none()
        && let Some(line) = input.get("CommandLine").and_then(Value::as_str)
    {
        input["command"] = json!(line);
    }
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

/// A `session/prompt` answer's `usage` (Antigravity 1.5.24 sends one on
/// every answer that ends a turn: `{inputTokens, outputTokens,
/// cachedReadTokens, cachedWriteTokens, thoughtTokens, totalTokens}`,
/// measured 2026-12-04). Its input side adds up every model call of the
/// turn, so it is not the context: the input here is `context` (the last
/// `usage_update`'s `used`), the output and the thinking are the answer's
/// (`outputTokens` counts the thinking: 221 out with 213 thought for a
/// five-word reply). `None` when the answer carries no usage (a prompt a
/// Send-now overtook).
pub fn prompt_usage(answer: &Value, context: u64) -> Option<Usage> {
    let usage = answer.get("usage").filter(|u| u.is_object())?;
    let n = |key: &str| usage.get(key).and_then(Value::as_u64);
    Some(Usage {
        input_tokens: context,
        output_tokens: n("outputTokens")?,
        reasoning_tokens: n("thoughtTokens"),
        ..Usage::default()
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

/// Item 1318: a prompt's `stopReason` that means the reply was cut short by
/// a cap, in his words; `None` for an end that is not a cut. ACP's stop
/// reasons are `end_turn`, `max_tokens`, `max_turn_requests`, `refusal`
/// and `cancelled` (agentclientprotocol.com, prompt turn — external).
pub fn cap_cut(stop_reason: &str) -> Option<String> {
    match stop_reason {
        "max_tokens" => Some("the reply reached the model's output limit (max_tokens)".into()),
        "max_turn_requests" => Some(
            "the turn reached Antigravity's limit of model requests (max_turn_requests)".into(),
        ),
        _ => None,
    }
}

/// Item 1318: whether a failed prompt's words say its connection dropped
/// rather than the request being refused — what, after part of a reply, is
/// a cut-off. ~~(Node's fetch and socket errors, which the CLI runs on)~~
/// (struck 2026-12-16, item 1320: `agy` 1.x is a Go binary — its build
/// string reads `go1.28` — with a gRPC client, so Node's words cannot come
/// from it; they are kept, harmless.) Item 1320 adds Go's and gRPC's own
/// words, each found in the installed binary's strings (`strings` on
/// `~/.local/bin/agy`, 2026-12-16): "connection reset by peer", "unexpected
/// EOF", "i/o timeout", "transport is closing", "error reading from
/// server", "stream terminated by RST_STREAM", "connection error". Which of
/// them reaches ACP's error message is still inferred: no recorded run has
/// dropped its connection (none in `~/.gemini/antigravity-cli/log`).
pub fn network_cut(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    [
        "fetch failed",
        "terminated",
        "econnreset",
        "etimedout",
        "socket hang up",
        "network",
        "stream disconnected",
        "premature close",
        "connection reset by peer",
        "unexpected eof",
        "i/o timeout",
        "transport is closing",
        "error reading from server",
        "rst_stream",
        "connection error",
    ]
    .iter()
    .any(|w| m.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capped_or_dropped_reply_is_a_cut_off() {
        assert!(cap_cut("max_tokens").unwrap().contains("max_tokens"));
        assert!(cap_cut("max_turn_requests").is_some());
        for end in ["end_turn", "refusal", "cancelled"] {
            assert_eq!(cap_cut(end), None, "{end}");
        }
        assert!(network_cut("TypeError: fetch failed"));
        assert!(network_cut("read ECONNRESET"));
        // Item 1320: Go's and gRPC's words, as the Go binary has them.
        assert!(network_cut(
            "rpc error: code = Unavailable desc = error reading from server: read tcp 10.0.0.2:5->1.2.3.4:443: read: connection reset by peer"
        ));
        assert!(network_cut("unexpected EOF"));
        assert!(network_cut(
            "stream terminated by RST_STREAM with error code: INTERNAL_ERROR"
        ));
        assert!(!network_cut(
            "rpc error: code = InvalidArgument desc = bad schema"
        ));
        assert!(!network_cut("Invalid argument: model not found"));
    }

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

    /// Item 1329: agy's MCP call (kind `execute`, title "MCP Tool …",
    /// `rawInput {ServerName, ToolName, Arguments}` — the recorded shape,
    /// 1216b report) draws as Claude's row for that tool, on every server.
    #[test]
    fn an_mcp_call_is_claudes_row_for_its_tool_not_a_shell_row() {
        let frame = |server: &str, tool: &str, args: Value| {
            json!({"sessionUpdate": "tool_call", "toolCallId": "b1", "name": "call_mcp_tool",
                "kind": "execute", "title": format!("MCP Tool {tool}"), "status": "pending",
                "rawInput": {"ServerName": server, "ToolName": tool, "Arguments": args}})
        };
        let nav = frame(
            "playwright",
            "browser_navigate",
            json!({"url": "https://example.com"}),
        );
        assert_eq!(tool_name(&nav), "mcp__playwright__browser_navigate");
        assert_eq!(tool_input(&nav), json!({"url": "https://example.com"}));
        let snap = frame("playwright", "browser_snapshot", json!({}));
        assert_eq!(tool_name(&snap), "mcp__playwright__browser_snapshot");
        assert_eq!(tool_input(&snap), json!({}));
        let own = frame("nightloom", "send_file", json!({"path": "/w/a.txt"}));
        assert_eq!(tool_name(&own), "mcp__nightloom__send_file");
        assert_eq!(tool_input(&own)["path"], "/w/a.txt");
        let other = frame("openalex", "search_works", json!({"query": "agents"}));
        assert_eq!(tool_name(&other), "mcp__openalex__search_works");
        assert_eq!(tool_input(&other), json!({"query": "agents"}));
        assert!(tool_input(&other).get("command").is_none());
        // A later update carrying only `rawInput` reads the same.
        let bare = json!({"rawInput": {"ServerName": "playwright", "ToolName": "browser_click"}});
        assert_eq!(tool_name(&bare), "mcp__playwright__browser_click");
        assert_eq!(tool_input(&bare), json!({}));
        // Nightloom's helper tool stays an Agent row.
        let ask = frame(
            "nightloom",
            "ask_engine",
            json!({"engine": "claude", "task": "x"}),
        );
        assert_eq!(tool_name(&ask), crate::codex::helpers::AGENT_TOOL);
    }

    #[test]
    fn the_real_agy_shapes_read_as_rows_and_usage() {
        // As `agy acp` 1.5.24 sent them (notes/runner-design/1125-live-logs).
        let call = json!({"sessionUpdate": "tool_call", "toolCallId": "call_1",
            "name": "run_command", "status": "in_progress", "kind": "execute",
            "title": "echo hi > a.txt",
            "rawInput": {"CommandLine": "echo hi > a.txt", "WaitMsBeforeAsync": 5000,
                         "toolSummary": "Write hi to a.txt"}});
        assert_eq!(tool_name(&call), SHELL);
        assert_eq!(tool_input(&call)["command"], "echo hi > a.txt");
        let answer = json!({"stopReason": "end_turn", "usage": {"inputTokens": 12042,
            "outputTokens": 99, "cachedReadTokens": 7827, "cachedWriteTokens": 0,
            "thoughtTokens": 50, "totalTokens": 19968}});
        let u = prompt_usage(&answer, 10009).unwrap();
        assert_eq!(
            (u.input_tokens, u.output_tokens, u.reasoning_tokens),
            (10009, 99, Some(50))
        );
        assert_eq!(prompt_usage(&json!({"stopReason": "end_turn"}), 5), None);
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
