//! The engines a batch row is asked on: OpenRouter's chat completions (one
//! HTTP request a row, real money) and his Claude plan (`claude -p`, one
//! process a row, plan quota). Tests use a fake ([`Engine`] is the seam).

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

/// A model given as `plan:<model>` runs on his Claude plan.
pub const PLAN_PREFIX: &str = "plan:";
/// OpenRouter's chat completions endpoint.
pub const OPENROUTER_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
/// One request's limit.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
/// Waits before the retries of a rate-limited or failed request.
const BACKOFF: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(8)];
/// The most of an error body kept in a record.
const ERROR_CHARS: usize = 300;

/// One row's request.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    /// The model id as the engine takes it (no `plan:`).
    pub model: String,
    pub prompt: String,
    pub system: Option<String>,
    pub schema: Option<Value>,
    pub provider: Option<String>,
    pub effort: Option<String>,
    pub max_tokens: u32,
    /// Sent as `provider.max_price` (USD per million tokens): no provider
    /// dearer than the price the reserve was built on may serve the row.
    pub max_price: Option<super::Rate>,
}

/// One row's answer, or why there is none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reply {
    pub answer: Option<String>,
    pub error: Option<String>,
    pub finish_reason: Option<String>,
    pub provider: Option<String>,
    /// The model that answered, when the engine says.
    pub model: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cost_usd: f64,
    pub plan_equiv_usd: Option<f64>,
    /// Calls that may have been billed but whose cost never came back
    /// (a timeout or cut connection after sending, an unreadable reply).
    pub possibly_billed: u32,
}

impl Reply {
    pub fn failed(e: impl Into<String>) -> Self {
        Self {
            error: Some(e.into()),
            ..Self::default()
        }
    }
}

#[async_trait::async_trait]
pub trait Engine: Send + Sync {
    async fn ask(&self, q: &Question) -> Reply;
}

fn clip(s: &str) -> String {
    if s.chars().count() <= ERROR_CHARS {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(ERROR_CHARS).collect::<String>())
    }
}

// ---- OpenRouter -------------------------------------------------------------

pub struct OpenRouter {
    key: String,
    url: String,
    client: reqwest::Client,
    /// The price, for a reply that carries no `usage.cost`.
    rate: Option<super::Rate>,
}

impl OpenRouter {
    pub fn new(key: String, rate: Option<super::Rate>) -> Self {
        Self::at(key, OPENROUTER_URL.into(), rate)
    }

    /// At another address (a test's local server).
    pub fn at(key: String, url: String, rate: Option<super::Rate>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_default();
        Self {
            key,
            url,
            client,
            rate,
        }
    }
}

/// The request body for `q`. `usage.include` asks OpenRouter for the cost;
/// a named provider is pinned (no fallbacks); a schema is sent strict.
pub fn openrouter_body(q: &Question) -> Value {
    let mut messages = Vec::new();
    if let Some(s) = q.system.as_deref().filter(|s| !s.trim().is_empty()) {
        messages.push(json!({"role": "system", "content": s}));
    }
    messages.push(json!({"role": "user", "content": q.prompt}));
    let mut body = json!({
        "model": q.model,
        "messages": messages,
        "max_tokens": q.max_tokens,
        "usage": {"include": true},
    });
    let mut provider = serde_json::Map::new();
    if let Some(p) = q.provider.as_deref().filter(|p| !p.trim().is_empty()) {
        provider.insert("order".into(), json!([p]));
        provider.insert("allow_fallbacks".into(), json!(false));
    }
    if let Some(r) = q.max_price {
        provider.insert(
            "max_price".into(),
            json!({"prompt": r.input, "completion": r.output}),
        );
    }
    if !provider.is_empty() {
        body["provider"] = Value::Object(provider);
    }
    if let Some(e) = &q.effort {
        body["reasoning"] = json!({"effort": e});
    }
    if let Some(schema) = &q.schema {
        body["response_format"] = json!({
            "type": "json_schema",
            "json_schema": {"name": "answer", "strict": true, "schema": schema},
        });
    }
    body
}

/// A chat-completions reply (HTTP 200) read into a [`Reply`].
pub fn parse_openrouter(v: &Value, rate: Option<super::Rate>) -> Reply {
    let u = &v["usage"];
    let n = |x: &Value| x.as_u64().unwrap_or(0);
    let input_tokens = n(&u["prompt_tokens"]);
    let output_tokens = n(&u["completion_tokens"]);
    let cost = u["cost"]
        .as_f64()
        .or_else(|| rate.map(|r| r.cost(input_tokens, output_tokens)))
        .unwrap_or(0.0);
    let choice = &v["choices"][0];
    let error = v["error"]["message"]
        .as_str()
        .or_else(|| choice["error"]["message"].as_str())
        .map(clip);
    Reply {
        answer: choice["message"]["content"].as_str().map(str::to_string),
        error,
        finish_reason: choice["finish_reason"]
            .as_str()
            .or_else(|| choice["native_finish_reason"].as_str())
            .map(str::to_string),
        provider: v["provider"].as_str().map(str::to_string),
        model: v["model"].as_str().map(str::to_string),
        input_tokens,
        output_tokens,
        reasoning_tokens: n(&u["completion_tokens_details"]["reasoning_tokens"]),
        cost_usd: cost,
        plan_equiv_usd: None,
        possibly_billed: 0,
    }
}

/// Whether an HTTP status is worth a retry.
fn transient(status: u16) -> bool {
    status == 408 || status == 429 || status >= 500
}

#[async_trait::async_trait]
impl Engine for OpenRouter {
    async fn ask(&self, q: &Question) -> Reply {
        let body = openrouter_body(q);
        let scrub = |s: &str| crate::agent::cross::scrub(s, Some(&self.key));
        let mut last = String::new();
        let mut billed = 0;
        for wait in std::iter::once(None).chain(BACKOFF.iter().map(Some)) {
            if let Some(w) = wait {
                tokio::time::sleep(*w).await;
            }
            let sent = self
                .client
                .post(&self.url)
                .bearer_auth(&self.key)
                .header("X-Title", "Nightloom batch")
                .json(&body)
                .send()
                .await;
            let resp = match sent {
                Ok(r) => r,
                Err(e) => {
                    // Not connected or not built: never reached OpenRouter.
                    // Anything else (a timeout, a cut reply) may be billed.
                    if !(e.is_connect() || e.is_builder()) {
                        billed += 1;
                    }
                    last = clip(&scrub(&format!("request failed: {e}")));
                    continue;
                }
            };
            let status = resp.status().as_u16();
            let text = match resp.text().await {
                Ok(t) => t,
                Err(e) => {
                    billed += 1;
                    last = clip(&scrub(&format!("the reply was cut: {e}")));
                    continue;
                }
            };
            if status == 200 {
                let mut r = match serde_json::from_str::<Value>(&text) {
                    Ok(v) => parse_openrouter(&v, self.rate),
                    Err(e) => {
                        billed += 1;
                        Reply::failed(format!("the reply is not JSON: {e}"))
                    }
                };
                r.possibly_billed += billed;
                return r;
            }
            last = clip(&scrub(&format!("HTTP {status}: {text}")));
            if !transient(status) {
                break;
            }
        }
        Reply {
            possibly_billed: billed,
            ..Reply::failed(last)
        }
    }
}

// ---- his Claude plan --------------------------------------------------------

/// `claude -p` on his Max plan: one process a row, no tools, no settings
/// file, no MCP server, one turn; the prompt on stdin.
pub struct ClaudePlan {
    pub binary: PathBuf,
}

impl ClaudePlan {
    pub fn new() -> Self {
        Self {
            binary: PathBuf::from(crate::agent::resolve_binary("claude")),
        }
    }
}

impl Default for ClaudePlan {
    fn default() -> Self {
        Self::new()
    }
}

/// The command line for `q` (the prompt goes on stdin).
pub fn plan_argv(q: &Question) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p",
        "--output-format",
        "json",
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--max-turns",
        "1",
        "--no-session-persistence",
    ]
    .map(String::from)
    .to_vec();
    if !q.model.is_empty() {
        a.push("--model".into());
        a.push(q.model.clone());
    }
    if let Some(s) = q.system.as_deref().filter(|s| !s.trim().is_empty()) {
        a.push("--append-system-prompt".into());
        a.push(s.to_string());
    }
    a
}

/// The prompt `claude -p` is sent: with a schema, the JSON-only line.
pub fn plan_prompt(q: &Question) -> String {
    match &q.schema {
        Some(s) => format!(
            "{}\n\nAnswer with one JSON value and nothing else, matching this JSON Schema:\n{}",
            q.prompt, s
        ),
        None => q.prompt.clone(),
    }
}

/// `claude -p --output-format json`'s one object read into a [`Reply`].
pub fn parse_plan(v: &Value) -> Reply {
    let u = &v["usage"];
    let n = |x: &Value| x.as_u64().unwrap_or(0);
    let is_error = v["is_error"].as_bool().unwrap_or(false);
    let result = v["result"].as_str().map(str::to_string);
    Reply {
        error: is_error.then(|| {
            clip(&format!(
                "{}: {}",
                v["subtype"].as_str().unwrap_or("error"),
                result.as_deref().unwrap_or("")
            ))
        }),
        answer: if is_error { None } else { result },
        finish_reason: v["stop_reason"]
            .as_str()
            .or_else(|| v["subtype"].as_str())
            .map(str::to_string),
        provider: Some("claude-plan".into()),
        model: v["modelUsage"]
            .as_object()
            .and_then(|m| m.keys().next().cloned()),
        input_tokens: n(&u["input_tokens"])
            + n(&u["cache_read_input_tokens"])
            + n(&u["cache_creation_input_tokens"]),
        output_tokens: n(&u["output_tokens"]),
        reasoning_tokens: 0,
        cost_usd: 0.0,
        plan_equiv_usd: v["total_cost_usd"].as_f64(),
        possibly_billed: 0,
    }
}

#[async_trait::async_trait]
impl Engine for ClaudePlan {
    async fn ask(&self, q: &Question) -> Reply {
        use tokio::io::AsyncWriteExt;
        let mut cmd = tokio::process::Command::new(&self.binary);
        cmd.args(plan_argv(q))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            // His plan's login, never a key or another address.
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("ANTHROPIC_AUTH_TOKEN")
            .env_remove("ANTHROPIC_BASE_URL")
            .env("PATH", crate::agent::child_path());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return Reply::failed(format!("could not start claude: {e}")),
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(plan_prompt(q).as_bytes()).await;
        }
        let out = match tokio::time::timeout(REQUEST_TIMEOUT, child.wait_with_output()).await {
            Ok(Ok(o)) => o,
            Ok(Err(e)) => return Reply::failed(format!("claude failed: {e}")),
            Err(_) => return Reply::failed("claude took over 5 minutes"),
        };
        let text = String::from_utf8_lossy(&out.stdout);
        match serde_json::from_str::<Value>(text.trim()) {
            Ok(v) => parse_plan(&v),
            Err(_) => Reply::failed(clip(&format!(
                "claude exited {} without a JSON result: {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            ))),
        }
    }
}
