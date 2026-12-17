//! Nightloom's own tools served over MCP, for the Claude Code engine.
//!
//! The mirror image of `nightloom-mcp`'s client. That crate lets tools that
//! live in another process appear as ordinary [`Tool`]s here; this module
//! lets tools that live *here* appear in another process — specifically in
//! `claude -p`, which owns its own loop and tool set and so cannot be handed
//! a `Vec<Box<dyn Tool>>` the way the API engine's `Chat` is. Passed to the
//! CLI as `--mcp-config`, the ~~four~~ five tools below reach the model there
//! as `mcp__nightloom__search_chats` and so on.
//!
//! ~~Four tools, and no more~~ Five tools since 2026-09-16 (`context_status`,
//! below): `search_chats` and `read_chat` (the user's other
//! conversations, which the CLI has no other way into), `remember` (the
//! memory inbox, so an observation made on this engine lands in the same
//! place as one made on the other), and `fetch_page` — the API engine's
//! `web_fetch` under a name that says what it is for. Claude Code's own
//! `WebFetch` runs a page through a summarising model and truncates a long
//! one; asked to reproduce a long post it refused with "content truncated",
//! and the model then worked around it with `curl` and a 30k-token `cat`.
//! Nightloom's fetch returns the extracted text itself, with an `offset` to
//! continue past a cut, which is the tool that job needed.
//!
//! **`context_status` (2026-09-16, nightshift backlog 073).** How full the
//! model's own context window is, from the last turn that completed in this
//! chat: `{used, window, pct, turns}`. The server runs in its own process
//! and has no view of the desktop's state, so the desktop writes the figure
//! to one small file in the config dir at the end of every agent turn
//! ([`write_context_status`], called from `send_agent`) and the tool reads
//! it back. "Last turn" is exact: the turn asking is still running and its
//! own usage is not known until it ends, so the answer is the prefix this
//! turn started from. One file, not one per chat, because one chat runs at
//! a time and the file names its session id for the reader to check.
//!
//! **No approval layer here.** On the API engine every one of these calls
//! goes through [`crate::approval`]; on this engine the CLI's own permission
//! system judges an `mcp__nightloom__*` call like any other tool call, and
//! the user's `~/.claude/settings.json` allowlist is where a standing grant
//! lives. `search_chats` and `read_chat` read the user's own logs on this
//! machine and change nothing; `remember` appends one line to the inbox
//! (`Effect::Session` on the API engine, for the reason `remember.rs`
//! gives); `fetch_page` leaves the machine. A gate of our own in front of a
//! gate of theirs would prompt twice for the same call, or — headless —
//! deny once for it.
//!
//! **A dream's server (2026-09-16, nightshift backlog 070).** Started with
//! `--dream <json>` the server serves **one** tool, `propose_instructions`,
//! and none of the four above: a dream on the Claude Code engine must not
//! be able to read the user's other chats, write to the inbox it is
//! draining, or leave the machine — the same tool set `dream::prepare`
//! gives the API engine's pass, reached the only way the CLI can reach a
//! tool of ours. The JSON names the store the proposal is filed beside, the
//! target it is for and the path of the always-loaded file, and the tool is
//! built by the same `ProposeInstructions::new(..).against(..)` the provider
//! path calls, so the file it writes is the same file by construction.
//! It needs no config dir and reads no registry.
//!
//! The wire is what the client already speaks: newline-delimited JSON-RPC
//! 2.0 over stdio, `initialize` / `tools/list` / `tools/call`. The client's
//! message types are not reused because it has none to reuse — it builds
//! and reads `serde_json::Value`s in place, and so does this. A tool that
//! *ran* and failed comes back as a result with `isError: true` and the
//! tool's message as its text, which is the distinction `client.rs` draws
//! from the other side ("a tool that ran and failed" versus "the server is
//! broken") and the one the protocol draws: the model is meant to read a
//! tool failure and react to it, and a JSON-RPC error is for a request the
//! server could not serve at all. Those are here too — an unknown tool is
//! invalid params, an unknown method is method-not-found — and a line that
//! is not JSON costs a line on stderr, not the session.
//!
//! Every request is answered on its own task, with one writer shared under
//! a mutex, so a `fetch_page` waiting on a slow origin does not hold up a
//! `search_chats` sent beside it. The CLI is free to send several at once,
//! and the cost of serving them in order would be exactly the stall
//! `tools::blocking` exists to avoid.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nightloom_core::ToolDef;
use nightloom_core::tool::{CancellationToken, Effect, Tool};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use serde::{Deserialize, Serialize};

use crate::capture;
use crate::project::{PROJECTS_DIR, Registry, SESSIONS_DIR};
use crate::proposal::{ProposalTarget, ProposeInstructions};
use crate::tools::{ChatDir, ChatDirs, Fetch, ReadChat, Remember, SearchChats};

/// The protocol revision this server speaks — the one the client asks for,
/// and the one `http.rs` was verified against.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// The name the server is configured under on the CLI's side, and so the
/// middle of every tool's name there: `mcp__nightloom__search_chats`. The
/// `--mcp-config` JSON the desktop hands the CLI has to use this key, or
/// the allowlist line documented for `~/.claude/settings.json` matches
/// nothing.
pub const SERVER_NAME: &str = "nightloom";

/// What the sidebar calls the chats with no project, and what a result
/// line from them says in `all` scope. The same string `connect` uses.
const UNFILED_NAME: &str = "Unfiled chats";

/// Sent back with `initialize` for the host to put in front of the model.
/// The three sentences the engine note carries as well; here because a host
/// that surfaces server instructions gets them even when Nightloom's own
/// prompt layer is switched off for the chat.
///
/// The fetch sentence says *when* each fetch is the right one rather than
/// "fetch_page, not WebFetch" (its wording until 2026-09-17, nightshift
/// backlog 125): on a site that pre-renders for crawlers and serves a
/// JavaScript shell to everyone else, the CLI's `WebFetch` got the article
/// where `fetch_page` got the title, and a flat preference sent the model to
/// the wrong tool first and left it to deduce the fallback.
const INSTRUCTIONS: &str = "Nightloom's tools. For the whole text of a page use fetch_page \
     (WebFetch summarises and truncates); if fetch_page reports the page as a JavaScript \
     shell or returns only its title, use WebFetch on that URL instead of retrying. \
     To find or quote one of the user's other chats use search_chats, then read_chat — when \
     the message points outside this chat (an earlier decision, 'as we discussed', a name you \
     have no context for), not on every turn; recent chats rank first. context_status says \
     how full your context window was when this turn began. When the user asks where \
     memory says something, use memory_where. For the user's Notion pages use notion_search, \
     then notion_read_page or notion_list_children — read-only, and only the page tree the \
     user shared; a page outside it is not found.";

/// What `initialize` says to an incognito chat (`--incognito`, nightshift
/// backlog 405): [`INSTRUCTIONS`] without the sentences about the tools it
/// does not serve — a server must not name a reader it withheld.
const INCOGNITO_INSTRUCTIONS: &str = "Nightloom's tools. For the whole text of a page use \
     fetch_page (WebFetch summarises and truncates); if fetch_page reports the page as a \
     JavaScript shell or returns only its title, use WebFetch on that URL instead of retrying. \
     context_status says how full your context window was when this turn began.";

/// Claude's browser as the user sees it (nightshift item 1203, a bug he
/// reported 2026-12-06): a chat told him the sign-in page was "a separate
/// window … find it in the Dock or with Cmd+Tab" — the browser is headless
/// WebKit, shown only as a tab inside Nightloom — then ended on a plain
/// question. Every chat this server serves (the CLI's, all of which carry
/// the Playwright server beside this one) reads it; ~70 tokens (~330 characters).
pub(crate) const BROWSER_INSTRUCTION: &str = " Your browser (playwright) is headless: the user \
     sees it only as a tab inside Nightloom, from the Claude's browser chip above their message \
     box — never a separate window, the Dock or Cmd+Tab. For a sign-in or anything needing their \
     hands, call mcp__nightloom__ask_user_to_drive if listed; else ask them to open the chip, do it, \
     and tell you.";

/// The sentence for `send_file` (nightshift backlog 343), present only when
/// the server serves it — a server started with `--root`. On this engine
/// the tool is deferred and the model sees its name before its
/// description; the sentence is what says a file can be handed over at all.
const SEND_FILE_INSTRUCTION: &str = " To give the user a file (a PDF, an image, anything \
     you made), use send_file: it attaches the file to your reply; a path in your text \
     does not.";

/// The sentence for `make_sheet` (item 1308), present only when the server
/// serves it: on this engine the tool is deferred, and without the line a
/// model asked for a spreadsheet reaches for a script and a package first
/// (1263's screenshot: openpyxl missing, installed, retried).
const MAKE_SHEET_INSTRUCTION: &str = " To make a spreadsheet (.xlsx, .csv), use make_sheet \
     with the rows: it writes the file and shows it in your reply as a table, with no package \
     or script.";

/// The sentence for `preview` (nightshift item 430), present only when the
/// server serves it: the model would otherwise start a dev server with a
/// background shell command, which nothing promises will outlive the reply.
const PREVIEW_INSTRUCTION: &str = " To run a dev server or anything else that must still \
     be up after your reply (so the user, or your next message, can load it), use preview \
     with action start: Nightloom runs it between messages and shows it to the user. A \
     background shell command is not promised to outlive your reply.";

/// The sentence for `mark_file` (nightshift backlog 377), present only
/// when the server serves it — a server started with `--root` for a chat
/// that writes. The CLI puts server instructions in the model's system
/// prompt, and on this engine the tool is deferred, so this is where the
/// model learns to tag what it makes.
const MARK_FILE_INSTRUCTION: &str = " Each time you create a file or folder, call mark_file \
     on it: for \"user\" when it is something the user should open (a report, a draft, a \
     document they asked for), \"self\" when it is your own working material; the user's \
     ones are listed for them in Nightloom.";

/// `add_folder`'s line (nightshift item 613), present only when the tool is.
const ADD_FOLDER_INSTRUCTION: &str = " When the user asks you to look in a folder on their \
     computer outside the folders you can see (\"look in my ICS 46 folder\"), find its absolute \
     path, call add_folder on it (ToolSearch mcp__nightloom__add_folder by that full name), \
     and once it is added read it in the same turn; it stays in the chat's Folders list. \
     scope project only when the user says every chat in the project should see it.";

/// The last sentence of [`INSTRUCTIONS`], present only when the tool is: a
/// server started for an incognito chat (`--no-remember`) must not tell the
/// model to reach for a tool it does not serve.
const REMEMBER_INSTRUCTION: &str =
    " To leave something for the user's long-term memory use remember.";

/// A ChatGPT or Gemini chat's server (item 1216, `--ask-engine`): one line
/// naming the one tool it serves and nothing else (review of 0735e416,
/// finding 3: the chat server's text named tools this server has not).
/// Static, so the engine's cached prefix never changes for it.
const ASK_ENGINE_INSTRUCTIONS: &str = "Nightloom's tool: ask_engine, a read-only helper on another \
     AI engine (claude, chatgpt, gemini or openrouter) that does a task you write in full and \
     reports back.";

/// [`ASK_ENGINE_INSTRUCTIONS`] for a poll-mode server (item 1251, a Gemini
/// chat's): the two tools. Static as well.
const ASK_ENGINE_POLL_INSTRUCTIONS: &str = "Nightloom's tools: ask_engine, a read-only helper on \
     another AI engine (claude, chatgpt, gemini or openrouter) that does a task you write in full \
     and reports back; and ask_engine_result, which waits for a helper that answered \"Still \
     running — ticket …\" — call it again while it says still running.";

/// What `initialize` says to a dream: the one tool, and when to call it —
/// the instruction's own rule, restated where a host that surfaces server
/// instructions will put it.
/// Item 1323: the flag that gives a ChatGPT or Gemini chat's server a Claude
/// chat's readers.
pub const CHAT_READERS_ARG: &str = "--chat-readers";

/// Item 1323: the readers a ChatGPT or Gemini chat gets, by name — the
/// read-only ones a Claude chat runs unasked, and `fetch_page`, which asks
/// where a call leaving the machine asks. Nothing that writes his memory,
/// backlog or files.
pub const CHAT_READER_TOOLS: &[&str] = &[
    "search_chats",
    "read_chat",
    "fetch_page",
    "memory_where",
    "notion_search",
    "notion_read_page",
    "notion_list_children",
];

/// Item 1323: their sentence, after the server's own.
const CHAT_READERS_INSTRUCTION: &str = " The user's other Nightloom chats: search_chats finds them, \
read_chat reads one. For the whole text of a web page use fetch_page; memory_where says where in \
the user's memory a belief is written; notion_search, notion_read_page and notion_list_children \
read the user's Notion.";

const DREAM_INSTRUCTIONS: &str = "Nightloom's dream server: one tool, propose_instructions, \
     which proposes a full replacement for the always-loaded instruction file of the folder \
     you are consolidating into. Call it at most once, and only when an observation \
     contradicts or extends what that file says; the file itself is not yours to write.";

/// The name the CLI gives one of this server's tools:
/// `mcp__nightloom__propose_instructions`. The spelling `--allowedTools`
/// takes and the model calls by; the CLI's `ToolSearch` resolves nothing
/// shorter.
pub fn mcp_name(tool: &str) -> String {
    format!("mcp__{SERVER_NAME}__{tool}")
}

/// Every tool this server can serve, with its [`Effect`] — the same value
/// the tool's own `effect()` returns, which a test holds this table to.
///
/// Here because the Claude Code engine's approval card had no other way to
/// know it (nightshift backlog 317, 2026-10-06): a deferred call arrives as
/// a bare name, and every one was labelled `mutating` — `search_chats`, a
/// local read, among them.
const OWN_EFFECTS: &[(&str, Effect)] = &[
    ("search_chats", Effect::ReadOnly),
    ("read_chat", Effect::ReadOnly),
    ("remember", Effect::Session),
    // Feedback to the agent (item 805): one new item in his backlog.
    (crate::feedback::TOOL_NAME, Effect::Session),
    ("fetch_page", Effect::Mutating),
    ("context_status", Effect::ReadOnly),
    // A helper on another engine (item 1216 slice 2): leaves the machine
    // and may spend money; served alone with `--ask-engine`.
    (crate::agent::ask_engine::TOOL_NAME, Effect::Mutating),
    // Its poll (item 1251): waits on a helper already started.
    (crate::agent::ask_engine::RESULT_TOOL, Effect::ReadOnly),
    ("memory_where", Effect::ReadOnly),
    ("ask", Effect::ReadOnly),
    ("propose_instructions", Effect::Mutating),
    // The note editor's rename (item 460), served alone in `--rename-note`.
    ("rename_note", Effect::Mutating),
    ("notion_search", Effect::ReadOnly),
    ("notion_read_page", Effect::ReadOnly),
    ("notion_list_children", Effect::ReadOnly),
    ("send_file", Effect::Session),
    // A spreadsheet written in the chat's folder, then sent (item 1308).
    (crate::tools::make_sheet::NAME, Effect::Mutating),
    ("mark_file", Effect::Session),
    // An evidence table (item 798): its own new files in the notes folder.
    (crate::evidence::TOOL_NAME, Effect::Session),
    // The message's usage cap (item 538): written to the chat's own ledger.
    (crate::agent::budget::TOOL_NAME, Effect::Session),
    // A hand-off chain's run log and state file (items 789, 791): this
    // chat's own two files.
    (crate::chain::LOG_TOOL, Effect::Session),
    (crate::chain::STATE_TOOL, Effect::Session),
    // Home's routing (item 763 H5): one line in Home's own ledger; the
    // app starts nothing that may write without his tap.
    (crate::home::route::START_TOOL, Effect::Session),
    (crate::home::route::SEND_TOOL, Effect::Session),
    (crate::home::route::STATUS_TOOL, Effect::ReadOnly),
    // Home's stage (item 845): its own task files, and the mark on the
    // list of his clicks.
    (crate::home::tasks::TOOL, Effect::Session),
    (crate::home::tasks::EVENTS_TOOL, Effect::Session),
    // Home's Reminders writer (item 872): changes his Reminders — on his
    // tap, by the `home_write` card.
    (crate::home::reminders::TOOL, Effect::Mutating),
    // Home asks him to take the page in Claude's browser (item 872 step
    // 5): its own card asks first, every time.
    (crate::home::drive::TOOL, Effect::Mutating),
    // Runs a command of the model's (nightshift item 430): what Bash is.
    ("preview", Effect::Mutating),
    // His terminal tabs, read (item 1275): nothing typed into them.
    (crate::terminal_read::LIST_TOOL, Effect::ReadOnly),
    (crate::terminal_read::READ_TOOL, Effect::ReadOnly),
    // The note organisers (item 472), served with `--notes`.
    (crate::tools::notes::LIST_NAME, Effect::ReadOnly),
    (crate::tools::notes::FOLDER_NAME, Effect::Mutating),
    (crate::tools::notes::MOVE_NAME, Effect::Mutating),
    // Widens what the chat may read (item 613): the card asks first.
    (crate::tools::add_folder::NAME, Effect::Mutating),
    // Brings a secret he types into the chat (item 766): the card asks first.
    (crate::secret::TOOL_NAME, Effect::Mutating),
    // The image tool that is not built yet (item 823): it writes one line
    // to Nightloom's own log and fails, so no card asks.
    (crate::image_tool::TOOL_NAME, Effect::Session),
    // A batch of model calls (item 1278): leaves the machine, may spend
    // money (capped), writes its output beside the input.
    (crate::batch::tool::TOOL_NAME, Effect::Mutating),
];

/// The effect of a call by the name the CLI reports it under: this
/// server's own tools by the table above, anything else — the CLI's own
/// tools, another server's — `Mutating`, the default every unclassified
/// tool gets (`approval.rs`).
pub fn effect_of(cli_name: &str) -> Effect {
    cli_name
        .strip_prefix("mcp__")
        .and_then(|rest| rest.strip_prefix(SERVER_NAME))
        .and_then(|rest| rest.strip_prefix("__"))
        .and_then(|tool| OWN_EFFECTS.iter().find(|(n, _)| *n == tool))
        .map_or(Effect::Mutating, |(_, e)| *e)
}

/// What `initialize` says, for the tool set it is serving.
fn instructions_for(tools: &[Box<dyn Tool>]) -> String {
    if tools.len() == 1 && tools[0].def().name == "propose_instructions" {
        return DREAM_INSTRUCTIONS.to_string();
    }
    // A ChatGPT or Gemini chat's server: `ask_engine` first, then
    // `ask_engine_result` (poll mode), then the terminal readers when
    // served (item 1275), whose sentence follows.
    if tools
        .first()
        .is_some_and(|t| t.def().name == crate::agent::ask_engine::TOOL_NAME)
    {
        let polls = tools
            .iter()
            .any(|t| t.def().name == crate::agent::ask_engine::RESULT_TOOL);
        let mut out = if polls {
            ASK_ENGINE_POLL_INSTRUCTIONS
        } else {
            ASK_ENGINE_INSTRUCTIONS
        }
        .to_string();
        if tools
            .iter()
            .any(|t| t.def().name == crate::terminal_read::LIST_TOOL)
        {
            out.push_str(crate::terminal_read::INSTRUCTION);
        }
        // Item 1323: the chat readers, when served.
        if tools.iter().any(|t| t.def().name == "search_chats") {
            out.push_str(CHAT_READERS_INSTRUCTION);
        }
        return out;
    }
    // The door's server (item 767): the four chat tools and nothing else.
    if tools
        .iter()
        .any(|t| t.def().name == crate::door::tools::START)
    {
        return crate::door::tools::INSTRUCTIONS.to_string();
    }
    let remembers = tools.iter().any(|t| t.def().name == "remember");
    let sends = tools
        .iter()
        .any(|t| t.def().name == crate::tools::send_file::NAME);
    let mut out = if tools.iter().any(|t| t.def().name == "search_chats") {
        INSTRUCTIONS.to_string()
    } else {
        INCOGNITO_INSTRUCTIONS.to_string()
    };
    out.push_str(BROWSER_INSTRUCTION);
    if remembers {
        out.push_str(REMEMBER_INSTRUCTION);
    }
    if tools
        .iter()
        .any(|t| t.def().name == crate::feedback::TOOL_NAME)
    {
        out.push_str(crate::feedback::INSTRUCTION);
    }
    if sends {
        out.push_str(SEND_FILE_INSTRUCTION);
    }
    if tools
        .iter()
        .any(|t| t.def().name == crate::tools::make_sheet::NAME)
    {
        out.push_str(MAKE_SHEET_INSTRUCTION);
    }
    if tools
        .iter()
        .any(|t| t.def().name == crate::preview::TOOL_NAME)
    {
        out.push_str(PREVIEW_INSTRUCTION);
    }
    if tools
        .iter()
        .any(|t| t.def().name == crate::tools::mark_file::NAME)
    {
        out.push_str(MARK_FILE_INSTRUCTION);
    }
    if tools
        .iter()
        .any(|t| t.def().name == crate::tools::add_folder::NAME)
    {
        out.push_str(ADD_FOLDER_INSTRUCTION);
    }
    // Item 798: present only when the evidence table is served.
    if tools
        .iter()
        .any(|t| t.def().name == crate::evidence::TOOL_NAME)
    {
        out.push_str(crate::evidence::INSTRUCTION);
    }
    // Item 766: present only when the tool is served.
    if tools
        .iter()
        .any(|t| t.def().name == crate::secret::TOOL_NAME)
    {
        out.push_str(crate::secret::INSTRUCTION);
    }
    // Item 763 H5: Home's chats only.
    if tools
        .iter()
        .any(|t| t.def().name == crate::home::route::START_TOOL)
    {
        out.push_str(crate::home::route::INSTRUCTION);
    }
    // Item 845: the stage's tools, Home's chats only.
    if tools
        .iter()
        .any(|t| t.def().name == crate::home::tasks::TOOL)
    {
        out.push_str(crate::home::tasks::INSTRUCTION);
    }
    // Item 872: Home's Reminders writer, where it is served.
    if tools
        .iter()
        .any(|t| t.def().name == crate::home::reminders::TOOL)
    {
        out.push_str(crate::home::reminders::INSTRUCTION);
    }
    // Item 872 step 5: `ask_user_to_drive`'s longer sentence, Home's chats
    // only. Item 1203 serves the tool in every chat; the others read
    // [`BROWSER_INSTRUCTION`]'s clause on it, so their prefix grows less.
    if tools
        .iter()
        .any(|t| t.def().name == crate::home::drive::TOOL)
        && tools
            .iter()
            .any(|t| t.def().name == crate::home::tasks::TOOL)
    {
        out.push_str(crate::home::drive::INSTRUCTION);
    }
    // Item 1275: present only when the terminal readers are served.
    if tools
        .iter()
        .any(|t| t.def().name == crate::terminal_read::LIST_TOOL)
    {
        out.push_str(crate::terminal_read::INSTRUCTION);
    }
    // Item 472: present only when the organisers are served.
    if tools
        .iter()
        .any(|t| t.def().name == crate::tools::notes::MOVE_NAME)
    {
        out.push(' ');
        out.push_str(&crate::tools::notes::prompt_sentence(|n| n.to_string()));
    }
    out
}

/// Build the tool set for one project, or for the unfiled chats when there
/// is none, from the config dir the registry lives under.
///
/// Built from `config` rather than from `Project::session_dir()`, for the
/// reason [`capture::session_dirs`] gives: a job handed its config
/// explicitly reads the registry from it and should find the chats beside
/// that registry. The `ChatDirs` is the one `connect` builds — every
/// project's sessions named as the picker names them, the unfiled ones
/// after, the open project's directory as the default scope — so a search
/// here answers what the same search on the other engine would.
///
/// An id the registry does not know is an error rather than a fall-through
/// to the unfiled chats: the desktop passes the open project's id, and a
/// server quietly searching the wrong chats is the failure that would never
/// be noticed.
///
/// `remember` is left out when `remember` is false — the server for an
/// incognito or ephemeral chat (2026-09-15), which must not be able to
/// write to memory. The two readers and the fetch stay: an incognito chat
/// may read everything; it is other chats that may not read it, and the
/// readers refuse such a chat on their own (`tools/chats.rs`).
pub fn tools_in(
    config: &Path,
    project_id: Option<&str>,
    remember: bool,
) -> Result<Vec<Box<dyn Tool>>, String> {
    tools_in_chat(config, project_id, remember, None)
}

/// [`tools_in`] for a named chat (item 737): `current` is the chat asking,
/// where `search_chats`' `scope: chain` starts when the model names none.
pub fn tools_in_chat(
    config: &Path,
    project_id: Option<&str>,
    remember: bool,
    current: Option<&str>,
) -> Result<Vec<Box<dyn Tool>>, String> {
    let mut all: Vec<ChatDir> = capture::session_dirs(config)
        .into_iter()
        .map(|d| ChatDir {
            name: d.project.unwrap_or_else(|| UNFILED_NAME.to_string()),
            dir: d.dir,
        })
        .collect();
    // Item 1351: on the away server, the Mac's copies of its chats (every
    // project's since the "available away" mark was retired) are chats
    // too — searchable and readable like the server's own. Nothing on a
    // Mac, which has no mirror.
    let mirror = crate::sync::Layout::new(config);
    let mirrored = mirror.projects();
    for m in &mirrored {
        let dir = mirror.sessions(&m.id);
        if dir.is_dir() {
            all.push(ChatDir {
                name: m.name.clone(),
                dir,
            });
        }
    }
    if mirror.unfiled_sessions().is_dir() {
        all.push(ChatDir {
            name: UNFILED_NAME.to_string(),
            dir: mirror.unfiled_sessions(),
        });
    }
    let mut is_home = false;
    let (active, source, workspace) = match project_id {
        Some(id) => {
            let registry = Registry::load_in(config);
            // Item 1345: a project this home's registry lacks — Away's
            // stand-in for a Mac project (every one, since item 1351) —
            // used to end the server here, and with it the chat's
            // permission tool: every Away turn in such a project died at
            // its first permission check ("MCP tool mcp__nightloom__ask
            // … not found. Available MCP tools: none"). Serve on with the
            // project's sessions folder as the scope instead.
            match registry.find(id) {
                None => {
                    eprintln!(
                        "nightloom mcp: no project with id {id:?} in {}; serving without it",
                        config.display()
                    );
                    (
                        config.join(PROJECTS_DIR).join(id).join(SESSIONS_DIR),
                        // Item 1351: its name from the Mac's list, so the
                        // project's chats read as the project's.
                        mirrored.iter().find(|m| m.id == id).map(|m| m.name.clone()),
                        None,
                    )
                }
                Some(project) => {
                    is_home = project.source.as_deref() == Some(crate::home::SOURCE);
                    (
                        config
                            .join(PROJECTS_DIR)
                            .join(&project.id)
                            .join(SESSIONS_DIR),
                        Some(project.name.clone()),
                        // From `config`, not the global store, for the reason the
                        // sessions path above is.
                        Some(project.workspace.clone().unwrap_or_else(|| {
                            config
                                .join(PROJECTS_DIR)
                                .join(&project.id)
                                .join(crate::project::WORKSPACE_DIR)
                        })),
                    )
                }
            }
        }
        None => (config.join(capture::UNFILED).join(SESSIONS_DIR), None, None),
    };
    let chats = ChatDirs { active, all };
    let mut tools: Vec<Box<dyn Tool>> = vec![
        Box::new(SearchChats::new(chats.clone()).in_chat(current.map(str::to_string))),
        Box::new(ReadChat::new(chats)),
    ];
    if remember {
        tools.push(Box::new(Remember::new(
            config.to_path_buf(),
            source.clone(),
        )));
    }
    // A chat that writes nothing keeps its pages out of the config dir
    // (nightshift backlog 186): a scratch folder removed when this server
    // ends. `remember` false is exactly that chat (`mode.writes_nothing()`
    // in the desktop).
    if remember {
        tools.push(Box::new(FetchPage::in_dir(config.join(FETCHED_DIR))));
    } else {
        tools.push(Box::new(FetchPage::scratch_in(std::env::temp_dir())));
    }
    tools.push(Box::new(ContextStatusTool {
        config: config.to_path_buf(),
    }));
    // Where in memory a belief lives (nightshift backlog 296): read-only, so
    // an incognito chat's server keeps it like the other readers.
    tools.push(Box::new(crate::memory_where::MemoryWhere::new(
        crate::memory_where::MemoryRoots::discover(config, workspace),
    )));
    // Read-only Notion (nightshift backlog 319): served always, the token
    // read only when a call needs one — a server that read the keychain at
    // start would do it on every turn. Nothing here can write to Notion.
    tools.extend(crate::notion::tools(crate::notion::Notion::from_store()));
    // Feedback to the agent (item 805): a chat that writes, only — it
    // files into his backlog, which an incognito or ephemeral chat
    // promised not to touch. Last, so the tools above keep their places.
    let image_project = source.clone();
    if remember {
        tools.push(Box::new(crate::feedback::SendFeedbackTool::new(
            config.to_path_buf(),
            project_id.map(str::to_string),
            source,
            current.map(str::to_string),
        )));
    }
    // Home's routing (item 763 H5): the three chat tools, for a chat of
    // Home's project that writes — never another project's chat, so no
    // chat but Home can start chats. (An incognito server drops them.)
    if is_home && remember {
        tools.extend(crate::home::route::tools(config, current));
        // Item 845: the stage — what Home is doing, and what he did on it.
        tools.extend(crate::home::tasks::tools(config));
    }
    // The image tool that is not built yet (item 823, stage 1): every
    // chat, incognito too — it only counts the call, and a chat that
    // writes nothing leaves no words in the count. Last, so the tools
    // above keep their places.
    tools.push(Box::new(crate::image_tool::GenerateImage::new(
        config.to_path_buf(),
        "claude-code",
        current.map(str::to_string),
        image_project,
        !remember,
    )));
    // A batch of model calls (item 1278): a chat that writes, only — it
    // writes an output file and may spend money. Last, so the tools above
    // keep their places; a warm chat's hold leaves it out until its cache
    // would have died anyway (`tool_hold`).
    if remember {
        tools.push(Box::new(crate::batch::tool::BatchLlm::for_chat(
            Some(config.to_path_buf()),
            current,
        )));
    }
    Ok(tools)
}

// ---- context_status (nightshift backlog 073, 2026-09-16) -------------------

/// The file the desktop writes at the end of every agent turn and the tool
/// reads: in the config dir, beside the registry.
pub const CONTEXT_STATUS_FILE: &str = "context-status.json";

/// What the model can ask about its own window. `used` is the newest
/// round's whole prompt plus its output — the prefix the next request
/// carries, the same figure the top bar's gauge shows — never the turn's
/// running total, which counts the prefix once per round. `window` and
/// `pct` are absent for a model the limits table does not know: a guessed
/// denominator would promise headroom nobody verified.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextStatus {
    /// Nightloom's chat id, so a reader can tell whose figure this is.
    pub session_id: String,
    pub model: Option<String>,
    pub used: u64,
    pub window: Option<u64>,
    pub pct: Option<u8>,
    /// User messages in the chat so far, the asking turn's included.
    pub turns: u32,
    /// When the turn it describes ended, RFC 3339.
    pub at: String,
}

impl ContextStatus {
    /// Built from what `send_agent` has in hand once a turn is over.
    pub fn new(
        session_id: impl Into<String>,
        model: Option<String>,
        used: u64,
        window: Option<u64>,
        turns: u32,
    ) -> Self {
        let pct = window
            .filter(|w| *w > 0)
            .map(|w| ((used as f64 / w as f64) * 100.0).round().min(100.0) as u8);
        Self {
            session_id: session_id.into(),
            model,
            used,
            window,
            pct,
            turns,
            at: chrono::Utc::now().to_rfc3339(),
        }
    }
}

/// Write the status for the tool to read. Best-effort by design: the
/// desktop calls this after the turn's work is done, and a failure to
/// write a status file must not fail the turn — it is reported, not raised.
pub fn write_context_status(config: &Path, status: &ContextStatus) -> Result<(), String> {
    let text = serde_json::to_string_pretty(status).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(config).map_err(|e| e.to_string())?;
    std::fs::write(config.join(CONTEXT_STATUS_FILE), text).map_err(|e| e.to_string())
}

/// Before a turn: make the file describe *this* chat, from its own log
/// (review 2026-09-17 FC-d, backlog 134). The file is one for the config
/// dir and was written only at a turn's end, so a new chat's first turn —
/// and a turn after a project switch, or after a rewind — read the
/// previous chat's figure with no way to tell. Now `send_agent` calls
/// this first: a chat with a completed turn gets its own newest reading
/// (the same figures the end-of-turn write takes from the log); a chat
/// with none has the file removed, so the tool says "no reading" as its
/// description promises. Best-effort, like the write.
pub fn refresh_context_status(
    config: &Path,
    session_id: &str,
    model: Option<String>,
    window: Option<u64>,
    events: &[nightloom_core::SessionEvent],
) -> Result<(), String> {
    let used = events.iter().rev().find_map(|e| match e {
        nightloom_core::SessionEvent::AssistantMessage { usage, .. } => {
            Some(usage.input_tokens + usage.output_tokens)
        }
        _ => None,
    });
    let Some(used) = used else {
        let path = config.join(CONTEXT_STATUS_FILE);
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    };
    let turns = events
        .iter()
        .filter(|e| matches!(e, nightloom_core::SessionEvent::UserMessage { .. }))
        .count() as u32;
    write_context_status(
        config,
        &ContextStatus::new(session_id, model, used, window, turns),
    )
}

/// The last written status, or `None` for no file or an unreadable one.
pub fn read_context_status(config: &Path) -> Option<ContextStatus> {
    let text = std::fs::read_to_string(config.join(CONTEXT_STATUS_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// The tool. Reads the file on every call rather than at start-up: the
/// server is spawned per turn by the CLI, but nothing about that is
/// promised, and a read is one small file.
struct ContextStatusTool {
    config: PathBuf,
}

#[async_trait::async_trait]
impl Tool for ContextStatusTool {
    fn effect(&self) -> Effect {
        Effect::ReadOnly
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: "context_status".into(),
            description: "How full your context window was when this turn began: tokens used \
                 (the whole prompt plus the last reply), the model's window, the percentage, \
                 and how many turns this chat has had. From the last completed turn in this \
                 chat; nothing during the first turn. Use it before a long read or when \
                 deciding whether to wrap up."
                .into(),
            input_schema: json!({ "type": "object", "properties": {} }),
        }
    }

    async fn call(&self, _input: Value, _cancel: &CancellationToken) -> Result<String, String> {
        match read_context_status(&self.config) {
            Some(s) => serde_json::to_string(&s).map_err(|e| e.to_string()),
            None => Err(
                "no turn has completed in this chat yet, so there is no reading — \
                 the first turn's usage is known only when it ends"
                    .into(),
            ),
        }
    }
}

/// `web_fetch` under the name and description this engine needs.
///
/// A wrapper rather than a flag on [`Fetch`], because nothing about the
/// tool changes — only what it is called and the first sentence of what it
/// says about itself, both of which exist to win a choice the API engine
/// never has to make: there, `web_fetch` is the only fetch; here it sits
/// beside the CLI's `WebFetch`, and a model choosing between two fetches by
/// name will take the built-in one unless told why not to.
///
/// One thing *is* added on this engine (2026-09-17, nightshift backlog
/// 125): when the fetch reports a JavaScript shell, the error names
/// `WebFetch` as the next call. The inner tool cannot — on the API engine
/// there is no `WebFetch` — and the measured case (Obsidian Publish) is one
/// where the CLI's fetch was served the article the shell stands in for.
///
/// **Read by pointer (2026-09-22, nightshift backlog 165, pass 2).** Until
/// then the reply was the page 16 KiB at a time, and an agent read a long
/// document whole by paging — Stuart 9's six subagents took 2.7 M
/// characters of pages into their contexts that way, and each later
/// request re-read all of it. Now the whole text is saved to a file
/// under the config dir ([`FETCHED_DIR`], named by a hash of the URL) and
/// the reply is a pointer: the header, the path, an outline (every
/// heading with its line number and character offset) and the first
/// [`FETCH_HEAD`] characters. The rest is asked for by section —
/// `offset`/`length` here (a second call reads the saved file, no second
/// fetch for an hour), or the CLI's `Read` on the path with a line range.
/// A PDF, refused before, is saved and its text extracted with poppler's
/// `pdftotext -layout` when it is installed (page breaks are the outline);
/// never the page images.
///
/// **Where they are kept (2026-09-23, nightshift backlog 186).** An
/// ordinary chat's pages go under [`FETCHED_DIR`] and are pruned at every
/// fresh fetch: older than [`FETCH_KEEP_SECS`] (a week), then oldest first
/// past [`FETCH_KEEP_BYTES`] (500 MB) — before, nothing ever deleted them.
/// An incognito or ephemeral chat's server (`--no-remember`, a chat that
/// "writes nothing and no other chat can read") saves nothing under the
/// config dir: its pages go to a folder of its own in the system temporary
/// directory, made at its first fetch and removed when the server ends
/// ([`ScratchDir`]).
struct FetchPage {
    inner: Fetch,
    /// Where pages are saved.
    store: FetchStore,
}

/// Where a [`FetchPage`] saves pages.
enum FetchStore {
    /// An ordinary chat's: `<config>/fetched/`, pruned at every fetch.
    Kept(PathBuf),
    /// A chat that writes nothing: a folder of this server's own under
    /// `parent` (the system temporary directory), made on first use.
    Scratch {
        parent: PathBuf,
        dir: std::sync::Mutex<Option<ScratchDir>>,
    },
}

impl FetchStore {
    /// The folder to save into, made if it is a scratch folder not yet made.
    fn dir(&self) -> Result<PathBuf, String> {
        match self {
            FetchStore::Kept(dir) => Ok(dir.clone()),
            FetchStore::Scratch { parent, dir } => {
                let mut slot = dir.lock().unwrap_or_else(|e| e.into_inner());
                if slot.is_none() {
                    *slot = Some(ScratchDir::create(parent)?);
                }
                Ok(slot.as_ref().map(|s| s.path.clone()).unwrap_or_default())
            }
        }
    }
}

/// How long an ordinary chat's saved page is kept.
pub const FETCH_KEEP_SECS: u64 = 7 * 24 * 60 * 60;
/// The most the saved pages may take together before the oldest go.
pub const FETCH_KEEP_BYTES: u64 = 500 * 1024 * 1024;
/// A chat that writes nothing: the name its scratch folder starts with, in
/// the system temporary directory.
pub const SCRATCH_FETCH_PREFIX: &str = "nightloom-fetched-";
/// The lock file inside a scratch folder, held for the life of the server
/// that owns it.
const SCRATCH_LOCK: &str = ".lock";

/// An incognito chat's fetch folder: removed when dropped, which is when
/// the server's tools are — at the end of its stdin, or at a termination
/// signal ([`serve_stdio`]). A server killed outright cannot clean up, so
/// its folder carries a lock file the server holds while it lives
/// (`File::lock`, released by the OS at exit however the process ends), and
/// the next scratch folder made anywhere sweeps every one whose lock is free
/// ([`sweep_orphaned_scratch`]).
struct ScratchDir {
    path: PathBuf,
    /// Held while the folder lives; `None` only inside [`Drop`], which
    /// lets go of it before removing the folder.
    lock: Option<std::fs::File>,
}

impl ScratchDir {
    /// Sweep the orphans, then make the folder and take its lock *before*
    /// giving the lock file the name a sweep looks for: a lock visible to
    /// another server's sweep is always already held, and a folder with no
    /// lock file yet is one a sweep leaves alone.
    ///
    /// The lock file is renamed into place, not the folder: Windows will
    /// not rename a folder while a file inside it is open (CI went red on
    /// windows-latest at e33c711 when the folder itself was staged and
    /// renamed with the lock held inside it). Renaming the open file is
    /// allowed on every platform — std opens files sharing delete access.
    fn create(parent: &Path) -> Result<Self, String> {
        sweep_orphaned_scratch(parent);
        let id = uuid::Uuid::new_v4().simple().to_string();
        let path = parent.join(format!("{SCRATCH_FETCH_PREFIX}{id}"));
        let fail = |e: std::io::Error| format!("cannot make a folder for this chat's pages: {e}");
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path).map_err(fail)?;
        let staged = path.join(format!("{SCRATCH_LOCK}.new"));
        let placed = std::fs::File::create(&staged)
            .and_then(|lock| lock.lock().map(|()| lock))
            .and_then(|lock| std::fs::rename(&staged, path.join(SCRATCH_LOCK)).map(|()| lock));
        match placed {
            Ok(lock) => Ok(Self {
                path,
                lock: Some(lock),
            }),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&path);
                Err(fail(e))
            }
        }
    }
}

impl Drop for ScratchDir {
    /// Let go of the lock first: Windows cannot finish removing a folder
    /// while a file in it is still open.
    fn drop(&mut self) {
        drop(self.lock.take());
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Remove every scratch folder under `parent` whose owner is gone — its
/// lock can be taken. A folder with no lock file is not ours to judge and
/// is left. Best effort: an error is a folder left for the next sweep.
fn sweep_orphaned_scratch(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(SCRATCH_FETCH_PREFIX) {
            continue;
        }
        let dir = entry.path();
        let Ok(lock) = std::fs::File::open(dir.join(SCRATCH_LOCK)) else {
            continue;
        };
        if lock.try_lock().is_ok() {
            // Closed before the removal, for Windows (see `Drop`).
            drop(lock);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// Prune an ordinary chat's saved pages: every page older than `max_age`,
/// then the oldest until the rest fit in `max_bytes`. A page is its files
/// together — `<stem>.txt`, `.head`, `.pdf` — aged by the newest of them,
/// so a page is never half-deleted. Best effort; returns how many pages
/// went.
pub fn prune_fetched(
    dir: &Path,
    now: std::time::SystemTime,
    max_age: std::time::Duration,
    max_bytes: u64,
) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    // stem -> (newest modification, total bytes, files)
    let mut pages: HashMap<String, (std::time::SystemTime, u64, Vec<PathBuf>)> = HashMap::new();
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let stem = name.split('.').next().unwrap_or("").to_string();
        let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        let page = pages
            .entry(stem)
            .or_insert((std::time::UNIX_EPOCH, 0, Vec::new()));
        page.0 = page.0.max(modified);
        page.1 += meta.len();
        page.2.push(entry.path());
    }
    let mut pages: Vec<_> = pages.into_values().collect();
    pages.sort_by_key(|p| p.0);
    let mut total: u64 = pages.iter().map(|p| p.1).sum();
    let mut removed = 0;
    for (modified, bytes, files) in pages {
        let stale = now.duration_since(modified).is_ok_and(|age| age > max_age);
        if !stale && total <= max_bytes {
            // Sorted oldest first: nothing after this one is stale either.
            break;
        }
        for f in files {
            let _ = std::fs::remove_file(f);
        }
        total = total.saturating_sub(bytes);
        removed += 1;
    }
    removed
}

/// The folder under the config dir that fetched pages are saved to.
pub const FETCHED_DIR: &str = "fetched";
/// How much of the text the first reply carries.
pub const FETCH_HEAD: usize = 6_000;
/// The most one call returns, whatever `length` asks (the old whole
/// window).
pub const FETCH_MAX_LENGTH: usize = 16_000;
/// A saved page younger than this answers an `offset` call without a
/// second fetch.
const FETCH_CACHE_SECS: u64 = 60 * 60;
/// How many outline entries at most: past this, a page's headings are
/// its own text to read.
const OUTLINE_MAX: usize = 80;

impl FetchPage {
    /// An ordinary chat's fetch: pages kept in `dir`, pruned at each fetch.
    fn in_dir(dir: PathBuf) -> Self {
        Self {
            inner: Fetch::default(),
            store: FetchStore::Kept(dir),
        }
    }

    /// A chat that writes nothing: pages in a scratch folder of this
    /// server's own under `parent`, removed when the tool is dropped.
    fn scratch_in(parent: PathBuf) -> Self {
        Self {
            inner: Fetch::default(),
            store: FetchStore::Scratch {
                parent,
                dir: std::sync::Mutex::new(None),
            },
        }
    }
}

/// The sentence added to a shell verdict here and nowhere else.
const SHELL_ENGINE_HINT: &str = " On this engine, try WebFetch on the same URL: sites that \
     pre-render for crawlers have served it the article where this tool got the shell.";

/// A shell verdict from the inner fetch, with [`SHELL_ENGINE_HINT`] on the
/// end; any other error as it was.
fn with_engine_hint(err: String) -> String {
    if err.contains(crate::tools::SHELL_PHRASE) {
        format!("{err}{SHELL_ENGINE_HINT}")
    } else {
        err
    }
}

/// A stable file name for a URL: FNV-1a over its bytes, hex. Not a
/// security boundary — a name the second call finds the first call's
/// file by.
pub fn page_file_stem(url: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// One outline entry: a heading (or a PDF page), where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineEntry {
    pub line: usize,
    pub offset: usize,
    pub text: String,
}

/// The outline of a saved text: markdown headings (`html_to_text` writes
/// `#`s for `<h1>`–`<h6>`) with their 1-based line and 0-based character
/// offset; for a PDF's text, its page breaks (`pdftotext` writes a form
/// feed between pages). Capped at [`OUTLINE_MAX`].
pub fn outline(text: &str) -> Vec<OutlineEntry> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    let mut page = 1usize;
    for (i, line) in text.split('\n').enumerate() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix('#')
            && let Some(title) = rest.trim_start_matches('#').strip_prefix(' ')
        {
            let level =
                trimmed.len() - rest.len() + rest.len() - rest.trim_start_matches('#').len();
            let title: String = title.chars().take(90).collect();
            out.push(OutlineEntry {
                line: i + 1,
                offset,
                text: format!("{} {}", "#".repeat(level), title.trim()),
            });
        } else if line.contains('\u{c}') {
            page += 1;
            let first: String = line.replace('\u{c}', "").trim().chars().take(60).collect();
            out.push(OutlineEntry {
                line: i + 1,
                offset,
                text: format!(
                    "page {page}{}",
                    if first.is_empty() {
                        String::new()
                    } else {
                        format!(" · {first}")
                    }
                ),
            });
        }
        if out.len() >= OUTLINE_MAX {
            break;
        }
        offset += line.chars().count() + 1;
    }
    out
}

/// The pointer reply: header, the saved path with the text's size, the
/// outline, the window from `offset` of up to `length` characters, and
/// how to read the rest. Pure over its inputs.
pub fn pointer_reply(
    header: &str,
    path: &Path,
    text: &str,
    offset: usize,
    length: usize,
) -> Result<String, String> {
    let total = text.chars().count();
    let lines = text.split('\n').count();
    if offset > 0 && offset >= total {
        return Err(format!(
            "offset {offset} is past the end of the page, which is {total} characters long \
             (saved at {})",
            path.display()
        ));
    }
    let length = length.clamp(1, FETCH_MAX_LENGTH);
    let start = text.char_indices().nth(offset).map(|(i, _)| i).unwrap_or(0);
    let rest = &text[start..];
    let shown: String = rest.chars().take(length).collect();
    let end = offset + shown.chars().count();
    let mut out = format!(
        "{header} — {total} characters, {lines} lines, saved to {}\n",
        path.display()
    );
    if offset == 0 {
        let o = outline(text);
        if !o.is_empty() {
            out.push_str("\nOutline (line · character offset):\n");
            for e in &o {
                out.push_str(&format!("  L{} · c{}  {}\n", e.line, e.offset, e.text));
            }
        }
    }
    if offset > 0 {
        out.push_str(&format!("\n(characters {offset}–{end} of {total})\n"));
    }
    out.push('\n');
    out.push_str(&shown);
    if end < total {
        out.push_str(&format!(
            "\n\n… (showing characters {offset}–{end} of {total}). Read the section you need, \
             not the whole: fetch_page again with offset=<character> and length (up to \
             {FETCH_MAX_LENGTH}) from the outline above, or Read {} with offset/limit in lines.",
            path.display()
        ));
    }
    Ok(out)
}

/// `pdftotext`, wherever Homebrew or a package put it; `None` when it is
/// not installed ([`crate::attach::find_pdftotext`], shared with the
/// long-PDF note since the item 491 follow-up).
fn pdftotext_binary() -> Option<PathBuf> {
    crate::attach::find_pdftotext()
}

/// A PDF's text through `pdftotext -layout`, or why not.
async fn pdf_text(binary: &Path, pdf: &Path, txt: &Path) -> Result<String, String> {
    let out = tokio::process::Command::new(binary)
        .arg("-layout")
        .arg(pdf)
        .arg(txt)
        .output()
        .await
        .map_err(|e| format!("pdftotext could not run: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "pdftotext failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    std::fs::read_to_string(txt).map_err(|e| format!("cannot read the extracted text: {e}"))
}

#[async_trait::async_trait]
impl Tool for FetchPage {
    fn effect(&self) -> Effect {
        self.inner.effect()
    }

    fn def(&self) -> ToolDef {
        ToolDef {
            name: "fetch_page".into(),
            description: "The whole page, saved to a file and read by pointer; use this, not \
                 WebFetch, to read an article — unless it reports the page as a JavaScript \
                 shell or returns only a title, when WebFetch on the same URL may be served \
                 the article. The reply is the page's outline (each heading with its line and \
                 character offset), the first 6,000 characters, and the path the whole text \
                 was saved to. Read the section you need rather than the whole document: call \
                 again with offset (a character position from the outline) and length (up to \
                 16,000), or Read the saved file with offset/limit in lines. A PDF is saved \
                 and its text extracted the same way (never its page images). This call \
                 leaves the machine: the URL is sent to whoever serves it, so do not put \
                 anything from the workspace in a query string."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "Absolute http or https URL to fetch." },
                    "offset": { "type": "integer", "description": "Character position to start from (from the outline); 0 is the head. A call with an offset reads the saved copy, no second fetch." },
                    "length": { "type": "integer", "description": "How many characters to return, up to 16000; the first call returns 6000." }
                },
                "required": ["url"]
            }),
        }
    }

    async fn call(&self, input: Value, cancel: &CancellationToken) -> Result<String, String> {
        let url = input["url"].as_str().unwrap_or("").trim().to_string();
        if url.is_empty() {
            return Err("url is empty".into());
        }
        let offset = input["offset"].as_u64().unwrap_or(0) as usize;
        let length = input["length"]
            .as_u64()
            .map(|n| n as usize)
            .unwrap_or(if offset == 0 {
                FETCH_HEAD
            } else {
                FETCH_MAX_LENGTH
            });
        let stem = page_file_stem(&url);
        let dir = self.store.dir()?;
        let txt = dir.join(format!("{stem}.txt"));
        let head = dir.join(format!("{stem}.head"));
        // A saved copy answers a call for a later section without a
        // second fetch.
        let cached = std::fs::metadata(&txt)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() < FETCH_CACHE_SECS);
        if offset > 0
            && cached
            && let Ok(text) = std::fs::read_to_string(&txt)
        {
            let header = std::fs::read_to_string(&head)
                .unwrap_or_else(|_| format!("fetched {url} (saved copy)"));
            return pointer_reply(header.trim(), &txt, &text, offset, length);
        }
        let fetched = self
            .inner
            .fetch(&url, cancel)
            .await
            .map_err(with_engine_hint)?;
        let header = fetched.header();
        if let FetchStore::Kept(_) = self.store {
            prune_fetched(
                &dir,
                std::time::SystemTime::now(),
                std::time::Duration::from_secs(FETCH_KEEP_SECS),
                FETCH_KEEP_BYTES,
            );
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot save the page: {e}"))?;
        let text = match fetched.body {
            crate::tools::FetchedBody::Text(text) => text,
            crate::tools::FetchedBody::Pdf(bytes) => {
                let pdf = dir.join(format!("{stem}.pdf"));
                std::fs::write(&pdf, &bytes).map_err(|e| format!("cannot save the PDF: {e}"))?;
                let Some(binary) = pdftotext_binary() else {
                    return Err(format!(
                        "{} served a PDF ({} bytes), saved to {}. No text extractor is installed \
                         on this machine (poppler's pdftotext), so its text cannot be read here; \
                         tell the user the PDF is saved at that path and that `brew install \
                         poppler` lets Nightloom read PDFs.",
                        fetched.landed,
                        bytes.len(),
                        pdf.display()
                    ));
                };
                pdf_text(&binary, &pdf, &txt).await?
            }
        };
        let _ = std::fs::write(&txt, &text);
        let _ = std::fs::write(&head, &header);
        pointer_reply(&header, &txt, &text, offset, length)
    }
}

/// Serve the tools for `project_id` over `reader`/`writer` until the stream
/// ends. The entry point both binaries call with stdin and stdout; tests
/// call it with the two ends of a `tokio::io::duplex`.
pub async fn serve(
    config: PathBuf,
    args: ServeArgs,
    reader: impl AsyncRead + Send + Unpin + 'static,
    writer: impl AsyncWrite + Send + Unpin + 'static,
) -> Result<(), String> {
    // The note editor's server (item 460): `rename_note` for one note and
    // nothing else — none of the chat tools, whatever else was passed.
    if let Some(rename) = &args.rename {
        let tools: Vec<Box<dyn Tool>> = vec![Box::new(crate::note_edit::RenameNote::new(rename))];
        serve_tools(tools, reader, writer).await;
        return Ok(());
    }
    // A ChatGPT or Gemini chat's server (item 1216 slice 2, `--ask-engine`):
    // `ask_engine` alone — none of a Claude chat's tools.
    // In poll mode (item 1251, a Gemini chat's) `ask_engine_result` beside
    // it, sharing its helpers.
    if let Some(chat) = &args.ask_engine {
        let ask = crate::agent::ask_engine::AskEngine::new(chat.clone());
        let result = chat.poll.then(|| ask.result_tool());
        let mut tools: Vec<Box<dyn Tool>> = vec![Box::new(ask)];
        if let Some(result) = result {
            tools.push(Box::new(result));
        }
        // Item 1275: his terminal tabs, read-only, when the app named its
        // socket (`Attach::terminals`, never for a chat that writes
        // nothing); last, so the tools above keep their places, and a warm
        // chat meets them at its cold moment (`tool_hold` below).
        if let (Some(sock), false) = (&args.preview, args.incognito) {
            tools.extend(crate::terminal_read::tools(sock.clone()));
        }
        // Item 1323: a Claude chat's readers — his other chats, a page's
        // whole text, where in memory a belief lives, his Notion — after
        // them, for the same reason; never for a chat that writes nothing.
        if args.chat_readers && !args.incognito {
            let current = chat
                .dir
                .file_name()
                .map(|s| s.to_string_lossy().into_owned());
            match tools_in_chat(&config, args.project.as_deref(), true, current.as_deref()) {
                Ok(all) => tools.extend(
                    all.into_iter()
                        .filter(|t| CHAT_READER_TOOLS.contains(&t.def().name.as_str())),
                ),
                Err(e) => eprintln!("nightloom mcp: the chat readers are not served: {e}"),
            }
        }
        // A warm chat keeps the definitions its cache holds (slice 3 added
        // `mode`; `tool_hold`): its log is `<logs>/<chat>.jsonl`, its
        // directory `<logs>/ask/<chat>`.
        if let (Some(logs), Some(id)) = (
            chat.dir.parent().and_then(Path::parent),
            chat.dir.file_name(),
        ) {
            let log = logs.join(format!("{}.jsonl", id.to_string_lossy()));
            let instructions = instructions_for(&tools);
            let (tools, i) = crate::tool_hold::hold(
                tools,
                Some(instructions.clone()),
                &log,
                chrono::Utc::now().timestamp_millis(),
            );
            serve_tools_instructed(tools, i.unwrap_or(instructions), reader, writer).await;
            return Ok(());
        }
        serve_tools(tools, reader, writer).await;
        return Ok(());
    }
    // The door's server (item 767, `--outside`): for an agent that is not
    // a Nightloom chat — the four chat tools, none of a chat's own.
    if args.outside {
        let tools = crate::door::tools::tools(config, args.outside_as.clone());
        serve_tools(tools, reader, writer).await;
        return Ok(());
    }
    let mut tools = match &args.dream {
        Some(dream) => dream_tools(dream),
        // Item 1345: never a server that fails to start — the chat's
        // `--permission-prompt-tool` names this server's `ask`, and a
        // missing server ends the turn at its first permission check.
        None => tools_in_chat(
            &config,
            args.project.as_deref(),
            args.remember,
            args.current_chat().as_deref(),
        )
        .unwrap_or_else(|e| {
            eprintln!("nightloom mcp: serving without the chat tools: {e}");
            Vec::new()
        }),
    };
    // A chat that continues another after a hand-off is told where the
    // rest of its conversation is (item 749), beside the tools' own words.
    let note = match (&args.dream, args.current_chat()) {
        (None, Some(chat)) if !args.incognito => {
            let dir = match args.project.as_deref() {
                Some(id) => config.join(PROJECTS_DIR).join(id).join(SESSIONS_DIR),
                None => config.join(capture::UNFILED).join(SESSIONS_DIR),
            };
            crate::tools::handoff_note(&dir, &chat)
        }
        _ => None,
    };
    // An incognito chat's server (backlog 405): nothing that reads his
    // chats, his memory or his Notion.
    // A chat with a card keeps the past-chat readers (item 1059, phase 3):
    // its hook pauses each call for his answer on that one query or chat.
    if args.incognito {
        tools.retain(|t| {
            let name = t.def().name;
            !crate::incognito::SERVER_DROPS.contains(&name.as_str())
                || (args.chats_on_ask
                    && crate::incognito::ASKED_SERVER_TOOLS.contains(&name.as_str()))
        });
    }
    if args.ask {
        tools.push(Box::new(crate::agent::ask::PromptTool));
    }
    // `send_file` (nightshift backlog 343): served when the desktop named
    // the chat's folder, never to a dream. A chat that writes nothing
    // (`remember` off) keeps its copies in the temporary folder.
    if let (Some(root), None) = (&args.root, &args.dream) {
        use crate::tools::send_file;
        let store = if args.remember {
            send_file::store_in(&config)
        } else {
            send_file::scratch_store()
        };
        tools.push(Box::new(crate::tools::SendFile::new(
            root.clone(),
            store.clone(),
        )));
        // `make_sheet` (item 1308): beside it — a spreadsheet with no
        // package to install, sent the same way.
        tools.push(Box::new(crate::tools::MakeSheet::new(root.clone(), store)));
        // `mark_file` (nightshift backlog 377): beside it, for a chat that
        // writes — the marks go in the config dir, which an incognito or
        // ephemeral chat promised not to touch.
        if args.remember {
            use crate::tools::mark_file;
            tools.push(Box::new(crate::tools::MarkFile::new(
                root.clone(),
                mark_file::manifest_in(&config),
                args.project.clone(),
            )));
            // `evidence_table` (item 798): its note and CSV go in the
            // chat's notes folder, and a page is checked against the copy
            // `fetch_page` kept under the config dir — so a chat that
            // writes, only.
            tools.push(Box::new(crate::evidence::EvidenceTable::new(
                crate::evidence::Places::in_root(root.clone(), Some(config.join(FETCHED_DIR))),
            )));
        }
    }
    // The note organisers (item 472): over the vault the desktop granted
    // this chat, for a chat that writes — never a dream's, an incognito
    // one's (whose `remember` is off) or the note editor's.
    if let (Some(dir), None, true) = (&args.notes, &args.dream, args.remember) {
        tools.extend(crate::tools::notes::note_tools(dir.clone()));
    }
    // `set_budget` (item 538): served when the desktop named the chat's
    // directory, where the turn's budget ledger is — never to a dream.
    if let (Some(dir), None) = (&args.budget_dir, &args.dream) {
        // `log_run` and `write_state` (items 789, 791): for a chat that
        // hands off in place and so has a chain beside its log
        // (`<logs>/ask/<chat>` is the budget dir), and writes.
        if let (Some(logs), true) = (dir.parent().and_then(Path::parent), args.remember) {
            tools.extend(crate::chain::tools(logs, args.current_chat().as_deref()));
        }
        tools.push(Box::new(crate::agent::budget::SetBudget::new(dir.clone())));
        // `add_folder` (nightshift item 613): beside it, for a chat that
        // writes — the grant is kept on the chat's log or the project's
        // registry, which an incognito or ephemeral chat promised not to
        // touch. The tool grants nothing itself: the card's answer does.
        if args.remember && !args.incognito {
            tools.push(Box::new(crate::tools::AddFolder::new(
                dir.clone(),
                args.root.clone(),
            )));
        }
        // `request_secret` (item 766): wherever the chat's directory is
        // named, incognito included — the value never reaches any record,
        // so a chat that writes nothing loses nothing by having it.
        tools.push(Box::new(crate::secret::RequestSecret::new(dir.clone())));
        // `use_saved_login` (item 1204): beside it, the same way — wherever
        // the chat's directory is named, so the list never changes per chat.
        tools.push(Box::new(crate::saved_login::UseSavedLogin::new(
            dir.clone(),
        )));
    }
    // Home's Reminders writer (item 872): where Home's stage is served (a
    // chat of Home's that writes), with the app's socket when it named
    // one — the app makes the change, since Reminders is allowed to it.
    // Last of Home's, so the tools above keep their places.
    if args.dream.is_none()
        && tools
            .iter()
            .any(|t| t.def().name == crate::home::tasks::TOOL)
    {
        tools.push(Box::new(crate::home::reminders::UpdateReminders::new(
            config.clone(),
            args.preview.clone(),
        )));
    }
    // `ask_user_to_drive` (item 872 step 5): where the chat's directory is
    // named — its gate's hook and the turn's hand-back note both live
    // there. ~~Home's chats only~~ (until 2026-12-06): item 1203, his bug —
    // every chat has Claude's browser, so every chat can hand him the page.
    // After the Reminders writer, so the tools above keep their places.
    if let (Some(dir), None) = (&args.budget_dir, &args.dream) {
        tools.push(Box::new(crate::home::drive::AskUserToDrive::new(
            dir.clone(),
        )));
    }
    // `preview` (nightshift item 430): the desktop's socket, the chat and
    // its folder all named — never for a dream.
    if let (Some(sock), Some(chat), Some(root), None) =
        (&args.preview, &args.preview_chat, &args.root, &args.dream)
    {
        tools.push(Box::new(crate::preview::PreviewTool::new(
            sock.clone(),
            chat.clone(),
            root.clone(),
        )));
    }
    // `terminals` and `read_terminal` (item 1275): his tabs in the app,
    // over the same socket — every chat that names it, but never a dream
    // or a chat that writes nothing (incognito, ephemeral), which promised
    // to know nothing of his. Last, so the tools above keep their places;
    // a warm chat meets them at its cold moment (`tool_hold`).
    if let (Some(sock), None, false, true) =
        (&args.preview, &args.dream, args.incognito, args.remember)
    {
        tools.extend(crate::terminal_read::tools(sock.clone()));
    }
    // A warm chat keeps the tool definitions and instructions its cache
    // holds until its cold moment (item 1267's follow-up, `tool_hold`):
    // the chat's log is beside its `ask/<chat>` folder, or in its
    // project's sessions folder.
    let instructions = format!("{}{}", instructions_for(&tools), note.unwrap_or_default());
    let log = match (&args.dream, args.current_chat()) {
        (None, Some(chat)) => {
            let logs = args
                .budget_dir
                .as_deref()
                .and_then(Path::parent)
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .unwrap_or_else(|| match args.project.as_deref() {
                    Some(id) => config.join(PROJECTS_DIR).join(id).join(SESSIONS_DIR),
                    None => config.join(capture::UNFILED).join(SESSIONS_DIR),
                });
            Some(logs.join(format!("{chat}.jsonl")))
        }
        _ => None,
    };
    let (tools, instructions) = match log {
        Some(log) => {
            let (tools, i) = crate::tool_hold::hold(
                tools,
                Some(instructions),
                &log,
                chrono::Utc::now().timestamp_millis(),
            );
            (tools, i.unwrap_or_default())
        }
        None => (tools, instructions),
    };
    serve_tools_instructed(tools, instructions, reader, writer).await;
    Ok(())
}

impl ServeArgs {
    /// The chat this server is for, when the desktop said (item 737): the
    /// `--preview-chat` it names before every turn, else the last part of
    /// the `--budget-dir` (`<logs>/ask/<chat id>`). `None` from a server
    /// run by hand, or for a dream.
    pub fn current_chat(&self) -> Option<String> {
        self.preview_chat
            .clone()
            .or_else(|| {
                self.budget_dir
                    .as_ref()
                    .and_then(|d| d.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .filter(|c| crate::store::is_log_id(c))
    }
}

/// What a server is started with, from either binary's argument parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServeArgs {
    /// The open project's id, or none for the unfiled chats.
    pub project: Option<String>,
    /// Whether `remember` is served. Off for an incognito or ephemeral
    /// chat, which is the `--no-remember` flag.
    pub remember: bool,
    /// A dream's server (`--dream <json>`, 2026-09-16): `propose_instructions`
    /// alone. `project` is not consulted and `remember` is `false`, which
    /// is also the truth — the inbox is what the dream is draining.
    pub dream: Option<DreamServe>,
    /// Serve `ask`, the permission host a chat in the Ask position names
    /// with `--permission-prompt-tool` (`--ask`, 2026-09-16, nightshift
    /// backlog 084; `agent::ask::PromptTool` says what it does and why it
    /// refuses). Off otherwise: a tool that only refuses has no business
    /// in a chat that is not asking.
    pub ask: bool,
    /// The chat's folder (`--root <dir>`, nightshift backlog 343): served
    /// with it, `send_file` sends files from inside it. Absent, no
    /// `send_file` — the CLI's own `mcp-serve`, run by hand, has no chat.
    pub root: Option<PathBuf>,
    /// An incognito chat's server (`--incognito`, nightshift backlog 405):
    /// none of [`crate::incognito::SERVER_DROPS`] — the other chats, where
    /// in memory a belief lives, his Notion. Implies `--no-remember`.
    pub incognito: bool,
    /// With `incognito`, keep `search_chats` and `read_chat`
    /// ([`crate::incognito::CHATS_ON_ASK_ARG`], item 1059 phase 3): the
    /// chat's hook pauses each call on its own card. Off for a chat that
    /// cannot show one.
    pub chats_on_ask: bool,
    /// The desktop's preview socket and the chat (`--preview <socket>`,
    /// `--preview-chat <id>`, nightshift item 430): with both and a
    /// `--root`, `preview` is served. The chat is rewritten into the
    /// arguments before each turn (`preview::with_chat`).
    pub preview: Option<PathBuf>,
    pub preview_chat: Option<String>,
    /// The note editor's server (`--rename-note <json>`, item 460): serves
    /// `rename_note` for that one note, alone.
    pub rename: Option<crate::note_edit::RenameServe>,
    /// The knowledge vault a chat was granted (`--notes <dir>`, item 472):
    /// with it, and for a chat that writes, `list_notes`,
    /// `make_note_folder` and `move_notes` are served over that folder.
    pub notes: Option<PathBuf>,
    /// The chat's directory (`--budget-dir <dir>`, item 538), where its
    /// turn's budget ledger is: with it, `set_budget` is served. Rewritten
    /// into the arguments before each turn (`agent::budget::with_budget_dir`).
    pub budget_dir: Option<PathBuf>,
    /// The door's server (`--outside`, item 767): `chat_list`, `chat_show`,
    /// `chat_start` and `chat_send` alone, for an agent outside Nightloom
    /// (`crate::door::tools`). Every other field is ignored.
    pub outside: bool,
    /// Who the sidebar says started a chat this server starts (`--as <who>`).
    pub outside_as: Option<String>,
    /// A ChatGPT or Gemini chat's server (`--ask-engine <json>`, item 1216
    /// slice 2): `ask_engine` alone, for that chat's folder and directory.
    pub ask_engine: Option<crate::agent::ask_engine::AskEngineServe>,
    /// Item 1323: with `ask_engine`, a ChatGPT or Gemini chat's server also
    /// serves a Claude chat's readers ([`CHAT_READER_TOOLS`]) for
    /// `project` (`--chat-readers`); never with `--incognito`.
    pub chat_readers: bool,
}

impl ServeArgs {
    pub fn for_project(project: Option<String>) -> Self {
        Self {
            project,
            remember: true,
            dream: None,
            ask: false,
            root: None,
            incognito: false,
            chats_on_ask: false,
            preview: None,
            preview_chat: None,
            rename: None,
            notes: None,
            budget_dir: None,
            outside: false,
            outside_as: None,
            ask_engine: None,
            chat_readers: false,
        }
    }

    pub fn for_dream(dream: DreamServe) -> Self {
        Self {
            project: None,
            remember: false,
            dream: Some(dream),
            ask: false,
            root: None,
            incognito: false,
            chats_on_ask: false,
            preview: None,
            preview_chat: None,
            rename: None,
            notes: None,
            budget_dir: None,
            outside: false,
            outside_as: None,
            ask_engine: None,
            chat_readers: false,
        }
    }
}

/// What a dream's server is told on the command line, as the JSON after
/// `--dream`: enough to build the one tool, and nothing that names the
/// user's chats. The always-loaded file is passed as a *path* and read
/// here under the preamble's cap (`prompt::read_capped`) rather than as
/// its text, because the text is what the tool's guard compares against
/// and it may be 32 KiB — too much for one argument and pointless to copy
/// when both processes can read the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DreamServe {
    /// Where the proposal is filed: the project's store, or the config dir
    /// for the user's file (`ProposalTarget::store_in`).
    pub store: PathBuf,
    pub target: ProposalTarget,
    /// The target's `AGENTS.md` — read for the guard, never written.
    pub instructions: PathBuf,
}

impl DreamServe {
    /// The argument as it goes after `--dream`. One line of JSON; the
    /// desktop puts it inside the `--mcp-config` JSON, escaped once more.
    pub fn to_arg(&self) -> String {
        serde_json::to_string(self).expect("three plain fields serialize")
    }

    pub fn parse(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("--dream is not a dream target: {e}"))
    }
}

/// The dream's tool set: `propose_instructions` and nothing else, built the
/// way `dream::prepare` builds it — same constructor, same guard against
/// the file's current text — so what a dream on this engine can propose,
/// and where the proposal lands, is what the other engine's dream can and
/// does. The slot the constructor returns is dropped: the pass in the other
/// process reads "did it propose" off the store instead.
pub fn dream_tools(dream: &DreamServe) -> Vec<Box<dyn Tool>> {
    let current = crate::prompt::read_capped(&dream.instructions);
    let (propose, _slot) = ProposeInstructions::new(dream.store.clone(), dream.target.clone());
    vec![Box::new(propose.against(current.as_deref()))]
}

/// The write half of the stream, shared by every request's task. The mutex
/// is what keeps two replies from interleaving halves of two lines — the
/// same shape as the client's `SharedWriter`, for the same reason.
type SharedWriter = Arc<tokio::sync::Mutex<Box<dyn AsyncWrite + Send + Unpin>>>;

/// Serve an explicit tool set. Returns when the reader reaches EOF, which
/// is how the CLI ends a session: it closes the server's stdin and waits.
pub async fn serve_tools(
    tools: Vec<Box<dyn Tool>>,
    reader: impl AsyncRead + Send + Unpin + 'static,
    writer: impl AsyncWrite + Send + Unpin + 'static,
) {
    serve_tools_noted(tools, None, reader, writer).await;
}

/// [`serve_tools`] with a sentence for this chat added to `initialize`'s
/// instructions (item 749: the hand-off note).
pub async fn serve_tools_noted(
    tools: Vec<Box<dyn Tool>>,
    note: Option<String>,
    reader: impl AsyncRead + Send + Unpin + 'static,
    writer: impl AsyncWrite + Send + Unpin + 'static,
) {
    let instructions = format!("{}{}", instructions_for(&tools), note.unwrap_or_default());
    serve_tools_instructed(tools, instructions, reader, writer).await;
}

/// [`serve_tools`] with `initialize`'s instructions given whole — a warm
/// chat's held text (`tool_hold`).
pub async fn serve_tools_instructed(
    tools: Vec<Box<dyn Tool>>,
    instructions: String,
    reader: impl AsyncRead + Send + Unpin + 'static,
    writer: impl AsyncWrite + Send + Unpin + 'static,
) {
    let note: Arc<str> = instructions.into();
    let tools: Arc<Vec<Box<dyn Tool>>> = Arc::new(tools);
    let writer: SharedWriter = Arc::new(tokio::sync::Mutex::new(Box::new(writer)));
    // One token for the life of the server, cancelled when the client goes
    // (stdin closes): the CLI ends a call it no longer wants by ending the
    // process, and every tool here either finishes in milliseconds or
    // bounds itself (the fetch's 30s) — except `ask_engine`, whose helper
    // would otherwise run on for its whole wall clock after a Codex or agy
    // that dropped the call (item 1216, review of 0735e416, finding 1).
    let cancel = CancellationToken::new();
    // Each call's own token, by its request id (item 1216 slice 2): a
    // `notifications/cancelled` naming it cancels that call alone — the one
    // tool that runs for minutes (`ask_engine`) stops its helper on it.
    let calls: Arc<std::sync::Mutex<HashMap<String, CancellationToken>>> = Arc::default();
    let mut lines = BufReader::new(reader).lines();
    let mut in_flight = tokio::task::JoinSet::new();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                // The client's rule from the other side: a line we cannot
                // parse is the peer's problem, not a reason to end the
                // session. Said on stderr, which the CLI keeps for a server
                // that misbehaves, and nowhere else — a reply with a null id
                // is a message nobody is waiting for.
                eprintln!("nightloom mcp-serve: ignoring a line that is not JSON: {e}");
                continue;
            }
        };
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            // A reply to a request we never made. This server makes none.
            continue;
        };
        let id = msg.get("id").filter(|v| !v.is_null()).cloned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = id else {
            // A notification is owed nothing. `notifications/initialized`
            // is the one that always arrives; `cancelled` ends the call it
            // names; anything else (`progress`) is ignored.
            if method == "notifications/cancelled"
                && let Some(req) = params.get("requestId").filter(|r| !r.is_null())
                && let Some(token) = calls
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&req.to_string())
            {
                token.cancel();
            }
            continue;
        };
        let method = method.to_string();
        let tools = Arc::clone(&tools);
        let note = Arc::clone(&note);
        let writer = Arc::clone(&writer);
        let cancel = cancel.child_token();
        let id_key = id.to_string();
        calls
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id_key.clone(), cancel.clone());
        let calls = Arc::clone(&calls);
        in_flight.spawn(async move {
            let answered = handle(&tools, &note, &method, params, &cancel).await;
            calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(&id_key);
            let reply = match answered {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                Err((code, message)) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": code, "message": message },
                }),
            };
            write_line(&writer, &reply).await;
        });
        // Finished tasks are reaped as we go, so a long session does not
        // accumulate a handle per call.
        while in_flight.try_join_next().is_some() {}
    }
    // EOF: the client is done, so nobody waits on a call still running:
    // each is cancelled (a tool that honours its token stops — the helper
    // behind `ask_engine` is killed), then awaited, so a reply still goes
    // out — to a closed pipe it costs nothing — rather than dropped
    // mid-write.
    cancel.cancel();
    while in_flight.join_next().await.is_some() {}
}

/// Answer one request. `Err` is a JSON-RPC error: something the server
/// could not serve at all, as distinct from a tool that ran and failed.
async fn handle(
    tools: &[Box<dyn Tool>],
    instructions: &str,
    method: &str,
    params: Value,
    cancel: &CancellationToken,
) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => {
            // Answered with the client's own revision when it named one. The
            // methods this server implements have been the same across every
            // revision — the argument `client.rs` makes for accepting
            // whatever a server chose — and a host that sees a version it
            // did not ask for may disconnect, which is a worse outcome than
            // agreeing to a revision whose only relevant parts are these.
            let version = params["protocolVersion"]
                .as_str()
                .unwrap_or(PROTOCOL_VERSION);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
                "instructions": instructions,
            }))
        }
        // Answerable by every peer regardless of capabilities, and a host
        // using it as a keepalive concludes from silence that we are gone.
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({
            "tools": tools.iter().map(|t| {
                let d = t.def();
                json!({
                    "name": d.name,
                    "description": d.description,
                    "inputSchema": d.input_schema,
                })
            }).collect::<Vec<_>>()
        })),
        "tools/call" => {
            let name = params["name"]
                .as_str()
                .ok_or_else(|| (-32602, "tools/call needs a tool name".to_string()))?;
            let tool = tools
                .iter()
                .find(|t| t.def().name == name)
                .ok_or_else(|| (-32602, format!("unknown tool: {name}")))?;
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let (text, is_error) = match tool.call(arguments, cancel).await {
                Ok(text) => (text, false),
                Err(message) => (message, true),
            };
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": is_error,
            }))
        }
        other => Err((-32601, format!("method not found: {other}"))),
    }
}

async fn write_line(writer: &SharedWriter, value: &Value) {
    let Ok(mut line) = serde_json::to_string(value) else {
        return;
    };
    line.push('\n');
    let mut w = writer.lock().await;
    // A write that fails means the pipe is going, and the read loop's own
    // EOF is what ends the server; there is nobody left to tell.
    let _ = w.write_all(line.as_bytes()).await;
    let _ = w.flush().await;
}

/// The arguments after `mcp-serve` / `--mcp-serve`: `--project <id>` or
/// `--project=<id>`, `--no-remember` (2026-09-15), `--dream <json>` or
/// `--dream=<json>` (2026-09-16), and nothing else. Parsed by hand rather
/// than with clap because the desktop binary has no clap and does not want
/// one for a flag that Tauri must never see.
pub fn parse_args(args: &[String]) -> Result<ServeArgs, String> {
    let mut out = ServeArgs::for_project(None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--project" {
            let id = it
                .next()
                .ok_or_else(|| "--project needs a project id".to_string())?;
            out.project = Some(id.clone());
        } else if let Some(id) = arg.strip_prefix("--project=") {
            out.project = Some(id.to_string());
        } else if arg == "--no-remember" {
            out.remember = false;
        } else if arg == "--incognito" {
            out.incognito = true;
            out.remember = false;
        } else if arg == crate::incognito::CHATS_ON_ASK_ARG {
            out.chats_on_ask = true;
        } else if arg == "--ask" {
            out.ask = true;
        } else if arg == "--outside" {
            out.outside = true;
            out.remember = false;
        } else if arg == "--as" {
            let who = it.next().ok_or_else(|| "--as needs a name".to_string())?;
            out.outside_as = Some(who.clone());
        } else if arg == "--root" {
            let dir = it
                .next()
                .ok_or_else(|| "--root needs the chat's folder".to_string())?;
            out.root = Some(PathBuf::from(dir));
        } else if let Some(dir) = arg.strip_prefix("--root=") {
            out.root = Some(PathBuf::from(dir));
        } else if arg == "--preview" {
            let sock = it
                .next()
                .ok_or_else(|| "--preview needs the desktop's socket".to_string())?;
            out.preview = Some(PathBuf::from(sock));
        } else if arg == "--preview-chat" {
            let id = it
                .next()
                .ok_or_else(|| "--preview-chat needs the chat's id".to_string())?;
            out.preview_chat = Some(id.clone());
        } else if arg == "--notes" {
            let dir = it
                .next()
                .ok_or_else(|| "--notes needs the knowledge folder".to_string())?;
            out.notes = Some(PathBuf::from(dir));
        } else if arg == "--budget-dir" {
            let dir = it
                .next()
                .ok_or_else(|| "--budget-dir needs the chat's directory".to_string())?;
            out.budget_dir = Some(PathBuf::from(dir));
        } else if arg == CHAT_READERS_ARG {
            out.chat_readers = true;
        } else if arg == "--ask-engine" {
            let json = it
                .next()
                .ok_or_else(|| "--ask-engine needs the chat".to_string())?;
            out.ask_engine = Some(crate::agent::ask_engine::AskEngineServe::parse(json)?);
            out.remember = false;
        } else if arg == "--rename-note" {
            let json = it
                .next()
                .ok_or_else(|| "--rename-note needs the note".to_string())?;
            out.rename = Some(crate::note_edit::RenameServe::parse(json)?);
            out.remember = false;
        } else if arg == "--dream" {
            let json = it
                .next()
                .ok_or_else(|| "--dream needs a dream target".to_string())?;
            out.dream = Some(DreamServe::parse(json)?);
            out.remember = false;
        } else if let Some(json) = arg.strip_prefix("--dream=") {
            out.dream = Some(DreamServe::parse(json)?);
            out.remember = false;
        } else {
            return Err(format!(
                "unknown argument {arg:?}; the flags are --project <id>, --no-remember, --incognito, --ask, --root <dir>, --preview <socket>, --preview-chat <id>, --notes <dir>, --budget-dir <dir>, --dream <json> and --outside [--as <who>]"
            ));
        }
    }
    Ok(out)
}

/// Serve on this process's stdin and stdout until they close, on a runtime
/// of this call's own. What a binary with no runtime of its own — the
/// desktop, whose `main` is Tauri's — calls from the top of `main`; the CLI
/// is already inside one and awaits [`serve`] directly.
///
/// A dream's server needs no config dir: everything it serves is named in
/// its argument, and a dream over a test home must not read the real one.
pub fn run_blocking(args: &[String]) -> Result<(), String> {
    let args = parse_args(args)?;
    let config = match crate::project::config_dir() {
        Some(config) => config,
        None if args.dream.is_some() || args.rename.is_some() || args.ask_engine.is_some() => {
            PathBuf::new()
        }
        None => return Err("no user config directory — there are no chats to serve".to_string()),
    };
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(serve_stdio(config, args))
}

/// [`serve`] on this process's stdin and stdout, ended by their close *or*
/// by a termination signal (SIGTERM, SIGINT, SIGHUP) — either way the tools
/// are dropped rather than the process torn down around them, so an
/// incognito chat's scratch folder of fetched pages is removed
/// (nightshift backlog 186). Only the real server installs the handlers;
/// tests call [`serve`] and leave the test process's signals alone.
///
/// On a signal this **exits the process** once the tools are dropped,
/// rather than returning. Returning let the runtime drop, and a runtime
/// waits without limit for its blocking threads — one of which is parked
/// in the read of stdin, which nothing can cancel — so the server lived
/// until stdin closed, and with the handlers in place a second signal no
/// longer killed it either (night review 2026-09-23, finding 2; measured
/// by `nightloom-cli`'s `tests/mcp_serve_signal.rs`).
pub async fn serve_stdio(config: PathBuf, args: ServeArgs) -> Result<(), String> {
    let served = serve(config, args, tokio::io::stdin(), tokio::io::stdout());
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
            signal(SignalKind::hangup()),
        ) else {
            return served.await;
        };
        tokio::select! {
            result = served => return result,
            _ = term.recv() => {}
            _ = int.recv() => {}
            _ = hup.recv() => {}
        }
        // `select!` has dropped `served` — the tools, and with them an
        // incognito chat's scratch folder, are gone. Leave now: see above.
        std::process::exit(0);
    }
    #[cfg(not(unix))]
    served.await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observe;
    use nightloom_core::{ContentBlock, Session, Usage};
    use std::fs;

    // Read by pointer (nightshift backlog 165, pass 2, 2026-09-22).

    /// The outline: headings with their 1-based line and 0-based character
    /// offset (characters, not bytes — the offsets are what `offset` takes),
    /// a PDF's page breaks the same way, and a cap.
    #[test]
    fn the_outline_lists_headings_and_pdf_pages_by_line_and_character() {
        let text = "# Title\nIntro — with a dash.\n## Part one\nbody\n### Sub\nmore\n";
        let o = outline(text);
        assert_eq!(
            o.iter()
                .map(|e| (e.line, e.offset, e.text.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (1, 0, "# Title"),
                (3, 29, "## Part one"),
                (5, 46, "### Sub")
            ]
        );
        // The dash is one character and three bytes: offsets count characters.
        assert_eq!(text.chars().nth(29), Some('#'));
        let pdf = "first page\ntext\n\u{c}Second page starts here\nmore\n\u{c}\n";
        let o = outline(pdf);
        assert_eq!(
            o.iter()
                .map(|e| (e.line, e.text.as_str()))
                .collect::<Vec<_>>(),
            vec![(3, "page 2 · Second page starts here"), (5, "page 3")]
        );
        let many: String = (0..200).map(|i| format!("# h{i}\n")).collect();
        assert_eq!(outline(&many).len(), OUTLINE_MAX);
        assert!(outline("no headings\nat all\n").is_empty());
    }

    /// The reply: the head with the outline and the saved path, a later
    /// section without the outline, the cap on `length`, and the end.
    #[test]
    fn the_pointer_reply_carries_the_path_the_outline_and_one_window() {
        let path = Path::new("/tmp/fetched/abc.txt");
        let body: String = (0..40)
            .map(|i| format!("## Section {i}\n{}\n", "x".repeat(500)))
            .collect();
        let head = pointer_reply(
            "fetched https://e.x/p (text/html)",
            path,
            &body,
            0,
            FETCH_HEAD,
        )
        .unwrap();
        assert!(
            head.starts_with("fetched https://e.x/p (text/html) — "),
            "{head}"
        );
        assert!(head.contains("saved to /tmp/fetched/abc.txt"));
        assert!(head.contains("Outline (line · character offset):\n  L1 · c0  ## Section 0\n"));
        assert!(head.contains("L3 · c514  ## Section 1"));
        assert!(head.contains("showing characters 0–6000 of"), "{head}");
        assert!(head.contains("Read /tmp/fetched/abc.txt with offset/limit"));
        // Well under the old 16 KiB window: the outline plus the head.
        assert!(head.len() < 6_000 + 3_000, "{}", head.len());
        let later = pointer_reply("h", path, &body, 514, 100).unwrap();
        assert!(!later.contains("Outline"));
        assert!(later.contains("(characters 514–614 of"));
        assert!(later.contains("## Section 1\n"));
        let capped = pointer_reply("h", path, &body, 0, 1_000_000).unwrap();
        assert!(capped.contains(&format!("showing characters 0–{FETCH_MAX_LENGTH} of")));
        let end = pointer_reply("h", path, "short", 0, FETCH_HEAD).unwrap();
        assert!(end.ends_with("\n\nshort"), "{end}");
        assert!(
            pointer_reply("h", path, "short", 9, 10)
                .unwrap_err()
                .contains("past the end")
        );
        assert_eq!(
            page_file_stem("https://e.x/p"),
            page_file_stem("https://e.x/p")
        );
        assert_ne!(
            page_file_stem("https://e.x/p"),
            page_file_stem("https://e.x/q")
        );
    }

    // Where fetched pages are kept (nightshift backlog 186, 2026-09-23).

    /// A one-page HTTP server on loopback serving `body` as text/plain to
    /// every request; returns its base URL. The fetch allows loopback.
    async fn one_page_server(body: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(reply.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });
        format!("http://{addr}")
    }

    /// The path a pointer reply says the page was saved to.
    fn saved_path(reply: &str) -> PathBuf {
        let after = reply.split("saved to ").nth(1).expect(reply);
        PathBuf::from(after.lines().next().unwrap().trim())
    }

    /// An incognito chat's server (`remember` false) saves its fetches
    /// outside the config dir, and the folder is gone once the server's
    /// tools are dropped — which is what the end of the chat is.
    #[tokio::test]
    async fn an_incognito_fetch_leaves_nothing_under_the_config_dir_after_the_chat_closes() {
        let (config, id) = fixture("incognito-fetch");
        let base = one_page_server("A page an incognito chat read.\n# Heading\nBody.\n").await;
        let tools = tools_in(&config, Some(&id), false).unwrap();
        let fetch = tools.iter().find(|t| t.def().name == "fetch_page").unwrap();
        let reply = fetch
            .call(
                json!({ "url": format!("{base}/secret") }),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        let saved = saved_path(&reply);
        assert!(saved.is_file(), "{reply}");
        assert!(!saved.starts_with(&config), "{}", saved.display());
        let scratch = saved.parent().unwrap().to_path_buf();
        assert!(
            scratch
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(SCRATCH_FETCH_PREFIX)
        );
        // A second section is read from the scratch copy, as before.
        let again = fetch
            .call(
                json!({ "url": format!("{base}/secret"), "offset": 5 }),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(saved_path(&again), saved);
        assert!(!config.join(FETCHED_DIR).exists());
        drop(tools);
        assert!(!scratch.exists(), "{} survived the chat", scratch.display());
        assert!(!config.join(FETCHED_DIR).exists());
        let _ = fs::remove_dir_all(&config);
    }

    /// A server killed outright cannot remove its folder; the next scratch
    /// folder made sweeps every one whose owner's lock is free, and leaves
    /// a live server's alone.
    #[test]
    fn a_killed_servers_scratch_folder_is_swept_and_a_live_ones_is_not() {
        let parent = crate::tools::test_dir("mcp-scratch-sweep");
        let live = ScratchDir::create(&parent).unwrap();
        fs::write(live.path.join("a.txt"), "live").unwrap();
        let orphan = parent.join(format!("{SCRATCH_FETCH_PREFIX}dead"));
        fs::create_dir_all(&orphan).unwrap();
        fs::write(orphan.join(SCRATCH_LOCK), "").unwrap();
        fs::write(orphan.join("b.txt"), "left by a killed server").unwrap();
        let unrelated = parent.join("something-else");
        fs::create_dir_all(&unrelated).unwrap();
        let next = ScratchDir::create(&parent).unwrap();
        assert!(!orphan.exists());
        assert!(live.path.join("a.txt").is_file());
        assert!(unrelated.is_dir());
        let (live_path, next_path) = (live.path.clone(), next.path.clone());
        drop(live);
        drop(next);
        assert!(!live_path.exists() && !next_path.exists());
        let _ = fs::remove_dir_all(&parent);
    }

    fn aged(path: &Path, bytes: usize, days: u64) {
        fs::write(path, "x".repeat(bytes)).unwrap();
        let t = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    /// Pruning: past the age every page goes; past the cap the oldest go
    /// first; a page's files go together.
    #[test]
    fn saved_pages_are_pruned_by_age_then_oldest_first_past_the_cap() {
        let dir = crate::tools::test_dir("mcp-fetched-prune");
        aged(&dir.join("old.txt"), 10, 8);
        aged(&dir.join("old.head"), 5, 8);
        aged(&dir.join("mid.txt"), 100, 3);
        aged(&dir.join("mid.pdf"), 100, 3);
        aged(&dir.join("new.txt"), 100, 1);
        let week = std::time::Duration::from_secs(FETCH_KEEP_SECS);
        let now = std::time::SystemTime::now();
        assert_eq!(prune_fetched(&dir, now, week, 1_000), 1);
        assert!(!dir.join("old.txt").exists() && !dir.join("old.head").exists());
        assert!(dir.join("mid.txt").exists() && dir.join("new.txt").exists());
        // 300 bytes kept against a 150-byte cap: the older page goes whole.
        assert_eq!(prune_fetched(&dir, now, week, 150), 1);
        assert!(!dir.join("mid.txt").exists() && !dir.join("mid.pdf").exists());
        assert!(dir.join("new.txt").exists());
        assert_eq!(prune_fetched(&dir, now, week, 150), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    /// And it happens at the next fetch of an ordinary chat, not only when
    /// called.
    #[tokio::test]
    async fn an_ordinary_fetch_prunes_stale_pages_before_saving() {
        let dir = crate::tools::test_dir("mcp-fetched-prune-on-fetch");
        aged(&dir.join("stale.txt"), 10, 8);
        aged(&dir.join("stale.head"), 10, 8);
        aged(&dir.join("recent.txt"), 10, 2);
        let base = one_page_server("An ordinary page.\n").await;
        let tool = FetchPage::in_dir(dir.clone());
        let reply = tool
            .call(
                json!({ "url": format!("{base}/p") }),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(saved_path(&reply).starts_with(&dir));
        assert!(!dir.join("stale.txt").exists() && !dir.join("stale.head").exists());
        assert!(dir.join("recent.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// The measurement for the 165 pass-2 report, on the network and on a
    /// PDF Stuart 9's agents read: `cargo test -p nightloom-service --
    /// --ignored measure_read_by_pointer --nocapture`. Prints before/after.
    #[tokio::test]
    #[ignore]
    async fn measure_read_by_pointer_on_a_real_page_and_a_real_pdf() {
        let dir =
            std::env::temp_dir().join(format!("nightloom-165-measure-{}", uuid::Uuid::new_v4()));
        let tool = FetchPage::in_dir(dir.clone());
        let cancel = CancellationToken::new();
        let url = "https://plato.stanford.edu/entries/scientific-underdetermination/";
        let reply = tool.call(json!({ "url": url }), &cancel).await.unwrap();
        let saved = fs::read_to_string(dir.join(format!("{}.txt", page_file_stem(url)))).unwrap();
        println!(
            "PAGE {url}\n  whole text {} chars ({} calls of 16 KiB before)\n  first reply {} chars; outline entries {}",
            saved.chars().count(),
            saved.len().div_ceil(16 * 1024),
            reply.chars().count(),
            outline(&saved).len()
        );
        let later = tool
            .call(
                json!({ "url": url, "offset": 20000, "length": 4000 }),
                &cancel,
            )
            .await
            .unwrap();
        println!(
            "  a section call (offset 20000, length 4000): {} chars, from the saved copy",
            later.chars().count()
        );
        let pdf = Path::new(
            "/Users/swaraagsistla/.claude/projects/-Users-swaraagsistla-Documents-ComputerScience-Nightloom-projects-Value-Generalization/0a35e04d-4fed-4a67-bfcb-79b476f208c6/tool-results/webfetch-1789698329528-z3ehym.pdf",
        );
        if pdf.is_file()
            && let Some(bin) = pdftotext_binary()
        {
            let txt = dir.join("z3ehym.txt");
            let text = pdf_text(&bin, pdf, &txt).await.unwrap();
            let reply = pointer_reply("fetched (pdf)", &txt, &text, 0, FETCH_HEAD).unwrap();
            println!(
                "PDF {} bytes\n  extracted text {} chars, {} pages\n  first reply {} chars",
                fs::metadata(pdf).unwrap().len(),
                text.chars().count(),
                text.matches('\u{c}').count() + 1,
                reply.chars().count()
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// A config dir with one registered project that has one logged chat.
    /// Returns the config dir and the project's id.
    fn fixture(name: &str) -> (PathBuf, String) {
        let config = crate::tools::test_dir(&format!("mcp-server-{name}"));
        let workspace = config.join("ws");
        fs::create_dir_all(&workspace).unwrap();
        let project = Registry::load_in(&config)
            .create("Lanternfish", Some(workspace), None)
            .unwrap();
        let sessions = config
            .join(PROJECTS_DIR)
            .join(&project.id)
            .join(SESSIONS_DIR);
        let mut s = Session::with_log(&sessions).unwrap();
        s.record_user("how do I rewind a session?");
        s.record_assistant(
            "test-model",
            vec![ContentBlock::Text {
                text: "A rewind is a marker that supersedes.".into(),
            }],
            Some("end_turn".into()),
            Usage::default(),
        );
        s.record_title("Rewinding");
        (config, project.id)
    }

    /// A shell verdict gains the one sentence this engine can add — the
    /// CLI's `WebFetch` as the next call — and every other error is left
    /// exactly as the fetch wrote it (nightshift backlog 125).
    #[test]
    fn a_shell_verdict_names_webfetch_and_other_errors_are_untouched() {
        let shell = format!(
            "https://x.example/p returned 2.8 KB of HTML whose only readable text is its \
             title, \"P\". The page is almost certainly {}, which this tool does not run.",
            crate::tools::SHELL_PHRASE
        );
        let hinted = with_engine_hint(shell.clone());
        assert!(hinted.starts_with(&shell), "{hinted}");
        assert!(hinted.contains("try WebFetch on the same URL"), "{hinted}");

        let other = "https://x.example/p returned 404 Not Found".to_string();
        assert_eq!(with_engine_hint(other.clone()), other);
    }

    /// The server on one end of a pipe, and the client's read and write
    /// halves on the other.
    fn start(
        config: PathBuf,
        project: Option<String>,
    ) -> (
        tokio::io::ReadHalf<tokio::io::DuplexStream>,
        tokio::io::WriteHalf<tokio::io::DuplexStream>,
    ) {
        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        tokio::spawn(async move {
            serve(config, ServeArgs::for_project(project), sr, sw)
                .await
                .unwrap();
        });
        tokio::io::split(client_side)
    }

    async fn send(w: &mut (impl AsyncWrite + Unpin), line: &str) {
        w.write_all(line.as_bytes()).await.unwrap();
        w.write_all(b"\n").await.unwrap();
        w.flush().await.unwrap();
    }

    async fn recv(lines: &mut tokio::io::Lines<BufReader<impl AsyncRead + Unpin>>) -> Value {
        let line = tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line())
            .await
            .expect("a reply within ten seconds")
            .unwrap()
            .expect("a reply before EOF");
        serde_json::from_str(&line).unwrap()
    }

    /// Item 1345: Away serves a project the Mac marked "available away"
    /// from a stand-in its registry lacks, and passes its id with `--ask`.
    /// The server ended at start ("no project with id …"), so Claude Code
    /// had no `mcp__nightloom__ask` and the turn died at its first
    /// permission check. It must start, and serve `ask`.
    #[tokio::test]
    async fn an_unknown_project_still_serves_the_permission_tool() {
        let (config, _) = fixture("unknown-project");
        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        let mut args = ServeArgs::for_project(Some("92cfedde-not-in-registry".into()));
        args.ask = true;
        let served = tokio::spawn(async move { serve(config, args, sr, sw).await });
        let (r, mut w) = tokio::io::split(client_side);
        let mut lines = BufReader::new(r).lines();
        send(&mut w, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
        let reply = tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line())
            .await
            .expect("a reply within ten seconds")
            .unwrap();
        let Some(line) = reply else {
            panic!("the server ended at start: {:?}", served.await.unwrap());
        };
        let list: Value = serde_json::from_str(&line).unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(
            names.contains(&crate::agent::ask::PROMPT_TOOL_NAME),
            "{names:?}"
        );
        assert!(names.contains(&"search_chats"), "{names:?}");
    }

    /// Item 1267's follow-up: a warm chat's server lists the definitions
    /// and instructions its hold has (`tool_hold`), not today's — the
    /// change reaches it at the cold moment, never by breaking its cache.
    #[tokio::test]
    async fn a_warm_chats_server_lists_its_held_tools_and_instructions() {
        let config = crate::tools::test_dir("mcp-server-held");
        let sessions = config.join(capture::UNFILED).join(SESSIONS_DIR);
        let mut s = Session::with_log(&sessions).unwrap();
        s.record_user("hi");
        s.record_assistant_timed(
            "m",
            vec![ContentBlock::Text {
                text: "hello".into(),
            }],
            Some("end_turn".into()),
            Usage {
                input_tokens: 1000,
                output_tokens: 10,
                cache_read_tokens: Some(900),
                ..Usage::default()
            },
            None,
            chrono::Utc::now() - chrono::Duration::minutes(5),
            Some(nightloom_core::CacheTtl::OneHour),
        );
        let id = s.id.clone();
        let mut held = crate::tool_hold::HeldTools::default();
        for t in tools_in(&config, None, true).unwrap() {
            let mut d = t.def();
            d.description = format!("HELD {}", d.name);
            held.defs.insert(d.name.clone(), d);
        }
        held.taken_ms = chrono::Utc::now().timestamp_millis() - 600_000;
        let file = crate::tool_hold::file_for(&sessions, &id);
        crate::tool_hold::save(&file, &held).unwrap();
        // The instructions held for exactly the set this server serves.
        let mut args = ServeArgs::for_project(None);
        args.preview_chat = Some(id.clone());

        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        let cfg = config.clone();
        let serve_args = args.clone();
        tokio::spawn(async move { serve(cfg, serve_args, sr, sw).await.unwrap() });
        let (r, mut w) = tokio::io::split(client_side);
        let mut lines = BufReader::new(r).lines();
        send(&mut w, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
        let list = recv(&mut lines).await;
        let tools = list["result"]["tools"].as_array().unwrap();
        let search = tools.iter().find(|t| t["name"] == "search_chats").unwrap();
        assert_eq!(search["description"], "HELD search_chats");
        assert!(
            tools
                .iter()
                .all(|t| t["description"].as_str().unwrap().starts_with("HELD "))
        );
        // The served set's instructions were recorded on the way, and a
        // second server for the chat answers with them.
        let after = crate::tool_hold::load(&file).unwrap();
        assert_eq!(after.instructions.len(), 1);
        let mut edited = after.clone();
        for v in edited.instructions.values_mut() {
            *v = "HELD INSTRUCTIONS".into();
        }
        crate::tool_hold::save(&file, &edited).unwrap();
        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        tokio::spawn(async move { serve(config, args, sr, sw).await.unwrap() });
        let (r, mut w) = tokio::io::split(client_side);
        let mut lines = BufReader::new(r).lines();
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
        )
        .await;
        let init = recv(&mut lines).await;
        assert_eq!(init["result"]["instructions"], "HELD INSTRUCTIONS");
    }

    /// Item 1275: the terminal readers come with the app's socket, last,
    /// with their sentence — never to an incognito chat or without it.
    #[tokio::test]
    async fn the_terminal_readers_are_served_with_the_socket_and_not_incognito() {
        async fn listed(config: PathBuf, args: ServeArgs) -> (Vec<String>, String) {
            let (client_side, server_side) = tokio::io::duplex(1 << 16);
            let (sr, sw) = tokio::io::split(server_side);
            tokio::spawn(async move { serve(config, args, sr, sw).await.unwrap() });
            let (r, mut w) = tokio::io::split(client_side);
            let mut lines = BufReader::new(r).lines();
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
            )
            .await;
            let init = recv(&mut lines).await;
            send(&mut w, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).await;
            let list = recv(&mut lines).await;
            let names = list["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect();
            (
                names,
                init["result"]["instructions"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        }
        let (config, id) = fixture("terminals");
        let mut args = ServeArgs::for_project(Some(id.clone()));
        args.preview = Some(config.join("s.sock"));
        let (names, instructions) = listed(config.clone(), args.clone()).await;
        let n = names.len();
        assert_eq!(
            &names[n - 2..],
            [
                crate::terminal_read::LIST_TOOL,
                crate::terminal_read::READ_TOOL
            ]
        );
        assert!(instructions.contains(crate::terminal_read::INSTRUCTION));

        let mut incognito = args.clone();
        incognito.incognito = true;
        incognito.remember = false;
        let (names, instructions) = listed(config.clone(), incognito).await;
        assert!(!names.iter().any(|n| n == crate::terminal_read::LIST_TOOL));
        assert!(!instructions.contains("terminal"));

        let (names, _) = listed(config.clone(), ServeArgs::for_project(Some(id))).await;
        assert!(!names.iter().any(|n| n.contains("terminal")));
        let _ = fs::remove_dir_all(&config);
    }

    #[tokio::test]
    async fn the_handshake_the_listing_and_the_five_tools_over_a_pipe() {
        let (config, id) = fixture("session");
        let (r, mut w) = start(config.clone(), Some(id));
        let mut lines = BufReader::new(r).lines();

        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
        )
        .await;
        let init = recv(&mut lines).await;
        assert_eq!(init["id"], 1);
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(init["result"]["serverInfo"]["name"], SERVER_NAME);
        assert!(init["result"]["capabilities"]["tools"].is_object());

        // Owed nothing, and gets nothing: the next reply is to the next
        // request, not a complaint about this.
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        )
        .await;

        send(&mut w, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).await;
        let list = recv(&mut lines).await;
        assert_eq!(list["id"], 2);
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "search_chats",
                "read_chat",
                "remember",
                "fetch_page",
                "context_status",
                "memory_where",
                "notion_search",
                "notion_read_page",
                "notion_list_children",
                "send_feedback",
                "generate_image",
                "batch_llm"
            ]
        );
        // The MCP spelling, not the trait's: a host reads `inputSchema`.
        assert!(list["result"]["tools"][0]["inputSchema"]["properties"]["query"].is_object());
        assert!(
            list["result"]["tools"][3]["description"]
                .as_str()
                .unwrap()
                .contains("not WebFetch"),
            "fetch_page says which fetch to use"
        );

        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search_chats","arguments":{"query":"rewind"}}}"#,
        )
        .await;
        let hit = recv(&mut lines).await;
        assert_eq!(hit["id"], 3);
        assert_eq!(hit["result"]["isError"], false);
        let text = hit["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("Rewinding"),
            "the logged chat is found: {text}"
        );
        assert!(
            text.contains("the chats of Lanternfish"),
            "the project's directory is the default scope: {text}"
        );

        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"remember","arguments":{"text":"The user prefers rewinds to edits.","kind":"user_stated"}}}"#,
        )
        .await;
        let remembered = recv(&mut lines).await;
        assert_eq!(remembered["result"]["isError"], false);
        let backlog = observe::backlog_in(&config);
        assert_eq!(backlog.pending.len(), 1);
        assert_eq!(
            backlog.pending[0].obs.source.as_deref(),
            Some("Lanternfish"),
            "an observation from a project is filed under its name"
        );

        // A tool that ran and failed: a result the model reads, not a
        // protocol error.
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"read_chat","arguments":{"session":"zzzzzzzz"}}}"#,
        )
        .await;
        let failed = recv(&mut lines).await;
        assert_eq!(failed["result"]["isError"], true);
        assert!(
            failed["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("zzzzzzzz")
        );

        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":6,"method":"resources/list"}"#,
        )
        .await;
        let unknown = recv(&mut lines).await;
        assert_eq!(unknown["id"], 6);
        assert_eq!(unknown["error"]["code"], -32601);

        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"no_such_tool"}}"#,
        )
        .await;
        let no_tool = recv(&mut lines).await;
        assert_eq!(no_tool["error"]["code"], -32602);

        // Not JSON, and the server is still there to answer the next line.
        send(&mut w, "this is not a request").await;
        send(&mut w, r#"{"jsonrpc":"2.0","id":8,"method":"ping"}"#).await;
        let pong = recv(&mut lines).await;
        assert_eq!(pong["id"], 8);
        assert!(pong["result"].is_object());
    }

    #[tokio::test]
    async fn no_project_means_the_unfiled_chats_and_an_unfiled_source() {
        let (config, _) = fixture("unfiled");
        let (r, mut w) = start(config.clone(), None);
        let mut lines = BufReader::new(r).lines();
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"remember","arguments":{"text":"Something said with no project open.","kind":"inferred"}}}"#,
        )
        .await;
        let reply = recv(&mut lines).await;
        assert_eq!(reply["result"]["isError"], false);
        let backlog = observe::backlog_in(&config);
        assert_eq!(backlog.pending[0].obs.source, None);
    }

    /// Was "refused" until item 1345 (merged in f0af6114 without this
    /// test being updated; it failed on nightshift from then): an unknown
    /// id — Away's stand-in for a Mac project — must serve, scoped to that
    /// id's own sessions folder, never another project's chats (item 1351).
    #[test]
    fn an_unknown_project_id_serves_scoped_to_its_own_folder_not_the_wrong_chats() {
        let (config, _) = fixture("unknown-id");
        let tools = tools_in(&config, Some("not-a-project"), true)
            .expect("an unknown id still builds its tools (item 1345)");
        assert!(tools.iter().any(|t| t.def().name == "search_chats"));
    }

    /// Item 1308: beside `send_file`, the server serves `make_sheet`, says
    /// so in its instructions, and a call over the wire writes the xlsx in
    /// the chat's folder and answers with `send_file`'s line, so the reply
    /// draws the sheet card.
    #[tokio::test]
    async fn make_sheet_is_served_with_a_root_and_writes_then_sends() {
        use crate::tools::send_file;
        let (config, id) = fixture("make-sheet");
        let root = config.join("chat-folder");
        std::fs::create_dir_all(&root).unwrap();
        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        let args = ServeArgs {
            remember: true,
            root: Some(root.clone()),
            ..ServeArgs::for_project(Some(id.clone()))
        };
        let cfg = config.clone();
        tokio::spawn(async move { serve(cfg, args, sr, sw).await.unwrap() });
        let (r, mut w) = tokio::io::split(client_side);
        let mut lines = BufReader::new(r).lines();
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .await;
        let init = recv(&mut lines).await;
        assert!(
            init["result"]["instructions"]
                .as_str()
                .unwrap()
                .contains("use make_sheet"),
            "{init}"
        );
        send(&mut w, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).await;
        let list = recv(&mut lines).await;
        assert!(
            list["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "make_sheet"),
            "{list}"
        );
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"make_sheet","arguments":{"path":"q4.xlsx","rows":[["Line","Oct","Nov"],["GPU hours",1240,1410],["Total","=SUM(B2:B2)","=SUM(C2:C2)"]]}}}"#,
        )
        .await;
        let reply = recv(&mut lines).await;
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let sent = send_file::parse_marker(text).expect("the card's line");
        assert_eq!(sent.name, "q4.xlsx");
        assert_eq!(
            std::fs::read(&sent.path).unwrap(),
            std::fs::read(root.join("q4.xlsx")).unwrap()
        );
    }

    /// Backlog 343: with `--root` the server serves `send_file`, says so in
    /// its instructions, and a call over the wire copies a file from the
    /// chat's folder into the config dir's store and answers with the line
    /// the chip is drawn from; a path outside is a tool error. Without
    /// `--root`, no `send_file`. A chat that writes nothing copies into the
    /// temporary folder instead, never the config dir.
    #[tokio::test]
    async fn send_file_is_served_with_a_root_and_copies_into_the_store() {
        use crate::tools::send_file;
        let (config, id) = fixture("send-file");
        let root = config.join("chat-folder");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("report.pdf"), b"%PDF").unwrap();
        for remember in [true, false] {
            let (client_side, server_side) = tokio::io::duplex(1 << 16);
            let (sr, sw) = tokio::io::split(server_side);
            let args = ServeArgs {
                remember,
                root: Some(root.clone()),
                ..ServeArgs::for_project(Some(id.clone()))
            };
            let cfg = config.clone();
            tokio::spawn(async move { serve(cfg, args, sr, sw).await.unwrap() });
            let (r, mut w) = tokio::io::split(client_side);
            let mut lines = BufReader::new(r).lines();
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            )
            .await;
            let init = recv(&mut lines).await;
            assert!(
                init["result"]["instructions"]
                    .as_str()
                    .unwrap()
                    .contains("use send_file"),
                "{init}"
            );
            send(&mut w, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).await;
            let list = recv(&mut lines).await;
            assert!(
                list["result"]["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == "send_file"),
                "{list}"
            );
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"send_file","arguments":{"path":"report.pdf"}}}"#,
            )
            .await;
            let reply = recv(&mut lines).await;
            assert_eq!(reply["result"]["isError"], false, "{reply}");
            let text = reply["result"]["content"][0]["text"].as_str().unwrap();
            let sent = send_file::parse_marker(text).expect("the chip's line");
            let store = if remember {
                send_file::store_in(&config)
            } else {
                send_file::scratch_store()
            };
            assert_eq!(
                PathBuf::from(&sent.path),
                store.join(&sent.id).join("report.pdf")
            );
            assert_eq!(std::fs::read(&sent.path).unwrap(), b"%PDF");
            if !remember {
                std::fs::remove_dir_all(store.join(&sent.id)).unwrap();
            }
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"send_file","arguments":{"path":"../registry.json"}}}"#,
            )
            .await;
            let refused = recv(&mut lines).await;
            assert_eq!(refused["result"]["isError"], true, "{refused}");
        }
        // Only the remembering chat's copy is under the config dir.
        let kept = std::fs::read_dir(send_file::store_in(&config))
            .unwrap()
            .count();
        assert_eq!(kept, 1);
        // No root, no tool.
        let (r, mut w) = start(config.clone(), Some(id));
        let mut lines = BufReader::new(r).lines();
        send(&mut w, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
        let list = recv(&mut lines).await;
        assert!(
            !list["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "send_file")
        );
    }

    /// Backlog 377: a server with `--root` for a chat that writes serves
    /// `mark_file` and says in its instructions to tag what it makes; a
    /// call over the wire lands in the config dir's manifest under the
    /// project's id. A chat that writes nothing gets neither.
    #[tokio::test]
    async fn mark_file_is_served_to_a_chat_that_writes_and_records_in_the_manifest() {
        use crate::tools::mark_file;
        let (config, id) = fixture("mark-file");
        let root = config.join("chat-folder");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("plan.md"), b"# plan").unwrap();
        for remember in [true, false] {
            let (client_side, server_side) = tokio::io::duplex(1 << 16);
            let (sr, sw) = tokio::io::split(server_side);
            let args = ServeArgs {
                remember,
                root: Some(root.clone()),
                ..ServeArgs::for_project(Some(id.clone()))
            };
            let cfg = config.clone();
            tokio::spawn(async move { serve(cfg, args, sr, sw).await.unwrap() });
            let (r, mut w) = tokio::io::split(client_side);
            let mut lines = BufReader::new(r).lines();
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            )
            .await;
            let init = recv(&mut lines).await;
            let says = init["result"]["instructions"]
                .as_str()
                .unwrap()
                .contains("call mark_file");
            assert_eq!(says, remember, "{init}");
            send(&mut w, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).await;
            let list = recv(&mut lines).await;
            let served = list["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "mark_file");
            assert_eq!(served, remember, "{list}");
            if remember {
                send(
                    &mut w,
                    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mark_file","arguments":{"path":"plan.md","for":"user","title":"The plan"}}}"#,
                )
                .await;
                let reply = recv(&mut lines).await;
                assert_eq!(reply["result"]["isError"], false, "{reply}");
            }
        }
        let listed = mark_file::for_user(&mark_file::manifest_in(&config), Some(&id), 10);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title.as_deref(), Some("The plan"));
        assert!(listed[0].path.ends_with("plan.md"));
    }

    /// Item 472: `--notes <dir>` serves the note organisers over that
    /// folder to a chat that writes, with the sentence that says so; a chat
    /// that writes nothing gets neither. A call over the wire moves a note
    /// in the fixture vault.
    #[tokio::test]
    async fn the_note_organisers_are_served_with_notes_to_a_chat_that_writes() {
        let (config, id) = fixture("notes-tools");
        let vault = config.join("fixture-vault");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(vault.join("alice.md"), b"# alice").unwrap();
        assert_eq!(
            parse_args(&["--notes".to_string(), "/v".to_string()])
                .unwrap()
                .notes,
            Some(PathBuf::from("/v"))
        );
        for remember in [true, false] {
            let (client_side, server_side) = tokio::io::duplex(1 << 16);
            let (sr, sw) = tokio::io::split(server_side);
            let args = ServeArgs {
                remember,
                notes: Some(vault.clone()),
                ..ServeArgs::for_project(Some(id.clone()))
            };
            let cfg = config.clone();
            tokio::spawn(async move { serve(cfg, args, sr, sw).await.unwrap() });
            let (r, mut w) = tokio::io::split(client_side);
            let mut lines = BufReader::new(r).lines();
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            )
            .await;
            let init = recv(&mut lines).await;
            let says = init["result"]["instructions"]
                .as_str()
                .unwrap()
                .contains("move_notes to move or rename");
            assert_eq!(says, remember, "{init}");
            send(&mut w, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).await;
            let list = recv(&mut lines).await;
            let names: Vec<&str> = list["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|t| t["name"].as_str())
                .collect();
            for n in ["list_notes", "make_note_folder", "move_notes"] {
                assert_eq!(names.contains(&n), remember, "{n}: {names:?}");
            }
            if remember {
                send(
                    &mut w,
                    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"move_notes","arguments":{"moves":[{"from":"alice.md","to":"people/"}]}}}"#,
                )
                .await;
                let reply = recv(&mut lines).await;
                assert_eq!(reply["result"]["isError"], false, "{reply}");
            }
        }
        assert!(vault.join("people/alice.md").is_file());
        assert!(!vault.join("alice.md").exists());
    }

    /// Item 737: the chat a server is for, from what the desktop already
    /// passes — the preview's chat, else the ask directory's name.
    #[test]
    fn the_current_chat_comes_from_the_preview_chat_or_the_budget_dir() {
        let args = |s: &[&str]| s.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let of = |a: &[&str]| parse_args(&args(a)).unwrap().current_chat();
        assert_eq!(of(&[]), None);
        assert_eq!(
            of(&["--preview", "/s.sock", "--preview-chat", "c-1"]).as_deref(),
            Some("c-1")
        );
        assert_eq!(
            of(&["--budget-dir", "/logs/ask/c-2"]).as_deref(),
            Some("c-2")
        );
        assert_eq!(
            of(&["--budget-dir", "/logs/ask/c-2", "--preview-chat", "c-1"]).as_deref(),
            Some("c-1")
        );
        assert_eq!(of(&["--budget-dir", "/logs/ask/.."]), None);
    }

    /// Item 1216 (review of 0735e416, finding 1): when the client's stdin
    /// closes, a call still running is cancelled — a tool waiting on its
    /// token ends at once rather than running out its own clock.
    #[tokio::test]
    async fn a_closed_stdin_cancels_the_calls_still_running() {
        struct Waits(Arc<std::sync::atomic::AtomicBool>);
        #[async_trait::async_trait]
        impl Tool for Waits {
            fn def(&self) -> ToolDef {
                ToolDef {
                    name: "waits".into(),
                    description: "Waits for its token.".into(),
                    input_schema: json!({"type": "object"}),
                }
            }
            fn effect(&self) -> Effect {
                Effect::ReadOnly
            }
            async fn call(&self, _: Value, cancel: &CancellationToken) -> Result<String, String> {
                cancel.cancelled().await;
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok("stopped".into())
            }
        }
        let saw = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let tools: Vec<Box<dyn Tool>> = vec![Box::new(Waits(Arc::clone(&saw)))];
        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        let served = tokio::spawn(serve_tools(tools, sr, sw));
        let (r, mut w) = tokio::io::split(client_side);
        send(&mut w, r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"waits","arguments":{}}}"#).await;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(!saw.load(std::sync::atomic::Ordering::SeqCst));
        drop((r, w));
        tokio::time::timeout(std::time::Duration::from_secs(5), served)
            .await
            .expect("the server ended once its stdin closed")
            .unwrap();
        assert!(saw.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// Item 1216 slice 2: `--ask-engine <json>` serves `ask_engine` alone,
    /// and a `notifications/cancelled` for an unknown id is harmless.
    #[tokio::test]
    async fn an_ask_engine_server_serves_that_tool_alone() {
        let serve_arg = crate::agent::ask_engine::AskEngineServe {
            dir: std::env::temp_dir(),
            cwd: std::env::temp_dir(),
            wall_s: None,
            poll: false,
        };
        let args = parse_args(&["--ask-engine".into(), serve_arg.to_arg()]).unwrap();
        assert_eq!(args.ask_engine.as_ref(), Some(&serve_arg));
        assert!(!args.remember);
        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        tokio::spawn(async move { serve(PathBuf::new(), args, sr, sw).await.unwrap() });
        let (r, mut w) = tokio::io::split(client_side);
        let mut lines = BufReader::new(r).lines();
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":99}}"#,
        )
        .await;
        send(&mut w, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
        let listed = recv(&mut lines).await;
        let names: Vec<&str> = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert_eq!(names, [crate::agent::ask_engine::TOOL_NAME]);
        // Its instructions name that tool and none it does not serve.
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{}}"#,
        )
        .await;
        let init = recv(&mut lines).await;
        let said = init["result"]["instructions"].as_str().unwrap();
        assert_eq!(said, ASK_ENGINE_INSTRUCTIONS);
        for absent in [
            "fetch_page",
            "WebFetch",
            "playwright",
            "browser",
            "context_status",
        ] {
            assert!(!said.contains(absent), "{absent} named: {said}");
        }
        send(&mut w, r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"ask_engine","arguments":{"engine":"nope","task":"x"}}}"#).await;
        let refused = recv(&mut lines).await;
        assert_eq!(refused["result"]["isError"], true);
    }

    /// Item 1251: a poll-mode server (a Gemini chat's) serves `ask_engine`
    /// and `ask_engine_result`, says so in `initialize`, and refuses a
    /// ticket it never gave.
    #[tokio::test]
    async fn a_poll_mode_server_serves_the_poll_tool_too() {
        let serve_arg = crate::agent::ask_engine::AskEngineServe {
            dir: std::env::temp_dir(),
            cwd: std::env::temp_dir(),
            wall_s: None,
            poll: true,
        };
        let args = parse_args(&["--ask-engine".into(), serve_arg.to_arg()]).unwrap();
        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        tokio::spawn(async move { serve(PathBuf::new(), args, sr, sw).await.unwrap() });
        let (r, mut w) = tokio::io::split(client_side);
        let mut lines = BufReader::new(r).lines();
        send(&mut w, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
        let listed = recv(&mut lines).await;
        let names: Vec<&str> = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert_eq!(
            names,
            [
                crate::agent::ask_engine::TOOL_NAME,
                crate::agent::ask_engine::RESULT_TOOL
            ]
        );
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{}}"#,
        )
        .await;
        let init = recv(&mut lines).await;
        assert_eq!(
            init["result"]["instructions"].as_str().unwrap(),
            ASK_ENGINE_POLL_INSTRUCTIONS
        );
        send(&mut w, r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"ask_engine_result","arguments":{"ticket":"h9"}}}"#).await;
        let refused = recv(&mut lines).await;
        assert_eq!(refused["result"]["isError"], true);
    }

    /// Item 1275: a ChatGPT or Gemini chat's server given the app's socket
    /// serves the terminal readers after its own tools, and its sentence
    /// after theirs; `--incognito` keeps them out.
    /// Item 1323: `--chat-readers` gives a ChatGPT or Gemini chat's server a
    /// Claude chat's readers after its own tools, with their sentence;
    /// `--incognito` (a chat that writes nothing) gets none of them.
    #[tokio::test]
    async fn an_ask_engine_server_with_chat_readers_serves_them_after_its_own() {
        let config = std::env::temp_dir().join(format!("nl-1323-{}", std::process::id()));
        std::fs::create_dir_all(&config).unwrap();
        let serve_arg = crate::agent::ask_engine::AskEngineServe {
            dir: std::env::temp_dir(),
            cwd: std::env::temp_dir(),
            wall_s: None,
            poll: false,
        };
        let mut flags = vec![
            "--ask-engine".to_string(),
            serve_arg.to_arg(),
            CHAT_READERS_ARG.into(),
        ];
        for incognito in [false, true] {
            if incognito {
                flags.push("--incognito".into());
            }
            let (client_side, server_side) = tokio::io::duplex(1 << 16);
            let (sr, sw) = tokio::io::split(server_side);
            let args = parse_args(&flags).unwrap();
            let cfg = config.clone();
            tokio::spawn(async move { serve(cfg, args, sr, sw).await.unwrap() });
            let (r, mut w) = tokio::io::split(client_side);
            let mut lines = BufReader::new(r).lines();
            send(&mut w, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
            let list = recv(&mut lines).await;
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{}}"#,
            )
            .await;
            let init = recv(&mut lines).await;
            let names: Vec<String> = list["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect();
            let said = init["result"]["instructions"].as_str().unwrap();
            assert_eq!(names[0], crate::agent::ask_engine::TOOL_NAME);
            if incognito {
                assert_eq!(names.len(), 1, "{names:?}");
                assert_eq!(said, ASK_ENGINE_INSTRUCTIONS);
            } else {
                assert_eq!(names[1..], *CHAT_READER_TOOLS, "{names:?}");
                assert_eq!(
                    said,
                    format!("{ASK_ENGINE_INSTRUCTIONS}{CHAT_READERS_INSTRUCTION}")
                );
            }
        }
        let _ = std::fs::remove_dir_all(&config);
    }

    #[tokio::test]
    async fn an_ask_engine_server_with_the_socket_serves_the_terminal_readers_last() {
        async fn listed(args: ServeArgs) -> (Vec<String>, String) {
            let (client_side, server_side) = tokio::io::duplex(1 << 16);
            let (sr, sw) = tokio::io::split(server_side);
            tokio::spawn(async move { serve(PathBuf::new(), args, sr, sw).await.unwrap() });
            let (r, mut w) = tokio::io::split(client_side);
            let mut lines = BufReader::new(r).lines();
            send(&mut w, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
            let list = recv(&mut lines).await;
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{}}"#,
            )
            .await;
            let init = recv(&mut lines).await;
            (
                list["result"]["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| t["name"].as_str().unwrap().to_string())
                    .collect(),
                init["result"]["instructions"].as_str().unwrap().to_string(),
            )
        }
        for poll in [false, true] {
            let serve_arg = crate::agent::ask_engine::AskEngineServe {
                dir: std::env::temp_dir(),
                cwd: std::env::temp_dir(),
                wall_s: None,
                poll,
            };
            let mut flags = vec![
                "--ask-engine".to_string(),
                serve_arg.to_arg(),
                "--preview".into(),
                "/nonexistent/s.sock".into(),
            ];
            let (names, said) = listed(parse_args(&flags).unwrap()).await;
            let mut want = vec![crate::agent::ask_engine::TOOL_NAME];
            let mut base = ASK_ENGINE_INSTRUCTIONS;
            if poll {
                want.push(crate::agent::ask_engine::RESULT_TOOL);
                base = ASK_ENGINE_POLL_INSTRUCTIONS;
            }
            want.extend([
                crate::terminal_read::LIST_TOOL,
                crate::terminal_read::READ_TOOL,
            ]);
            assert_eq!(names, want);
            assert_eq!(said, format!("{base}{}", crate::terminal_read::INSTRUCTION));

            flags.push("--incognito".into());
            let (names, said) = listed(parse_args(&flags).unwrap()).await;
            assert!(!names.iter().any(|n| n.contains("terminal")));
            assert_eq!(said, base);
        }
    }

    #[test]
    fn the_flag_parses_both_spellings_and_nothing_else() {
        let args = |s: &[&str]| s.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(parse_args(&[]).unwrap(), ServeArgs::for_project(None));
        assert_eq!(
            parse_args(&args(&["--project", "abc"]))
                .unwrap()
                .project
                .as_deref(),
            Some("abc")
        );
        assert_eq!(
            parse_args(&args(&["--project=abc"]))
                .unwrap()
                .project
                .as_deref(),
            Some("abc")
        );
        assert!(parse_args(&args(&["--project"])).is_err());
        assert_eq!(
            parse_args(&args(&["--root", "/w/p"])).unwrap().root,
            Some(PathBuf::from("/w/p"))
        );
        assert_eq!(
            parse_args(&args(&["--root=/w/p"])).unwrap().root,
            Some(PathBuf::from("/w/p"))
        );
        assert!(parse_args(&args(&["--root"])).is_err());
        assert!(parse_args(&args(&["--verbose"])).is_err());
        let parsed = parse_args(&args(&["--project", "abc", "--no-remember"])).unwrap();
        assert_eq!(parsed.project.as_deref(), Some("abc"));
        assert!(!parsed.remember);
        assert!(
            parse_args(&args(&["--no-remember"]))
                .unwrap()
                .project
                .is_none()
        );
    }

    /// `--no-remember` is a server with three tools and instructions that
    /// never name the fourth; the default server keeps all four and the
    /// sentence. The readers stay either way — an incognito chat may read
    /// other chats; it is other chats that may not read it.
    #[test]
    fn no_remember_drops_the_tool_and_the_sentence_about_it() {
        let (config, id) = fixture("no-remember");
        let names = |remember: bool| {
            tools_in(&config, Some(&id), remember)
                .unwrap()
                .iter()
                .map(|t| t.def().name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(true),
            [
                "search_chats",
                "read_chat",
                "remember",
                "fetch_page",
                "context_status",
                "memory_where",
                "notion_search",
                "notion_read_page",
                "notion_list_children",
                "send_feedback",
                "generate_image",
                "batch_llm"
            ]
        );
        assert_eq!(
            names(false),
            [
                "search_chats",
                "read_chat",
                "fetch_page",
                "context_status",
                "memory_where",
                "notion_search",
                "notion_read_page",
                "notion_list_children",
                "generate_image"
            ]
        );
        let with = instructions_for(&tools_in(&config, Some(&id), true).unwrap());
        let without = instructions_for(&tools_in(&config, Some(&id), false).unwrap());
        assert!(with.contains("use remember"), "{with}");
        assert!(!without.contains("remember"), "{without}");
        assert!(without.contains("search_chats"));
        // Item 1203: every chat is told where its browser is.
        assert!(with.contains(BROWSER_INSTRUCTION) && without.contains(BROWSER_INSTRUCTION));
    }

    /// Item 1203 (his bug, 2026-12-06): a chat told him its sign-in page
    /// was "a separate window … in the Dock or with Cmd+Tab". The sentence
    /// names the tab inside Nightloom, the chip, and the hand-over.
    #[test]
    fn the_browser_sentence_names_the_tab_and_the_hand_over() {
        let s = BROWSER_INSTRUCTION;
        for must in [
            "headless",
            "tab inside Nightloom",
            "Claude's browser chip",
            "never a separate window",
            "ask_user_to_drive",
        ] {
            assert!(s.contains(must), "{must}: {s}");
        }
        // Short: it is in every chat's cached prefix (~4 characters a token).
        assert!(s.len() < 400, "{} chars", s.len());
    }

    /// Backlog 405: `--incognito` parses (and implies `--no-remember`), and
    /// the server it starts serves none of the tools that read his chats,
    /// memory or Notion, and does not name them in `initialize`.
    #[tokio::test]
    async fn an_incognito_server_serves_nothing_of_his() {
        let parsed = parse_args(&["--incognito".to_string()]).unwrap();
        assert!(parsed.incognito && !parsed.remember);
        let (config, _id) = fixture("incognito-server");
        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        let root = config.join("chat-folder");
        std::fs::create_dir_all(&root).unwrap();
        let args = ServeArgs {
            root: Some(root),
            ..parsed
        };
        let cfg = config.clone();
        tokio::spawn(async move { serve(cfg, args, sr, sw).await.unwrap() });
        let (r, mut w) = tokio::io::split(client_side);
        let mut lines = BufReader::new(r).lines();
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .await;
        let init = lines.next_line().await.unwrap().unwrap();
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        )
        .await;
        let list = lines.next_line().await.unwrap().unwrap();
        for gone in crate::incognito::SERVER_DROPS
            .iter()
            .chain(&["remember", "mark_file"])
        {
            assert!(!list.contains(&format!("\"{gone}\"")), "{gone} in {list}");
            assert!(!init.contains(gone), "{gone} named in {init}");
        }
        assert!(list.contains("\"fetch_page\""), "{list}");
    }

    /// Item 1059, phase 3: `--chats-on-ask` keeps the two past-chat
    /// readers on an incognito server (the hook cards each call) and
    /// nothing else it drops; without `--incognito` the flag changes
    /// nothing.
    #[tokio::test]
    async fn an_incognito_server_with_a_card_keeps_the_chat_readers() {
        let parsed = parse_args(&[
            "--incognito".to_string(),
            crate::incognito::CHATS_ON_ASK_ARG.to_string(),
        ])
        .unwrap();
        assert!(parsed.incognito && parsed.chats_on_ask && !parsed.remember);
        let (config, _id) = fixture("incognito-chats-on-ask");
        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        let root = config.join("chat-folder");
        std::fs::create_dir_all(&root).unwrap();
        let args = ServeArgs {
            root: Some(root),
            ..parsed
        };
        let cfg = config.clone();
        tokio::spawn(async move { serve(cfg, args, sr, sw).await.unwrap() });
        let (r, mut w) = tokio::io::split(client_side);
        let mut lines = BufReader::new(r).lines();
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .await;
        let _init = lines.next_line().await.unwrap().unwrap();
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        )
        .await;
        let list = lines.next_line().await.unwrap().unwrap();
        for kept in crate::incognito::ASKED_SERVER_TOOLS {
            assert!(
                list.contains(&format!("\"{kept}\"")),
                "{kept} not in {list}"
            );
        }
        for gone in crate::incognito::SERVER_DROPS
            .iter()
            .filter(|t| !crate::incognito::ASKED_SERVER_TOOLS.contains(t))
            .chain(&["remember", "mark_file"])
        {
            assert!(!list.contains(&format!("\"{gone}\"")), "{gone} in {list}");
        }
    }

    /// Item 430: `--preview <socket> --preview-chat <id>` parse, and with
    /// `--root` the server lists `preview` and says when to use it; without
    /// the chat it serves no `preview`.
    #[tokio::test]
    async fn the_preview_tool_is_served_with_the_socket_the_chat_and_the_folder() {
        let parsed = parse_args(&[
            "--preview".to_string(),
            "/tmp/p.sock".to_string(),
            "--preview-chat".to_string(),
            "chat-9".to_string(),
        ])
        .unwrap();
        assert_eq!(parsed.preview.as_deref(), Some(Path::new("/tmp/p.sock")));
        assert_eq!(parsed.preview_chat.as_deref(), Some("chat-9"));
        let (config, id) = fixture("preview-server");
        let root = config.join("chat-folder");
        std::fs::create_dir_all(&root).unwrap();
        for (chat, served) in [(Some("chat-9".to_string()), true), (None, false)] {
            let (client_side, server_side) = tokio::io::duplex(1 << 16);
            let (sr, sw) = tokio::io::split(server_side);
            let args = ServeArgs {
                root: Some(root.clone()),
                preview_chat: chat,
                ..ServeArgs {
                    project: Some(id.clone()),
                    ..parsed.clone()
                }
            };
            let cfg = config.clone();
            tokio::spawn(async move { serve(cfg, args, sr, sw).await.unwrap() });
            let (r, mut w) = tokio::io::split(client_side);
            let mut lines = BufReader::new(r).lines();
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            )
            .await;
            let init = lines.next_line().await.unwrap().unwrap();
            send(
                &mut w,
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
            )
            .await;
            let list = lines.next_line().await.unwrap().unwrap();
            assert_eq!(list.contains("\"preview\""), served, "{list}");
            assert_eq!(init.contains("use preview"), served, "{init}");
        }
    }

    fn dream_target(config: &Path) -> DreamServe {
        DreamServe {
            store: config.to_path_buf(),
            target: ProposalTarget::User,
            instructions: config.join(crate::prompt::INSTRUCTION_FILE),
        }
    }

    /// The flag parses both spellings into the same target, refuses a
    /// value that is not one, and still needs a value.
    #[test]
    fn the_dream_flag_parses_both_spellings_into_the_same_target() {
        let target = dream_target(Path::new("/cfg"));
        let arg = target.to_arg();
        let args = |s: &[&str]| s.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let spaced = parse_args(&args(&["--dream", &arg])).unwrap();
        let joined = parse_args(&args(&[&format!("--dream={arg}")])).unwrap();
        assert_eq!(spaced, joined);
        assert_eq!(spaced.dream.as_ref(), Some(&target));
        assert_eq!(spaced, ServeArgs::for_dream(target));
        assert!(parse_args(&args(&["--dream"])).is_err());
        assert!(parse_args(&args(&["--dream", "not json"])).is_err());
        assert_eq!(
            mcp_name("propose_instructions"),
            "mcp__nightloom__propose_instructions"
        );
    }

    /// A dream's server lists exactly one tool — not the chats, not the
    /// inbox, not the fetch — says so in its instructions, and the
    /// proposal it writes through `tools/call` is the file the provider
    /// path's tool writes: same store, same target, same fields, same
    /// guard against the file's current text.
    #[tokio::test]
    async fn a_dream_server_serves_propose_instructions_alone_and_writes_the_same_file() {
        let config = crate::tools::test_dir("mcp-server-dream");
        fs::write(
            config.join(crate::prompt::INSTRUCTION_FILE),
            "# Me\n\nBe terse.\n",
        )
        .unwrap();
        let dream = dream_target(&config);

        let names: Vec<String> = dream_tools(&dream).iter().map(|t| t.def().name).collect();
        assert_eq!(names, ["propose_instructions"]);
        let said = instructions_for(&dream_tools(&dream));
        assert!(said.contains("propose_instructions"), "{said}");
        for absent in [
            "search_chats",
            "read_chat",
            "remember",
            "fetch_page",
            "context_status",
        ] {
            assert!(!said.contains(absent), "{absent} in {said}");
        }

        let (client_side, server_side) = tokio::io::duplex(1 << 16);
        let (sr, sw) = tokio::io::split(server_side);
        let args = ServeArgs::for_dream(dream.clone());
        // A config dir that does not exist: a dream's server must not need one.
        let no_config = config.join("no-such-config");
        tokio::spawn(async move {
            serve(no_config, args, sr, sw).await.unwrap();
        });
        let (r, mut w) = tokio::io::split(client_side);
        let mut lines = BufReader::new(r).lines();

        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
        )
        .await;
        let init = recv(&mut lines).await;
        assert_eq!(init["result"]["instructions"], DREAM_INSTRUCTIONS);

        send(&mut w, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).await;
        let list = recv(&mut lines).await;
        let listed = list["result"]["tools"].as_array().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["name"], "propose_instructions");
        assert!(listed[0]["inputSchema"]["properties"]["text"].is_object());

        // The other four are unknown here, not merely hidden.
        send(
            &mut w,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"remember","arguments":{"text":"x","kind":"inferred"}}}"#,
        )
        .await;
        let refused = recv(&mut lines).await;
        assert_eq!(refused["error"]["code"], -32602);
        assert!(observe::backlog_in(&config).pending.is_empty());

        // Through the wire.
        send(
            &mut w,
            r##"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"propose_instructions","arguments":{"text":"# Me\n\nBe expansive.\n","why":"Observation 1."}}}"##,
        )
        .await;
        let proposed = recv(&mut lines).await;
        assert_eq!(proposed["result"]["isError"], false, "{proposed}");
        let over_wire = crate::proposal::list_in(&config);
        assert_eq!(over_wire.len(), 1);

        // The same call on the provider path's tool, in process. Proposal
        // files are named by a millisecond stamp, and on CI's Linux runner
        // the two calls landed in the same millisecond, so the second
        // overwrote the first and the count below read 1 (every push since
        // 09-14). A turn never proposes twice in a millisecond; the test can.
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        let (direct, _slot) = ProposeInstructions::new(dream.store.clone(), dream.target.clone());
        let direct = direct.against(Some("# Me\n\nBe terse.\n"));
        direct
            .call(
                json!({ "text": "# Me\n\nBe expansive.\n", "why": "Observation 1." }),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        let both = crate::proposal::list_in(&config);
        assert_eq!(both.len(), 2);
        let (a, b) = (&both[0].proposal, &both[1].proposal);
        // Everything but the stamp.
        assert_eq!(
            (a.v, &a.target, &a.why, &a.text, a.from_dream),
            (b.v, &b.target, &b.why, &b.text, b.from_dream)
        );
        assert!(a.held.is_none() && b.held.is_none());
        // The file the proposal is for was read for the guard, not written.
        assert_eq!(
            fs::read(config.join(crate::prompt::INSTRUCTION_FILE)).unwrap(),
            b"# Me\n\nBe terse.\n"
        );

        // And the guard holds over the wire too: a biographical section the
        // file does not have is held, not offered.
        send(
            &mut w,
            r##"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"propose_instructions","arguments":{"text":"# Me\n\n**Personal context**\n\nLifts.\n","why":"no"}}}"##,
        )
        .await;
        let held = recv(&mut lines).await;
        assert_eq!(held["result"]["isError"], false);
        assert!(
            held["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("Not proposed"),
        );
        assert_eq!(crate::proposal::list_in(&config).len(), 2);
    }

    /// Backlog 319: asked to edit a Notion page, the server has nothing
    /// to do it with — every write a Notion MCP offers is an unknown tool
    /// here, and the listing holds only the three readers.
    #[tokio::test]
    async fn an_edit_to_a_notion_page_is_an_unknown_tool() {
        let (config, id) = fixture("notion-write");
        let (r, mut w) = start(config, Some(id));
        let mut lines = BufReader::new(r).lines();
        send(&mut w, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
        let list = recv(&mut lines).await;
        let notion: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .filter(|n| n.contains("notion"))
            .collect();
        assert_eq!(
            notion,
            ["notion_search", "notion_read_page", "notion_list_children"]
        );
        for (n, name) in [
            "notion_update_page",
            "notion_create_page",
            "notion_append_block_children",
            "notion_update_block",
            "notion_delete_block",
            "API-patch-page",
        ]
        .iter()
        .enumerate()
        {
            send(
                &mut w,
                &json!({"jsonrpc": "2.0", "id": 10 + n, "method": "tools/call",
                    "params": {"name": name, "arguments": {"page_id": "x", "properties": {}}}})
                .to_string(),
            )
            .await;
            let refused = recv(&mut lines).await;
            assert_eq!(refused["error"]["code"], -32602, "{name}: {refused}");
        }
    }

    /// Backlog 317: the table the approval card reads a deferred call's
    /// effect from says what each served tool's own `effect()` says, and
    /// names every tool any server here serves — so `search_chats` is
    /// read-only on the card, and a tool added without a row fails here
    /// rather than showing as `mutating`. Anything not ours is `Mutating`.
    #[test]
    fn the_effect_table_matches_every_served_tool() {
        let (config, id) = fixture("effect-table");
        let mut served = tools_in(&config, Some(&id), true).unwrap();
        served.extend(dream_tools(&dream_target(&config)));
        served.push(Box::new(crate::agent::ask::PromptTool));
        served.push(Box::new(crate::tools::SendFile::new(&config, &config)));
        served.push(Box::new(crate::tools::MakeSheet::new(&config, &config)));
        served.push(Box::new(crate::tools::MarkFile::new(
            &config, &config, None,
        )));
        served.push(Box::new(crate::preview::PreviewTool::new(
            config.clone(),
            "c".into(),
            config.clone(),
        )));
        served.push(Box::new(crate::note_edit::RenameNote::new(
            &crate::note_edit::RenameServe {
                dir: config.clone(),
                name: "n.md".into(),
            },
        )));
        served.extend(crate::tools::notes::note_tools(config.clone()));
        let ask =
            crate::agent::ask_engine::AskEngine::new(crate::agent::ask_engine::AskEngineServe {
                dir: config.clone(),
                cwd: config.clone(),
                wall_s: None,
                poll: true,
            });
        served.push(Box::new(ask.result_tool()));
        served.push(Box::new(ask));
        served.push(Box::new(crate::agent::budget::SetBudget::new(
            config.clone(),
        )));
        served.push(Box::new(crate::tools::AddFolder::new(config.clone(), None)));
        served.push(Box::new(crate::secret::RequestSecret::new(config.clone())));
        served.push(Box::new(crate::evidence::EvidenceTable::new(
            crate::evidence::Places::in_root(config.clone(), None),
        )));
        crate::chain::ensure(&config, "c").unwrap();
        served.extend(crate::chain::tools(&config, Some("c")));
        served.extend(crate::home::route::tools(&config, None));
        served.extend(crate::home::tasks::tools(&config));
        served.push(Box::new(crate::home::reminders::UpdateReminders::new(
            config.clone(),
            None,
        )));
        served.push(Box::new(crate::home::drive::AskUserToDrive::new(
            config.clone(),
        )));
        served.extend(crate::terminal_read::tools(config.join("s.sock")));
        for tool in &served {
            let name = tool.def().name;
            assert_eq!(
                effect_of(&mcp_name(&name)),
                tool.effect(),
                "{name}: the table disagrees with the tool"
            );
            assert!(
                OWN_EFFECTS.iter().any(|(n, _)| *n == name),
                "{name} has no row"
            );
        }
        for (name, _) in OWN_EFFECTS {
            assert!(
                served.iter().any(|t| t.def().name == *name),
                "{name} is in the table but served nowhere"
            );
        }
        assert_eq!(effect_of("mcp__nightloom__search_chats"), Effect::ReadOnly);
        assert_eq!(effect_of("search_chats"), Effect::Mutating);
        assert_eq!(effect_of("mcp__other__search_chats"), Effect::Mutating);
        assert_eq!(effect_of("mcp__nightloomx__search_chats"), Effect::Mutating);
        assert_eq!(effect_of("Bash"), Effect::Mutating);
    }

    /// Not a test: the dream's server, for [`crate::dream`]'s end-to-end
    /// test. That test stands in a shell script for `claude`, and the
    /// script needs a real server process to call `propose_instructions`
    /// on — this crate builds no binary, so the test binary is it. Run
    /// under `cargo test` with nothing set, this passes and does nothing;
    /// run as `<test exe> --exact mcp_server::tests::dream_server_entry
    /// --nocapture` with `NIGHTLOOM_TEST_DREAM` holding the `--dream` JSON,
    /// it serves that dream on stdin/stdout until EOF, the way
    /// `run_blocking` would. The harness's own lines on stdout are the
    /// fake's problem, and the fake reads none of them.
    #[test]
    fn dream_server_entry() {
        let Ok(json) = std::env::var("NIGHTLOOM_TEST_DREAM") else {
            return;
        };
        run_blocking(&["--dream".to_string(), json]).unwrap();
    }

    /// `context_status` (nightshift backlog 073): nothing before a turn has
    /// completed — a tool error the model can read, not a server error —
    /// then exactly what the desktop wrote, with the percentage rounded
    /// against the window and absent when the window is unknown.
    #[tokio::test]
    async fn context_status_reads_what_the_desktop_wrote() {
        let (config, id) = fixture("context-status");
        let tools = tools_in(&config, Some(&id), true).unwrap();
        let tool = tools
            .iter()
            .find(|t| t.def().name == "context_status")
            .expect("the tool is served");
        assert_eq!(tool.effect(), Effect::ReadOnly);
        let cancel = CancellationToken::new();

        let err = tool.call(json!({}), &cancel).await.unwrap_err();
        assert!(err.contains("no turn has completed"), "{err}");

        let status = ContextStatus::new(
            "s-1",
            Some("claude-opus-5".into()),
            61_000,
            Some(200_000),
            4,
        );
        assert_eq!(status.pct, Some(31));
        write_context_status(&config, &status).unwrap();
        let text = tool.call(json!({}), &cancel).await.unwrap();
        let back: ContextStatus = serde_json::from_str(&text).unwrap();
        assert_eq!(back, status);
        assert_eq!(read_context_status(&config), Some(status));

        let unknown = ContextStatus::new("s-1", None, 5_000, None, 1);
        assert_eq!(unknown.pct, None);
        write_context_status(&config, &unknown).unwrap();
        let back: ContextStatus =
            serde_json::from_str(&tool.call(json!({}), &cancel).await.unwrap()).unwrap();
        assert_eq!(back.window, None);
        assert_eq!(back.used, 5_000);
        assert_eq!(back.turns, 1);
    }

    /// Before a turn the file describes the chat about to run (backlog 134,
    /// review C's FC-d): a new chat's first turn found the previous chat's
    /// figure and could not tell. A chat with a completed turn gets its own
    /// newest reading from its log; one with none has the file removed.
    #[test]
    fn the_status_is_refreshed_from_the_chats_own_log_before_a_turn() {
        let (config, _) = fixture("context-refresh");
        // Chat A ran three turns: the end-of-turn write.
        write_context_status(
            &config,
            &ContextStatus::new("chat-a", Some("m".into()), 140_000, Some(200_000), 3),
        )
        .unwrap();
        // Chat B, brand new: nothing completed, so no reading at all.
        refresh_context_status(&config, "chat-b", None, None, &[]).unwrap();
        assert_eq!(read_context_status(&config), None);
        // Chat C, with one exchange in its log: its own figure, not A's.
        let mut c = Session::new();
        c.record_user("first");
        c.record_assistant(
            "m",
            vec![],
            None,
            nightloom_core::Usage {
                input_tokens: 9_000,
                output_tokens: 1_000,
                ..Default::default()
            },
        );
        c.record_user("second");
        refresh_context_status(
            &config,
            "chat-c",
            Some("m".into()),
            Some(200_000),
            c.events(),
        )
        .unwrap();
        let back = read_context_status(&config).unwrap();
        assert_eq!(back.session_id, "chat-c");
        assert_eq!(back.used, 10_000);
        assert_eq!(back.turns, 2);
        assert_eq!(back.pct, Some(5));
        // Removing when there is no file is not an error.
        refresh_context_status(&config, "chat-d", None, None, &[]).unwrap();
        refresh_context_status(&config, "chat-d", None, None, &[]).unwrap();
    }
}
