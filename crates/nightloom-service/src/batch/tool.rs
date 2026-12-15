//! The `batch_llm` tool: a chat's door to [`super`]. `estimate` asks
//! nothing; `start` checks everything and starts the run detached, so the
//! turn can end; `status` and `stop` read and stop it. Every answer is a
//! few lines; the rows' answers stay in the output file.

use std::path::{Path, PathBuf};

use nightloom_core::ToolDef;
use nightloom_core::tool::{CancellationToken, Effect, Tool};
use serde_json::{Value, json};

use super::Settings;
use super::cli;

pub const TOOL_NAME: &str = "batch_llm";

pub struct BatchLlm {
    config: Option<PathBuf>,
    /// The chat this server serves (item 1278b): the run's row goes there
    /// when the environment does not say.
    chat: Option<String>,
}

impl BatchLlm {
    pub fn new(config: Option<PathBuf>) -> Self {
        Self { config, chat: None }
    }

    /// The tool for a named chat (item 1278b).
    pub fn for_chat(config: Option<PathBuf>, chat: Option<&str>) -> Self {
        Self {
            config,
            chat: chat.map(str::to_string),
        }
    }
}

fn path_in(root: &Path, p: &str) -> PathBuf {
    let p = Path::new(p);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

/// The tool's arguments read into [`Settings`].
pub fn settings_of(input: &Value, root: &Path) -> Result<Settings, String> {
    let s = |k: &str| {
        input
            .get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    let file = s("input").ok_or("input is required: the JSONL or CSV file of rows")?;
    let template = input
        .get("prompt")
        .and_then(Value::as_str)
        .filter(|v| !v.trim().is_empty())
        .ok_or("prompt is required: the template, with {field} slots")?;
    let model = s("model").ok_or("model is required: an OpenRouter id or plan:<model>")?;
    let mut st = Settings::new(path_in(root, file), template.to_string(), model.to_string());
    if let Some(o) = s("out") {
        st.out = path_in(root, o);
    }
    if let Some(n) = input.get("concurrency").and_then(Value::as_u64) {
        st.concurrency = n as usize;
    }
    if let Some(n) = input.get("max_tokens").and_then(Value::as_u64) {
        st.max_tokens = n.min(u32::MAX as u64) as u32;
    }
    if let Some(x) = input.get("max_usd").and_then(Value::as_f64) {
        st.max_usd = x;
    }
    match input.get("schema") {
        None | Some(Value::Null) => {}
        Some(Value::String(t)) => {
            st.schema =
                Some(serde_json::from_str(t).map_err(|e| format!("schema is not JSON: {e}"))?)
        }
        Some(v) => st.schema = Some(v.clone()),
    }
    st.system = s("system").map(str::to_string);
    st.provider = s("provider").map(str::to_string);
    st.effort = s("effort").map(str::to_ascii_lowercase);
    st.retry = input.get("retry").and_then(Value::as_bool).unwrap_or(false);
    st.validate()?;
    Ok(st)
}

#[async_trait::async_trait]
impl Tool for BatchLlm {
    fn effect(&self) -> Effect {
        Effect::Mutating
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: TOOL_NAME.into(),
            description: "Run one prompt template over every row of a JSONL or CSV file on one \
                 model, in parallel, without writing a script. The prompt's {field} slots are \
                 filled from each row. model: an OpenRouter id (costs real money, capped by \
                 max_usd, default $1) or plan:<model> for the Claude plan. Answers go to a JSONL \
                 file beside the input (row, answer, error, cost, finish reason, provider, \
                 tokens); a re-run skips answered rows, retry re-asks errors and empties. \
                 action estimate: the cost, asking nothing. start: checks, then runs in the \
                 background and answers at once. status / stop: by out (the output file)."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["estimate", "start", "status", "stop"]},
                    "input": {"type": "string", "description": "The rows: a .jsonl or .csv file."},
                    "prompt": {"type": "string", "description": "The template; {field} slots, {a.b} nested."},
                    "model": {"type": "string", "description": "OpenRouter id, or plan:<model>."},
                    "out": {"type": "string", "description": "The output JSONL (default beside the input)."},
                    "concurrency": {"type": "integer", "description": "Rows at once (default 4)."},
                    "schema": {"type": "object", "description": "JSON Schema the answer must match."},
                    "system": {"type": "string"},
                    "provider": {"type": "string", "description": "Pin an OpenRouter provider."},
                    "effort": {"type": "string", "enum": ["minimal", "low", "medium", "high"]},
                    "max_tokens": {"type": "integer", "description": "Per answer (default 2048)."},
                    "max_usd": {"type": "number", "description": "Spend ceiling for the output file (default 1)."},
                    "retry": {"type": "boolean", "description": "Re-ask rows that failed or came back empty."}
                },
                "required": ["action"]
            }),
        }
    }

    async fn call(&self, input: Value, _cancel: &CancellationToken) -> Result<String, String> {
        let root = std::env::current_dir().map_err(|e| e.to_string())?;
        let action = input.get("action").and_then(Value::as_str).unwrap_or("");
        let out_only = || -> Result<PathBuf, String> {
            input
                .get("out")
                .and_then(Value::as_str)
                .filter(|o| !o.trim().is_empty())
                .map(|o| path_in(&root, o))
                .ok_or_else(|| format!("{action} needs out: the output file"))
        };
        match action {
            "status" => cli::status_text(&out_only()?),
            "stop" => cli::stop(&out_only()?),
            "estimate" | "start" => {
                let st = settings_of(&input, &root)?;
                let home = std::env::var_os("HOME").map(PathBuf::from);
                let config = self.config.clone();
                let chat = self.chat.clone();
                let start = action == "start";
                // Reading the file and the prices is blocking work.
                tokio::task::spawn_blocking(move || {
                    let p = cli::prepare(st, config.as_deref(), home.as_deref())
                        .map_err(|e| format!("Refused: {e}"))?;
                    if !start {
                        return Ok(format!(
                            "{} Output would be {}.",
                            p.plan.line(p.settings.engine_kind()),
                            p.settings.out.display()
                        ));
                    }
                    let pid = cli::spawn_detached_from(&p, chat.as_deref())?;
                    Ok(cli::started_text(&p, pid))
                })
                .await
                .map_err(|e| e.to_string())?
            }
            other => Err(format!(
                "action must be estimate, start, status or stop (got {other:?})"
            )),
        }
    }
}
