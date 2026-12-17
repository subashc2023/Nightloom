#!/usr/bin/env python3
"""A stand-in for `agy acp` (item 1125): the Agent Client Protocol shapes the
real `agy acp` 1.5.24 sent on 2026-12-04 (notes/runner-design/1125-live-logs
in nightshift-code; first built from agentclientprotocol.com/protocol/schema
and antigravity.google/docs/ide/extensions/acp.md). No network, no account.

Measured and copied here: the thinking option's id is `thought_level`
(Low/Medium/High/Extra = low/medium/high/xhigh); `session/new` also sends
`models` and `modes` and a `mode` option; every prompt answer that ends a
turn carries `usage`; permission requests have string ids and offer Allow
and Deny only (flag `offer-always` adds the ACP "always" option); a command
call is `run_command` with `rawInput.CommandLine`, announced `in_progress`
then `pending` before the request; a denied call ends `failed` with the
refusal as `rawOutput`; a second prompt mid-turn answers the first at once
(`end_turn`, no usage) and the stream carries on under the second.

FAKE_GEMINI_DIR holds `scenario` (what the next prompt does), `calls.jsonl`
(every line received, a {"pid"} per process, a {"decision"} per permission
answered) and `sessions.txt` (sessions that survive a restart).

Scenarios: text, tool, approve, ask (item 1176), hang, deaf, signed-out, quota, exit, exit_in_tool, slow,
silent-seat (item 1181), steer (a second session/prompt mid-turn steers it; flag `refuse-steer`
refuses it instead). Flag `no-image` turns image prompts off.
`--version` prints a version; `models` prints slugs.
"""
import json, os, sys, uuid, time

DIR = os.environ.get("FAKE_GEMINI_DIR", ".")
ASKED = set()


def log(obj):
    with open(os.path.join(DIR, "calls.jsonl"), "a") as f:
        f.write(json.dumps(obj) + "\n")


def scenario():
    try:
        return open(os.path.join(DIR, "scenario")).read().strip()
    except OSError:
        return "text"


def flag(name):
    return os.path.exists(os.path.join(DIR, name))


def send(obj):
    obj["jsonrpc"] = "2.0"
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()


def update(sid, upd):
    send({"method": "session/update", "params": {"sessionId": sid, "update": upd}})


def chunk(sid, text, kind="agent_message_chunk"):
    update(sid, {"sessionUpdate": kind, "content": {"type": "text", "text": text}})


def known():
    try:
        return set(open(os.path.join(DIR, "sessions.txt")).read().split())
    except OSError:
        return set()


def remember(sid):
    with open(os.path.join(DIR, "sessions.txt"), "a") as f:
        f.write(sid + "\n")


MODELS = [
    {"value": "gemini-4-neon", "name": "Gemini 4 Neon"},
    {"value": "gemini-4-carbon", "name": "Gemini 4 Carbon"},
]
EFFORTS = [{"value": v, "name": n} for v, n in
           [("low", "Low"), ("medium", "Medium"), ("high", "High"), ("xhigh", "Extra")]]
MODES = [{"value": v, "name": v.title()} for v in ["default", "accept-edits", "auto", "plan"]]
config = {"model": "gemini-4-neon", "thought_level": "high", "mode": "default"}
PERM = [0]


def options():
    opts = [
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": config["model"], "options": MODELS},
        {"id": "thought_level", "name": "Thinking Level", "category": "thought_level",
         "type": "select", "currentValue": config["thought_level"], "options": EFFORTS},
    ]
    # Item 1216d: an agy that offers no mode choice at all.
    if not flag("no_mode"):
        opts.append({"id": "mode", "name": "Mode", "category": "mode", "type": "select",
                     "currentValue": config["mode"], "options": MODES})
    return opts


def session_result(sid):
    return {"sessionId": sid,
            "models": {"availableModels": [{"modelId": m["value"] + "-high", "name": m["name"] + " (High)"}
                                           for m in MODELS],
                       "currentModelId": config["model"] + "-high"},
            "modes": {"currentModeId": config["mode"],
                      "availableModes": [{"id": m["value"], "name": m["name"]} for m in MODES]},
            "configOptions": options()}


USED = [0]


def usage(sid, out):
    USED[0] += 1000 + out
    update(sid, {"sessionUpdate": "usage_update", "used": USED[0], "size": 1048576})
    return {"inputTokens": 900, "outputTokens": out, "cachedReadTokens": 100,
            "cachedWriteTokens": 0, "thoughtTokens": out // 2, "totalTokens": 1000 + out}


def run_command(sid, cid, line, status):
    raw = {"CommandLine": line, "WaitMsBeforeAsync": 5000, "toolSummary": line}
    return {"sessionUpdate": "tool_call_update", "toolCallId": cid, "name": "run_command",
            "args": raw, "status": status, "kind": "execute", "title": line, "rawInput": raw}


def lines():
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        msg = json.loads(line)
        log(msg)
        yield msg


INPUT = None


def next_msg():
    try:
        return next(INPUT)
    except StopIteration:
        sys.exit(0)


def wait_cancel(sid):
    while True:
        m = next_msg()
        if m.get("method") == "session/cancel":
            return


def prompt(msg):
    sid = msg["params"]["sessionId"]
    rid = msg["id"]
    sc = scenario()
    # Sent before every turn by the real one; the client ignores them.
    update(sid, {"sessionUpdate": "available_commands_update",
                 "availableCommands": [{"name": "compact", "description": "Compact the conversation now"}]})
    update(sid, {"sessionUpdate": "config_option_update", "configOptions": options()})
    update(sid, {"sessionUpdate": "session_info_update", "title": "A Title"})
    if sc == "quota":
        send({"id": rid, "error": {"code": -32603, "message": "RESOURCE_EXHAUSTED: You have exhausted your quota for this period."}})
        return
    if sc == "signed-out":
        send({"id": rid, "error": {"code": -32000, "message": "Authentication required"}})
        return
    if sc == "text":
        chunk(sid, "Thinking it over.", "agent_thought_chunk")
        chunk(sid, "Hello ")
        chunk(sid, "there.")
    elif sc == "tool":
        update(sid, {"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "echo hi",
                     "kind": "execute", "status": "pending", "rawInput": {"command": "echo hi"}})
        update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed",
                     "content": [{"type": "content", "content": {"type": "text", "text": "hi\n"}}]})
        chunk(sid, "Done.")
    elif sc == "approve":
        call = run_command(sid, "t2", "rm build.log", "in_progress")
        call["sessionUpdate"] = "tool_call"
        update(sid, call)
        update(sid, run_command(sid, "t2", "rm build.log", "pending"))
        opts = [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]
        if flag("offer-always"):
            opts.append({"optionId": "always", "name": "Always allow", "kind": "allow_always"})
        opts.append({"optionId": "deny", "name": "Deny", "kind": "reject_once"})
        PERM[0] += 1
        pid = str(PERM[0])
        ask = dict(run_command(sid, "t2", "rm build.log", "pending"), sessionUpdate="tool_call")
        send({"id": pid, "method": "session/request_permission", "params": {
            "sessionId": sid, "toolCall": ask, "options": opts}})
        while True:
            m = next_msg()
            if m.get("id") == pid and "method" not in m:
                break
            if m.get("method") == "session/cancel":
                # The answer to the permission still comes (cancelled).
                continue
        outcome = m.get("result", {}).get("outcome", {})
        log({"decision": outcome})
        if outcome.get("outcome") == "cancelled":
            send({"id": rid, "result": {"stopReason": "cancelled"}})
            return
        if outcome.get("optionId") in ("allow", "always"):
            update(sid, run_command(sid, "t2", "rm build.log", "in_progress"))
            done = run_command(sid, "t2", "rm build.log", "completed")
            done["rawOutput"] = {"output": "removed", "exit_code": 0}
            done["content"] = [{"type": "content", "content": {"type": "text", "text": "removed"}}]
            update(sid, done)
            chunk(sid, "Removed it.")
        else:
            update(sid, run_command(sid, "t2", "rm build.log", "in_progress"))
            failed = run_command(sid, "t2", "rm build.log", "failed")
            why = "permission check failed for unsandboxed \"rm build.log\": user denied permission"
            failed["rawOutput"] = why
            failed["content"] = [{"type": "content", "content": {"type": "text", "text": why}}]
            update(sid, failed)
            chunk(sid, "Left it alone.")
    elif sc == "silent-seat":
        # Item 1181, as the real one did (2026-12-05): a council seat's first
        # prompt thinks and searches, then ends `end_turn` with no message
        # text; asked again, it writes the answer. Every other prompt: text.
        said = " ".join(b.get("text", "") for b in msg["params"]["prompt"] if b.get("type") == "text")
        if "You are one member of a council" in said:
            chunk(sid, "Planning the answer.", "agent_thought_chunk")
        else:
            chunk(sid, "Written out.")
    elif sc == "hang":
        chunk(sid, "Working")
        wait_cancel(sid)
        send({"id": rid, "result": {"stopReason": "cancelled", "usage": usage(sid, 7)}})
        return
    elif sc == "deaf":
        chunk(sid, "Working")
        while True:
            next_msg()
    elif sc == "exit":
        chunk(sid, "Half a")
        sys.exit(3)
    elif sc == "exit_in_tool":
        # Item 1320: the server gone while a command runs.
        update(sid, {"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "sleep 60",
                     "kind": "execute", "status": "in_progress", "rawInput": {"command": "sleep 60"}})
        time.sleep(0.2)
        sys.exit(3)
    elif sc == "max_tokens":
        # Item 1318: ACP's token cap, after part of a reply.
        chunk(sid, "Half a")
        send({"id": rid, "result": {"stopReason": "max_tokens", "usage": usage(sid, 9)}})
        return
    elif sc == "max_tokens_empty":
        send({"id": rid, "result": {"stopReason": "max_tokens"}})
        return
    elif sc == "netdrop":
        # Item 1318: the connection lost mid-reply (Node's fetch error).
        chunk(sid, "Half a")
        send({"id": rid, "error": {"code": -32603, "message": "TypeError: fetch failed"}})
        return
    elif sc == "badreq":
        chunk(sid, "Half a")
        send({"id": rid, "error": {"code": -32603, "message": "Invalid argument: tool schema rejected"}})
        return
    elif sc == "ask":
        # Item 1176, as the real one did (2026-12-05): `ask_question` goes
        # `pending`, the question is said as text, the prompt ends
        # `end_turn`; the next prompt is the answer and completes the call.
        q = {"questions": [{"is_multi_select": False, "options": ["Red", "Blue"],
                            "question": "Which color do you prefer?"}]}
        call = {"toolCallId": "call_q1", "name": "ask_question", "args": q, "kind": "other",
                "title": "Run ask_question", "rawInput": q}
        if sid not in ASKED:
            ASKED.add(sid)
            update(sid, dict(call, sessionUpdate="tool_call", status="in_progress"))
            update(sid, dict(call, sessionUpdate="tool_call_update", status="pending"))
            chunk(sid, "Which color do you prefer?\n- [1] Red\n- [2] Blue")
        else:
            said = " ".join(b.get("text", "") for b in msg["params"]["prompt"] if b.get("type") == "text")
            log({"answer": said})
            update(sid, dict(call, sessionUpdate="tool_call_update", status="in_progress"))
            update(sid, dict(call, sessionUpdate="tool_call_update", status="completed"))
            chunk(sid, "You chose " + said + ".")
    elif sc == "browser":
        # Item 1323b: two Playwright calls, each asking permission as agy
        # asks for every MCP call: a navigate, then a snapshot.
        answers = []
        for cid, tool, args in (("b1", "browser_navigate", {"url": "https://example.com"}),
                                ("b2", "browser_snapshot", {})):
            raw = {"ServerName": "playwright", "ToolName": tool, "Arguments": args}
            call = {"sessionUpdate": "tool_call", "toolCallId": cid, "name": "call_mcp_tool",
                    "kind": "execute", "title": "MCP Tool " + tool, "status": "pending", "rawInput": raw}
            update(sid, call)
            PERM[0] += 1
            pid = str(PERM[0])
            send({"id": pid, "method": "session/request_permission", "params": {
                "sessionId": sid, "toolCall": call,
                "options": [{"optionId": "once", "name": "Allow", "kind": "allow_once"},
                            {"optionId": "always", "name": "Always", "kind": "allow_always"},
                            {"optionId": "deny", "name": "Deny", "kind": "reject_once"}]}})
            while True:
                m = next_msg()
                if m.get("id") == pid and "method" not in m:
                    break
            answers.append(m.get("result", {}).get("outcome", {}))
            update(sid, dict(call, sessionUpdate="tool_call_update", status="completed"))
        log({"browser_answers": answers})
        chunk(sid, "Done.")
    elif sc in ("ask-poll", "ask-poll-unfinished", "ask-poll-failed"):
        # Item 1251: a poll-mode `ask_engine` (shapes as the real agy's,
        # 2026-12-11): the start answers with a ticket; each poll is a
        # `call_mcp_tool` of its own, asking permission like any MCP call.
        def mcp(cid, tool, args, status, text=None):
            raw = {"ServerName": "nightloom", "ToolName": tool, "Arguments": args}
            u = {"sessionUpdate": "tool_call_update", "toolCallId": cid, "name": "call_mcp_tool",
                 "kind": "execute", "title": "MCP Tool " + tool, "status": status, "rawInput": raw}
            if text is not None:
                u["content"] = [{"type": "content", "content": {"type": "text", "text": text}}]
            return u
        task = {"engine": "claude", "task": "Read a.txt and report."}
        update(sid, dict(mcp("a1", "ask_engine", task, "in_progress"), sessionUpdate="tool_call"))
        update(sid, mcp("a1", "ask_engine", task, "completed",
                        "Still running — ticket h1. The Claude helper has run 1m 00s. Call "
                        "ask_engine_result with ticket \"h1\" to wait for its report."))
        if sc == "ask-poll-unfinished":
            chunk(sid, "I will look later.")
        else:
            PERM[0] += 1
            pid = str(PERM[0])
            ask = dict(mcp("p1", "ask_engine_result", {"ticket": "h1"}, "pending"), sessionUpdate="tool_call")
            send({"id": pid, "method": "session/request_permission", "params": {
                "sessionId": sid, "toolCall": ask,
                "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                            {"optionId": "deny", "name": "Deny", "kind": "reject_once"}]}})
            while True:
                m = next_msg()
                if m.get("id") == pid and "method" not in m:
                    break
            log({"decision": m.get("result", {}).get("outcome", {})})
            update(sid, mcp("p1", "ask_engine_result", {"ticket": "h1"}, "completed",
                            "Still running — ticket h1. The Claude helper has run 3m 30s."))
            update(sid, dict(mcp("p2", "ask_engine_result", {"ticket": "h1"}, "in_progress"),
                             sessionUpdate="tool_call"))
            if sc == "ask-poll-failed":
                update(sid, mcp("p2", "ask_engine_result", {"ticket": "h1"}, "failed",
                                "the helper's runner failed: boom"))
            else:
                update(sid, mcp("p2", "ask_engine_result", {"ticket": "h1"}, "completed",
                                "The code word is heliotrope."))
            chunk(sid, "Done.")
    elif sc == "steer":
        chunk(sid, "Working")
        while True:
            m = next_msg()
            if m.get("method") == "session/cancel":
                send({"id": rid, "result": {"stopReason": "cancelled"}})
                return
            if m.get("method") != "session/prompt":
                continue
            said = " ".join(b.get("text", "") for b in m["params"]["prompt"] if b.get("type") == "text")
            if flag("refuse-steer"):
                send({"id": m["id"], "error": {"code": -32603, "message": "a prompt is already running"}})
                chunk(sid, " and done.")
                break
            # As the real one did (2026-12-04): the first prompt is
            # answered at once, `end_turn` with no usage; the stream carries
            # on and the second prompt's answer ends the turn.
            send({"id": rid, "result": {"stopReason": "end_turn"}})
            chunk(sid, " still going")
            chunk(sid, "Heard: " + said)
            send({"id": m["id"], "result": {"stopReason": "end_turn", "usage": usage(sid, 11)}})
            return
    send({"id": rid, "result": {"stopReason": "end_turn", "usage": usage(sid, 42)}})


def main():
    global INPUT
    if len(sys.argv) > 1 and sys.argv[1] == "--version":
        print("agy 1.5.20")
        return
    if len(sys.argv) > 1 and sys.argv[1] == "models":
        print("gemini-4-neon\ngemini-4-carbon")
        return
    # Item 1216e: the write driver's pre-checks. `agy_mcp.txt` is what
    # `agy mcp list` prints (absent: none configured), `agy_plugins.json`
    # what `agy plugin list --json` prints (absent: `[]`); the `extras_fail`
    # flag makes both fail.
    if sys.argv[1:3] in (["mcp", "list"], ["plugin", "list"]):
        if os.path.exists(os.path.join(DIR, "extras_fail")):
            sys.exit(1)
        name, default = ("agy_mcp.txt", "No MCP servers configured.") if sys.argv[1] == "mcp" else ("agy_plugins.json", "[]")
        path = os.path.join(DIR, name)
        print(open(path).read() if os.path.exists(path) else default)
        return
    log({"pid": os.getpid(), "argv": sys.argv[1:]})
    INPUT = lines()
    while True:
        msg = next_msg()
        method = msg.get("method")
        rid = msg.get("id")
        if method == "initialize":
            caps = {"loadSession": True, "load_session": True,
                    "promptCapabilities": {"image": not flag("no-image"), "audio": False,
                                           "embeddedContext": True},
                    "auth": {"logout": {}, **({"status": {}} if flag("auth-status") else {})}}
            sc_caps = {"close": {}, "load": {}, "list": {}, "additionalDirectories": {}, "fork": {}}
            if not flag("no-resume"):
                sc_caps["resume"] = {}
            caps["sessionCapabilities"] = sc_caps
            send({"id": rid, "result": {"protocolVersion": 1, "agentCapabilities": caps,
                                        "agentInfo": {"name": "Antigravity ACP Server", "version": "1.5.24"},
                                        "authMethods": [{"id": "oauth-personal", "name": "Log in with Google",
                                                         "description": "Log in with your Google account"}]}})
        elif method == "session/new":
            if scenario() == "signed-out":
                send({"id": rid, "error": {"code": -32000, "message": "Authentication required"}})
                continue
            sid = str(uuid.uuid4())
            remember(sid)
            send({"id": rid, "result": session_result(sid)})
        elif method in ("session/resume", "session/load"):
            sid = msg["params"]["sessionId"]
            if sid not in known():
                send({"id": rid, "error": {"code": -32002, "message": "Session not found: " + sid}})
                continue
            if method == "session/load":
                update(sid, {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "old"}})
                chunk(sid, "replayed answer")
            send({"id": rid, "result": session_result(sid)})
        elif method == "session/set_config_option":
            p = msg["params"]
            pick = {"model": MODELS, "thought_level": EFFORTS, "mode": MODES}.get(p["configId"], [])
            values = [o["value"] for o in pick]
            if p["value"] not in values:
                send({"id": rid, "error": {"code": -32602, "message": "unknown value " + str(p["value"])}})
                continue
            config[p["configId"]] = p["value"]
            send({"id": rid, "result": {"configOptions": options()}})
        elif method == "session/prompt":
            if scenario() == "slow":
                time.sleep(0.2)
            prompt(msg)
        elif method == "session/cancel":
            pass
        # Item 1326: Settings' check closes its empty session; `logout` signs the fake out;
        # `auth/status` answers only with the `auth-status` flag (the real 1.5.32 does not offer it).
        elif method == "session/close":
            send({"id": rid, "result": {}})
        elif method == "logout":
            with open(os.path.join(DIR, "scenario"), "w") as f:
                f.write("signed-out")
            send({"id": rid, "result": {}})
        elif method == "auth/status" and flag("auth-status"):
            state = "unauthenticated" if scenario() == "signed-out" else "authenticated"
            send({"id": rid, "result": {"state": state}})
        elif rid is not None and method is not None:
            send({"id": rid, "error": {"code": -32601, "message": "Method not found"}})


if __name__ == "__main__":
    main()
