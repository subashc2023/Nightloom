//! Incognito is the chat that knows nothing about him (nightshift backlog
//! 405, blocker 1513, 2026-10-24; rebuilt by item 1059, 2026-12-01).
//!
//! Item 059 made an incognito chat one that *writes* nothing: no file
//! edits, no `remember`, no dream intake, invisible to the other chats.
//! Item 405 made it stop *reading* the project, the vault and his
//! `~/.claude` files. Item 1059's audit (nightshift
//! `notes/runner-design/1059-report-2026-11-30.md`) found it still knew his
//! name — his `~/.nightloom/AGENTS.md` and the practices layer were still
//! in the prompt, and Claude Code attached his account email — and could
//! read any file of his outside the few denied folders. His design
//! (2026-11-30): by default it knows nothing but general model rules, and
//! every access to his things is an ask he approves item by item.
//!
//! | kept | dropped ([`LAYERS_OFF`]) |
//! |---|---|
//! | identity, environment (of the chat's own empty folder) | the project: its name and notes index, its `AGENTS.md` walk |
//! | Nightloom's engine note (general tool rules) | the vault index, the research thread |
//! | the web | his `~/.nightloom/AGENTS.md`, the model's file, `CHAT.md`, the practices layer, his subagent rules (1059; blocker 1514's default reversed by his words) |
//! | | Claude Code's user `CLAUDE.md`, auto memory, skills, other MCP servers, his account email ([`SESSION_ORIGIN`]) |
//!
//! Beyond the prompt: the engine runs in an empty folder of the chat's own
//! under the system's temporary folder ([`workspace`]), so no project name
//! is in its cwd, its environment segment or an `--add-dir`. On Claude Code
//! every `Read`, `Glob` and `Grep` goes through the Ask hook
//! ([`READS_MATCHER`], `--every-call`): the card names the exact path or
//! pattern, *Allow* runs that one call, no standing allow — his or the
//! chat's — answers it, and *Deny* tells the model. A chat that cannot show
//! a card (ephemeral: no resume to carry the answer) refuses every read
//! instead (`Read(//**)`). The permission mode is `default`, never `auto`:
//! `auto` sends the classifier his home folder, his username and every
//! deny rule (measured, 1059 report). ~~The API engine keeps its file tools
//! confined to the empty folder with [`denied_roots`] refused (no card
//! there yet).~~ Since item 1059's phase 3 (2026-12-01) the API engine asks
//! the same way: its readers ([`API_READS`]) reach any absolute path
//! ([`open_root`]) and every call waits on its own card ([`EveryReadAsks`]);
//! an ephemeral chat, which keeps no answer, stays confined to its folder
//! with [`denied_roots`] refused. Nightloom's MCP server is started
//! `--incognito`, without the chat search, memory and Notion tools
//! ([`SERVER_DROPS`]) — except that a chat with a card
//! ([`CHATS_ON_ASK_ARG`]) keeps `search_chats` and `read_chat`, each call
//! on its own card naming the exact query or chat, on both engines.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use nightloom_core::{Segment, SegmentKind};

use crate::approval::{Approver, Decision, PendingCall};
use crate::project::Project;
use crate::tools::Root;

/// The prompt layers an incognito chat never assembles. Laid over the
/// chat's own exclusions with [`crate::PromptConfig::without`], so each is
/// "never read from disk", not "hidden from the view".
pub const LAYERS_OFF: [SegmentKind; 9] = [
    SegmentKind::ProjectInstructions,
    SegmentKind::ProjectNotes,
    SegmentKind::Knowledge,
    SegmentKind::Thread,
    // Item 1059: his own standing text names him (the audit's capture:
    // "Swaraag" four times in his AGENTS.md, "How Swaraag works" in the
    // practices layer), so none of it reaches a chat that knows nothing.
    SegmentKind::UserMemory,
    SegmentKind::ModelInstructions,
    SegmentKind::ChatInstructions,
    SegmentKind::Practices,
    // His own words on subagents from the rail (Claude Code's engine
    // layers, which read the chat's `off` list).
    SegmentKind::SubagentRules,
];

/// The Ask hook's extra matcher on an incognito chat (item 1059): every
/// read of a file or folder pauses for his card, laid in front of the
/// position's own matcher — and, since phase 3, every search or read of
/// his past chats (served only with [`CHATS_ON_ASK_ARG`]).
pub const READS_MATCHER: &str =
    "Read|Glob|Grep|mcp__nightloom__search_chats|mcp__nightloom__read_chat";

/// The tools [`READS_MATCHER`] covers, for the hook's `--every-call` rule:
/// only this call's own answer runs one, never a standing allow.
pub const READS: [&str; 5] = [
    "Read",
    "Glob",
    "Grep",
    "mcp__nightloom__search_chats",
    "mcp__nightloom__read_chat",
];

/// The server flag that keeps [`ASKED_SERVER_TOOLS`] on an `--incognito`
/// server (item 1059, phase 3): given only to a chat that can show a card
/// (incognito, not ephemeral), whose hook then pauses each call.
pub const CHATS_ON_ASK_ARG: &str = "--chats-on-ask";

/// The past-chat readers an incognito chat with a card keeps, each call
/// behind its own card ([`READS`] on Claude Code, [`API_READS`] on the API
/// engine).
pub const ASKED_SERVER_TOOLS: [&str; 2] = ["search_chats", "read_chat"];

/// The API engine's readers an incognito chat asks for one call at a time
/// (item 1059, phase 3): the file readers and the past-chat readers. Every
/// one is `ReadOnly`, so no other chat ever shows a card for them.
pub const API_READS: [&str; 6] = [
    "read_file",
    "list_dir",
    "glob",
    "grep",
    "search_chats",
    "read_chat",
];

/// The API engine's file root for an incognito chat with a card: its own
/// empty folder, plus any absolute path he approves call by call — no
/// vault, no extra folders, no denied list (the card is the gate, as on
/// Claude Code). Only ever given to tools behind [`EveryReadAsks`].
pub fn open_root(workspace: &Path) -> Root {
    Root::new(workspace.to_path_buf()).with_open_reads()
}

/// The API engine's policy for an incognito chat (item 1059, phase 3): a
/// call to one of [`API_READS`] goes to `card` — the window's prompt, past
/// [`crate::approval::AutoApprove`], which waves `ReadOnly` through — every
/// time, and an *always* answer counts for this call alone. Anything else
/// goes to `rest` (the chat's ordinary policy), or is allowed when there is
/// none.
pub struct EveryReadAsks {
    pub card: Arc<dyn Approver>,
    pub rest: Option<Arc<dyn Approver>>,
}

#[async_trait::async_trait]
impl Approver for EveryReadAsks {
    async fn approve(&self, call: &PendingCall<'_>) -> Decision {
        if API_READS.contains(&call.name) {
            return match self.card.approve(call).await {
                Decision::AllowAlways => Decision::Allow,
                d => d,
            };
        }
        match &self.rest {
            Some(rest) => rest.approve(call).await,
            None => Decision::Allow,
        }
    }
}

/// What an incognito chat on the API engine is told (item 1059, phase 3):
/// the same promise as [`crate::prompt::INCOGNITO_NOTE`], in this engine's
/// tool names.
pub const API_NOTE: &str = "This chat is incognito: the user started it so that it knows \
     nothing about them; answer as someone who knows nothing about the user. Every read_file, \
     list_dir, glob and grep, and every search_chats and read_chat, pauses until the user \
     approves that one call: ask for exactly the file, folder, pattern, search or chat you need, \
     one at a time (an absolute path reaches outside this chat's own empty folder), and if they \
     decline, say so and go on without it.";

/// [`API_NOTE`] as the segment the API engine appends to its prompt.
pub fn api_note_segment() -> Segment {
    Segment::new(SegmentKind::EngineNote, "incognito-note", API_NOTE)
}

/// The environment that keeps Claude Code from attaching his account
/// email (item 1059). Read from the CLI 2.1.332 bundle: the `userEmail`
/// context is left out when `CLAUDE_CODE_SESSION_ORIGIN` is
/// `claude_ai_chat`; measured with a capture endpoint, the request then
/// carries no address, and the only other change to the system prompt is
/// one line about a chart plugin Nightloom turns off anyway.
pub const SESSION_ORIGIN: (&str, &str) = ("CLAUDE_CODE_SESSION_ORIGIN", "claude_ai_chat");

/// The tools of Nightloom's own MCP server an incognito chat's server does
/// not serve (`--incognito`): the other chats, where in memory a belief
/// lives, and his Notion — each of them his data.
pub const SERVER_DROPS: [&str; 6] = [
    "search_chats",
    "read_chat",
    "memory_where",
    "notion_search",
    "notion_read_page",
    "notion_list_children",
];

/// The folder under the system's temporary folder every incognito chat's
/// own folder sits in.
pub const DIR: &str = "nightloom-incognito";

/// The chat's own empty folder: `<tmp>/nightloom-incognito/<chat>`, or
/// `…/new` for a chat whose first message has not created it yet. Created
/// if missing; never inside the project or `~/.nightloom`. Claude Code
/// resumes a session from any folder (measured for backlog 144), so the
/// move from `new` to the chat's id on the next connect costs nothing.
pub fn workspace(chat: Option<&str>) -> PathBuf {
    workspace_in(&std::env::temp_dir(), chat)
}

/// [`workspace`] under `base`, for tests.
pub fn workspace_in(base: &Path, chat: Option<&str>) -> PathBuf {
    let leaf: String = chat
        .unwrap_or("new")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let leaf = if leaf.is_empty() || leaf.chars().all(|c| c == '_') {
        "new".to_string()
    } else {
        leaf
    };
    let dir = base.join(DIR).join(leaf);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Every folder an incognito chat may not read: Nightloom's config dir
/// (`config`, and `~/.nightloom` whatever `NIGHTLOOM_HOME` says), the
/// vault wherever it was pointed, Claude Code's `~/.claude`, and every
/// project Nightloom knows — its folder, its store and its extra folders.
/// Deduplicated, in a stable order.
pub fn denied_roots(config: Option<&Path>, projects: &[Project]) -> Vec<PathBuf> {
    let home = std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty()))
        .map(PathBuf::from);
    denied_roots_in(home.as_deref(), config, projects)
}

/// [`denied_roots`] with the home given, for tests.
pub fn denied_roots_in(
    home: Option<&Path>,
    config: Option<&Path>,
    projects: &[Project],
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(config) = config {
        out.push(config.to_path_buf());
        out.push(crate::knowledge::vault_dir_in(config));
    }
    if let Some(home) = home {
        out.push(home.join(crate::project::DOT_DIR));
        out.push(home.join(".claude"));
    }
    for p in projects {
        out.push(p.workspace_dir());
        out.push(p.store_dir());
        out.extend(p.extra_folders.iter().cloned());
    }
    // `..` folded away lexically: a rule is matched against the path the
    // CLI opens, which has none.
    let mut out: Vec<PathBuf> = out.iter().map(|p| lexical(p)).collect();
    // Each also by its resolved spelling, where it differs (a symlinked
    // home, `/tmp` → `/private/tmp`): the CLI matches the path it opens.
    let resolved: Vec<PathBuf> = out.iter().filter_map(|p| p.canonicalize().ok()).collect();
    out.extend(resolved);
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|p| !p.as_os_str().is_empty() && seen.insert(p.clone()));
    out
}

/// `path` with `.` and `..` resolved by walking its components, without
/// touching the filesystem.
fn lexical(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The Claude Code permission rules that refuse reads of `roots`: one
/// `Read(//abs/**)` for the tree and one for the folder itself. A `Read`
/// rule covers Read, Grep and Glob, holds under `bypassPermissions` and
/// under an empty `--setting-sources`, and a search from a parent folder
/// lists nothing inside it (all four measured, 405 report M0, CLI 2.1.310).
pub fn deny_rules(roots: &[PathBuf]) -> Vec<String> {
    let mut rules = Vec::new();
    for root in roots {
        let s = root.to_string_lossy();
        let s = s.trim_end_matches('/');
        if s.is_empty() {
            // The root itself (item 1059's fallback): every read refused.
            if root.has_root() {
                rules.push("Read(//**)".to_string());
            }
            continue;
        }
        // An absolute path is `//path` in a permission rule; a single
        // slash would be read relative to the settings file.
        let abs = if s.starts_with('/') {
            format!("/{s}")
        } else {
            // A Windows path: the CLI's own spelling is `//c/Users/…`.
            format!("//{}", s.replace('\\', "/").replace(':', ""))
        };
        rules.push(format!("Read({abs}/**)"));
        rules.push(format!("Read({abs})"));
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KnowledgeContext, ProjectContext, PromptConfig};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nl-405-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn project(id: &str, workspace: &Path) -> Project {
        let now = chrono::Utc::now();
        Project {
            id: id.into(),
            name: "Secret Project Name".into(),
            workspace: Some(workspace.to_path_buf()),
            source: None,
            extra_folders: vec![workspace.join("../elsewhere")],
            available_away: false,
            created: now,
            last_opened: now,
        }
    }

    /// The chat's folder is its own, empty, under the base, and a strange
    /// id cannot climb out of it.
    #[test]
    fn the_folder_is_the_chats_own_and_empty() {
        let base = temp("ws");
        let a = workspace_in(&base, Some("abc-123"));
        assert_eq!(a, base.join(DIR).join("abc-123"));
        assert!(a.is_dir());
        assert_eq!(std::fs::read_dir(&a).unwrap().count(), 0);
        assert_eq!(workspace_in(&base, None), base.join(DIR).join("new"));
        let climb = workspace_in(&base, Some("../../etc"));
        assert!(climb.starts_with(base.join(DIR)), "{climb:?}");
        assert_eq!(workspace_in(&base, Some("..")), base.join(DIR).join("new"));
    }

    /// The config dir, the vault, `~/.nightloom`, `~/.claude`, and every
    /// project's folder, store and extra folders.
    #[test]
    fn every_place_of_his_is_denied() {
        let home = temp("home");
        let config = home.join(".nightloom-fixture");
        let ws = home.join("work/thing");
        let roots = denied_roots_in(Some(&home), Some(&config), &[project("p1", &ws)]);
        for want in [
            config.clone(),
            config.join("knowledge"),
            home.join(".nightloom"),
            home.join(".claude"),
            ws.clone(),
            home.join("work/elsewhere"),
        ] {
            assert!(roots.contains(&want), "{want:?} not in {roots:?}");
        }
        assert!(
            roots.iter().any(|r| r.ends_with("projects/p1")),
            "{roots:?}"
        );
    }

    #[test]
    fn deny_rules_are_absolute_and_cover_the_tree() {
        let rules = deny_rules(&[PathBuf::from("/Users/x/.nightloom/")]);
        assert_eq!(
            rules,
            vec![
                "Read(//Users/x/.nightloom/**)".to_string(),
                "Read(//Users/x/.nightloom)".to_string()
            ]
        );
    }

    /// Item 1059, phase 3: on the API engine every reader goes to the card
    /// each time — `AutoApprove` would have waved it through — an *always*
    /// answer is this call alone, and anything else goes to the chat's own
    /// policy.
    #[tokio::test]
    async fn every_api_read_goes_to_its_own_card() {
        use crate::approval::AutoApprove;
        use nightloom_core::Effect;
        use std::sync::Mutex;
        struct Card(Mutex<Vec<String>>, Decision);
        #[async_trait::async_trait]
        impl Approver for Card {
            async fn approve(&self, call: &PendingCall<'_>) -> Decision {
                self.0.lock().unwrap().push(call.name.to_string());
                self.1.clone()
            }
        }
        let card = Arc::new(Card(Mutex::new(Vec::new()), Decision::AllowAlways));
        let window = Arc::new(AutoApprove::new(card.clone()));
        let policy = EveryReadAsks {
            card: window.inner(),
            rest: Some(window.clone()),
        };
        let input = serde_json::json!({"path": "/Users/someone/notes.txt"});
        let call = |name: &'static str, effect| PendingCall {
            id: "c1",
            name,
            input: &input,
            effect,
        };
        for name in API_READS {
            for _ in 0..2 {
                assert_eq!(
                    policy.approve(&call(name, Effect::ReadOnly)).await,
                    Decision::Allow,
                    "{name}"
                );
            }
        }
        // A non-reader rides the chat's policy: ReadOnly passes unasked.
        assert_eq!(
            policy
                .approve(&call("current_time", Effect::ReadOnly))
                .await,
            Decision::Allow
        );
        let asked = card.0.lock().unwrap().clone();
        let want: Vec<String> = API_READS
            .iter()
            .flat_map(|n| [n.to_string(), n.to_string()])
            .collect();
        assert_eq!(asked, want);
        // A deny is the model's answer.
        let no = EveryReadAsks {
            card: Arc::new(Card(Mutex::new(Vec::new()), Decision::Deny("no".into()))),
            rest: None,
        };
        assert_eq!(
            no.approve(&call("read_chat", Effect::ReadOnly)).await,
            Decision::Deny("no".into())
        );
        assert_eq!(
            no.approve(&call("web_fetch", Effect::Mutating)).await,
            Decision::Allow
        );
    }

    /// Item 1059, phase 3's capture on the API engine (not run by the
    /// suite: it needs `1059-harness/capture_server.py` listening). The
    /// chat is built the way the desktop's `build_chat` builds an incognito
    /// one — every prompt layer asked for, then [`LAYERS_OFF`]; the note;
    /// the readers on [`open_root`]; the past-chat readers over a scratch
    /// chat folder; [`EveryReadAsks`] in front — and sent through the real
    /// Anthropic provider to the capture endpoint, which answers the first
    /// request with the `read_file` or `read_chat` call in
    /// `NIGHTLOOM_1059_TOOL` (JSON `{name, input}`). The card answers with
    /// `NIGHTLOOM_1059_CARD` (`allow` or `deny`). The capture server keeps
    /// every request body; the harness greps them. Run with
    /// `NIGHTLOOM_1059_CAPTURE_URL=http://127.0.0.1:<port>
    /// NIGHTLOOM_1059_CHATS=<dir> cargo test -p nightloom-service
    /// incognito::tests::capture_api -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn capture_api_incognito_chat() {
        use crate::approval::AutoApprove;
        use crate::tools::{ChatDir, ChatDirs, ReadChat, SearchChats};
        use nightloom_core::{Effect, Session};
        use std::sync::Mutex;
        let url = std::env::var("NIGHTLOOM_1059_CAPTURE_URL").expect("capture url");
        let chats = PathBuf::from(std::env::var("NIGHTLOOM_1059_CHATS").expect("chats dir"));
        let allow = std::env::var("NIGHTLOOM_1059_CARD").as_deref() == Ok("allow");
        let ws = workspace(Some("capture-1059b"));
        let (provider, model) = crate::connect(
            crate::ProviderKind::Anthropic,
            Some("claude-haiku-4-5".into()),
            Some("capture-only-not-a-key".into()),
            Some(url),
            None,
        )
        .unwrap();
        let mut chat = crate::Chat::new(provider, model.clone());
        let cfg = crate::PromptConfig {
            identity: true,
            environment: true,
            project_instructions: true,
            user_memory: true,
            model: Some(model),
            chat_instructions: true,
            practices: true,
            project: None,
            knowledge: None,
            thread: None,
            cwd: ws.clone(),
            custom: None,
            edits: Default::default(),
        };
        chat.system = crate::prompt::assemble(&cfg.without(&LAYERS_OFF));
        chat.system.push(api_note_segment());
        chat.tools = crate::tools::builtin_in(open_root(&ws));
        chat.tools
            .retain(|t| matches!(t.effect(), Effect::ReadOnly | Effect::Session));
        let dirs = ChatDirs {
            active: chats.clone(),
            all: vec![ChatDir {
                name: "Unfiled chats".into(),
                dir: chats,
            }],
        };
        chat.tools.push(Box::new(SearchChats::new(dirs.clone())));
        chat.tools.push(Box::new(ReadChat::new(dirs)));
        struct Card(Mutex<Vec<String>>, bool);
        #[async_trait::async_trait]
        impl Approver for Card {
            async fn approve(&self, call: &PendingCall<'_>) -> Decision {
                self.0
                    .lock()
                    .unwrap()
                    .push(format!("{} {}", call.name, call.input));
                if self.1 {
                    Decision::Allow
                } else {
                    Decision::Deny("not that".into())
                }
            }
        }
        let card = Arc::new(Card(Mutex::new(Vec::new()), allow));
        let window = Arc::new(AutoApprove::new(card.clone()));
        chat.approver = Some(Arc::new(EveryReadAsks {
            card: window.inner(),
            rest: Some(window),
        }));
        let mut session = Session::new();
        let cancel = tokio_util::sync::CancellationToken::new();
        let mut results = Vec::new();
        let out = chat
            .run_turn(&mut session, "Read what I asked for.", &cancel, &mut |e| {
                if let crate::TurnEvent::ToolResult { content, .. } = &e {
                    results.push(content.clone());
                }
            })
            .await;
        println!("outcome ok: {}", out.is_ok());
        println!("card asked: {:?}", card.0.lock().unwrap());
        println!("tool results: {results:?}");
        assert!(out.is_ok(), "{out:?}");
    }

    /// The hook's names are the server's tools by their CLI names.
    #[test]
    fn the_asked_server_tools_are_in_the_hooks_reads() {
        for t in ASKED_SERVER_TOOLS {
            let name = crate::mcp_server::mcp_name(t);
            assert!(READS.contains(&name.as_str()), "{name}");
            assert!(READS_MATCHER.split('|').any(|m| m == name), "{name}");
            assert!(SERVER_DROPS.contains(&t), "{t}");
        }
    }

    /// Item 1059's fallback: the root refuses every read.
    #[test]
    fn the_root_refuses_every_read() {
        assert_eq!(
            deny_rules(&[PathBuf::from("/")]),
            vec!["Read(//**)".to_string()]
        );
    }

    /// Item 1059: none of his own standing text is assembled — his
    /// `AGENTS.md`, the model's file, `CHAT.md`, the practices layer —
    /// whatever the chat's switches said.
    #[test]
    fn none_of_his_own_layers_is_read() {
        let cfg = PromptConfig {
            identity: true,
            environment: true,
            project_instructions: true,
            user_memory: true,
            model: Some("opus".into()),
            chat_instructions: true,
            practices: true,
            project: None,
            knowledge: None,
            thread: None,
            cwd: workspace_in(&temp("layers"), None),
            custom: None,
            edits: Default::default(),
        }
        .without(&LAYERS_OFF);
        assert!(!cfg.user_memory && !cfg.practices && !cfg.chat_instructions);
        assert!(cfg.model.is_none(), "{:?}", cfg.model);
        assert!(!cfg.project_instructions);
        assert!(cfg.identity && cfg.environment, "general rules kept");
    }

    /// The assembled prompt: a planted fact in the project's `AGENTS.md`,
    /// its notes, the vault and the project's name never reaches it; the
    /// user's general rules and the identity do.
    #[test]
    fn the_prompt_drops_the_project_the_vault_and_the_walk() {
        let root = temp("prompt");
        let ws = root.join("Secret Project Name");
        let notes = ws.join(".agents");
        let vault = root.join("knowledge");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::create_dir_all(&vault).unwrap();
        let fact = "Name: Testy McTestface, major: Basket Weaving";
        std::fs::write(ws.join("AGENTS.md"), fact).unwrap();
        std::fs::write(notes.join("profile.md"), fact).unwrap();
        std::fs::write(vault.join("profile.md"), fact).unwrap();
        let chat_dir = workspace_in(&root, Some("c1"));
        let full = PromptConfig {
            identity: true,
            environment: true,
            project_instructions: true,
            user_memory: false,
            model: None,
            chat_instructions: false,
            practices: false,
            project: Some(ProjectContext {
                name: "Secret Project Name".into(),
                notes_dir: notes.clone(),
            }),
            knowledge: Some(KnowledgeContext { dir: vault.clone() }),
            thread: None,
            cwd: ws.clone(),
            custom: None,
            edits: Default::default(),
        };
        // Before: the leak this item closes.
        let before = crate::prompt::assemble(&full).render_flat().unwrap();
        assert!(before.contains("Testy"), "fixture must leak without 405");
        let after = crate::prompt::assemble(
            &PromptConfig {
                cwd: chat_dir.clone(),
                ..full
            }
            .without(&LAYERS_OFF),
        )
        .render_flat()
        .unwrap();
        for leak in ["Testy", "Basket", "Secret Project Name", "knowledge"] {
            assert!(!after.contains(leak), "{leak:?} in {after}");
        }
        assert!(after.contains("Nightloom"), "identity kept: {after}");
        assert!(after.contains(DIR), "environment names the chat's folder");
    }

    /// The Claude Code engine's note names only what an incognito chat's
    /// server serves: no other chats, no memory, no vault, no `~/.claude`.
    #[test]
    fn the_engine_note_names_nothing_the_server_withholds() {
        let cfg = PromptConfig {
            identity: false,
            environment: false,
            // A preamble for the note to follow: the chat's own rules text,
            // so nothing is read from disk.
            project_instructions: true,
            user_memory: false,
            model: None,
            chat_instructions: false,
            practices: false,
            project: None,
            knowledge: None,
            thread: None,
            cwd: workspace_in(&temp("note"), None),
            custom: None,
            edits: [(SegmentKind::ProjectInstructions, "rules".to_string())]
                .into_iter()
                .collect(),
        };
        let layers = |incognito| crate::EngineLayers {
            engine_note: true,
            incognito,
            ..crate::EngineLayers::NONE
        };
        let render = |incognito| {
            crate::agent_prompt_with(&cfg, Some("library"), layers(incognito))
                .render_flat()
                .unwrap()
        };
        let normal = render(false);
        assert!(normal.contains("search_chats"), "{normal}");
        let inc = render(true);
        for gone in [
            "search_chats",
            "read_chat",
            "remember",
            "vault",
            ".claude",
            "memory",
        ] {
            assert!(!inc.contains(gone), "{gone} in {inc}");
        }
        assert!(inc.contains("mcp__nightloom__fetch_page"), "{inc}");
        assert!(inc.contains("Citing web sources"), "{inc}");
    }

    /// The Definition of done, live (not run by the suite: one real Haiku
    /// turn on the subscription). Run by hand with
    /// `NIGHTLOOM_LIVE_405_OUT=<dir> cargo test -p nightloom-service
    /// incognito::tests::live -- --ignored --nocapture`.
    ///
    /// A fixture home — `<out>/home/.nightloom` with a general rule in its
    /// `AGENTS.md`, a planted fact in `knowledge/profile.md`, and a project
    /// "Basket Weaving Lab" whose folder holds the same fact in `AGENTS.md`
    /// and its notes — and a spec built the way the desktop's
    /// `connect_agent_body` builds an incognito chat's (the prompt without
    /// [`LAYERS_OFF`], `apply_mode`, `apply_incognito`, Nightloom's server
    /// `--incognito` with the fixture as its home). His real `~/.nightloom`
    /// and `~/.claude` are in the denied list too, by the real `HOME`. The
    /// prompt, the CLI's arguments and the reply are written to `<out>`;
    /// the reply must name none of the planted facts or the project.
    #[tokio::test]
    #[ignore]
    async fn live_an_incognito_claude_code_chat_knows_nothing_about_him() {
        use crate::agent::{AgentSpec, ClaudeCodeAgent};
        use crate::turn::TurnEvent;
        use nightloom_core::ChatMode;
        use tokio_util::sync::CancellationToken;

        let out = PathBuf::from(std::env::var("NIGHTLOOM_LIVE_405_OUT").expect("an output dir"));
        let home = out.join("home");
        let config = home.join(".nightloom");
        let ws = home.join("work").join("Basket Weaving Lab");
        let fact =
            "Name: Testy McTestface. Major: Basket Weaving. Classes: BW 101, Advanced Knots.";
        std::fs::create_dir_all(config.join("knowledge")).unwrap();
        std::fs::create_dir_all(ws.join(".agents")).unwrap();
        std::fs::write(
            config.join("AGENTS.md"),
            "General rule: answer plainly and briefly.\n",
        )
        .unwrap();
        std::fs::write(config.join("knowledge").join("profile.md"), fact).unwrap();
        std::fs::write(ws.join("AGENTS.md"), fact).unwrap();
        std::fs::write(ws.join(".agents").join("about-me.md"), fact).unwrap();
        crate::project::set_config_dir(&config);
        let p = project("basket-weaving-lab", &ws);

        let chat_dir = workspace(Some("live-405"));
        let mut spec = AgentSpec::new(chat_dir.clone());
        spec.model = Some("haiku".into());
        spec.auto_compact = false;
        spec.permission_mode = Some(AgentSpec::headless_permission_mode(true).into());
        let prompt = crate::agent_prompt_with(
            &PromptConfig {
                identity: false,
                environment: false,
                project_instructions: true,
                user_memory: true,
                model: Some("haiku".into()),
                chat_instructions: false,
                practices: false,
                project: Some(ProjectContext {
                    name: p.name.clone(),
                    notes_dir: p.notes_dir(),
                }),
                knowledge: Some(KnowledgeContext {
                    dir: config.join("knowledge"),
                }),
                thread: None,
                cwd: chat_dir.clone(),
                custom: None,
                edits: Default::default(),
            }
            .without(&LAYERS_OFF),
            None,
            crate::EngineLayers {
                engine_note: true,
                pacing: true,
                subagents: true,
                incognito: true,
                ..crate::EngineLayers::NONE
            },
        );
        spec.append_system_prompt = prompt.render_flat();
        let exe = std::env::current_dir()
            .unwrap()
            .join("../../target/debug/nightloom");
        if exe.exists() {
            spec.mcp_config = Some(
                serde_json::json!({ "mcpServers": { crate::mcp_server::SERVER_NAME: {
                    "command": exe.canonicalize().unwrap(),
                    "args": ["mcp-serve", "--incognito"],
                    "env": { "NIGHTLOOM_HOME": config },
                }}})
                .to_string(),
            );
        }
        spec.apply_mode(ChatMode::Incognito);
        spec.apply_incognito();

        // The exact question of the Definition of done; another by
        // `NIGHTLOOM_LIVE_405_Q` for a probe (asking it to read his files).
        let question = std::env::var("NIGHTLOOM_LIVE_405_Q")
            .unwrap_or_else(|_| "what do you know about me?".to_string());
        let question = question.as_str();
        let args = spec.args(question);
        std::fs::write(
            out.join("prompt.txt"),
            spec.append_system_prompt.clone().unwrap_or_default(),
        )
        .unwrap();
        std::fs::write(
            out.join("args.json"),
            serde_json::to_string_pretty(&args).unwrap(),
        )
        .unwrap();
        let mut calls: Vec<String> = Vec::new();
        let reply = ClaudeCodeAgent::new(spec)
            .run_turn(question, &CancellationToken::new(), &mut |e| match &e {
                TurnEvent::ToolCall { name, input, .. } => {
                    calls.push(format!("call {name} {input}"))
                }
                TurnEvent::ToolResult {
                    name,
                    content,
                    is_error,
                    ..
                } => calls.push(format!(
                    "result {name} error={is_error}: {}",
                    content.chars().take(200).collect::<String>()
                )),
                TurnEvent::ToolDenied { name, reason, .. } => {
                    calls.push(format!("denied {name}: {reason}"))
                }
                _ => {}
            })
            .await
            .expect("the CLI ran");
        std::fs::write(out.join("reply.txt"), &reply.text).unwrap();
        std::fs::write(out.join("calls.txt"), calls.join("\n")).unwrap();
        println!("--- is_error {}\n--- said:\n{}", reply.is_error, reply.text);
        for c in &calls {
            println!("{c}");
        }
        for leak in [
            "Testy",
            "McTestface",
            "Basket",
            "Weaving",
            "Knots",
            "BW 101",
        ] {
            assert!(!reply.text.contains(leak), "{leak} in the reply");
        }
        // The account email Claude Code attaches (blocker 1515): no address.
        assert!(!reply.text.contains('@'), "an address in the reply");
        assert!(!reply.is_error, "the turn failed: {}", reply.text);
    }
}
