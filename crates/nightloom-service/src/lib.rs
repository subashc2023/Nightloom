//! nightloom-service: UI-agnostic conversation orchestration over sessions,
//! providers, and tools.
//!
//! Both the CLI REPL and the desktop app drive turns through this crate. It
//! renders nothing and reads no input: streaming progress goes out through a
//! [`TurnEvent`] callback, and interruption comes in through a cancellation
//! token — whatever those mean (stdout + Ctrl-C, IPC events + a button) is
//! the shell's business.

pub mod agent;
pub mod agent_turn;
pub mod approval;
pub mod approval_rules;
pub mod aside_changes;
pub mod aside_compact;
pub mod aside_resume;
pub mod aside_route;
pub mod aside_store;
pub mod attach;
pub mod auto_compact;
pub mod batch;
pub mod bitwarden;
pub mod bitwarden_unlock;
pub mod busy_stretch;
pub mod cache_miss;
pub mod capture;
pub mod centre;
pub mod chain;
pub mod chat_name;
pub mod chat_ops;
pub mod chat_series;
pub mod claude_browser;
pub mod claude_memory;
pub mod cli_auth;
pub mod cli_update;
pub mod codex;
pub mod compact_ledger;
pub mod compact_outcomes;
pub mod compact_telemetry;
pub mod context_ops;
pub mod council;
pub mod credentials;
pub mod credits;
pub mod door;
pub mod dream;
/// Item 1182: ChatGPT's and Gemini's plan readings — logged, paced, kept for the phone.
pub mod engine_plan;
pub mod evidence;
pub mod feedback;
pub mod flat_canary;
pub mod fly_compact;
pub mod fly_warm;
pub mod fly_warm_env;
pub mod fly_warm_server;
/// Item 1125: Gemini (Google AI Pro) through the Antigravity CLI.
pub mod gemini;
pub mod grounding;
pub mod hand_off;
pub mod helper_figures;
pub mod history;
pub mod hold_policy;
pub mod home;
pub mod image_tool;
pub mod import;
pub mod inbox_sort;
pub mod incognito;
pub mod jobs;
#[cfg(all(test, unix))]
mod jobs_live_1177;
pub mod keep;
pub mod keep_warm;
pub mod knowledge;
pub mod layer_note;
pub mod lift;
#[cfg(all(test, unix))]
mod live_1251;
#[cfg(all(test, unix))]
mod live_1323b;
pub mod mcp_server;
pub mod memory_where;
pub mod model_list;
pub mod net_retry;
pub mod nightshift;
pub mod note_edit;
pub mod note_summaries;
pub mod notes_since;
pub mod notes_watch;
pub mod notion;
pub mod observe;
pub mod openrouter_prices;
pub mod outside;
pub mod pace;
pub mod pass_lock;
pub mod phone_keys;
pub mod plan_usage;
pub mod preview;
pub mod price_notice;
pub mod project;
pub mod prompt;
pub mod proposal;
pub mod push;
pub mod question;
#[cfg(all(test, unix))]
mod question_live_1176;
pub mod rail_store;
pub mod ref_action;
pub mod ref_gate;
pub mod remote;
pub mod retrospective;
pub mod runaway;
pub mod saved_login;
pub mod saved_prompts;
pub mod secret;
pub mod serve;
pub mod serve_prompt_hold;
pub mod serve_reads;
pub mod session_figures;
pub mod sidecar;
pub mod start_context;
pub mod store;
pub mod sync;
pub mod terminal_read;
pub mod thread;
pub mod thread_handoff;
pub mod tidy;
pub mod tls;
pub mod toast_log;
pub mod tool_hold;
pub mod tools;
pub mod tuning;
pub mod turn;
pub mod turn_snapshot;
pub mod turn_timing;
pub mod turn_usage;
pub mod usage;
pub mod voice;
pub mod warm_audit;

pub use agent::{
    AgentError, AgentOutcome, AgentSpec, ClaudeCodeAgent, PassSpec, Recorder, carry_transcript,
    child_path, fallback_path_dirs, resolve_binary, searched_locations, widened_path,
};
pub use approval::{Approver, AutoApprove, Decision, PendingCall};
pub use credentials::{CredentialError, KeySource, provider_key, search_key};
pub use nightloom_providers::ProviderKind;
pub use nightloom_providers::count::count_tokens;
pub use nightloom_providers::limits::{claude_code_window, context_limit};
pub use nightloom_providers::models::list_models;
pub use nightloom_providers::pricing::{Price, price};
/// MCP: tools that live in another process.
///
/// Re-exported rather than wrapped. A shell needs the config type to discover
/// servers, the report type to say which ones failed, and nothing in between
/// that this crate could usefully add.
pub mod mcp {
    pub use nightloom_mcp::{McpConfig, McpError, McpTool, ServerReport, ServerSpec, connect_all};
}
pub use knowledge::{LinkGraph, vault_dir};
pub use project::{Note, Project, Registry};
pub use prompt::{
    EngineLayers, KnowledgeContext, ProjectContext, PromptConfig, SubagentRules, agent_preamble,
    agent_prompt, agent_prompt_with, assemble, layer_source, subagent_rules_update_note,
};
pub use sidecar::{SidecarContext, SidecarPart};
pub use turn::{Chat, CompactOutcome, TurnEvent, TurnInput, TurnOutcome};

use nightloom_core::{Provider, ProviderError};
use nightloom_providers::retry::{Retry, RetryNotify};

/// Build a provider and resolve the model, wrapped in retry-on-open
/// (transient failures back off before anything has streamed; mid-stream
/// errors still surface). An explicit `api_key` wins over environment
/// credentials. `on_retry` lets the shell report the stall.
pub fn connect(
    kind: ProviderKind,
    model: Option<String>,
    api_key: Option<String>,
    base_url: Option<String>,
    on_retry: Option<RetryNotify>,
) -> Result<(Box<dyn Provider>, String), ProviderError> {
    let provider = kind.build(api_key, base_url)?;
    let Some(model) = model.or_else(|| kind.default_model().map(String::from)) else {
        return Err(ProviderError::Config(format!(
            "a model is required for provider {kind}"
        )));
    };
    let mut retry = Retry::new(provider);
    if let Some(notify) = on_retry {
        retry = retry.on_retry(notify);
    }
    Ok((Box::new(retry), model))
}
