#!/usr/bin/env python3
"""A stand-in for the `codex` CLI, for Nightloom's tests and its window harness (item 1120).

Standard library only. It speaks what the build read of the Codex app-server protocol
(nightshift-code/notes/runner-design/1120-codex-protocol-notes-2026-12-03.md): newline-delimited
JSON-RPC over stdio with no "jsonrpc" field. It talks to no network and reads no account.
Shapes checked against the real `codex app-server` 0.173.0 on 2026-12-03 (its generated schema and a
signed-out live run: nightshift-code/notes/runner-design/1120-verify-report-2026-12-03.md).
Between runs it remembers one thing, in FAKE_CODEX_DIR: threads started that never ran a turn.
`thread/resume` refuses those as the real server does ("no rollout found for thread id …": a thread
is written to disk at its first turn) and accepts any other id.

Run as the CLI would be:

    fake_app_server.py app-server        the protocol, on stdio
    fake_app_server.py --version         prints a version line
    fake_app_server.py login status      exit 0 (signed in) or 1 (the `signed_out` scenario)
    fake_app_server.py logout            exit 0

Two environment variables:

    FAKE_CODEX_DIR       a folder. `<dir>/scenario` (one word) is read at each `turn/start`, so a test
                         can change it between turns; `<dir>/calls.jsonl` gets one line per message
                         this process received, and one `{"pid": N}` line at start.
    FAKE_CODEX_SCENARIO  the scenario when there is no such file (default `plain`).

Scenarios (the word names what the next turn does):

    plain            a thinking summary, then "Hello from Codex." in three deltas, usage, completed
    approval         a command that asks first: accepted, it runs; declined, the reply says so
    patch            a file change that asks first
    tools            a command, a file change, an MCP call and a web search, none asking
    limit            the turn fails: usageLimitExceeded (account/rateLimits/read answers with a reset)
    limit_noreset    the same, and account/rateLimits/read fails
    unauthorized     the turn fails: unauthorized
    signed_out       as the real server signed out: `login status` exits 1, model/list still answers,
                     a turn starts, retries on 401 (`error` with willRetry, a `warning`), then fails
                     with codexErrorInfo {"httpConnectionFailed": {"httpStatusCode": 401}}
    login_ok         account/login/start answers an address, then account/login/completed success
    login_fail       the same, then completed with success false and Codex's words
    login_wait       the address only; the login ends on account/login/cancel
    list_refused     `login status` exits 1 and model/list is refused (not seen from the real
                     server, which lists models signed out; kept for the cache fallback)
    failed           the turn fails with a plain message after one delta
    slow             forty deltas a tenth of a second apart; `turn/interrupt` ends it interrupted
    steered          as the real 0.173.0 server did with a steer (item 1121's finish): the turn's own
                     `userMessage` item first, then one message of twenty deltas a tenth of a second
                     apart; a steer taken meanwhile is put into the thread only after that message
                     (a `userMessage` item with its input), and a second message answers it
    die              two deltas, then the process exits (code 1) mid-reply
    die_in_tool      a command starts (one line of output), then the process exits mid-call (item 1320)
    capped           as 0.173.0 sends a reply its output cap ended (item 1320, read from the openai/codex
                     source at rust-v0.173.0): one delta, then the turn fails with
                     "Incomplete response returned, reason: max_output_tokens", codexErrorInfo `other`
    capped_empty     the same with no delta first
    questions        the server asks things this build does not answer (user input, permissions,
                     an MCP elicitation), then replies
    nodelta          a reply that arrives only as the completed item (no deltas)
    compacts         a plain reply during which Codex compacts the thread (a `contextCompaction`
                     item and `thread/compacted`)
    unkept           `turn/start` names a turn that the thread never keeps (not in `thread/turns/list`,
                     refused as a fork's `lastTurnId`), and the turn fails before anything is written
                     (the 1121 review's finding 4)
    turns_refused    `thread/turns/list` is refused (finding 3); turns run as `plain`

Item 1121 (shapes from the real 0.173.0 server, nightshift-code/notes/runner-design/
1121-usage-pass-2026-12-03.md): each thread's turn ids are kept in FAKE_CODEX_DIR/threads.json, so
`thread/turns/list` lists them, `thread/fork {threadId, lastTurnId}` makes a thread holding the turns
through `lastTurnId` with the same ids (the parent untouched), `thread/compact/start` answers `{}` and
runs as a turn (failing 401 in `signed_out`, waiting for `turn/interrupt` in `slow`), and
`turn/steer {threadId, expectedTurnId, input}` answers `{turnId}` while that turn runs.
"""

import contextlib
import fcntl
import json
import os
import queue
import sys
import threading
import time

DIR = os.environ.get("FAKE_CODEX_DIR") or ""
OUT_LOCK = threading.Lock()
LOG_LOCK = threading.Lock()


def scenario():
    if DIR:
        try:
            with open(os.path.join(DIR, "scenario"), encoding="utf-8") as f:
                word = f.read().strip()
                if word:
                    return word
        except OSError:
            pass
    return os.environ.get("FAKE_CODEX_SCENARIO") or "plain"


def log(entry):
    if not DIR:
        return
    with LOG_LOCK:
        with open(os.path.join(DIR, "calls.jsonl"), "a", encoding="utf-8") as f:
            f.write(json.dumps(entry) + "\n")


def unwritten(add=None, drop=None):
    """The threads started that never ran a turn (FAKE_CODEX_DIR/unwritten, one id a line)."""
    path = os.path.join(DIR, "unwritten") if DIR else ""
    with LOG_LOCK, across_processes():
        try:
            with open(path, encoding="utf-8") as f:
                ids = [l.strip() for l in f if l.strip()]
        except OSError:
            ids = []
        if path and (add or drop):
            ids = [i for i in ids if i != drop] + ([add] if add else [])
            write_whole(path, "".join(i + "\n" for i in ids))
    return ids


@contextlib.contextmanager
def across_processes():
    """1121w2 review: a council's seats are separate fake servers sharing DIR. LOG_LOCK is per process, so one
    seat read threads.json while another had truncated it ("w") — an empty read, an unknown thread, a seat that
    failed to fork (the flaky stopped_during_the_seats test, 2 of 45 runs under load). An flock serialises the
    read-modify-write across processes; write_whole replaces the file in one rename."""
    if not DIR:
        yield
        return
    with open(os.path.join(DIR, "store.lock"), "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)


def write_whole(path, text):
    tmp = "%s.%d.tmp" % (path, os.getpid())
    with open(tmp, "w", encoding="utf-8") as f:
        f.write(text)
    os.replace(tmp, path)


STORE = {"threads": {}, "next": 0}


def store(change=None):
    """Each thread's turn ids and the turn counter (FAKE_CODEX_DIR/threads.json), across processes."""
    global STORE
    path = os.path.join(DIR, "threads.json") if DIR else ""
    with LOG_LOCK, across_processes():
        if path:
            try:
                with open(path, encoding="utf-8") as f:
                    STORE = json.load(f)
            except (OSError, ValueError):
                pass
        if change:
            out = change(STORE)
            if path:
                write_whole(path, json.dumps(STORE))
            return out
        return STORE


def new_turn(thread, kept=True):
    def add(st):
        st["next"] += 1
        turn = "turn_%d" % st["next"]
        if kept:
            st["threads"].setdefault(thread, []).append(turn)
        return turn
    return store(add)


def send(message):
    with OUT_LOCK:
        sys.stdout.write(json.dumps(message) + "\n")
        sys.stdout.flush()


def notify(method, params):
    send({"method": method, "params": params})


# The fake's one model: its default window and its maximum (the real catalog has 272,000-500,000
# and 272,000-872,000).
DEFAULT_WINDOW = 272000
MAX_WINDOW = 400000

MODELS = [
    {
        "id": "gpt-fake-large",
        "model": "gpt-fake-large",
        "displayName": "GPT Fake Large",
        "hidden": False,
        "defaultReasoningEffort": "medium",
        "supportedReasoningEfforts": [
            {"reasoningEffort": "low", "description": "Fast"},
            {"reasoningEffort": "medium", "description": "Balanced"},
            {"reasoningEffort": "high", "description": "Deep"},
        ],
        "inputModalities": ["text", "image"],
        "isDefault": True,
    },
    {
        "id": "gpt-fake-mini",
        "model": "gpt-fake-mini",
        "displayName": "GPT Fake Mini",
        "hidden": False,
        "defaultReasoningEffort": "low",
        "supportedReasoningEfforts": [{"reasoningEffort": "low", "description": "Fast"}],
        "isDefault": False,
    },
    {
        "id": "gpt-fake-hidden",
        "model": "gpt-fake-hidden",
        "displayName": "Hidden",
        "hidden": True,
        "supportedReasoningEfforts": [],
        "isDefault": False,
    },
]


class Server:
    def __init__(self):
        self.initialized = False
        self.threads = 0
        self.turns = 0
        self.server_ids = 9000
        self.answers = {}  # server request id -> Queue
        self.interrupts = {}  # turn id -> Event
        self.windows = {}  # thread id -> the window its config asked for
        self.ready = {}  # thread id -> its MCP servers ready (item 1323c)
        self.running = set()  # turn ids in progress
        self.steers = {}  # turn id -> steered inputs not yet put into the thread

    def window(self, thread):
        """As the real server: `config.model_context_window` clamped to the model's maximum, then
        95% of it; with none asked, 95% of the default."""
        asked = self.windows.get(thread)
        return min(asked, MAX_WINDOW) * 95 // 100 if asked else DEFAULT_WINDOW * 95 // 100

    # ---- requests the server makes of the client ----

    def ask(self, method, params, wait=30.0):
        self.server_ids += 1
        rid = self.server_ids
        box = queue.Queue()
        self.answers[rid] = box
        send({"method": method, "id": rid, "params": params})
        try:
            answer = box.get(timeout=wait)
        except queue.Empty:
            answer = {"timeout": True}
        notify("serverRequest/resolved", {"threadId": params.get("threadId"), "requestId": rid})
        return answer

    # ---- one turn, on its own thread ----

    def agent_message(self, thread, turn, item_id, parts, pause=0.0, stop=None):
        notify("item/started", {"threadId": thread, "turnId": turn,
                                "item": {"type": "agentMessage", "id": item_id, "text": ""}})
        said = ""
        for part in parts:
            if stop is not None and stop.is_set():
                break
            notify("item/agentMessage/delta",
                   {"threadId": thread, "turnId": turn, "itemId": item_id, "delta": part})
            said += part
            if pause:
                time.sleep(pause)
        notify("item/completed", {"threadId": thread, "turnId": turn,
                                  "item": {"type": "agentMessage", "id": item_id, "text": said}})

    def usage(self, thread, turn, inp=1200, cached=1000, out=30, reasoning=10):
        notify("thread/tokenUsage/updated", {
            "threadId": thread, "turnId": turn,
            "tokenUsage": {
                "total": {"inputTokens": inp, "cachedInputTokens": cached, "outputTokens": out,
                          "reasoningOutputTokens": reasoning, "totalTokens": inp + out},
                "last": {"inputTokens": inp, "cachedInputTokens": cached, "outputTokens": out,
                         "reasoningOutputTokens": reasoning, "totalTokens": inp + out},
                "modelContextWindow": self.window(thread),
            },
        })

    def done(self, thread, turn, status="completed", error=None):
        self.running.discard(turn)
        notify("turn/completed", {"threadId": thread, "turn": {
            "id": turn, "status": status, "items": [], "error": error}})

    def run_compact(self, thread, turn, kind):
        stop = self.interrupts[turn]
        notify("turn/started", {"threadId": thread,
                                "turn": {"id": turn, "status": "inProgress", "items": []}})
        item = {"type": "contextCompaction", "id": "compact_%s" % turn}
        notify("item/started", {"threadId": thread, "turnId": turn, "item": item})
        if kind in ("signed_out", "unauthorized"):
            error = {"message": "Error running remote compact task: unexpected status 401 Unauthorized: "
                                "Missing bearer or basic authentication in header",
                     "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 401}},
                     "additionalDetails": None}
            notify("error", {"threadId": thread, "turnId": turn, "error": error, "willRetry": False})
            return self.done(thread, turn, "failed", error)
        if kind == "failed":
            error = {"message": "Error running remote compact task: stream disconnected",
                     "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 503}}}
            return self.done(thread, turn, "failed", error)
        if kind == "slow":
            stop.wait(4.0)
            if stop.is_set():
                return self.done(thread, turn, "interrupted")
        notify("item/completed", {"threadId": thread, "turnId": turn, "item": item})
        notify("thread/compacted", {"threadId": thread, "turnId": turn})
        self.done(thread, turn)

    def servers_up(self, thread, params):
        # Item 1323b: each MCP server in the thread's config comes up after
        # the answer, as the real server's do (`startupStatus/updated`).
        # Item 1323c: as on the real 0.173, a turn sees only the servers
        # ready when it starts (`turn_tools` in the log); scenario
        # `slow_servers` holds each one back 1.5 s.
        names = [k.split(".", 1)[1] for k in (params.get("config") or {})
                 if k.startswith("mcp_servers.")]
        ready = self.ready.setdefault(thread, set())

        def status(name, what):
            notify("mcpServer/startupStatus/updated", {
                "threadId": thread, "name": name, "environmentId": None,
                "status": what, "error": None, "failureReason": None})

        for name in names:
            status(name, "starting")
        if scenario() != "slow_servers":
            for name in names:
                ready.add(name)
                status(name, "ready")
            return

        def later():
            time.sleep(1.5)
            for name in names:
                ready.add(name)
                status(name, "ready")
        threading.Thread(target=later, daemon=True).start()

    def run_turn(self, thread, turn, kind):
        stop = self.interrupts[turn]
        notify("turn/started", {"threadId": thread,
                                "turn": {"id": turn, "status": "inProgress", "items": []}})
        if kind in ("limit", "limit_noreset"):
            error = {"message": "You've hit your usage limit. Try again later.",
                     "codexErrorInfo": "usageLimitExceeded"}
            notify("error", {"threadId": thread, "turnId": turn, "error": error, "willRetry": False})
            return self.done(thread, turn, "failed", error)
        if kind == "unauthorized":
            error = {"message": "401 Unauthorized: sign in again", "codexErrorInfo": "unauthorized",
                     "additionalDetails": None}
            return self.done(thread, turn, "failed", error)
        if kind == "signed_out":
            said = ("unexpected status 401 Unauthorized: Missing bearer or basic authentication "
                    "in header, url: https://api.openai.com/v1/responses")
            for i in range(1, 3):
                notify("error", {"threadId": thread, "turnId": turn, "willRetry": True, "error": {
                    "message": "Reconnecting... %d/5" % i,
                    "codexErrorInfo": {"responseStreamDisconnected": {"httpStatusCode": 401}},
                    "additionalDetails": said, "misalignment": None}})
            notify("warning", {"threadId": thread,
                               "message": "Falling back from WebSockets to HTTPS transport. " + said})
            error = {"message": said, "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 401}},
                     "additionalDetails": None, "misalignment": None}
            notify("error", {"threadId": thread, "turnId": turn, "error": error, "willRetry": False})
            return self.done(thread, turn, "failed", error)
        if kind == "unkept":
            error = {"message": "stream disconnected before completion",
                     "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 503}}}
            return self.done(thread, turn, "failed", error)
        if kind == "failed":
            self.agent_message(thread, turn, "msg_1", ["Half a"])
            error = {"message": "stream disconnected before completion",
                     "codexErrorInfo": {"httpConnectionFailed": {"httpStatusCode": 503}}}
            return self.done(thread, turn, "failed", error)
        if kind == "overflow":
            # Item 1318: a refusal after part of a reply stays an error.
            self.agent_message(thread, turn, "msg_1", ["Half a"])
            error = {"message": "Codex ran out of room in the model's context window.",
                     "codexErrorInfo": "contextWindowExceeded"}
            return self.done(thread, turn, "failed", error)
        if kind == "steered":
            def user_message(item_id, content):
                item = {"type": "userMessage", "id": item_id, "content": content}
                notify("item/started", {"threadId": thread, "turnId": turn, "item": item})
                notify("item/completed", {"threadId": thread, "turnId": turn, "item": item})
            user_message("user_0", self.first_input)
            self.agent_message(thread, turn, "msg_1", ["%d\n" % i for i in range(1, 21)],
                               pause=0.1, stop=stop)
            taken = self.steers.get(turn) or []
            for i, content in enumerate(taken):
                user_message("user_steer_%d" % i, content)
            if taken:
                self.agent_message(thread, turn, "msg_2", ["STEERED"])
            self.usage(thread, turn)
            return self.done(thread, turn)
        if kind == "slow":
            self.agent_message(thread, turn, "msg_1", ["tick %d " % i for i in range(40)],
                               pause=0.1, stop=stop)
            if stop.is_set():
                return self.done(thread, turn, "interrupted")
            self.usage(thread, turn)
            return self.done(thread, turn)
        if kind == "die":
            notify("item/started", {"threadId": thread, "turnId": turn,
                                    "item": {"type": "agentMessage", "id": "msg_1", "text": ""}})
            for part in ["Half ", "a reply"]:
                notify("item/agentMessage/delta",
                       {"threadId": thread, "turnId": turn, "itemId": "msg_1", "delta": part})
            time.sleep(0.2)
            os._exit(1)
        if kind == "die_in_tool":
            cmd = {"type": "commandExecution", "id": "cmd_1", "command": "sleep 60", "cwd": "/tmp",
                   "status": "inProgress"}
            notify("item/started", {"threadId": thread, "turnId": turn, "item": cmd})
            notify("item/commandExecution/outputDelta",
                   {"threadId": thread, "turnId": turn, "itemId": "cmd_1", "delta": "started\n"})
            time.sleep(0.2)
            os._exit(1)
        if kind in ("capped", "capped_empty"):
            if kind == "capped":
                # The source keeps an incomplete item for traces only, so no `item/completed`.
                notify("item/started", {"threadId": thread, "turnId": turn,
                                        "item": {"type": "agentMessage", "id": "msg_1", "text": ""}})
                notify("item/agentMessage/delta",
                       {"threadId": thread, "turnId": turn, "itemId": "msg_1", "delta": "Half a"})
            error = {"message": "Incomplete response returned, reason: max_output_tokens",
                     "codexErrorInfo": "other", "additionalDetails": None}
            notify("error", {"threadId": thread, "turnId": turn, "error": error, "willRetry": False})
            return self.done(thread, turn, "failed", error)
        if kind in ("approval", "patch"):
            if kind == "approval":
                item = {"type": "commandExecution", "id": "cmd_1", "command": "touch made-by-codex.txt",
                        "cwd": "/tmp", "status": "inProgress", "commandActions": []}
                method = "item/commandExecution/requestApproval"
                params = {"itemId": "cmd_1", "threadId": thread, "turnId": turn,
                          "reason": "writes a file", "command": item["command"], "cwd": "/tmp"}
            else:
                item = {"type": "fileChange", "id": "patch_1", "status": "inProgress",
                        "changes": [{"path": "/tmp/a.txt", "kind": "add", "diff": "+hello\n"}]}
                method = "item/fileChange/requestApproval"
                params = {"itemId": "patch_1", "threadId": thread, "turnId": turn,
                          "reason": "adds a file"}
            notify("item/started", {"threadId": thread, "turnId": turn, "item": item})
            answer = self.ask(method, params)
            decision = (answer.get("result") or {}).get("decision")
            log({"decision": decision})
            if decision in ("accept", "acceptForSession"):
                if kind == "approval":
                    notify("item/commandExecution/outputDelta",
                           {"threadId": thread, "turnId": turn, "itemId": "cmd_1", "delta": "ran\n"})
                    item.update(status="completed", aggregatedOutput="ran\n", exitCode=0)
                else:
                    item.update(status="completed")
                notify("item/completed", {"threadId": thread, "turnId": turn, "item": item})
                self.agent_message(thread, turn, "msg_1", ["Done."])
            elif decision == "cancel":
                item.update(status="declined")
                notify("item/completed", {"threadId": thread, "turnId": turn, "item": item})
                return self.done(thread, turn, "interrupted")
            else:
                item.update(status="declined")
                notify("item/completed", {"threadId": thread, "turnId": turn, "item": item})
                self.agent_message(thread, turn, "msg_1", ["Skipped: you declined it."])
            self.usage(thread, turn)
            return self.done(thread, turn)
        if kind == "tools":
            cmd = {"type": "commandExecution", "id": "cmd_1", "command": "ls", "cwd": "/tmp",
                   "status": "inProgress"}
            notify("item/started", {"threadId": thread, "turnId": turn, "item": cmd})
            notify("item/commandExecution/outputDelta",
                   {"threadId": thread, "turnId": turn, "itemId": "cmd_1", "delta": "a.txt\nb.txt\n"})
            cmd = dict(cmd, status="failed", aggregatedOutput="a.txt\nb.txt\n", exitCode=2)
            notify("item/completed", {"threadId": thread, "turnId": turn, "item": cmd})
            self.usage(thread, turn, inp=1000, cached=0, out=20, reasoning=0)
            patch = {"type": "fileChange", "id": "patch_1", "status": "inProgress",
                     "changes": [{"path": "/tmp/a.txt", "kind": "update", "diff": "-a\n+b\n"}]}
            notify("item/started", {"threadId": thread, "turnId": turn, "item": patch})
            notify("item/completed", {"threadId": thread, "turnId": turn,
                                      "item": dict(patch, status="completed")})
            mcp = {"type": "mcpToolCall", "id": "mcp_1", "server": "docs", "tool": "search",
                   "status": "inProgress", "arguments": {"q": "nightloom"}, "result": None, "error": None}
            notify("item/started", {"threadId": thread, "turnId": turn, "item": mcp})
            notify("item/completed", {"threadId": thread, "turnId": turn, "item": dict(
                mcp, status="completed", result={"content": [{"type": "text", "text": "found it"}]})})
            # A web search arrives whole: no `item/started`.
            notify("item/completed", {"threadId": thread, "turnId": turn, "item": {
                "type": "webSearch", "id": "web_1", "query": "nightloom codex",
                "action": {"type": "search", "query": "nightloom codex"}}})
            self.agent_message(thread, turn, "msg_1", ["All four ran."])
            self.usage(thread, turn, inp=1500, cached=1000, out=40, reasoning=5)
            return self.done(thread, turn)
        if kind == "questions":
            a = self.ask("item/tool/requestUserInput",
                         {"threadId": thread, "turnId": turn, "itemId": "ask_1",
                          "questions": [{"id": "q1", "header": "Pick", "question": "Which one?",
                                         "isOther": True, "isSecret": False,
                                         "options": [{"label": "Red", "description": "warm"},
                                                     {"label": "Blue", "description": "calm"}]}],
                          "isBlocking": True, "autoResolutionMs": None})
            b = self.ask("item/permissions/requestApproval",
                         {"threadId": thread, "turnId": turn, "itemId": "perm_1", "cwd": "/tmp",
                          "permissions": {"network": {"enabled": True}}})
            c = self.ask("mcpServer/elicitation/request",
                         {"threadId": thread, "turnId": turn, "serverName": "docs", "mode": "form",
                          "message": "Fill this in", "requestedSchema": {"type": "object"}})
            log({"unanswered": [a, b, c]})
            # Item 1176: the turn goes on with his answer.
            try:
                chose = a["result"]["answers"]["q1"]["answers"][0]
                said = "You chose " + chose + "." if chose in ("Red", "Blue") else "I went on without them."
            except (KeyError, TypeError, IndexError):
                said = "I went on without them."
            self.agent_message(thread, turn, "msg_1", [said])
            self.usage(thread, turn)
            return self.done(thread, turn)
        if kind == "browserapproval":
            # Item 1323b: two Playwright calls Codex asks about (an asking
            # chat's tools are `prompt`): a navigate, then a snapshot.
            meta = lambda tool, args: {"codex_approval_kind": "mcp_tool_call", "tool_name": tool,
                                       "tool_params": args}
            a = self.ask("mcpServer/elicitation/request",
                         {"threadId": thread, "turnId": turn, "serverName": "playwright", "mode": "form",
                          "message": "Allow browser_navigate?", "requestedSchema": {"type": "object"},
                          "_meta": meta("browser_navigate", {"url": "https://example.com"})})
            b = self.ask("mcpServer/elicitation/request",
                         {"threadId": thread, "turnId": turn, "serverName": "playwright", "mode": "form",
                          "message": "Allow browser_snapshot?", "requestedSchema": {"type": "object"},
                          "_meta": meta("browser_snapshot", {})})
            log({"mcp_answers": [a, b]})
            self.agent_message(thread, turn, "msg_1", ["Done."])
            self.usage(thread, turn)
            return self.done(thread, turn)
        if kind == "mcpapproval":
            # Item 1216 (review of 0735e416, finding 5): one call announced
            # with its arguments spelled apart from `tool_params` (null vs
            # {}), one never announced; Codex asks for both.
            notify("item/started", {"threadId": thread, "turnId": turn, "item": {
                "type": "mcpToolCall", "id": "mcp_1", "server": "docs", "tool": "look",
                "arguments": None, "status": "inProgress"}})
            meta = lambda tool: {"codex_approval_kind": "mcp_tool_call", "tool_name": tool,
                                 "tool_params": {}}
            a = self.ask("mcpServer/elicitation/request",
                         {"threadId": thread, "turnId": turn, "serverName": "docs", "mode": "form",
                          "message": "Allow look?", "requestedSchema": {"type": "object"},
                          "_meta": meta("look")})
            b = self.ask("mcpServer/elicitation/request",
                         {"threadId": thread, "turnId": turn, "serverName": "docs", "mode": "form",
                          "message": "Allow peek?", "requestedSchema": {"type": "object"},
                          "_meta": meta("peek")})
            log({"mcp_answers": [a, b]})
            notify("item/completed", {"threadId": thread, "turnId": turn, "item": {
                "type": "mcpToolCall", "id": "mcp_1", "server": "docs", "tool": "look",
                "arguments": None, "status": "completed",
                "result": {"content": [{"type": "text", "text": "looked"}]}}})
            self.agent_message(thread, turn, "msg_1", ["Done."])
            self.usage(thread, turn)
            return self.done(thread, turn)
        if kind == "askhelper":
            # Item 1251 review: an `ask_engine` call of nightloom's own
            # server, whose helper's stream the test has put in `forks/`.
            args = {"engine": "claude", "task": "Read a.txt and report."}
            item = {"type": "mcpToolCall", "id": "ask_1", "server": "nightloom",
                    "tool": "ask_engine", "arguments": args, "status": "inProgress"}
            notify("item/started", {"threadId": thread, "turnId": turn, "item": item})
            notify("item/completed", {"threadId": thread, "turnId": turn, "item": dict(
                item, status="completed",
                result={"content": [{"type": "text", "text": "The report."}]})})
            self.agent_message(thread, turn, "msg_1", ["Done."])
            self.usage(thread, turn)
            return self.done(thread, turn)
        if kind == "nodelta":
            notify("item/completed", {"threadId": thread, "turnId": turn, "item": {
                "type": "reasoning", "id": "rs_1", "summary": ["Weighing it."], "content": []}})
            notify("item/completed", {"threadId": thread, "turnId": turn, "item": {
                "type": "agentMessage", "id": "msg_1", "text": "Whole at once."}})
            self.usage(thread, turn)
            return self.done(thread, turn)
        if kind == "compacts":
            item = {"type": "contextCompaction", "id": "compact_1"}
            notify("item/started", {"threadId": thread, "turnId": turn, "item": item})
            notify("item/completed", {"threadId": thread, "turnId": turn, "item": item})
            notify("thread/compacted", {"threadId": thread, "turnId": turn})
        # plain
        notify("item/started", {"threadId": thread, "turnId": turn,
                                "item": {"type": "reasoning", "id": "rs_1", "summary": [], "content": []}})
        notify("item/reasoning/summaryTextDelta",
               {"threadId": thread, "turnId": turn, "itemId": "rs_1", "summaryIndex": 0,
                "delta": "Thinking it over."})
        notify("item/completed", {"threadId": thread, "turnId": turn, "item": {
            "type": "reasoning", "id": "rs_1", "summary": ["Thinking it over."], "content": []}})
        self.agent_message(thread, turn, "msg_1", ["Hello", " from", " Codex."], pause=0.01)
        self.usage(thread, turn)
        self.done(thread, turn)

    # ---- requests the client makes ----

    def handle(self, msg):
        method = msg.get("method")
        rid = msg.get("id")
        params = msg.get("params") or {}
        if method is None:
            # An answer to something this server asked.
            box = self.answers.pop(rid, None)
            if box is not None:
                box.put(msg)
            return
        if rid is None:
            if method == "initialized":
                self.initialized = True
            return

        def ok(result):
            send({"id": rid, "result": result})

        def err(message, code=-32600, data=None):
            error = {"code": code, "message": message}
            if data is not None:
                error["data"] = data
            send({"id": rid, "error": error})

        if method == "initialize":
            return ok({"userAgent": "fake-codex/0.0.1", "codexHome": DIR or "/tmp/fake-codex-home",
                       "platformFamily": "unix", "platformOs": "macos"})
        if not self.initialized:
            return err("Not initialized")
        kind = scenario()
        if method == "test/exit":
            os._exit(0)
        if method == "model/list":
            if kind == "list_refused":
                return err("Not signed in", data={"type": "unauthorized"})
            return ok({"data": MODELS, "nextCursor": None})
        if method == "account/login/start":
            # Item 1121 wave 2: the shapes measured live, signed out, 2026-12-04.
            ok({"type": "chatgpt", "loginId": "login-1",
                "authUrl": "https://auth.openai.com/oauth/authorize?fake=1"})
            if kind == "login_ok":
                notify("account/login/completed", {"loginId": "login-1", "success": True, "error": None})
            elif kind == "login_fail":
                notify("account/login/completed", {"loginId": "login-1", "success": False,
                                                   "error": "Login server error: Login was not completed"})
            return
        if method == "account/login/cancel":
            ok({"status": "canceled"})
            notify("account/login/completed", {"loginId": params.get("loginId"), "success": False,
                                               "error": "Login server error: Login was not completed"})
            return
        if method == "account/rateLimits/read":
            if kind == "limit_noreset":
                return err("rate limits are unavailable")
            return ok({"rateLimits": {
                "limitId": "codex", "limitName": None,
                "primary": {"usedPercent": 100, "windowDurationMins": 300, "resetsAt": 1790000000},
                "secondary": {"usedPercent": 40, "windowDurationMins": 10080, "resetsAt": 1790500000},
                "rateLimitReachedType": None}})
        if method == "thread/start":
            self.threads += 1
            thread = "thr_fake_%d_%d" % (os.getpid(), self.threads)
            unwritten(add=thread)
            self.windows[thread] = (params.get("config") or {}).get("model_context_window")
            store(lambda st: st["threads"].setdefault(thread, []))
            ok({"thread": {"id": thread, "sessionId": thread, "preview": "", "ephemeral": False,
                           "modelProvider": "openai", "forkedFromId": None, "turns": []},
                "model": params.get("model") or "gpt-fake-large", "modelProvider": "openai"})
            notify("thread/started", {"thread": {"id": thread}})
            return self.servers_up(thread, params)
        if method == "thread/resume":
            thread = params.get("threadId")
            if not thread:
                return err("threadId is required")
            if thread in unwritten():
                return err("no rollout found for thread id %s" % thread)
            self.windows[thread] = (params.get("config") or {}).get("model_context_window")
            ok({"thread": {"id": thread, "ephemeral": False}})
            return self.servers_up(thread, params)
        if method == "turn/start":
            thread = params.get("threadId")
            if not thread:
                return err("threadId is required")
            unwritten(drop=thread)
            log({"turn_tools": sorted(self.ready.get(thread, set()))})
            self.turns += 1
            turn = new_turn(thread, kept=kind != "unkept")
            self.interrupts[turn] = threading.Event()
            self.running.add(turn)
            ok({"turn": {"id": turn, "status": "inProgress", "items": [], "error": None}})
            self.steers[turn] = []
            self.first_input = params.get("input") or []
            worker = threading.Thread(target=self.run_turn, args=(thread, turn, kind), daemon=True)
            return worker.start()
        if method == "turn/interrupt":
            stop = self.interrupts.get(params.get("turnId"))
            if stop is not None:
                stop.set()
            return ok({})
        if method == "thread/turns/list":
            if kind == "turns_refused":
                return err("Unknown method: thread/turns/list", code=-32601)
            turns = list(store()["threads"].get(params.get("threadId"), []))
            if params.get("sortDirection") == "desc":
                turns.reverse()
            if params.get("limit"):
                turns = turns[:params["limit"]]
            return ok({"data": [{"id": t, "status": "completed", "items": [], "error": None}
                                for t in turns], "nextCursor": None})
        if method == "thread/fork":
            parent = params.get("threadId")
            turns = list(store()["threads"].get(parent, []))
            last = params.get("lastTurnId")
            if last is not None:
                if last not in turns:
                    return err("turn %s was not found in thread %s" % (last, parent))
                turns = turns[:turns.index(last) + 1]
            self.threads += 1
            thread = "thr_fork_%d_%d" % (os.getpid(), self.threads)
            store(lambda st: st["threads"].__setitem__(thread, turns))
            self.windows[thread] = (params.get("config") or {}).get("model_context_window")
            ok({"thread": {"id": thread, "sessionId": thread, "forkedFromId": parent,
                                  "ephemeral": bool(params.get("ephemeral")),
                                  "turns": [{"id": t, "status": "completed", "items": []} for t in turns]},
                       "model": params.get("model") or "gpt-fake-large", "modelProvider": "openai"})
            return self.servers_up(thread, params)
        if method == "thread/compact/start":
            thread = params.get("threadId")
            if not thread:
                return err("threadId is required")
            turn = new_turn(thread)
            self.interrupts[turn] = threading.Event()
            self.running.add(turn)
            ok({})
            worker = threading.Thread(target=self.run_compact, args=(thread, turn, kind), daemon=True)
            return worker.start()
        if method == "turn/steer":
            turn = params.get("expectedTurnId")
            if turn not in self.running:
                return err("no active turn to steer")
            self.steers.setdefault(turn, []).append(params.get("input") or [])
            return ok({"turnId": turn})
        return err("Unknown method: %s" % method, code=-32601)


def app_server(flags=()):
    log({"pid": os.getpid(), "flags": list(flags)})
    server = Server()
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        log(msg)
        server.handle(msg)


def main(argv):
    if argv[:1] == ["--version"]:
        print("codex-cli 0.0.1-fake")
        return 0
    if argv[:2] == ["login", "status"]:
        if scenario() in ("signed_out", "list_refused"):
            print("Not logged in")
            return 1
        # A real CLI prints who is signed in here; the app must never show or keep this line.
        print("Logged in using ChatGPT as someone@example.org")
        return 0
    if argv[:1] == ["logout"]:
        log({"cli": "logout"})
        print("Successfully logged out")
        return 0
    if argv[:1] == ["app-server"]:
        app_server(argv[1:])
        return 0
    # Item 1216d: `codex mcp list --json` — the servers in `mcp.json` (none
    # when it is absent); `mcp_list_fails` makes the command fail.
    if argv[:3] == ["mcp", "list", "--json"]:
        log({"cli": "mcp list"})
        if os.path.exists(os.path.join(DIR, "mcp_list_fails")):
            sys.stderr.write("Error: failed to load configuration\n")
            return 1
        try:
            print(open(os.path.join(DIR, "mcp.json")).read())
        except OSError:
            print("[]")
        return 0
    sys.stderr.write("fake codex: unknown arguments %r\n" % (argv,))
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
