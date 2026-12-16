//! Built-in tools: the file, search, shell, and planning capability every
//! shell (CLI, desktop) offers.
//!
//! Two things here are load-bearing beyond the code itself.
//!
//! **Descriptions are prompt text.** A `ToolDef.description` is not
//! documentation; it is the only instruction the model gets about when to
//! reach for a tool and how to use it well, and it is paid for on every
//! request. They are written as instructions ("read the file before editing
//! it", "use grep instead of shelling out to rg"), and they are built with
//! `\`-continued literals so that no accidental run of indentation leaks into
//! the model's context — a defect that is invisible in the source and very
//! visible in the tokens.
//!
//! **Errors are prompt text too.** [`Tool::call`]'s `Err` becomes a
//! `ToolResult` with `is_error: true` that is fed straight back to the model,
//! so every message here says what to do next, not merely what went wrong.
//!
//! Path-taking tools are confined to a [`Root`] — see that type for what the
//! confinement does and does not cover. The web tools are the exception that
//! proves it: there is no root for the network, so they are gated by their
//! `Effect` instead — see [`web`].

pub mod add_folder;
mod chats;
mod compact;
mod files;
pub mod make_sheet;
pub mod mark_file;
pub mod notes;
mod remember;
mod review;
mod root;
mod search;
pub mod send_file;
mod shell;
mod task;
mod todo;
mod web;

pub use add_folder::AddFolder;
pub use chats::{
    ChatDir, ChatDirs, READ_ASIDES_WORDS, ReadChat, SEARCH_ASIDES_WORDS, SearchChats, handoff_note,
};
pub use compact::{CompactContext, CompactSignal};
pub use make_sheet::MakeSheet;
pub use mark_file::MarkFile;
pub use remember::Remember;
pub use review::{Review, Reviewer, ReviewerSpec, bench};
pub use root::{Root, VAULT_ALIAS};
pub use send_file::SendFile;
pub use task::{Subagent, TurnHandle};
pub use todo::TodoWrite;
pub use web::{
    Fetch, Fetched, FetchedBody, SearchBackend, WebSearch, env_search_key, search_backend,
    search_backends, web_tools,
};
pub(crate) use web::{SHELL_PHRASE, html_to_text};

use chrono::{Local, Utc};
use nightloom_core::ToolDef;
use nightloom_core::tool::{CancellationToken, Effect, Tool};

/// What a tool says when the turn was interrupted while it was working.
///
/// One string rather than a phrasing per tool, because it is prompt text
/// like every other tool result: the model is reading the wreckage of a turn
/// the user stopped on purpose, and three different sentences for one event
/// invite it to treat them as three different problems. It reports the
/// interruption as a fact and asks for nothing — retrying is the last thing
/// anybody wants here.
pub(crate) const INTERRUPTED: &str =
    "the turn was interrupted before this call finished; nothing was returned";

/// Run `f`, giving up if the turn is cancelled first.
///
/// For work that is genuinely abandonable — a request in flight, where
/// dropping the future closes the connection and leaves nothing behind. A
/// child process is not abandonable and does not use this: `bash` has to kill
/// what it started, so it selects on the token itself and keeps its handle.
pub(crate) async fn interruptible<T>(
    cancel: &CancellationToken,
    f: impl std::future::Future<Output = T>,
) -> Result<T, String> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(INTERRUPTED.to_string()),
        out = f => Ok(out),
    }
}
/// Run a tool's synchronous filesystem work off the async runtime.
///
/// Every built-in read is `std::fs` inside an `async fn`, which is a claim the
/// executor takes at face value and the code does not honour: the future never
/// awaits, so it runs start to finish on its first poll and holds a worker
/// thread for the whole walk.
///
/// That cost two things. The engine batches adjacent `ReadOnly` calls and
/// polls them together, so three reads the model asked for at once ran one
/// after another anyway — real machinery over work that could not overlap,
/// passing its tests only because the scripted tools in them await. And a
/// `grep` over a large tree stalled every other task that happened to share
/// its thread, streaming included.
///
/// The token is handed to the closure rather than raced against it, so the
/// per-entry cancellation checks inside these walks keep working exactly as
/// they did. The engine still waits for the call — a blocking read is not
/// abandonable, which is what [`interruptible`] is for and this is not.
pub(crate) async fn blocking<T, F>(f: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(f).await {
        Ok(out) => out,
        // The closure panicked, or the runtime is going down. Neither is
        // something to retry, and the model gets told rather than left with a
        // call that produced nothing.
        Err(e) => Err(format!("the file system task did not finish: {e}")),
    }
}

use serde_json::{Value, json};
use std::path::PathBuf;

pub(crate) const READ_LIMIT: usize = 16 * 1024;

/// The built-in tools, confined to the current working directory.
pub fn builtin() -> Vec<Box<dyn Tool>> {
    builtin_in(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// The built-in tools, with every path argument resolved against — and
/// confined to — `root`.
///
/// Takes anything `Into<Root>`, so a caller holding a plain path hands over
/// the path. There is no second tree to carry: the docspace is
/// `<workspace>/.agents`, inside the one tree being confined to.
pub fn builtin_in(root: impl Into<Root>) -> Vec<Box<dyn Tool>> {
    let root = root.into();
    vec![
        Box::new(files::ReadFile::new(root.clone())),
        Box::new(files::WriteFile::new(root.clone())),
        Box::new(files::EditFile::new(root.clone())),
        Box::new(files::ListDir::new(root.clone())),
        Box::new(search::Glob::new(root.clone())),
        Box::new(search::Grep::new(root.clone())),
        Box::new(shell::Bash::new(root)),
        Box::new(CurrentTime),
        Box::new(TodoWrite::default()),
    ]
}

fn path_arg(input: &Value) -> Result<String, String> {
    str_arg(input, "path")
}

fn str_arg(input: &Value, name: &str) -> Result<String, String> {
    input[name]
        .as_str()
        .map(String::from)
        .ok_or_else(|| format!("missing required argument: {name}"))
}

fn truncated(text: String) -> String {
    if text.len() <= READ_LIMIT {
        return text;
    }
    let mut cut = READ_LIMIT;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}… (truncated)", &text[..cut])
}

#[cfg(test)]
pub(crate) fn test_dir(name: &str) -> PathBuf {
    // Anything deriving a path from the user's home — a project's session
    // logs and its docspace both do — must land in the temp tree and not in
    // the developer's real `~/.nightloom`. Set here rather than per test
    // because it is a process-wide `OnceLock`: whichever test runs first sets
    // it, and the rest see the same base.
    crate::project::set_config_dir(
        std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
    );
    let dir = std::env::temp_dir().join(format!("nightloom-tools-{}-{name}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct CurrentTime;

#[async_trait::async_trait]
impl Tool for CurrentTime {
    fn effect(&self) -> Effect {
        Effect::ReadOnly
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: "current_time".into(),
            description: "Get the current date and time, local and UTC.".into(),
            input_schema: json!({ "type": "object", "properties": {} }),
        }
    }

    async fn call(&self, _input: Value, _cancel: &CancellationToken) -> Result<String, String> {
        Ok(format!(
            "local: {}\nutc:   {}",
            Local::now().format("%Y-%m-%d %H:%M:%S %:z"),
            Utc::now().format("%Y-%m-%d %H:%M:%S UTC"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nightloom_core::tool::run_tool;

    #[tokio::test]
    async fn current_time_reports_local_and_utc() {
        let out = CurrentTime
            .call(json!({}), &CancellationToken::new())
            .await
            .unwrap();
        assert!(out.starts_with("local: "));
        assert!(out.contains("\nutc:   "));
        assert!(out.ends_with(" UTC"));
    }

    #[tokio::test]
    async fn unknown_tool_becomes_error_result() {
        let tools = builtin();
        let block = run_tool(
            &tools,
            "c1",
            "no_such_tool",
            json!({}),
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(
            block,
            nightloom_core::ContentBlock::ToolResult { is_error: true, .. }
        ));
    }

    #[test]
    fn the_tool_set_is_the_advertised_one() {
        let names: Vec<String> = builtin().iter().map(|t| t.def().name).collect();
        assert_eq!(
            names,
            [
                "read_file",
                "write_file",
                "edit_file",
                "list_dir",
                "glob",
                "grep",
                "bash",
                "current_time",
                "todo_write",
            ]
        );
    }

    /// The classification an approval policy sorts on, pinned in one place.
    ///
    /// A tool that never declares an effect is `Mutating`, so the risk this
    /// guards against is the opposite one: a tool talked into `ReadOnly`
    /// because it is *usually* harmless, after which no user is ever asked
    /// about it again.
    #[test]
    fn effects_are_classified_deliberately() {
        let mut tools = builtin();
        tools.push(Box::new(CompactContext::new(CompactSignal::new())));
        // Added by the shells rather than by `builtin`, and the two whose
        // classification is least obvious: fetching a page reads like a read.
        tools.extend(web_tools(|_| Some("k".into())));
        // Also shell-added. `Session` for a durable write deserves its row
        // here more than most: the argument (the inbox is quarantine, the
        // dream pass is the gate) lives on the impl, and this pin is what
        // makes revisiting it deliberate.
        tools.push(Box::new(Remember::new(std::env::temp_dir(), None)));
        // Shell-added too. `ReadOnly` for a read of the user's own logs on
        // this machine — but it is a read of *other conversations*, which
        // no `Root` confines, so the row is here to make widening what they
        // return (tool results, say) a deliberate act.
        let dirs = ChatDirs {
            active: std::env::temp_dir(),
            all: Vec::new(),
        };
        tools.push(Box::new(SearchChats::new(dirs.clone())));
        tools.push(Box::new(ReadChat::new(dirs)));
        let classified: Vec<(String, Effect)> =
            tools.iter().map(|t| (t.def().name, t.effect())).collect();
        assert_eq!(
            classified,
            [
                ("read_file", Effect::ReadOnly),
                ("write_file", Effect::Mutating),
                ("edit_file", Effect::Mutating),
                ("list_dir", Effect::ReadOnly),
                ("glob", Effect::ReadOnly),
                ("grep", Effect::ReadOnly),
                ("bash", Effect::Mutating),
                ("current_time", Effect::ReadOnly),
                ("todo_write", Effect::Session),
                ("compact_context", Effect::Session),
                ("web_fetch", Effect::Mutating),
                ("web_search", Effect::Mutating),
                ("remember", Effect::Session),
                ("search_chats", Effect::ReadOnly),
                ("read_chat", Effect::ReadOnly),
            ]
            .map(|(name, effect)| (name.to_string(), effect))
        );
    }

    /// Descriptions are tokens the model reads on every request. A wrapped
    /// literal that forgets its line-continuation backslash leaks a long run
    /// of source indentation into the prompt, which is invisible in the
    /// source and was a real defect here — this is the guard against it
    /// coming back.
    #[test]
    fn descriptions_carry_no_stray_whitespace() {
        // The two that are not in `builtin()` still ship descriptions the
        // model pays for, and are the likeliest to be missed by this guard.
        let mut tools = builtin();
        tools.push(Box::new(CompactContext::new(CompactSignal::new())));
        tools.extend(web_tools(|_| Some("k".into())));
        tools.push(Box::new(Subagent::new(
            std::sync::Arc::new(|| Err("not used".into())),
            std::sync::Arc::new(TurnHandle::default()),
        )));
        tools.push(Box::new(Review::new(
            vec![Reviewer::new(
                "gemini",
                "gemini-3-pro, from Google",
                std::sync::Arc::new(|| Err("not used".into())),
            )],
            Root::new("."),
            std::sync::Arc::new(TurnHandle::default()),
        )));
        let dirs = ChatDirs {
            active: std::env::temp_dir(),
            all: Vec::new(),
        };
        tools.push(Box::new(SearchChats::new(dirs.clone())));
        tools.push(Box::new(ReadChat::new(dirs)));
        for tool in tools {
            let def = tool.def();
            let d = &def.description;
            assert!(!d.is_empty(), "{}: empty description", def.name);
            assert!(
                !d.contains("  "),
                "{}: description contains a run of spaces",
                def.name
            );
            assert!(
                !d.contains('\t') && !d.contains(" \n") && !d.contains("\n "),
                "{}: description contains stray indentation",
                def.name
            );
            assert_eq!(d.trim(), d, "{}: description is not trimmed", def.name);
        }
    }
}
