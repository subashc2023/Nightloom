#!/usr/bin/env python3
"""A stand-in for `agy acp` (item 1125): the Agent Client Protocol shapes the
docs show (agentclientprotocol.com/protocol/schema; antigravity.google
/docs/ide/extensions/acp.md), nothing more. No network, no account.

FAKE_GEMINI_DIR holds `scenario` (what the next prompt does), `calls.jsonl`
(every line received, a {"pid"} per process, a {"decision"} per permission
answered) and `sessions.txt` (sessions that survive a restart).

Scenarios: text, tool, approve, hang, deaf, signed-out, quota, exit, slow,
steer (a second session/prompt mid-turn steers it; flag `refuse-steer`
refuses it instead). Flag `no-image` turns image prompts off.
`--version` prints a version; `models` prints slugs.
"""
import json, os, sys, uuid, time

DIR = os.environ.get("FAKE_GEMINI_DIR", ".")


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
EFFORTS = [{"value": v, "name": v.title()} for v in ["low", "medium", "high", "xhigh", "max"]]
config = {"model": "gemini-4-neon", "thinking": "medium"}


def options():
    return [
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": config["model"], "options": MODELS},
        {"id": "thinking", "name": "Thinking level", "category": "thought_level",
         "type": "select", "currentValue": config["thinking"], "options": EFFORTS},
    ]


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
        update(sid, {"sessionUpdate": "usage_update", "used": 1234, "size": 512000})
    elif sc == "tool":
        update(sid, {"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "echo hi",
                     "kind": "execute", "status": "pending", "rawInput": {"command": "echo hi"}})
        update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed",
                     "content": [{"type": "content", "content": {"type": "text", "text": "hi\n"}}]})
        chunk(sid, "Done.")
    elif sc == "approve":
        update(sid, {"sessionUpdate": "tool_call", "toolCallId": "t2", "title": "rm build.log",
                     "kind": "execute", "status": "pending", "rawInput": {"command": "rm build.log"}})
        send({"id": "perm-1", "method": "session/request_permission", "params": {
            "sessionId": sid,
            "toolCall": {"toolCallId": "t2", "title": "rm build.log", "kind": "execute"},
            "options": [
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                {"optionId": "always", "name": "Always allow", "kind": "allow_always"},
                {"optionId": "deny", "name": "Deny", "kind": "reject_once"},
            ]}})
        while True:
            m = next_msg()
            if m.get("id") == "perm-1" and "method" not in m:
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
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": "t2", "status": "completed",
                         "content": [{"type": "content", "content": {"type": "text", "text": "removed"}}]})
            chunk(sid, "Removed it.")
        else:
            update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": "t2", "status": "failed"})
            chunk(sid, "Left it alone.")
    elif sc == "hang":
        chunk(sid, "Working")
        wait_cancel(sid)
        send({"id": rid, "result": {"stopReason": "cancelled"}})
        return
    elif sc == "deaf":
        chunk(sid, "Working")
        while True:
            next_msg()
    elif sc == "exit":
        chunk(sid, "Half a")
        sys.exit(3)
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
            # The doc's claim, as an ACP server might do it: the first
            # prompt ends cancelled, the second carries on and ends the turn.
            send({"id": rid, "result": {"stopReason": "cancelled"}})
            chunk(sid, "Heard: " + said)
            send({"id": m["id"], "result": {"stopReason": "end_turn"}})
            return
    send({"id": rid, "result": {"stopReason": "end_turn"}})


def main():
    global INPUT
    if len(sys.argv) > 1 and sys.argv[1] == "--version":
        print("agy 1.5.20")
        return
    if len(sys.argv) > 1 and sys.argv[1] == "models":
        print("gemini-4-neon\ngemini-4-carbon")
        return
    log({"pid": os.getpid(), "argv": sys.argv[1:]})
    INPUT = lines()
    while True:
        msg = next_msg()
        method = msg.get("method")
        rid = msg.get("id")
        if method == "initialize":
            caps = {"loadSession": True, "promptCapabilities": {"image": not flag("no-image")}}
            if not flag("no-resume"):
                caps["sessionCapabilities"] = {"resume": {}}
            send({"id": rid, "result": {"protocolVersion": 1, "agentCapabilities": caps,
                                        "authMethods": [{"id": "oauth-personal", "name": "Log in with Google"}]}})
        elif method == "session/new":
            if scenario() == "signed-out":
                send({"id": rid, "error": {"code": -32000, "message": "Authentication required"}})
                continue
            sid = str(uuid.uuid4())
            remember(sid)
            send({"id": rid, "result": {"sessionId": sid, "configOptions": options()}})
        elif method in ("session/resume", "session/load"):
            sid = msg["params"]["sessionId"]
            if sid not in known():
                send({"id": rid, "error": {"code": -32002, "message": "Session not found: " + sid}})
                continue
            if method == "session/load":
                update(sid, {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "old"}})
                chunk(sid, "replayed answer")
            send({"id": rid, "result": {"configOptions": options()}})
        elif method == "session/set_config_option":
            p = msg["params"]
            values = [o["value"] for o in (MODELS if p["configId"] == "model" else EFFORTS)]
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
        elif rid is not None and method is not None:
            send({"id": rid, "error": {"code": -32601, "message": "Method not found"}})


if __name__ == "__main__":
    main()
