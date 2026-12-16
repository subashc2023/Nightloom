//! The transport: one child process speaking JSON-RPC over stdio, one JSON
//! object per line, the `"jsonrpc"` field omitted (item 1120).
//!
//! Nothing here knows a Codex method name beyond the `initialize` /
//! `initialized` handshake — it correlates requests with responses by id and
//! hands everything else (notifications, and requests the server makes of
//! the client) to whoever holds the [`Client`]. That is the seam
//! [`super`] describes: a second CLI with a line-delimited JSON-RPC server
//! reuses this file as it is.
//!
//! The child's stderr is discarded and its stdout is never logged: either
//! may name the signed-in account.

use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot};

/// How long the handshake may take before the server is called hung.
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(20);

/// Why a call on the transport failed.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ClientError {
    /// The binary is not there to run.
    #[error("{0} was not found")]
    NotFound(String),
    /// It is there and would not start.
    #[error("could not start {binary}: {why}")]
    Spawn { binary: String, why: String },
    /// The server answered the request with an error.
    #[error("{message}")]
    Rpc {
        code: i64,
        message: String,
        /// The error's `data`, when the server sent one.
        data: Option<Value>,
    },
    /// The process exited, or its pipe closed, before the answer.
    #[error("the app-server exited")]
    Closed,
    /// No answer within the caller's limit.
    #[error("the app-server did not answer {0} in time")]
    Timeout(String),
}

/// What the server sent that is not the answer to a request.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Notification {
        method: String,
        params: Value,
    },
    /// The server asks the client (an approval): answer with
    /// [`Client::respond`] or [`Client::respond_error`] under the same id.
    Request {
        id: Value,
        method: String,
        params: Value,
    },
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, ClientError>>>>>;

/// A running app-server and the pipe to it. Dropping it kills the process.
pub struct Client {
    child: Child,
    stdin: tokio::sync::Mutex<ChildStdin>,
    next_id: AtomicU64,
    pending: Pending,
    incoming: mpsc::UnboundedReceiver<Incoming>,
    reader: tokio::task::JoinHandle<()>,
    /// Whether every line carries `"jsonrpc": "2.0"` (ACP servers want it;
    /// Codex's app-server leaves it out). Item 1125.
    jsonrpc: bool,
    /// His "always" answers on this process's cards (item 1305b), kept
    /// here rather than handed to the CLI so his rules still meet every
    /// later call: for this process's life, as the CLI's own session cache
    /// would have kept them.
    pub(crate) always: crate::agent::engine_rules::Always,
}

/// How a server is greeted (item 1125: a second protocol on this
/// transport). [`Client::spawn`] is Codex's.
#[derive(Debug, Clone)]
pub struct Handshake {
    /// The `initialize` request's params.
    pub initialize: Value,
    /// Send the `initialized` notification after the answer (Codex does;
    /// the Agent Client Protocol has no such notification).
    pub initialized: bool,
    /// Put `"jsonrpc": "2.0"` on every line.
    pub jsonrpc: bool,
}

/// Who the client says it is in `initialize`.
#[derive(Debug, Clone)]
pub struct ClientInfo {
    pub name: String,
    pub title: String,
    pub version: String,
}

impl ClientInfo {
    /// Nightloom's own (`clientInfo.name` is `nightloom`).
    pub fn nightloom() -> Self {
        Self {
            name: "nightloom".into(),
            title: "Nightloom".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }
}

impl Client {
    /// Start `binary args…` in `cwd` and complete the handshake.
    ///
    /// `kill_on_drop`: the process never outlives its `Client`. The child's
    /// `PATH` is this process's widened one ([`crate::child_path`]) — a
    /// Dock-launched app inherits launchd's four directories, and the
    /// commands the model runs need the rest.
    pub async fn spawn(
        binary: &Path,
        args: &[&str],
        cwd: Option<&Path>,
        info: &ClientInfo,
    ) -> Result<Self, ClientError> {
        let handshake = Handshake {
            initialize: json!({ "clientInfo": {
                "name": info.name, "title": info.title, "version": info.version,
            } }),
            initialized: true,
            jsonrpc: false,
        };
        Self::spawn_with(binary, args, cwd, &handshake)
            .await
            .map(|(client, _)| client)
    }

    /// [`spawn`](Self::spawn) with another protocol's greeting; returns the
    /// `initialize` answer beside the client (item 1125).
    pub async fn spawn_with(
        binary: &Path,
        args: &[&str],
        cwd: Option<&Path>,
        handshake: &Handshake,
    ) -> Result<(Self, Value), ClientError> {
        let shown = binary.display().to_string();
        let mut cmd = Command::new(binary);
        cmd.args(args)
            .env("PATH", path_for(binary))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(cwd) = cwd.filter(|c| c.is_dir()) {
            cmd.current_dir(cwd);
        }
        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ClientError::NotFound(shown.clone())
            } else {
                ClientError::Spawn {
                    binary: shown.clone(),
                    why: e.to_string(),
                }
            }
        })?;
        let stdin = child.stdin.take().ok_or_else(|| ClientError::Spawn {
            binary: shown.clone(),
            why: "no stdin pipe".into(),
        })?;
        let stdout = child.stdout.take().ok_or_else(|| ClientError::Spawn {
            binary: shown.clone(),
            why: "no stdout pipe".into(),
        })?;
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let (tx, incoming) = mpsc::unbounded_channel();
        let reader = tokio::spawn(read_loop(stdout, pending.clone(), tx));
        let client = Self {
            child,
            stdin: tokio::sync::Mutex::new(stdin),
            next_id: AtomicU64::new(1),
            pending,
            incoming,
            reader,
            jsonrpc: handshake.jsonrpc,
            always: Default::default(),
        };
        let answer = client
            .request_within("initialize", handshake.initialize.clone(), HANDSHAKE_LIMIT)
            .await
            .map_err(|e| match e {
                // A process that exits at once is a binary that is not an
                // app-server (an old CLI, a wrapper that failed).
                ClientError::Closed => ClientError::Spawn {
                    binary: shown.clone(),
                    why: "it exited before answering `initialize`".into(),
                },
                other => other,
            })?;
        if handshake.initialized {
            client.notify("initialized", json!({})).await?;
        }
        Ok((client, answer))
    }

    /// Send a request and wait for its answer. Notifications and server
    /// requests that arrive meanwhile queue for [`next`](Self::next).
    pub async fn request(&self, method: &str, params: Value) -> Result<Value, ClientError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        lock(&self.pending).insert(id, tx);
        let line = json!({ "method": method, "id": id, "params": params });
        if let Err(e) = self.write(&line).await {
            lock(&self.pending).remove(&id);
            return Err(e);
        }
        rx.await.unwrap_or(Err(ClientError::Closed))
    }

    /// Send a request and hand back the wait for its answer, so the caller
    /// can keep reading [`next`](Self::next) while it runs (item 1125: an
    /// ACP `session/prompt` is answered only when the turn ends).
    pub async fn start_request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<oneshot::Receiver<Result<Value, ClientError>>, ClientError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        lock(&self.pending).insert(id, tx);
        let line = json!({ "method": method, "id": id, "params": params });
        if let Err(e) = self.write(&line).await {
            lock(&self.pending).remove(&id);
            return Err(e);
        }
        Ok(rx)
    }

    /// [`request`](Self::request) with a limit on the wait.
    pub async fn request_within(
        &self,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, ClientError> {
        match tokio::time::timeout(limit, self.request(method, params)).await {
            Ok(answer) => answer,
            Err(_) => Err(ClientError::Timeout(method.to_string())),
        }
    }

    /// Send a notification (no id, no answer).
    pub async fn notify(&self, method: &str, params: Value) -> Result<(), ClientError> {
        self.write(&json!({ "method": method, "params": params }))
            .await
    }

    /// Answer a request the server made.
    pub async fn respond(&self, id: Value, result: Value) -> Result<(), ClientError> {
        self.write(&json!({ "id": id, "result": result })).await
    }

    /// Refuse a request the server made, as JSON-RPC does.
    pub async fn respond_error(
        &self,
        id: Value,
        code: i64,
        message: &str,
    ) -> Result<(), ClientError> {
        self.write(&json!({ "id": id, "error": { "code": code, "message": message } }))
            .await
    }

    /// The next notification or server request; `None` once the process has
    /// exited and everything it sent has been read.
    pub async fn next(&mut self) -> Option<Incoming> {
        self.incoming.recv().await
    }

    /// What has already arrived and is waiting, without waiting for more
    /// (item 1125: the history an ACP `session/load` replays is dropped).
    pub fn drain(&mut self) -> Vec<Incoming> {
        let mut out = Vec::new();
        while let Ok(next) = self.incoming.try_recv() {
            out.push(next);
        }
        out
    }

    /// Whether the process has exited (or its pipe closed).
    pub fn is_closed(&mut self) -> bool {
        self.reader.is_finished() || matches!(self.child.try_wait(), Ok(Some(_)) | Err(_))
    }

    /// The process id, while it runs.
    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    async fn write(&self, value: &Value) -> Result<(), ClientError> {
        let mut value = value.clone();
        if self.jsonrpc {
            value["jsonrpc"] = json!("2.0");
        }
        let value = &value;
        let mut line = serde_json::to_string(value).map_err(|_| ClientError::Closed)?;
        line.push('\n');
        let mut stdin = self.stdin.lock().await;
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|_| ClientError::Closed)?;
        stdin.flush().await.map_err(|_| ClientError::Closed)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.reader.abort();
        let _ = self.child.start_kill();
    }
}

/// The child's `PATH`: [`crate::child_path`], led by the binary's own
/// `../codex-path` folder when there is one — an npm install of Codex keeps
/// its `rg` there and its Node wrapper puts it first; spawning the platform
/// binary directly ([`super::status::private_install`]) does the same here.
pub(crate) fn path_for(binary: &Path) -> std::ffi::OsString {
    let widened = crate::child_path();
    let Some(own) = binary
        .parent()
        .and_then(Path::parent)
        .map(|d| d.join("codex-path"))
        .filter(|d| d.is_dir())
    else {
        return widened;
    };
    let dirs = std::iter::once(own).chain(std::env::split_paths(&widened).collect::<Vec<_>>());
    std::env::join_paths(dirs).unwrap_or(widened)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Route each line: an answer to its waiting request, anything else to the
/// holder. On EOF every waiting request fails with [`ClientError::Closed`]
/// and the channel closes.
async fn read_loop(
    stdout: tokio::process::ChildStdout,
    pending: Pending,
    tx: mpsc::UnboundedSender<Incoming>,
) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Some(message) = parse_line(&line) else {
            continue;
        };
        match message {
            Line::Answer { id, result } => {
                if let Some(waiting) = lock(&pending).remove(&id) {
                    let _ = waiting.send(result);
                }
            }
            Line::Incoming(incoming) => {
                if tx.send(incoming).is_err() {
                    break;
                }
            }
        }
    }
    let waiting: Vec<_> = lock(&pending).drain().collect();
    for (_, tx) in waiting {
        let _ = tx.send(Err(ClientError::Closed));
    }
}

#[derive(Debug, PartialEq)]
enum Line {
    Answer {
        id: u64,
        result: Result<Value, ClientError>,
    },
    Incoming(Incoming),
}

/// One line of the server's stdout, or `None` for a line that is not a
/// message (blank, a stray log line, JSON of another shape).
fn parse_line(line: &str) -> Option<Line> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    let obj = v.as_object()?;
    let method = obj.get("method").and_then(Value::as_str);
    let id = obj.get("id").filter(|i| !i.is_null());
    match (method, id) {
        (Some(method), Some(id)) => Some(Line::Incoming(Incoming::Request {
            id: id.clone(),
            method: method.to_string(),
            params: obj.get("params").cloned().unwrap_or(Value::Null),
        })),
        (Some(method), None) => Some(Line::Incoming(Incoming::Notification {
            method: method.to_string(),
            params: obj.get("params").cloned().unwrap_or(Value::Null),
        })),
        (None, Some(id)) => {
            let id = id.as_u64()?;
            let result = match obj.get("error").filter(|e| !e.is_null()) {
                Some(e) => Err(ClientError::Rpc {
                    code: e.get("code").and_then(Value::as_i64).unwrap_or(0),
                    message: e
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("the app-server reported an error")
                        .to_string(),
                    data: e.get("data").filter(|d| !d.is_null()).cloned(),
                }),
                None => Ok(obj.get("result").cloned().unwrap_or(Value::Null)),
            };
            Some(Line::Answer { id, result })
        }
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_an_answer_a_notification_or_a_server_request() {
        assert_eq!(
            parse_line(r#"{"id":10,"result":{"thread":{"id":"thr_1"}}}"#),
            Some(Line::Answer {
                id: 10,
                result: Ok(json!({"thread": {"id": "thr_1"}})),
            })
        );
        assert_eq!(
            parse_line(r#"{"id":10,"error":{"code":-32600,"message":"Not initialized"}}"#),
            Some(Line::Answer {
                id: 10,
                result: Err(ClientError::Rpc {
                    code: -32600,
                    message: "Not initialized".into(),
                    data: None,
                }),
            })
        );
        assert_eq!(
            parse_line(r#"{"method":"turn/started","params":{"turn":{"id":"t"}}}"#),
            Some(Line::Incoming(Incoming::Notification {
                method: "turn/started".into(),
                params: json!({"turn": {"id": "t"}}),
            }))
        );
        assert_eq!(
            parse_line(
                r#"{"method":"item/commandExecution/requestApproval","id":"srv-1","params":{}}"#
            ),
            Some(Line::Incoming(Incoming::Request {
                id: json!("srv-1"),
                method: "item/commandExecution/requestApproval".into(),
                params: json!({}),
            }))
        );
        for junk in [
            "",
            "   ",
            "not json",
            "[1,2]",
            "{}",
            r#"{"id":"x","result":1}"#,
        ] {
            assert_eq!(parse_line(junk), None, "{junk}");
        }
    }

    #[tokio::test]
    async fn a_binary_that_is_not_there_says_so() {
        let missing = std::env::temp_dir().join(format!("no-codex-{}", uuid::Uuid::new_v4()));
        let err = Client::spawn(&missing, &["app-server"], None, &ClientInfo::nightloom())
            .await
            .err()
            .expect("no such binary");
        assert!(matches!(err, ClientError::NotFound(_)), "{err:?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn requests_are_answered_by_id_and_the_rest_is_handed_on() {
        let fake = super::super::testkit::Fake::new("plain");
        let mut client = Client::spawn(
            &fake.binary,
            &["app-server"],
            None,
            &ClientInfo::nightloom(),
        )
        .await
        .expect("the fake starts");
        let started = client
            .request("thread/start", json!({ "cwd": "/tmp" }))
            .await
            .expect("thread/start answers");
        assert!(started["thread"]["id"].as_str().is_some());
        // The fake announces the thread as a notification after its answer.
        let next = tokio::time::timeout(Duration::from_secs(10), client.next())
            .await
            .expect("a notification")
            .expect("the process is up");
        assert!(
            matches!(&next, Incoming::Notification { method, .. } if method == "thread/started"),
            "{next:?}"
        );
        let err = client
            .request("no/such/method", json!({}))
            .await
            .expect_err("unknown method");
        assert!(matches!(err, ClientError::Rpc { .. }), "{err:?}");
        // The handshake said who it was.
        let calls: Vec<_> = fake
            .calls()
            .into_iter()
            .filter(|c| c.get("method").is_some())
            .collect();
        assert_eq!(calls[0]["method"], "initialize");
        assert_eq!(calls[0]["params"]["clientInfo"]["name"], "nightloom");
        assert_eq!(calls[1]["method"], "initialized");
        assert!(calls.iter().all(|c| c.get("jsonrpc").is_none()));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_server_that_exits_fails_the_waiting_request_and_ends_the_stream() {
        let fake = super::super::testkit::Fake::new("plain");
        let mut client = Client::spawn(
            &fake.binary,
            &["app-server"],
            None,
            &ClientInfo::nightloom(),
        )
        .await
        .expect("the fake starts");
        let err = client
            .request("test/exit", json!({}))
            .await
            .expect_err("the fake exits on this");
        assert_eq!(err, ClientError::Closed);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(10), client.next())
                .await
                .expect("the stream ends"),
            None
        );
        assert!(client.is_closed());
    }
}
