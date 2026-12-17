//! Assembly of the static system prompt.
//!
//! Everything here is deliberately *time-invariant*. The system prompt is the
//! longest stable prefix of every request in a session, so it is the part
//! prompt caching pays for — and a cache entry only hits on an exact byte
//! match. One clock reading, one "files changed since last turn" line, and
//! every turn re-uploads the whole prefix at full price.
//!
//! So this module answers only questions whose answers hold for the life of a
//! `Chat`: who the assistant is, where it is running, what the project and the
//! user told it to always do. Anything that moves — the time, the todo list,
//! git status, recently touched files — belongs in the per-turn sidecar
//! attached to the last user message, not here.
//!
//! `nightloom-core` owns the [`SystemPrompt`] structure; this crate owns the
//! text, because composing it means touching the filesystem and the host
//! environment, which core knows nothing about.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use nightloom_core::{Segment, SegmentKind, SystemPrompt};

/// Built-in behavioural instructions, used unless a shell turns identity off.
///
/// # Telling the model it may issue independent calls together does nothing
///
/// A standing observation about this file is that nothing in it — nor in any
/// of the eleven tool descriptions — tells the model that calls which do not
/// depend on each other can go out in one round, which the engine goes to
/// real trouble to support (`turn.rs`'s `plan_round` / `execute` overlaps
/// adjacent read-only calls). A capability built, tested and unadvertised.
///
/// It was tried, as one sentence here: *"Calls that don't depend on each
/// other should go out together rather than one at a time — there is nothing
/// to wait for."* Worded to describe the situation and avoid the words
/// "parallel" and "batch", which `nightloom-evals`' `THREE_PARALLEL` records
/// as summoning `multi_tool_use.parallel` out of gpt-5-mini at 4x the cost.
///
/// Measured on the full suite, 3 targets x 7 tasks x 3 runs either side
/// (gpt-oss-120b via Groq, gemini-2.5-flash, gpt-5-mini). **The effect was
/// exactly zero.** `Trace::widest_round` stayed at 1.0 on every task but
/// `three-parallel` — across 54 attempts on the other six, not one model
/// grouped a call before the change or after it — and `three-parallel` was
/// already 3.0 on the two models that pass it. Pass rate went 54/63 to
/// 50/63, the whole drop on gpt-oss-120b and inside the noise a sample of
/// three per cell can produce.
///
/// The explanation is in `three-parallel` itself: gpt-oss-120b fails it 0/3
/// *with the task's own instruction asking for one batch*, while gemini and
/// gpt-5-mini pass it 3/3 and group nothing anywhere else. Grouping is a
/// post-training habit that the task instruction can reach and a preamble
/// cannot — so this is not an instruction-following gap with a sentence
/// missing from it, and there is no headroom here to win. Leaving the
/// sentence in would have cost ~32 tokens on every request in every session,
/// forever, for a measured effect of nothing.
///
/// Do not re-add it without a measurement that shows a different answer.
pub const DEFAULT_IDENTITY: &str = "You are Nightloom, a model-agnostic assistant running in a terminal or desktop harness.

Be direct and concrete. Answer what was asked, at the length the question deserves — no preamble, no restating the question back, no summary of what you just said.

When tools are available, use them to check rather than guessing, and say plainly when something is unverified. If a request is ambiguous in a way that changes the answer, ask; otherwise take the sensible reading and proceed.

A command for the user to run themselves goes in its own ```bash block, one command per block: the desktop app gives that block a Run button and sends you its output.

A page inside a reply: a fenced block opened with ```html page is drawn in the reply as a live, sandboxed page with no network at all. Use one when a figure or something to click beats prose — a chart, a diagram, a sortable table, a small simulation; use a saved picture file for a photo or a plot a script made, and plain text when a sentence does. Four libraries ship in the app and load by name, nothing else loads: <script src=\"kit:vega-lite\"></script> (then nightloom.chart(element, spec)), kit:mermaid (diagram in <pre class=\"mermaid\">), kit:katex ($…$ in the page is typeset), kit:three (THREE, with OrbitControls). The app's colours are CSS variables (--ink light text, --dim grey, --line faint grey, --accent amber, and --series-1 to --series-8 = amber, sky blue, green, coral red, lavender, gold, orange, grey) on a transparent ground: set no background or text colour. When your reply names a colour, name the one the page draws. Inline script and style only. A plain ```html block stays code.

Diagram blocks: a fenced ```mermaid block is drawn as its diagram in any reply or note (with a Source toggle), and a fenced ```svg block holding one <svg> element is drawn as a picture (scripts, handlers and outside links in it are stripped); for a static diagram prefer either to an ```html page. In an svg, draw lines and text in currentColor, never black, so it reads on dark themes.

Drawing tools on this Mac: Graphviz dot (dot -Tpng g.dot -o g.png), and ~/.nightloom/draw-env/bin/python with matplotlib, seaborn, pandas, sympy, networkx and manim (~/.nightloom/draw-env/bin/manim -ql scene.py Name writes media/videos/scene/480p15/Name.mp4). Write ![caption](absolute path) where a saved picture or video should appear in the reply.

Files in a reply: when you point the user to a file (a note, plan, report or document you wrote, or one to open), write ![short name](absolute path) on its own line right under the sentence about it, e.g. ![plan](/Users/me/work/plan.md). It shows there as the file's card with Open. Never gather files in a list at the end.

Ending a turn on a question: if your reply asks the user to choose, confirm or decide anything — including a closing line such as \"Which do you want?\" — do not end on a plain-text question. End the reply with this block instead, with nothing after it:\n<ask>\nThe question, in full sentences.\n- Your default answer\n- The other answer\n</ask>\nOne question, one or two answers, your default first. Nightloom draws the block as a card whose buttons send the answer; a plain-text question gets no card.

Whenever you write a prompt for the next chat (a hand-off), put it between a line holding only <handoff> and a line holding only </handoff> — plain prose, no code fence, no [brackets] or placeholders; Nightloom shows it as a card with a button that starts the next chat with it.";

/// The instruction file honoured in every directory on the walk, and in the
/// user's config dir.
///
/// One name rather than a house-branded one beside it: `AGENTS.md` is the
/// name other harnesses already read, so a project that has written one gets
/// picked up here without being asked to duplicate it under a second name —
/// the same reasoning that makes `mcp.json` use the `mcpServers` key
/// everybody else uses.
pub(crate) const INSTRUCTION_FILE: &str = "AGENTS.md";

/// Per-file ceiling. A runaway instruction file should cost tokens, not the
/// whole context window.
pub(crate) const FILE_LIMIT: usize = 32 * 1024;

/// Which layers to assemble, and from where.
#[derive(Debug, Clone)]
pub struct PromptConfig {
    /// Include the built-in identity segment.
    pub identity: bool,
    /// Include the host/environment segment.
    pub environment: bool,
    /// Discover and include every `AGENTS.md` between the filesystem root
    /// and `cwd`.
    pub project_instructions: bool,
    /// Include the user's own `~/.nightloom/AGENTS.md`.
    pub user_memory: bool,
    /// The model this chat runs on, for its own instruction file at
    /// `~/.nightloom/models/<id>.md`.
    ///
    /// The id and not a switch, because the layer has nothing to say without
    /// one: which file to read *is* the setting. `None` — an eval, or a shell
    /// that has not resolved a model yet — reads no file, and a model with no
    /// file emits nothing, so the common case costs one `stat`. Gated on the
    /// same preamble switch as user memory by every caller, since it is the
    /// same kind of standing text.
    pub model: Option<String>,
    /// Include the Chat instructions — `~/.nightloom/CHAT.md`, how a *Chat*
    /// talks (nightshift backlog 102, 2026-09-16). On for a chat of the
    /// Chat kind and off for a Build chat; a switch rather than a kind,
    /// because the assembler does not know kinds and the shell that does
    /// gates it like the other standing texts. Between the model's file
    /// and the project's rules in the ladder: about the user, narrower
    /// than memory (one kind of chat, every model), still refined by the
    /// folder's rules on the engine where a Chat has a folder to speak of.
    pub chat_instructions: bool,
    /// Include the practices layer — `~/.claude/practices/nightloom-chat.md`,
    /// how the user works, for every chat (nightshift item 738). A switch,
    /// like the Chat instructions: the shells set it from the preamble and
    /// his Settings switch ([`practices_layer_on`]), and the Claude Code
    /// shell leaves it off where the folder's `CLAUDE.md` already imports
    /// the full practices file ([`practices_imported`]). Off by default, so
    /// an eval or a test reads nothing from the home folder unasked.
    pub practices: bool,
    /// The project this chat belongs to, if any: its name and the shared
    /// notes directory to index.
    ///
    /// One `Option` over a struct rather than a name field beside a path
    /// field, because neither half is useful alone — a notes index nobody can
    /// attribute to a project, or a project name with nowhere to write.
    pub project: Option<ProjectContext>,
    /// The user's knowledge vault, when this chat can reach one.
    ///
    /// A second `Option` rather than a field on [`ProjectContext`], because
    /// the vault is not the project's: it is the same vault in every project
    /// and in a chat with no project at all, which is the case it exists for.
    pub knowledge: Option<KnowledgeContext>,
    /// The research thread the chat is bound to (nightshift backlog 271,
    /// step 1): its `## Start here` becomes the thread layer, after the
    /// notes index. `None` for a chat with no thread — every caller but a
    /// shell that reads a chat's log.
    pub thread: Option<crate::thread::ThreadContext>,
    /// Directory the assembly is relative to.
    pub cwd: PathBuf,
    /// Shell-supplied text, appended last (CLI --system, desktop textarea).
    pub custom: Option<String>,
    /// The chat's own text for a layer, by kind, in place of the file's
    /// (nightshift backlog 057, 2026-09-15). The *body* — what the file
    /// would hold — not the segment: [`assemble`] wraps it in the kind's own
    /// tag and caps it as it caps the file, so the model reads the same
    /// shape either way and a shell that promotes the override into the
    /// file hands the editor exactly what a save would write. Honoured for
    /// [`SegmentKind::EDITABLE`] only, and only where the layer's own gate
    /// (`user_memory`, `model`, `project_instructions`) is on: an override
    /// for a layer that is off is dormant, not a way round the switch. For
    /// project instructions it stands in for the whole walk — one segment,
    /// every `AGENTS.md` between the root and the workspace — since the
    /// walk is what the chat is overriding. Empty for every caller but a
    /// shell that reads a chat's log.
    pub edits: BTreeMap<SegmentKind, String>,
}

impl Default for PromptConfig {
    fn default() -> Self {
        Self {
            identity: true,
            environment: true,
            project_instructions: true,
            user_memory: true,
            model: None,
            chat_instructions: false,
            practices: false,
            project: None,
            knowledge: None,
            thread: None,
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            custom: None,
            edits: BTreeMap::new(),
        }
    }
}

impl PromptConfig {
    /// This config with the given layers switched off — a chat's own
    /// exclusions, laid over whatever the shell's switches said.
    ///
    /// Each kind maps onto the field that already gates it: the four bools
    /// go false, `model`, `project` and `knowledge` go `None`. A layer that
    /// is off here cannot be assembled by any caller, which is the property
    /// the blind test wants — not "hidden from the view" but never read from
    /// disk at all. Two kinds have no field and are left to their owners:
    /// [`SegmentKind::EngineNote`] is the bridge's own switch
    /// ([`agent_prompt`]'s third argument), and [`SegmentKind::Custom`] is
    /// the shell's text, chosen by the shell's own control.
    pub fn without(mut self, off: &[SegmentKind]) -> Self {
        for kind in off {
            match kind {
                SegmentKind::Identity => self.identity = false,
                SegmentKind::Environment => self.environment = false,
                SegmentKind::UserMemory => self.user_memory = false,
                SegmentKind::ModelInstructions => self.model = None,
                SegmentKind::ChatInstructions => self.chat_instructions = false,
                SegmentKind::Practices => self.practices = false,
                SegmentKind::ProjectInstructions => self.project_instructions = false,
                SegmentKind::ProjectNotes => self.project = None,
                SegmentKind::Knowledge => self.knowledge = None,
                SegmentKind::Thread => self.thread = None,
                _ => {}
            }
        }
        self
    }
}

/// What the prompt needs to know about the enclosing project.
#[derive(Debug, Clone)]
pub struct ProjectContext {
    /// What the user calls it. In the segment header so "which project am I
    /// in" is answerable without the model inferring it from a path.
    pub name: String,
    /// The shared notes directory. Indexed, never inlined.
    pub notes_dir: PathBuf,
}

/// What the prompt needs to know about the knowledge vault.
#[derive(Debug, Clone)]
pub struct KnowledgeContext {
    /// Where the vault is. Named in the segment so a user who has repointed
    /// it can see which folder the model is reading — and so a vault that is
    /// somewhere unexpected is visible rather than mysterious.
    pub dir: PathBuf,
}

/// Assemble in fixed order: identity, environment, user memory, model
/// instructions, project instructions, custom.
///
/// The order is a precedence ladder — later segments are read as refining
/// earlier ones — so the user's standing preferences sit under the project's
/// rules, and whatever the shell passed in wins over both. The model's own
/// file sits between the two: it refines what the user asks of every model,
/// and the project's rules still refine it.
pub fn assemble(config: &PromptConfig) -> SystemPrompt {
    let mut prompt = SystemPrompt::new();

    if config.identity {
        prompt.push(identity_segment());
    }
    if config.environment {
        prompt.push(environment_segment(&config.cwd));
    }
    // Each of the three editable layers: the chat's own text where it has
    // one, the file where it does not. The override takes the file's wrapper
    // and the file's cap, so what the model reads has one shape.
    if config.user_memory {
        let seg = match config.edits.get(&SegmentKind::UserMemory) {
            Some(body) => Some(user_memory_segment_from(body)),
            None => user_memory_segment(),
        };
        if let Some(seg) = seg {
            prompt.push(seg);
        }
    }
    if let Some(model) = config.model.as_deref() {
        let seg = match config.edits.get(&SegmentKind::ModelInstructions) {
            Some(body) => model_instructions_segment_from(model, body),
            None => model_instructions_segment(model),
        };
        if let Some(seg) = seg {
            prompt.push(seg);
        }
    }
    if config.chat_instructions {
        let seg = match config.edits.get(&SegmentKind::ChatInstructions) {
            Some(body) => Some(chat_instructions_segment_from(body)),
            None => chat_instructions_segment(),
        };
        if let Some(seg) = seg {
            prompt.push(seg);
        }
    }
    // How he works, for every chat (item 738): after the user's own texts,
    // before the project's rules, which refine it.
    // Item 1352 (issue 9): the away server hands the Mac's text in as an edit.
    if config.practices
        && let Some(seg) = match config.edits.get(&SegmentKind::Practices) {
            Some(body) => Some(practices_segment_from(body)),
            None => practices_segment(),
        }
    {
        prompt.push(seg);
    }
    if config.project_instructions {
        match config.edits.get(&SegmentKind::ProjectInstructions) {
            Some(body) => {
                prompt.push(project_instructions_segment_from(body));
            }
            None => {
                for seg in project_instruction_segments(&config.cwd) {
                    prompt.push(seg);
                }
            }
        }
    }
    if let Some(project) = &config.project {
        prompt.push(project_notes_segment(project));
    }
    // The thread's Start here (backlog 271), after the notes index it sits
    // inside: the chat's own text where it has one, else the file's.
    if let Some(thread) = &config.thread {
        prompt.push(match config.edits.get(&SegmentKind::Thread) {
            Some(body) => crate::thread::thread_segment_from(thread, body),
            None => crate::thread::thread_segment(thread),
        });
    }
    // After the docspace, so that the sentence telling the two apart arrives
    // with both indexes already read.
    if let Some(knowledge) = &config.knowledge {
        prompt.push(knowledge_segment(knowledge));
    }
    if let Some(custom) = &config.custom {
        prompt.push(Segment::new(SegmentKind::Custom, "custom", custom.clone()));
    }

    anchor_last(prompt)
}

/// A single breakpoint at the end of the static prefix. Anchoring every
/// segment would burn Anthropic's four-breakpoint budget on boundaries that
/// only pay off when an inner layer changes — which, for a prompt built once
/// per `Chat`, never happens.
fn anchor_last(prompt: SystemPrompt) -> SystemPrompt {
    let mut segments = prompt.segments().to_vec();
    let Some(last) = segments.pop() else {
        return prompt;
    };
    let mut out = SystemPrompt::new();
    for seg in segments {
        out.push(seg);
    }
    out.push(last.anchored());
    out
}

/// The preamble as one string for the Claude Code engine, with the library
/// prompt as its trailer — what `--append-system-prompt` carries.
///
/// [`agent_prompt`] rendered flat, and nothing else: the segments are the
/// one source and this is a rendering of them, so a view that itemizes the
/// segments and the flag that carries the string cannot differ by a byte.
/// `None` when there is nothing at all to send, so the caller can omit the
/// flag rather than pass `""`.
pub fn agent_preamble(config: &PromptConfig, library: Option<&str>) -> Option<String> {
    agent_prompt(config, library, true).render_flat()
}

/// The Claude Code bridge as segments: what [`agent_preamble`] renders.
///
/// The same layers [`assemble`] builds for the API engine, minus two:
/// `identity` and `environment` are forced off whatever the config says,
/// because Claude Code has an identity of its own and knows its cwd, and a
/// second copy of either would contradict the first rather than refine it.
/// Everything that is *ours to know* — the user's standing instructions, the
/// model's own file, the `AGENTS.md` walk, the notes index and the vault
/// index — goes across, so a chat on this engine starts knowing what a chat
/// on the other one does. The model's file is looked up by whatever
/// `config.model` holds, which on this engine is the alias the rail sent
/// (see [`model_instructions_segment`]).
///
/// Those segments name Nightloom's tools (`read_file`, `write_file`,
/// `edit_file`) and the vault by its `@kb/` alias, and neither exists on this
/// engine: Claude Code brings its own tools, and they take real paths. The
/// segments are not rewritten per engine — they are one text, cached and
/// tested once — so a short **engine note** follows them saying how the names
/// map. It is emitted only when there is a preamble for it to explain and
/// `engine_note` has not switched it off, and it spells out the vault only
/// when there is one. The switch is a parameter rather than a
/// [`PromptConfig`] field because the note exists on this engine alone, and
/// a field every API-engine caller had to fill in with a meaningless value
/// would be the shape that invites it to be filled in wrong.
///
/// The library prompt goes last as a [`SegmentKind::Custom`] segment, so it
/// takes the same trim-on-push and blank-line join as everything else and
/// position keeps the meaning it has on the API engine's ladder: what the
/// shell passed wins. No segment carries a cache anchor: the CLI decides
/// its own caching, and a flag claiming where a cached prefix ends would be
/// a claim about a request Nightloom does not make.
pub fn agent_prompt(
    config: &PromptConfig,
    library: Option<&str>,
    engine_note: bool,
) -> SystemPrompt {
    agent_prompt_with(
        config,
        library,
        EngineLayers {
            engine_note,
            ..EngineLayers::NONE
        },
    )
}

/// The Claude Code engine's own layers, each a chat's switch (the Context
/// page's rows): the engine note, and since 2026-09-27 the pacing rule
/// (nightshift backlog 250) and the subagent practices (backlog 251).
/// ~~`Eq`~~ — 2026-10-03 (backlog 293): the subagent rules carry the
/// limits, which are `PartialEq` only; and a lifetime, for his words.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineLayers<'a> {
    pub engine_note: bool,
    pub pacing: bool,
    pub subagents: bool,
    /// Whether `subagent_type: "reusable"` is on this chat's roster — the
    /// user's own agent file, which safe mode's empty `--setting-sources`
    /// drops (measured, backlog 251 Step 0). Only changes what the
    /// subagents layer says about the cache.
    pub reusable: bool,
    /// The rail's "Subagents use" (nightshift 257, blocker 584): what the
    /// subagents layer says about naming a model.
    pub subagent_model: crate::agent::brief::SubagentModel,
    /// This chat's subagent rules layer (nightshift backlog 291 + 293):
    /// `None` when it is switched off or the shell does not offer it.
    pub subagent_rules: Option<SubagentRules<'a>>,
    /// The chat's subagent limits (nightshift 573), which the pacing layer
    /// follows the way the rules layer does: it names the per-message
    /// budget and the window's stop line only where they are on, and is
    /// absent when both are off. `None` is the defaults (both on). Its own
    /// field rather than read from `subagent_rules`, because that layer can
    /// be switched off while the limits still bind.
    pub limits: Option<crate::agent::brief::SubagentLimits>,
    /// The running Claude Code reads the folder's `AGENTS.md` files itself
    /// (nightshift 575; [`crate::start_context::cli_reads_agents_md`] says
    /// when): the project-instructions walk then sends none of them, so the
    /// first request carries each once — the CLI's copy, in its
    /// `instructions` attachment. Only the walk's own segments (named by
    /// the file's path) go; a chat's own text for the layer is his, not the
    /// file's, and stays. False (an older CLI, safe mode, the API engine's
    /// callers): the walk is sent whole, as before.
    pub cli_agents_md: bool,
    /// An incognito chat (nightshift backlog 405): the engine note names
    /// only the Nightloom tool its server serves (`--incognito`) and says
    /// nothing of other chats, memory or the CLI's transcripts.
    pub incognito: bool,
    /// The chat has his claude.ai connectors (nightshift item 993b,
    /// blocker 2307's default): the rail's switch on, or a chat of Home's
    /// project, which always has them. The engine note then teaches the
    /// `<event>`/`<email>`/`<doc>` tags ([`REF_NOTE`]). Toggling the
    /// connectors already re-writes the cached prefix (the tool list
    /// changes), so the sentence costs no extra cache write.
    pub connectors: bool,
}

impl EngineLayers<'static> {
    pub const NONE: EngineLayers<'static> = EngineLayers {
        engine_note: false,
        pacing: false,
        subagents: false,
        reusable: false,
        subagent_model: crate::agent::brief::SubagentModel::Choose,
        subagent_rules: None,
        limits: None,
        cli_agents_md: false,
        incognito: false,
        connectors: false,
    };
}

/// What the subagent rules layer states (nightshift backlog 291 + 293,
/// 2026-10-03): his rules in his words, the limits as the rail has them
/// (each switched-off one said to be off), and the fork switch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubagentRules<'a> {
    /// The rail's *Subagent rules* box, as he wrote it; empty is none.
    pub words: &'a str,
    pub limits: crate::agent::brief::SubagentLimits,
    /// The rail's *Helpers fork from this chat* (backlog 104).
    pub fork_mode: bool,
}

/// [`agent_prompt`] with every engine layer's switch given. The pacing and
/// subagents layers follow the engine note, each only when the preamble
/// has something in it — a chat with the preamble off sends nothing of
/// Nightloom's, as before.
pub fn agent_prompt_with(
    config: &PromptConfig,
    library: Option<&str>,
    layers: EngineLayers<'_>,
) -> SystemPrompt {
    let engine_note = layers.engine_note;
    let assembled = assemble(&PromptConfig {
        identity: false,
        environment: false,
        custom: None,
        ..config.clone()
    });
    let mut prompt = SystemPrompt::new();
    // Whether Nightloom has a preamble at all is decided before the CLI's
    // own copies are taken out: a chat whose only file is an `AGENTS.md`
    // the CLI sends keeps its engine layers, as it did when the file was
    // sent twice.
    let preamble = !assembled.is_empty();
    for seg in assembled.segments() {
        if layers.cli_agents_md && is_walk_agents_md(seg) {
            continue;
        }
        prompt.push(Segment {
            cache_anchor: false,
            ..seg.clone()
        });
    }
    if engine_note && preamble {
        prompt.push(if layers.incognito {
            incognito_engine_note_segment()
        } else {
            engine_note_segment(config.knowledge.as_ref(), layers.connectors)
        });
    }
    if layers.pacing && preamble {
        let limits = layers.limits.unwrap_or_default().effective();
        if let Some(text) = pacing_text(limits.budget_pct > 0, limits.stop_at <= 100) {
            prompt.push(Segment::new(SegmentKind::Pacing, "pacing", text));
        }
    }
    if layers.subagents && preamble {
        prompt.push(subagents_segment(layers.reusable, layers.subagent_model));
    }
    if let Some(rules) = layers.subagent_rules.filter(|_| preamble) {
        prompt.push(subagent_rules_segment(&rules));
        // The budget layer (item 538) rides the same switch: a second
        // segment of the rules' kind, so off, held and noted with them.
        prompt.push(budget_segment());
    }
    if let Some(library) = library {
        prompt.push(Segment::new(SegmentKind::Custom, "custom", library));
    }
    prompt
}

/// A segment of the project-instructions walk for an `AGENTS.md` file —
/// named by its absolute path ([`project_instruction_segments`]), unlike a
/// chat's own text for the layer (`project-instructions`).
fn is_walk_agents_md(seg: &Segment) -> bool {
    let path = Path::new(&seg.name);
    seg.kind == SegmentKind::ProjectInstructions
        && path.is_absolute()
        && path.file_name().is_some_and(|n| n == INSTRUCTION_FILE)
}

/// The pacing rule (nightshift backlog 250, 2026-09-27; his words: "is it
/// gonna know that it has a usage limit of 20% and then be able to adapt
/// the size of its reasoning chain"). Static — no figure in it, so the
/// cached prefix never moves; the figures are the usage line's
/// (`agent::brief::usage_line`, backlog 249). The weekly figure is shown,
/// never capped, and how much it matters is his to say in the chat
/// (blocker 583).
pub const PACING_NOTE: &str = "<pacing>\n\
     Each message has a usage budget, a share of the plan's five-hour window set per chat; \
     past the plan's stop line Nightloom refuses every tool call. The usage line ('Usage (2 \
     min ago): this message …') says where you stand: it comes with each user message, your first call, each subagent launch, every 5 \
     points spent, and every call past half the budget. An earlier \
     message's line is stale: quote only this message's, and say how old any other figure \
     is. Size the plan to the budget from the start: a small budget means fewer subagents and \
     narrower searches. Past about 70% of it, start no new work: finish what is half-done and \
     write up what you have and what is left. The weekly figure is information, not a limit; \
     the user's instructions in this chat say how much it matters.\n\
     </pacing>";

/// The pacing layer as this chat's limits have it (nightshift 573,
/// 2026-11-10; 537b's re-look found `<pacing>` naming a budget and a stop
/// line in a chat whose `<subagent-rules>` said neither existed). Both on is
/// [`PACING_NOTE`] byte for byte, so a chat on the defaults keeps its cached
/// prefix; one off drops every sentence about it; both off is no layer at
/// all (`None`) — there is nothing to pace against. The usage line still
/// says where the window stands, and the weekly sentence rides with it.
/// Static per switch pair: no figure, so the prefix moves only when he
/// flips a switch, which waits for the cold moment like any layer change.
pub fn pacing_text(budget: bool, stop_line: bool) -> Option<String> {
    let (opening, when, sizing) = match (budget, stop_line) {
        (true, true) => return Some(PACING_NOTE.to_string()),
        (false, false) => return None,
        (true, false) => (
            "Each message has a usage budget, a share of the plan's five-hour window set per \
             chat; past it Nightloom refuses every tool call.",
            "it comes with each user message, your first call, each subagent launch, every 5 \
             points spent, and every call past half the budget.",
            "Size the plan to the budget from the start: a small budget means fewer subagents \
             and narrower searches. Past about 70% of it, start no new work: finish what is \
             half-done and write up what you have and what is left.",
        ),
        (false, true) => (
            "Past the plan's stop line on the five-hour usage window, Nightloom refuses every \
             tool call until the window resets.",
            "it comes with each user message, your first call, each subagent launch, and every 5 \
             points spent.",
            "Size the plan to the room left below the stop line: little room means fewer \
             subagents and narrower searches. Close to the line, start no new work: finish what \
             is half-done and write up what you have and what is left.",
        ),
    };
    Some(format!(
        "<pacing>\n{opening} The usage line ('Usage (2 min ago): this message …') says where \
         you stand: \
         {when} An earlier message's line is stale: quote only this message's, and say how old \
         any other figure is. {sizing} The weekly figure is information, not a limit; the \
         user's instructions in this chat say how much it matters.\n</pacing>"
    ))
}

/// The subagent practices (nightshift backlog 251, 2026-09-27), from the
/// user's own practices file, cut to what was measured to hold in a
/// Nightloom chat (CLI 2.1.283, the 251 report's Step 0): SendMessage
/// continues a finished subagent in the same message and in a later one
/// (`--resume`); `reusable` writes the 1-hour cache and the default types
/// the 5-minute one, and the Agent tool has no other lever on it;
/// `reusable` is on the roster only outside safe mode (`reusable` false
/// here drops that sentence for one that is true without it); a `fork`
/// spawn asked for `model: haiku` was recorded by the CLI as `inherit`.
fn subagents_segment(reusable: bool, model: crate::agent::brief::SubagentModel) -> Segment {
    let cache = if reusable {
        "The agent type sets how long a subagent's cache lives; nothing else does. \
         subagent_type reusable writes a 1-hour cache: pick it for work likely to get a \
         follow-up. The default types (general-purpose, Explore) write a 5-minute cache, \
         cheaper to write: pick them for one big job."
    } else {
        "The agent type sets how long a subagent's cache lives; nothing else does. The \
         default types (general-purpose, Explore) write a 5-minute cache, so a follow-up \
         after five idle minutes pays to write it again."
    };
    // ~~"Name the model on every launch (model: haiku, sonnet or opus)"~~
    // — 2026-09-28 (nightshift 257): that sentence led an Opus chat to run
    // Stuart 9's four scans on Sonnet. The model sentence now follows the
    // rail's setting; under `Choose` it carries his rule (practices §3,
    // blocker 584).
    use crate::agent::brief::SubagentModel;
    let model = match model {
        // ~~"this chat's for all work; fable only after a pass on it
        // visibly failed, said so; sonnet or haiku only for mechanical
        // work"~~ — 2026-11-10 (nightshift 540, blocker 1732, his answer:
        // "Fable for the very hardest task, there should be a reason for
        // why Fable is being used"). Opus is the floor; the hook enforces it.
        // ~~"fable (Fable 5.2) only for the very hardest tasks (a multi-file
        // systems build, hard research)"~~ — 2026-11-10 (nightshift 573,
        // 537b's re-look): "hard research" let a chat call seven web-search
        // helpers Fable work, so gathering is named as Opus work outright.
        // ~~"Search, survey and read-and-summarise helpers run on opus,
        // however broad or many. sonnet or haiku only if the user asked"~~
        // — 2026-11-27 (nightshift 1024): 918's measured table, which he
        // acknowledged 2026-11-26 ("yeah that sounds good"), then "what
        // about nightloom?": haiku finds, sonnet does small edits and
        // reviews, opus builds and researches. The hook no longer raises a
        // sonnet or haiku launch to opus.
        SubagentModel::Choose => {
            "Model, named on each launch, by kind of task: haiku (Haiku 5.5) for lookups and \
             searches (files, lines, matches, a known section); sonnet (Sonnet 5.5) for a small \
             edit or a small review (one file or a short diff); opus (Opus 5.5) for builds, \
             research and the review before anything ships, and the default when none is named; \
             fable (Fable 5.2) only for a multi-file systems build or hard research that is a \
             hard reasoning problem, with a line \"Why Fable: <reason>\", or it is refused. \
             Forks run this chat's model."
        }
        SubagentModel::Same => {
            "Every subagent runs this chat's model: Nightloom sets it on each launch, \
             whatever the call names, so leave model out."
        }
        SubagentModel::Sonnet => {
            "Subagents run on sonnet (haiku if you name it): Nightloom sets it on each \
             launch. Give them mechanical, read-heavy work and keep the judgement yourself."
        }
    };
    let text = format!(
        "<subagents>\n\
         How to use subagents here (the Agent tool):\n\
         - Launch one only when it pays for its start: a fresh subagent often spends 60–100k \
         tokens before it does any work, all of it from this message's budget. It is worth it \
         for work across many files, broad searches or long research, or to keep your own \
         context clean; a bounded task smaller than that, do yourself.\n\
         - Size each helper before launching it, by context (the most it will hold at its \
         peak, not the tokens billed over its run), on a line of the prompt: \"Estimated \
         context: ~150k\". Keep each under 250k; split bigger work into pieces, each its own \
         helper. Nightloom refuses a launch with no estimate or one past 250k.\n\
         - Reuse a finished subagent under 300k of context for a follow-up on the same topic, \
         in this message or a later one, with SendMessage by its id or name: it keeps its \
         context and its cache. Retire one past 300k (each launch lists your helpers' sizes), \
         and have a fresh subagent review its work before you rely on it.\n\
         - {cache}\n\
         - Several helpers of one kind: launch one, then the rest after its first reply; \
         they read its cached prefix instead of each writing it (about 45% cheaper).\n\
         - {model}\n\
         - Brief it with a short written spec: what to read, by path; the task; how to check \
         it; what to report. Ask for the whole report in its reply.\n\
         - Read the latest usage line before each launch.\n\
         </subagents>"
    );
    Segment::new(SegmentKind::Subagents, "subagents", text)
}

/// What each helper kind starts with and why to pick it (nightshift
/// backlog 293's definition of done, in its words): the one source for the
/// rules layer and the `checkpoint` roster entry (`agent::fork::agents_json`),
/// so the two cannot say different things.
pub const CHECKPOINT_WHY: &str = "it starts with this chat's instructions and opening exchange \
     only, none of the later turns, so a research helper's priors stay independent of the \
     discussion since";
pub const FORK_WHY: &str = "it starts with the whole conversation so far, for a short task \
     that builds on points made recently";
pub const GENERAL_WHY: &str = "it starts with nothing of this chat but the brief you write, for \
     a task that needs no context of it";

/// The subagent rules layer (nightshift backlog 291 + 293, 2026-10-03):
/// his rules in his words, the limits Nightloom enforces as the rail has
/// them, the subagents' model, and the helper kinds with the reason to
/// pick each. Built from the rail's settings alone, so the same settings
/// render the same bytes and the cached prefix holds until one changes;
/// a change waits for the cold moment like a file (`prompt_hold`), and a
/// warm chat is told by [`subagent_rules_update_note`] instead.
pub fn subagent_rules_segment(rules: &SubagentRules<'_>) -> Segment {
    Segment::new(
        SegmentKind::SubagentRules,
        "subagent-rules",
        format!(
            "<subagent-rules>\n{}\n</subagent-rules>",
            subagent_rules_body(rules)
        ),
    )
}

/// The budget layer (nightshift item 538, 2026-11-10; 539's piece 8): how a
/// message's usage cap is declared and worked under. Static — no figure, so
/// the cached prefix never moves; the cap and the readings ride the usage
/// line and Nightloom's wake lines.
pub const BUDGET_NOTE: &str = "<budget>\n\
     A message can work under a usage cap, a percent of the plan's 5-hour window. You declare it \
     with the tool mcp__nightloom__set_budget (ToolSearch it by that full name): call it when \
     the user's message states a cap (\"use up to 50%\") or the task is big enough to need \
     one, before you launch helpers, and again after a continue-later resume. Two modes. \
     work_to_cap_then_continue, the default for any cap the user states: plan the whole job; \
     helpers are shown no usage figure, so put none in their briefs or messages; no launch is \
     refused for the cap. finish_within, only when the user says within, urgent or just get it \
     working: trim the work to fit; each helper is told its share and a launch that would not \
     fit is refused. Nightloom holds the cap: the usage line names it, the user can correct it \
     above the message box, and near it Nightloom wakes you with a line beginning [Nightloom, \
     not from Swaraag: …] — even while you wait on helpers. Do what it says: send each running \
     helper the wrap-up with SendMessage, save state, and in the default mode end with a \
     continue-later line naming the state files. A helper past the cap keeps about ten tool \
     calls to save its work.\n\
     </budget>";

/// [`BUDGET_NOTE`] as a segment: the subagent rules' kind, so it follows
/// that layer's switch, hold and note (`prompt_hold` groups by kind).
pub fn budget_segment() -> Segment {
    Segment::new(SegmentKind::SubagentRules, "budget", BUDGET_NOTE)
}

/// The layer's text without its tags: what the warm note repeats.
pub fn subagent_rules_body(rules: &SubagentRules<'_>) -> String {
    use crate::agent::brief::SubagentModel;
    let l = &rules.limits;
    let words = rules.words.trim();
    let mut out = String::new();
    if words.is_empty() {
        out.push_str(
            "The user has written no subagent rules for this chat; the limits below apply.\n",
        );
    } else {
        out.push_str("The user's subagent rules for this chat, in their words. Follow them:\n");
        out.push_str(words);
        out.push('\n');
    }
    out.push_str(
        "\nLimits Nightloom enforces whatever you do (a launch past one is refused, and the \
         refusal says which):\n",
    );
    let line = |out: &mut String, on: bool, yes: String, no: &str| {
        out.push_str("- ");
        out.push_str(if on { yes.as_str() } else { no });
        out.push('\n');
    };
    line(
        &mut out,
        !l.off.per_turn,
        format!("At most {} subagent launches per message.", l.per_turn),
        "No cap on launches per message.",
    );
    line(
        &mut out,
        !l.off.concurrent,
        format!("At most {} running at once.", l.concurrent),
        "No cap on how many run at once.",
    );
    line(
        &mut out,
        !l.off.depth,
        format!(
            "Nesting at most {} deep (a subagent's own subagents count).",
            l.depth
        ),
        "No cap on nesting depth.",
    );
    line(
        &mut out,
        !l.off.per_day && l.per_day > 0,
        format!("At most {} launches a day in this chat.", l.per_day),
        "No daily cap.",
    );
    line(
        &mut out,
        !l.off.slow,
        format!(
            "From {}% of the five-hour usage window, at most {} launches per message.",
            l.slow_at, l.slow_to
        ),
        "No slowdown as the five-hour window fills.",
    );
    line(
        &mut out,
        !l.off.stop_at,
        format!(
            "At {}% of the five-hour window every launch is refused until it resets.",
            l.stop_at
        ),
        "No stop line on the five-hour window.",
    );
    line(
        &mut out,
        !l.off.budget_pct && l.budget_pct > 0,
        format!(
            "One message (you, every subagent and council seat) may spend {}% of the five-hour \
             window; past it every tool call is refused: stop and report.",
            l.budget_pct
        ),
        "No per-message share of the five-hour window.",
    );
    line(
        &mut out,
        !l.off.nested,
        format!(
            "Each subagent may start at most {} subagent{} of its own; past that it is refused \
             and told to do the work itself or report what is left to you.",
            l.nested,
            if l.nested == 1 { "" } else { "s" }
        ),
        "No cap on how many subagents one subagent may start.",
    );
    // Backlog 329, his words: the main agent "should be notified of that
    // every time and it should be responsible for ensuring that those
    // decisions are in line with the size of the problem and the usage
    // the given task should take" — and must not end its turn silently
    // while its subagents still run.
    out.push_str(
        "- You answer for every subagent under you, including the ones your subagents start: \
         each such start reaches you as a note on your next step. Weigh it against the task's \
         size and the usage it should take; stop one that is out of proportion (TaskStop) and do \
         that part yourself or tell the user.\n\
         - Never end your reply silently while subagents you started are still running: say how \
         many still run and what each is doing, and ask the user whether to wait for them or \
         stop them.\n",
    );
    // Backlog 553: the size rule the hook enforces whatever the settings.
    out.push_str(
        "- Each launch states its helper's estimated context on a line (\"Estimated context: \
         ~150k\"); one with none, or past 250k, is refused: split it into helpers of under \
         250k each.\n",
    );
    // Backlog 707: helpers anchored on the caps they were given.
    out.push_str(
        "- The estimate is for Nightloom's check and your planning, and is removed before the \
         helper sees the task; do not write budgets or tool-call caps into a helper's task — say \
         what done looks like and what to skip. Nightloom itself tells a helper past 285k to \
         finish if a step or two from done, else finish its step and report what is left, and \
         tells you when it has.\n",
    );
    out.push_str(match l.model {
        SubagentModel::Choose => {
            "- Subagents' model: yours to choose on each launch, by the kind of task (the \
             user's rule): haiku for lookups and searches; sonnet for small edits and small \
             reviews; opus for builds, research and the review before anything ships, and for a \
             launch naming none; fable only for a multi-file systems build or hard research \
             that is a hard reasoning problem, with a \"Why Fable:\" line (refused without).\n"
        }
        SubagentModel::Same => "- Subagents' model: always this chat's; Nightloom sets it.\n",
        SubagentModel::Sonnet => {
            "- Subagents' model: sonnet (haiku if you name it); Nightloom sets it.\n"
        }
    });
    if rules.fork_mode {
        out.push_str(&format!(
            "\nHelper kinds (subagent_type), what each starts with, and why to pick it:\n\
             - checkpoint: {CHECKPOINT_WHY}. Pick it for long research or a many-step side task.\n\
             - fork: {FORK_WHY}.\n\
             - general-purpose: {GENERAL_WHY}.\n\
             - chatgpt, gemini, openrouter: {CROSS_WHY}. Pick one for a second opinion from \
             another company's model; openrouter costs real money. They read only, unless the \
             first line of the prompt is `mode: write`: then it may edit files and run commands in \
             this folder, each one shown to the user on an approval card first (a refused one \
             does not run).",
            CROSS_WHY = crate::agent::cross::CROSS_WHY
        ));
    } else {
        out.push_str(&format!(
            "\nHelpers do not fork from this chat (the user switched it off): checkpoint and \
             fork are not on the roster. general-purpose: {GENERAL_WHY}."
        ));
    }
    out
}

/// The note a warm chat's next message carries when its subagent rules
/// changed (nightshift backlog 293; his words: "These are the new rules.
/// Make sure you follow them. They will be enforced even if you don't").
/// Appended after the message on the wire, never the log; the layer itself
/// is rewritten at the chat's next cold moment. `layer` is the new layer's
/// whole text, tags included.
pub fn subagent_rules_update_note(layer: &str) -> String {
    // The rules' own tags go; the budget layer that follows them in the
    // same group (item 538) keeps its own.
    let body = layer
        .trim()
        .trim_start_matches("<subagent-rules>")
        .replacen("</subagent-rules>", "", 1);
    let body = body.trim();
    format!(
        "<subagent-rules-update>\n\
         The user changed this chat's subagent rules. These are the new rules; they replace \
         the <subagent-rules> section of your instructions. Follow them: Nightloom enforces \
         the limits either way.\n\n{body}\n</subagent-rules-update>"
    )
}

/// How the names in the preamble read on Claude Code — see
/// [`agent_preamble`] for why this is a note after the segments rather than
/// a second wording of them.
///
/// A [`Segment`] rather than a bare string, so it goes through the same
/// trim-on-push and blank-line join as everything else and the rendered text
/// cannot differ by a byte from what a `SystemPrompt` would have produced;
/// its own [`SegmentKind::EngineNote`] so a chat can switch it off by kind
/// like any other layer. Only `Read`, `Write` and `Edit` are named: the CLI's default
/// tool set on macOS and Linux leaves out `Glob` and `Grep` (`external`, the
/// CLI reference for `--tools`), and promising a tool the model may not have
/// is the substituted-tool failure `safe_mode` documents.
fn engine_note_segment(knowledge: Option<&KnowledgeContext>, connectors: bool) -> Segment {
    let mut text = String::from(
        "<engine-note>\n\
         On this engine the file tools are Claude Code's own: read a note with Read, write \
         or revise one with Write or Edit. Where the sections above say read_file, \
         write_file or edit_file, they mean those.",
    );
    if let Some(knowledge) = knowledge {
        let alias = crate::tools::VAULT_ALIAS;
        let dir = knowledge.dir.display();
        // Item 472: the organisers the knowledge section names are
        // Nightloom's MCP tools here.
        {
            use crate::tools::notes::{FOLDER_NAME, LIST_NAME, MOVE_NAME};
            text.push_str(&format!(
                " The knowledge base's {LIST_NAME}, {FOLDER_NAME} and {MOVE_NAME} are \
                 {}, {} and {} (ToolSearch them by those full names).",
                crate::mcp_server::mcp_name(LIST_NAME),
                crate::mcp_server::mcp_name(FOLDER_NAME),
                crate::mcp_server::mcp_name(MOVE_NAME),
            ));
        }
        text.push_str(&format!(
            " {alias} stands for the vault directory {dir}, so {alias}/<name> means the file \
             {dir}/<name>; [[name]] means {alias}/<name>.md. That directory is granted to you. \
             When you change a vault note, amend it: strike a superseded claim through with \
             the date and put the new one beside it, and never rewrite a note whole — the \
             vault is a record of what was believed when, not only of what is believed now."
        ));
    }
    // The full names, because that is what the CLI's ToolSearch resolves: a
    // Sonnet turn asked for `select:search_chats,read_chat`, found nothing,
    // and spent two turns before the prefixed name worked (nightshift
    // backlog 046 pass 2). "This project" is said out loud for the same
    // reason — the same turn searched every project when asked about one.
    // The fetch sentence names the fallback (2026-09-17, nightshift backlog
    // 125): "use fetch_page, not WebFetch" sent a whole-page read to the
    // tool that, on a site pre-rendering for crawlers, got a JavaScript
    // shell where the CLI's WebFetch got the article, and the model spent
    // two calls deducing the switch the note now states.
    text.push_str(
        " Nightloom's own tools are the MCP tools named mcp__nightloom__fetch_page, \
         mcp__nightloom__search_chats, mcp__nightloom__read_chat and \
         mcp__nightloom__remember (ToolSearch them by those full names). For the whole \
         text of a page use fetch_page (WebFetch summarises and truncates); if \
         fetch_page reports a JavaScript shell or returns only a title, use WebFetch on \
         that URL instead of retrying. To find or quote another chat use \
         search_chats then read_chat — as you would reach for a web search: not every \
         turn, but whenever the message points outside this chat (an earlier decision, \
         'as we discussed', a name you have no context for), and before asking the user \
         to repeat themselves; recent chats rank first, and search this project unless \
         asked to look wider. To leave something for memory use remember: the vault and \
         remember are the durable memory here, and Claude Code's own auto memory for this \
         folder, if you have it, is the CLI's — read it, but keep what should last in the \
         vault.",
    );
    // The limit rule (nightshift backlog 164, 2026-09-18): a subagent
    // that died on the plan's usage limit was relaunched from scratch on
    // "continue" and paid its whole search again (his screenshot: 9 calls
    // redone). Its transcript is on disk up to the moment it died, and
    // the CLI's own SendMessage continues a spawned agent by id with its
    // context intact.
    text.push_str(
        " A subagent that stopped on the usage limit ('You've hit your session limit') is \
         resumed, not relaunched: when the window has reset, continue it with SendMessage \
         by its id or name so it keeps its context; if that fails, read its transcript \
         (this session's subagents folder under ~/.claude/projects, agent-<id>.jsonl, the \
         .meta.json beside it naming the call that spawned it) and take up from its last \
         result rather than repeating the search.",
    );
    // Continue later (nightshift backlog 543, 2026-11-10; his words: "these
    // models are gonna run to like 95% and then stop working then because
    // they don't want to hit the limit"): a turn that ends on its own with
    // work left had no way to come back — a timer tool needs an approval
    // nobody is there to give and dies with the turn's process. The desktop
    // reads this line off the reply at the turn's end and sends the chat a
    // message at the time (`chatResume.ts`).
    text.push(' ');
    text.push_str(CONTINUE_LATER_NOTE);
    // Item 1289: Claude Code stops a tracked background task at 2 hours.
    text.push(' ');
    text.push_str(LONG_JOB_NOTE);
    // Item 1333: a foreground wait holds his messages until it returns.
    text.push(' ');
    text.push_str(BACKGROUND_WAIT_NOTE);
    // Sources inline (nightshift backlog 213, 2026-09-25): the CLI's
    // WebSearch result ends by telling the model to include its sources as
    // Markdown links, which it did as one list at the foot of every reply.
    // The marker below is such a link, placed where the claim is; the
    // desktop draws it as a chip and folds any foot list.
    // His account details (nightshift backlog 446, 2026-10-28): in the 429
    // run the model wrote his account email and school into a public page
    // "using details from your account" before taking them out itself.
    text.push(' ');
    text.push_str(PERSONAL_DATA_NOTE);
    text.push(' ');
    text.push_str(CITE_NOTE);
    text.push(' ');
    text.push_str(RUN_BLOCK_NOTE);
    // Item 770: a page inside a reply, and the kit it may load by name.
    text.push(' ');
    text.push_str(PAGE_NOTE);
    // Item 821: a ```mermaid or ```svg block draws as its diagram.
    text.push(' ');
    text.push_str(DIAGRAM_NOTE);
    // Item 822: the drawing toolchain (Graphviz, the draw-env) and how its
    // output reaches the reply (820's strip).
    text.push(' ');
    text.push_str(DRAW_NOTE);
    // Item 1070b: where a file it points him to goes.
    text.push(' ');
    text.push_str(FILE_NOTE);
    // Item 1261: a new email he asks for is the 1259 card's block.
    text.push(' ');
    text.push_str(DRAFT_EMAIL_NOTE);
    // Item 583: the tag rule rode only in Nightloom's own wrap-up message,
    // so a hand-off he asked for in words came back as a fenced block.
    text.push(' ');
    text.push_str(HANDOFF_NOTE);
    // Item 753: a turn-end question is one tagged block, drawn as a card —
    // last in the note (a Haiku turn ignored it mid-note, 2026-11-16).
    text.push(' ');
    text.push_str(ASK_NOTE);
    // Item 993b: a chat with his connectors names what they returned as
    // typed tags the desktop draws as links to a card. After the ask rule,
    // and so last in such a chat's note: measured 2026-11-26 on Haiku 5.5
    // (`examples/ref_tags_live.rs`), the sentence just before ASK_NOTE got
    // no tags in a main chat's reply, twice (reworded once); at the note's
    // end every item it named was tagged (993b report). A chat without
    // connectors keeps ASK_NOTE last.
    if connectors {
        text.push(' ');
        text.push_str(REF_NOTE);
    }
    text.push_str("\n</engine-note>");
    Segment::new(SegmentKind::EngineNote, "engine-note", text)
}

/// How a chat asks Nightloom to continue it later (nightshift backlog 543b):
/// a line in its reply, no tool and no permission prompt. The desktop's
/// `extractContinue` reads exactly this shape.
pub const CONTINUE_LATER_NOTE: &str = "To be continued later without the user — you are stopping with \
     work left because the plan's usage window is nearly spent, or the work has to wait for a time — end \
     your reply with a line of its own: <continue-later at=\"reset\">what to do next, in a sentence</continue-later>. \
     Nightloom then sends this chat a message at that time, unattended, and you carry on; `at` is `reset` \
     (just after the 5-hour usage window resets), `weekly` (the weekly reset), a delay such as `+45m` or \
     `+2h`, or a clock time `HH:MM`. Use it instead of CronCreate or ScheduleWakeup, which end with the turn \
     here. A turn the usage limit cuts off itself is resumed by Nightloom at the reset without it. Do not \
     write the line when the work is finished or is waiting on the user.";

/// A long job outlives Claude Code's background cap (item 1289, measured
/// 2026-12-15: a labeling rerun died at 94% when the CLI stopped its tracked
/// background command at the 2-hour timeout). In every chat's engine note, so
/// asides (which fork the chat's prompt) read it too; a change reaches a warm
/// chat only through the prompt hold.
pub const LONG_JOB_NOTE: &str = "A job expected to run past about 90 minutes is started detached \
     (`nohup … > log 2>&1 &`) and watched through its log, or run through mcp__nightloom__batch_llm \
     when it is model calls over rows, never as a tracked background task, which Claude Code stops \
     at 2 hours.";

/// A wait never holds his messages (item 1333, measured 2026-12-16 on CLI
/// 2.1.351: a message sent during a foreground `sleep 30` was taken 28.7 s
/// later, during a `run_in_background` one in 0.04 s, and the CLI woke the
/// model itself when the sleep ended). Beside [`LONG_JOB_NOTE`], so it is
/// held the same way: a warm chat reads it only through the prompt hold.
/// The brief's hook refuses the plainest cases (`agent::wait_guard`).
pub const BACKGROUND_WAIT_NOTE: &str = "A wait, poll, sleep or command expected to run over about \
     a minute (a build, a test suite, waiting on a file, a server or a job) runs with Bash's \
     run_in_background: true, or as a Monitor until-loop where that tool is offered, never as a \
     foreground Bash call, which holds every message the user sends until it returns. Then end \
     your turn or go on with other work; you are told when it finishes, and you act on the result \
     then, even when you need it before you can answer. Shorter waits stay in the foreground.";

/// Where a command for him goes (nightshift item 503): a `bash` block gets
/// a Run button whose output comes back as a message. The API engine reads
/// the same sentence at the end of [`DEFAULT_IDENTITY`], which the Claude
/// Code engine does not send.
pub const RUN_BLOCK_NOTE: &str = "A command for the user to run themselves goes in its own \
     ```bash block, one command per block: the desktop app gives that block a Run button and \
     sends you its output.";

/// A page inside a reply (nightshift item 770, 2026-11-18): the fence the
/// desktop and the phone draw as a sandboxed page (`apps/desktop/src/lib/replyPage.ts`),
/// the four kit libraries bundled in the app and their names
/// (`pageKit.ts`; a test there pins these names against this sentence),
/// and when a page is the right form rather than a picture or prose. In
/// every chat's engine note and the API engine's identity, as the Run
/// block's sentence is. ~135 words in every chat (blocker note in the
/// 770 report: his call whether that is worth its tokens): the kit is
/// useless to a model that has not been told its names.
pub const PAGE_NOTE: &str = "Pages — use one unasked whenever the answer is numbers to compare or a trend (a chart), options set against several attributes (a sortable table), a timeline, steps to walk through, or something to try (a calculator, a slider, a small simulation): write a fenced block opened with ```html page, drawn in the reply as a live, sandboxed page with no network at all. Use a saved picture file for a photo or a plot a script made, and plain text when a sentence does. Four libraries ship in the app and load by name, nothing else loads: <script src=\"kit:vega-lite\"></script> (then nightloom.chart(element, spec)), kit:mermaid (diagram in <pre class=\"mermaid\">), kit:katex ($…$ in the page is typeset), kit:three (THREE, with OrbitControls). The app's colours are CSS variables (--ink light text, --dim grey, --line faint grey, --accent amber, and --series-1 to --series-8 = amber, sky blue, green, coral red, lavender, gold, orange, grey) on a transparent ground: set no background or text colour. When your reply names a colour, name the one the page draws. Inline script and style only. A plain ```html block stays code.";

/// Diagram blocks (nightshift item 821, 2026-11-18): the two fences every
/// markdown surface draws (`apps/desktop/src/lib/diagramBlock.ts`) — Mermaid
/// from 770's kit, SVG as a sanitised picture. One sentence beside
/// [`PAGE_NOTE`], in the same places.
pub const DIAGRAM_NOTE: &str = "Diagrams — draw one unasked whenever you explain how parts connect or what happens in what order (an architecture, a data or control flow, a state machine, a call sequence, a dependency tree): a fenced ```mermaid block is drawn as its diagram in any reply or note, and a fenced ```svg block holding one <svg> element as a picture (scripts, handlers and outside links in it are stripped); for a static diagram prefer either to an ```html page. In an svg, draw lines and text in currentColor, never black, so it reads on dark themes.";

/// The drawing toolchain on his Mac (nightshift item 822, 2026-11-18):
/// Graphviz from Homebrew and the uv env `~/.nightloom/draw-env` (checked by
/// nightshift-code `bin/drawcheck`), one usage line each, and the rule that
/// makes the output show — an absolute path in the reply is what 820's
/// strip (`apps/desktop/src/lib/replyMedia.ts`) picks up, and Manim's own
/// relative `media/...` path is not. Said whether or not the tools are
/// installed: the prompt stays byte-stable for the cache, and a missing
/// tool fails loudly in the shell. In every chat's engine note and the API
/// engine's identity, beside [`DIAGRAM_NOTE`].
pub const DRAW_NOTE: &str = "Drawing tools on this Mac — use them unasked when a plot of real data, a rendered graph or a short animation shows the answer better than words: Graphviz dot (dot -Tpng g.dot -o g.png), and ~/.nightloom/draw-env/bin/python with matplotlib, seaborn, pandas, sympy, networkx and manim (~/.nightloom/draw-env/bin/manim -ql scene.py Name writes media/videos/scene/480p15/Name.mp4). Write ![caption](absolute path) where a saved picture or video should appear in the reply.";

/// Files placed in a reply (nightshift item 1070b, 2026-12-03; his words: "show notes n shit in the middle of
/// responses instead of just at the bottom"): the `![name](path)` marker for a file was one clause at the end of
/// [`DRAW_NOTE`], read as being about drawings, and no reply used it. Its own note, imperative, with an example.
/// The desktop draws the marker as the file's card (`apps/desktop/src/lib/replyFileInline.ts`). In every chat's
/// engine note and the API engine's identity, after [`DRAW_NOTE`].
pub const FILE_NOTE: &str = "Files in a reply: when you point the user to a file (a note, plan, report or document you wrote, or one to open), write ![short name](absolute path) on its own line right under the sentence about it, e.g. ![plan](/Users/me/work/plan.md). It shows there as the file's card with Open. Never gather files in a list at the end.";

/// A new email drafted for him (nightshift item 1259's card, its note from item 1261): the `<draft-email>` block
/// `apps/desktop/src/lib/draftEmail.ts` reads (to, cc, subject, from; `<version label>` inside), drawn as the G3
/// card on the Mac, in asides, on Home's strip and on the phone. The card sends nothing by itself: Save and Send
/// are his clicks, Send after its 5 s hold. Led by its trigger (item 1261: models used no widget unasked). In
/// every non-incognito chat's engine note, after [`FILE_NOTE`] and away from the line before [`ASK_NOTE`] (993b:
/// the sentence just before it was ignored); not in the API engine's identity, which has no hold yet (blocker 2698).
pub const DRAFT_EMAIL_NOTE: &str = "Email drafts: whenever the user asks you to write or draft an email, or your answer is a new email for them to send, write it as this block instead of prose, each tag on a line of its own: <draft-email to=\"…\" cc=\"…\" subject=\"…\">, then each version between <version label=\"…\"> and </version> (one version, or two or three when the tone is the choice), then </draft-email>. Plain text inside, no markdown. Nightloom draws it as a card the user edits and sends themselves; writing it sends nothing.";

/// How a turn-end question is written (nightshift item 753, 2026-11-16): one
/// tagged block, last in the reply, which the desktop and the phone draw as
/// a card with a button per answer (`apps/desktop/src/lib/askTag.ts`); a
/// click sends the answer and files it as an answered blocker. Beside the
/// hand-off rule in every chat's engine note and the API engine's identity.
pub const ASK_NOTE: &str = "Ending a turn on a question: if your reply asks the user to choose, confirm or decide anything — including a closing line such as \"Which do you want?\" — do not end on a plain-text question. End the reply with this block instead, with nothing after it:\n<ask>\nThe question, in full sentences.\n- Your default answer\n- The other answer\n</ask>\nOne question, one or two answers, your default first. Nightloom draws the block as a card whose buttons send the answer; a plain-text question gets no card.";

/// How a chat with his connectors names what they returned (nightshift
/// item 993b): an event, an email or a Drive file as a typed inline tag,
/// whose grammar is `REF_ATTRS` in `apps/desktop/src/lib/refTag.ts` (a
/// doc's `type` may be written `kind`; `id` and `src` required). The
/// desktop draws each as a link that opens its card (`RefCard.svelte`).
/// Only in the engine note of a chat whose connectors are on
/// ([`EngineLayers::connectors`]), last, after [`ASK_NOTE`] (measured on
/// Haiku: before it, no tags). The fields are the
/// tool result's own (blocker 2306); `src` is the connector's server name
/// as Home's reach lists it (`claude.ai Gmail 2117773e`), which the card
/// matches to an account.
pub const REF_NOTE: &str = "Items from a connector are written as tags: every calendar event, email or Drive file your reply names from a connector tool's result is its tag, never plain text or a bold title — inline, on one line: <event id=\"…\" src=\"…\" start=\"…\">Title</event>, <email id=\"…\" thread=\"…\" src=\"…\" from=\"…\">Subject</email>, <doc id=\"…\" src=\"…\" type=\"doc\">Name</doc>. id is the tool's own (eventId, messageId, fileId); src is the connector's name, as claude.ai Gmail 2117773e for mcp__claude_ai_Gmail_2117773e__ tools. Copy only fields the tool returned, never invent one: event cal start end rsvp where organizer link; email thread from to at gist link; doc type owner edited link. Nightloom draws each tag as a link that opens the item.";

/// Where a prompt for the next chat goes (nightshift item 583, 2026-11-10):
/// the wrap-up's own sentence (`HANDOFF_ASK`, `apps/desktop/src/lib/handoffTag.ts`)
/// as a standing rule, so a hand-off he asks for in his own words is tagged
/// too — the card, its Continue button and the thread's keep read only the
/// tag (and, since 583, a fence under a hand-off heading as a fallback).
/// In every chat's engine note and the API engine's identity, threads
/// included: the desktop's hand-off features have no off switch the prompt
/// could follow.
pub const HANDOFF_NOTE: &str = "Whenever you write a prompt for the next chat (a hand-off), put it \
     between a line holding only <handoff> and a line holding only </handoff> — plain prose, no code \
     fence, no [brackets] or placeholders; Nightloom shows it as a card with a button that starts the \
     next chat with it.";

/// What a non-incognito chat on the Claude Code engine is told about the
/// account details the CLI attaches as context (nightshift backlog 446,
/// from the 429 run: message 1 wrote his account email and "UC Irvine" into
/// a landing page's footer and About, then removed both itself). The
/// incognito chat has the stricter [`INCOGNITO_NOTE`] instead.
pub const PERSONAL_DATA_NOTE: &str = "Claude Code attaches the account's email address as \
     context: do not put it, or the user's school, employer or other personal details, into \
     files the user might publish or share (a page, a README, a commit) unless they ask for it.";

/// What an incognito chat is told (nightshift backlog 405, item 1059).
/// ~~Claude Code attaches the account's email and no flag drops it (blocker
/// 1515)~~ — since item 1059 (2026-12-01) the CLI is started with
/// [`crate::incognito::SESSION_ORIGIN`], which leaves the email out
/// (measured by request capture, 1059 report); the sentence about any
/// account detail stays as the belt to that brace, for a CLI release that
/// attaches it another way. Every read pauses for his card, so the model
/// is told to ask for exactly the one thing it needs.
pub const INCOGNITO_NOTE: &str = "This chat is incognito: the user started it so that it knows \
     nothing about them; answer as someone who knows nothing about the user. If any context \
     names an email address or an account, do not use it, repeat it or infer anything from it. \
     Every Read, Glob and Grep pauses until the user approves that one call in the window: ask \
     for exactly the file, folder or pattern you need, one at a time, and if they decline, say so \
     and go on without it. Searching or reading the user's past chats, where offered, pauses the \
     same way: one search or one chat per approval.";

/// The engine note of an incognito chat (nightshift backlog 405): the file
/// tools' mapping, the one Nightloom tool its server serves, and the cite
/// rule — no vault, no `search_chats`/`read_chat`/`remember`, no pointer
/// into `~/.claude` (refused to it anyway).
fn incognito_engine_note_segment() -> Segment {
    let text = format!(
        "<engine-note>\n\
         On this engine the file tools are Claude Code's own: read a note with Read. Where \
         the sections above say read_file, they mean Read. Nightloom's own tool is the MCP \
         tool mcp__nightloom__fetch_page (ToolSearch it by that full name). For the whole \
         text of a page use fetch_page (WebFetch summarises and truncates); if fetch_page \
         reports a JavaScript shell or returns only a title, use WebFetch on that URL instead \
         of retrying. {INCOGNITO_NOTE} {CITE_NOTE} {RUN_BLOCK_NOTE} {PAGE_NOTE} {DIAGRAM_NOTE} {DRAW_NOTE} {FILE_NOTE} {HANDOFF_NOTE} {ASK_NOTE}\n</engine-note>"
    );
    Segment::new(SegmentKind::EngineNote, "engine-note", text)
}

/// How to cite a web source (nightshift backlog 213): a marker right after
/// the sentence it supports, `[[n]](url "title")`, which the desktop draws
/// as a chip (`apps/desktop/src/lib/cite.ts`). Said on the Claude Code
/// engine in the engine note and on the API engine in `web_search`'s own
/// description, so it is present exactly where web results can be.
///
/// The wording was measured (2026-09-25, `claude -p --model haiku`, one
/// WebSearch turn each): a softer first draft ("cite it right after that
/// sentence with a marker … do not also list them at the end") gave no
/// markers and no list; this one, with MUST and a worked example, gave a
/// marker after each sourced sentence and no foot list. One sample each.
pub const CITE_NOTE: &str = "Citing web sources: every sentence that states something you got \
     from a web search or fetch MUST end with a citation marker for that source, placed right \
     after the sentence's full stop: a Markdown link whose text is the source's number in square \
     brackets and whose title is the page's title, for example: Rust 1.85 shipped the 2024 \
     edition. [[1]](https://blog.rust-lang.org/2025/02/20/Rust-1.85.0.html \"Announcing Rust \
     1.85.0\") Number sources in the order you first cite them and reuse the number for the same \
     page. These inline markers are how you include your sources as Markdown hyperlinks; do not \
     add a list of sources at the end.";

pub fn identity_segment() -> Segment {
    Segment::new(SegmentKind::Identity, "identity", DEFAULT_IDENTITY)
}

/// Stable facts about the host.
///
/// NO CLOCK, NO DATE, NO TIME may ever be added here: this segment must be
/// byte-identical across every turn of a session or it defeats prompt
/// caching. That is the entire reason the environment is split between this
/// segment and the per-turn sidecar — time-varying context goes there.
pub fn environment_segment(cwd: &Path) -> Segment {
    let mut lines = vec![
        format!("cwd: {}", cwd.display()),
        format!("os: {} ({})", std::env::consts::OS, std::env::consts::ARCH),
    ];
    lines.push(format!("shell: {}", tool_shell()));
    if let Some(git) = find_git_repo(cwd) {
        lines.push(format!("git repo: {}", git.root.display()));
        if let Some(branch) = git.branch {
            lines.push(format!("git branch: {branch}"));
        }
    }

    let text = format!("<environment>\n{}\n</environment>", lines.join("\n"));
    Segment::new(SegmentKind::Environment, "environment", text)
}

/// The shell the `bash` tool runs a command in — deliberately **not** the one
/// the user launched from.
///
/// This read the launching terminal before, off `PSModulePath` on Windows and
/// `$SHELL` elsewhere, and that is a fact the model cannot act on: it never
/// touches the user's terminal, only the one `tools::shell` spawns. A live
/// session read `shell: powershell` here, opened with `Get-ChildItem`, and
/// spent two rounds discovering it had been handed cmd.exe — the environment
/// segment is the model's environment, and describing somebody else's is
/// worse than saying nothing. `$SHELL` was the same lie more quietly on Unix,
/// naming zsh or fish where `sh -c` is what runs.
///
/// It names the invocation as well as the binary, because "cmd.exe" alone
/// still leaves the quoting and builtin rules to be guessed at.
fn tool_shell() -> &'static str {
    if cfg!(windows) {
        "cmd.exe (your `bash` tool runs `cmd /C <command>`)"
    } else {
        "sh (your `bash` tool runs `sh -c <command>`)"
    }
}

struct GitInfo {
    root: PathBuf,
    /// `None` when the checkout is detached, or when `.git` is a worktree
    /// pointer file we deliberately don't chase.
    branch: Option<String>,
}

/// Locate the enclosing repository without shelling out to `git` — spawning a
/// process to read two files would be slower and could hang.
fn find_git_repo(cwd: &Path) -> Option<GitInfo> {
    for dir in cwd.ancestors() {
        let dot_git = dir.join(".git");
        if !dot_git.exists() {
            continue;
        }
        // In a linked worktree `.git` is a file holding `gitdir: <path>`.
        // Knowing we're in a repo is enough; the branch stays unknown.
        let branch = dot_git
            .is_dir()
            .then(|| std::fs::read_to_string(dot_git.join("HEAD")).ok())
            .flatten()
            .and_then(|head| parse_head(&head));
        return Some(GitInfo {
            root: dir.to_path_buf(),
            branch,
        });
    }
    None
}

/// `.git/HEAD` is either `ref: refs/heads/<branch>` or a bare sha (detached).
fn parse_head(head: &str) -> Option<String> {
    let head = head.trim();
    let reference = head.strip_prefix("ref:")?.trim();
    let branch = reference.strip_prefix("refs/heads/").unwrap_or(reference);
    (!branch.is_empty()).then(|| branch.to_string())
}

/// Every `AGENTS.md` from the filesystem root down to `cwd`, outermost-first.
///
/// The walk deliberately does **not** stop at the repository root. Stopping
/// there assumes the only instructions that can apply are ones committed to
/// this project, and that is the wrong assumption in the two places people
/// actually put them: a `~/dev/AGENTS.md` covering every checkout under it,
/// and a machine-wide file at the top of the drive. Those are not "some
/// unrelated tree the repo happens to sit in" — they are the layers a user
/// wrote precisely so they would not have to repeat themselves per repo.
///
/// Outermost-first because the order is a precedence ladder: each file reads
/// as refining the ones above it, so the closest to `cwd` — the most specific
/// — is the one the model sees last and weighs most.
///
/// Every level is a `stat` on a path that usually does not exist, which is
/// the cost of the whole walk; even a deeply nested path is a few dozen.
pub fn project_instruction_segments(cwd: &Path) -> Vec<Segment> {
    let mut found: Vec<Segment> = Vec::new();

    for dir in cwd.ancestors() {
        let path = dir.join(INSTRUCTION_FILE);
        let Some(content) = read_capped(&path) else {
            continue;
        };
        let display = path.display();
        let text = format!(
            "<project-instructions path=\"{display}\">\n{content}\n</project-instructions>"
        );
        found.push(Segment::new(
            SegmentKind::ProjectInstructions,
            display.to_string(),
            text,
        ));
    }

    // `ancestors()` walks innermost-first; the most specific file must land
    // last so it reads as refining the ones above it.
    found.reverse();
    found
}

/// A chat's own project instructions, standing in for the whole walk: one
/// segment, the same tag the files get but without a `path` — the text is
/// the chat's, and naming a file it is not the contents of would be a lie
/// the model might act on.
fn project_instructions_segment_from(body: &str) -> Segment {
    let content = truncate(body.to_string());
    Segment::new(
        SegmentKind::ProjectInstructions,
        "project-instructions",
        format!("<project-instructions>\n{content}\n</project-instructions>"),
    )
}

/// What an editable layer reads from disk, as a body a user could edit:
/// the seed for a chat's own text before it has one. The same reads the
/// prompt makes — `read_capped` on the same paths — rather than the
/// segment's text with its wrapper stripped, which would be a second parser
/// for a string this process rendered a moment ago. For the project walk
/// the files are joined with a blank line, outermost first, the order the
/// model reads them in; the override replaces the walk as one text. `None`
/// when nothing is on disk, or for a kind that is not editable.
pub fn layer_source(kind: SegmentKind, model: Option<&str>, cwd: &Path) -> Option<String> {
    match kind {
        SegmentKind::UserMemory => read_capped(&user_instruction_path()?),
        SegmentKind::ModelInstructions => {
            let model = model?.trim();
            if model.is_empty() {
                return None;
            }
            read_capped(&model_instruction_path(model)?)
        }
        SegmentKind::ChatInstructions => read_capped(&chat_instruction_path()?),
        SegmentKind::Practices => read_capped(&practices_path()?),
        SegmentKind::ProjectInstructions => {
            let mut bodies: Vec<String> = Vec::new();
            for dir in cwd.ancestors() {
                if let Some(content) = read_capped(&dir.join(INSTRUCTION_FILE)) {
                    bodies.push(content.trim().to_string());
                }
            }
            if bodies.is_empty() {
                return None;
            }
            bodies.reverse();
            Some(bodies.join("\n\n"))
        }
        _ => None,
    }
}

/// The user's own `AGENTS.md`, from `~/.nightloom/`.
///
/// First in the ladder and outside the walk, because it is the one layer that
/// is about the *user* rather than about a location on disk: it applies
/// wherever they are working, including outside any tree they own. Everything
/// the directory walk finds is read as refining it.
pub fn user_memory_segment() -> Option<Segment> {
    let content = read_capped(&user_instruction_path()?)?;
    Some(user_memory_segment_from(&content))
}

/// The memory segment around a given body — the file's, or a chat's own
/// text in its place. One function for both so the wrapper cannot drift.
fn user_memory_segment_from(body: &str) -> Segment {
    let content = truncate(body.to_string());
    Segment::new(
        SegmentKind::UserMemory,
        "user-memory",
        format!("<user-instructions>\n{content}\n</user-instructions>"),
    )
}

/// Where [`user_memory_segment`] reads from, exposed so a shell can name the
/// file in a "nothing found" message rather than leaving the user guessing.
pub fn user_instruction_path() -> Option<PathBuf> {
    Some(crate::project::config_dir()?.join(INSTRUCTION_FILE))
}

/// The folder under the config dir holding one instruction file per model.
const MODELS_DIR: &str = "models";

/// The model's own standing instructions, from `~/.nightloom/models/<id>.md`.
///
/// Between user memory and the project's rules in the ladder, because it is
/// about the user and not the folder — the same argument that puts memory
/// first — but narrower than memory: it is what they want of *this* model
/// and no other. The file is read whole under the same cap as `AGENTS.md`,
/// and named in the tag so the Context view says which model's it is. A
/// missing or empty file is the normal state and emits nothing, so a model
/// with no file costs no prompt at all; emptying the file is how the layer
/// is switched off, which the desktop's editor relies on.
///
/// The id is looked up exactly as the shell sent it and nowhere else. On
/// the Claude Code engine that is the alias (`opus`, `sonnet`) rather than
/// the dated id the CLI resolves it to, which arrives on the first turn —
/// after the prompt is built once for the session. So on that engine the
/// file is named after the alias. [`model_instruction_path`] is the one
/// place that mapping lives, so a later pass that wants to try the resolved
/// id as well has one function to extend.
pub fn model_instructions_segment(model: &str) -> Option<Segment> {
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    let content = read_capped(&model_instruction_path(model)?)?;
    model_instructions_segment_from(model, &content)
}

/// The model's segment around a given body — the file's, or a chat's own
/// text in its place. `None` for a blank model id, as the file lookup is,
/// so the two agree on what "no model" means.
fn model_instructions_segment_from(model: &str, body: &str) -> Option<Segment> {
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    let content = truncate(body.to_string());
    Some(Segment::new(
        SegmentKind::ModelInstructions,
        "model-instructions",
        format!("<model-instructions model=\"{model}\">\n{content}\n</model-instructions>"),
    ))
}

/// Where [`model_instructions_segment`] reads a model's file from — the one
/// lookup, exposed so a shell can list the folder and name the file it will
/// create.
pub fn model_instruction_path(model: &str) -> Option<PathBuf> {
    Some(model_instructions_dir()?.join(model_instruction_file(model)))
}

/// `~/.nightloom/models/`, exposed for the same reason as
/// [`user_instruction_path`].
pub fn model_instructions_dir() -> Option<PathBuf> {
    Some(crate::project::config_dir()?.join(MODELS_DIR))
}

/// The file name a model id gets: the id itself plus `.md`, with `/` — which
/// ids on the hosted routers carry (`deepseek/deepseek-v4-flash`) — written
/// as `__`, so the id stays one file in one folder rather than a folder with
/// a file in it. Nothing else is rewritten: a `:` is a legal file name here.
pub fn model_instruction_file(model: &str) -> String {
    format!("{}.md", model.trim().replace('/', "__"))
}

/// The one file the Chat instructions layer reads, in the config dir.
const CHAT_INSTRUCTION_FILE: &str = "CHAT.md";

/// The folder a *Chat* runs in — `~/.nightloom/chat/`, created empty on
/// first use and never written to by Nightloom.
const CHAT_DIR: &str = "chat";

/// How a Chat talks, from `~/.nightloom/CHAT.md` (nightshift backlog 102).
///
/// One file for the kind, beside the user's `AGENTS.md` and the `models/`
/// folder: it is standing text about the user — how they want a
/// conversation, as against a build, to go — and not about a folder or a
/// model. Read whole under the same cap as the rest; a missing or empty
/// file is the normal state and emits nothing, so a Chat with no file
/// costs no prompt. On the subscription engine it is appended after the
/// CLI's own prompt, which stays underneath (`--bare` would drop the
/// login with it, measured 2026-09-14) — claude.ai-like *on top of* Claude
/// Code, not instead of it.
pub fn chat_instructions_segment() -> Option<Segment> {
    let content = read_capped(&chat_instruction_path()?)?;
    Some(chat_instructions_segment_from(&content))
}

/// The Chat segment around a given body — the file's, or a chat's own text
/// in its place. One function for both so the wrapper cannot drift.
fn chat_instructions_segment_from(body: &str) -> Segment {
    let content = truncate(body.to_string());
    Segment::new(
        SegmentKind::ChatInstructions,
        "chat-instructions",
        format!("<chat-instructions>\n{content}\n</chat-instructions>"),
    )
}

/// Where [`chat_instructions_segment`] reads from, exposed so a shell can
/// name the file it edits.
pub fn chat_instruction_path() -> Option<PathBuf> {
    Some(crate::project::config_dir()?.join(CHAT_INSTRUCTION_FILE))
}

/// The neutral, empty directory a Chat is rooted in — `~/.nightloom/chat/`
/// (nightshift backlog 102). A Chat has no working folder: an unfiled
/// chat used to run in whatever directory the app was launched from,
/// which was accidental, and a Chat in a project must not read the
/// project's tree as its own. One fixed directory rather than a fresh
/// temporary one per chat because the CLI keeps its session files per
/// cwd, and `--resume` on the next turn has to find them where the last
/// turn left them. Created here so the caller can hand it to a process as
/// a cwd that exists; `None` on a machine with no config directory, where
/// the caller falls back as it always did.
pub fn chat_dir() -> Option<PathBuf> {
    let dir = crate::project::config_dir()?.join(CHAT_DIR);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// The practices layer's file, under the practices folder.
const PRACTICES_DIR: &str = "practices";
const PRACTICES_FILE: &str = "nightloom-chat.md";
/// His Settings switch for the layer, in the config dir: `{"on": false}`
/// turns it off for every chat; no file is on.
const PRACTICES_SWITCH_FILE: &str = "practices-layer.json";

/// How he works, for every chat (nightshift item 738): his practices
/// file's chat-sized layer, `~/.claude/practices/nightloom-chat.md`.
///
/// Read from the practices folder rather than copied into the config dir:
/// that repo owns the text and keeps it in step with practices.md
/// (`bin/chatlayer.py check`), so a copy would drift where nothing checks
/// it. A missing or empty file emits nothing — a machine without the
/// practices repo costs no prompt. Not editable per chat: the file is
/// re-worded in its repo, not in a chat.
pub fn practices_segment() -> Option<Segment> {
    let content = read_capped(&practices_path()?)?;
    if content.trim().is_empty() {
        return None;
    }
    Some(practices_segment_from(&content))
}

/// The practices segment around a given body. One function for the file
/// and the tests so the wrapper cannot drift.
pub fn practices_segment_from(body: &str) -> Segment {
    let content = truncate(body.trim().to_string());
    Segment::new(
        SegmentKind::Practices,
        "practices",
        format!("<practices>\n{content}\n</practices>"),
    )
}

/// Where [`practices_segment`] reads from: `~/.claude/practices/nightloom-chat.md`.
pub fn practices_path() -> Option<PathBuf> {
    Some(
        crate::usage::claude_dir()?
            .join(PRACTICES_DIR)
            .join(PRACTICES_FILE),
    )
}

/// His Settings switch for the practices layer (item 738): on unless the
/// config dir's switch file says `"on": false`.
pub fn practices_layer_on() -> bool {
    crate::project::config_dir().is_none_or(|dir| practices_layer_on_in(&dir))
}

/// [`practices_layer_on`] against a given config dir.
pub fn practices_layer_on_in(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(PRACTICES_SWITCH_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("on").and_then(serde_json::Value::as_bool))
        .unwrap_or(true)
}

/// Record his Settings switch for the practices layer in `dir`.
pub fn save_practices_layer(dir: &Path, on: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join(PRACTICES_SWITCH_FILE),
        serde_json::json!({ "on": on }).to_string(),
    )
}

/// Whether Claude Code, run in `cwd`, already loads the full practices
/// file: an `@…/practices/practices.md` import line in `~/.claude/CLAUDE.md`
/// or in a `CLAUDE.md` / `CLAUDE.local.md` of `cwd` or a folder above it.
/// There the chat-sized layer would be a second, shorter copy of rules the
/// model already reads, so the Claude Code shell leaves it out. Direct
/// imports only: a practices file reached through a chain of imports is
/// not seen, and the layer is sent (a duplicate, never a gap).
pub fn practices_imported(cwd: &Path) -> bool {
    let home = crate::usage::claude_dir().map(|d| d.join("CLAUDE.md"));
    practices_imported_in(cwd, home.as_deref())
}

/// [`practices_imported`] with the user-level file given.
pub fn practices_imported_in(cwd: &Path, user_file: Option<&Path>) -> bool {
    let imports = |path: &Path| {
        std::fs::read_to_string(path).is_ok_and(|text| {
            text.lines().any(|l| {
                let l = l.trim();
                l.starts_with('@') && l.contains("practices/practices.md")
            })
        })
    };
    if user_file.is_some_and(imports) {
        return true;
    }
    cwd.ancestors().any(|dir| {
        ["CLAUDE.md", "CLAUDE.local.md"]
            .iter()
            .any(|name| imports(&dir.join(name)))
    })
}

/// An index of the project's shared notes — the state every conversation in
/// this project starts from.
///
/// **The index, not the contents.** Inlining the notes would put an unbounded
/// pile of text in the one place that must stay small, and would make the
/// facility worse the more it was used. An index plus the file tools costs one
/// `read_file` for the note that turns out to matter, and nothing for the ones
/// that don't.
///
/// It belongs here rather than in the sidecar because it is stable for the
/// life of a `Chat`: assembled once, cached once, read free on every later
/// turn. The consequence, and it is the right trade, is that a note the model
/// writes mid-session is not reflected in the index until the next `Chat` —
/// the model has just written it, and `list_dir` answers if it forgets.
///
/// Always a segment, never `None`, even for an empty docspace: a facility the
/// model is not told about is a facility nobody uses, and the empty case is
/// where saying what it is for matters most.
///
/// **What it says about the path is load-bearing, and it was wrong for
/// thirteen commits.** The docspace spent one commit at `~/.nightloom`, and
/// this segment told the model the directory was outside the workspace and to
/// give the absolute path. Moving it back to `<workspace>/.agents` left that
/// sentence behind, and nothing failed: the model does as it is told, an
/// absolute path inside the root resolves like any other, and every call
/// succeeds. What was lost is the reason the docspace sits inside the tree at
/// all — a model told the notes are somewhere else has no reason to
/// expect `grep` or `glob` to reach them, and will not look. A prompt that is
/// wrong in a direction nothing errors on is the expensive kind.
pub fn project_notes_segment(project: &ProjectContext) -> Segment {
    let mut notes = crate::project::list_notes(&project.notes_dir);
    let name = &project.name;
    let dir = project.notes_dir.display();
    // The path the model should actually type. The docspace is a directory
    // inside the workspace, so its final component *is* its path relative to
    // the root every file tool already resolves against.
    let rel = project
        .notes_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| project.notes_dir.display().to_string());

    let mut text = format!(
        "<project-notes project=\"{name}\" dir=\"{dir}\">
"
    );
    text.push_str(&format!(
        "Shared notes for this project. Every conversation in it sees this index, and \
         anything written here reaches later conversations — this is where to leave \
         something for your next self.\n\n\
         A note is at {rel}/<name>, inside the workspace: read_file, write_file / edit_file, \
         grep and glob reach it. Only this index is loaded; the contents are not.\n\n\
         Worth writing down: a task list that outlives one conversation, a decision and \
         why it was made, a map of something that took real work to figure out. Not worth \
         writing down: anything already obvious from the code, or a summary of what you \
         just said. Correct a stale note in that note, not in a second note beside it: \
         strike the old claim through with the date and put the new claim next to it — \
         a wrong note costs more than a missing one.\n"
    ));
    if notes.is_empty() {
        text.push_str(
            "
The notes directory is currently empty.
",
        );
    } else {
        // Backlog 217: capped — past `LIST_NAME_CAP` names or
        // `LIST_TOKEN_CAP` tokens of listing the rest is one line with an
        // exact count, and the tools list it. Item 1076: by name, with no
        // sizes, so the listing changes only when a note is added, removed
        // or retitled — never on an edit. Recency order and sizes moved
        // every byte of this block on each note edit, and a changed block
        // here is a whole-history cache miss (7 misses, $9.04, 2026-11-19 to
        // 2026-12-01). What was edited lately rides in the turn instead
        // (`layer_note::recent_line`).
        notes.sort_by(|a, b| a.name.cmp(&b.name));
        let total = crate::project::note_counts(&project.notes_dir)
            .0
            .values()
            .sum::<usize>()
            .max(notes.len());
        let lines: Vec<String> = notes.iter().map(|note| note_entry("", note)).collect();
        let shown = capped_count(&lines);
        text.push_str("\nNotes now, by name:\n");
        for line in &lines[..shown] {
            text.push_str(line);
        }
        if shown < total {
            text.push_str(&more_line(total - shown));
        }
        text.push_str(&not_text_note(&notes[..shown], Some(&rel)));
    }
    text.push_str(&thread_conclusions(&project.notes_dir, &rel));
    text.push_str("</project-notes>");

    Segment::new(SegmentKind::ProjectNotes, "project-notes", text)
}

/// How many bytes of `memory/threads.md` ride in the start layer (item
/// 1047). VG's three threads render ~5.9 KB; past the cap whole thread
/// sections are kept up to it and the rest is one pointer line.
pub const THREAD_CONCLUSIONS_CAP: usize = 12 * 1024;

/// The thread lift's headline index (`memory/threads.md`, item 1038),
/// inlined after the notes listing — item 1047's measured arm A
/// (2026-12-02): as a listed note it was opened in 0 of 20 fresh chats;
/// inlined here, 6 of 10 chats went on to the thread ledger and 6 of 10
/// ledger-only questions were answered right against 4 of 10 without it.
///
/// Empty when the file is absent or blank (the lift is off or has not run),
/// so projects without it read exactly as before. It changes only when the
/// lift rewrites the file (at most once a day), and then this segment, like
/// any listing change, costs one cache write on a chat's next connect.
fn thread_conclusions(notes_dir: &Path, rel: &str) -> String {
    let path = notes_dir
        .join(crate::project::MEMORY_DIR)
        .join(crate::lift::THREADS_NOTE);
    let Ok(body) = std::fs::read_to_string(&path) else {
        return String::new();
    };
    let body = body.trim();
    if body.is_empty() {
        return String::new();
    }
    let file = format!(
        "{rel}/{}/{}",
        crate::project::MEMORY_DIR,
        crate::lift::THREADS_NOTE
    );
    let shown = if body.len() <= THREAD_CONCLUSIONS_CAP {
        body.to_string()
    } else {
        // Cut at the last thread section that fits, never mid-section; the
        // header before the first section always stays.
        let mut end = THREAD_CONCLUSIONS_CAP;
        while !body.is_char_boundary(end) {
            end -= 1;
        }
        let cut = body[..end].rfind("\n## ").unwrap_or(end);
        format!(
            "{}\n\n(More threads in {file}; read it for the rest.)",
            body[..cut].trim_end()
        )
    };
    format!("\n<thread-conclusions file=\"{file}\">\n{shown}\n</thread-conclusions>\n")
}

/// How many bytes of *listing* the vault index may occupy.
///
/// The docspace has no such limit and does not need one: it is a handful of
/// files about one folder, and every one of them is relevant to the chat that
/// is open. A vault is neither. It is meant to grow for years, and an index
/// that grew with it would make the facility worse the more it was used —
/// paying more prompt on every turn of every chat to list notes that have
/// nothing to do with the question. So the listing is capped and the rest is
/// reachable by search, which is the trade the docspace makes about note
/// *contents* applied one level up.
const VAULT_INDEX_BUDGET: usize = 4 * 1024;

/// Past this many names a list in the prompt stops (backlog 217, his "#1:
/// yeah that sounds good" to ~60 names / ~1,500 tokens): the rest are one
/// `list_dir`, `glob` or `grep` away, and every turn of every chat pays for
/// the names it lists.
pub const LIST_NAME_CAP: usize = 60;
/// Past this many estimated tokens of listing a list stops, whichever of
/// the two caps binds first.
pub const LIST_TOKEN_CAP: u64 = 1_500;

/// How many of `lines`, in order, fit both caps. The first line always
/// fits, so a non-empty list never renders as nothing.
fn capped_count(lines: &[String]) -> usize {
    let mut tokens = 0u64;
    let mut shown = 0usize;
    for line in lines {
        let cost = nightloom_core::estimate_tokens(line);
        if shown >= LIST_NAME_CAP || (shown > 0 && tokens + cost > LIST_TOKEN_CAP) {
            break;
        }
        tokens += cost;
        shown += 1;
    }
    shown
}

/// The line that stands for what a capped list left out.
fn more_line(more: usize) -> String {
    format!("  …and {more} more (use the tools to list them)\n")
}

/// The knowledge vault: an index of what the user knows.
///
/// The same shape as [`project_notes_segment`] and for the same reasons — the
/// index and never the contents, a segment rather than a sidecar part because
/// it is stable for the life of a `Chat` and so is written to the cache once
/// and read free afterwards, and emitted even when empty because a facility
/// the model was never told about is one nobody uses.
///
/// Three things it says earn their tokens:
///
/// * **`@kb/<name>` is the path.** The vault is outside the workspace, so
///   `Root` reaches it by alias; a model that does not know the alias has no
///   way to open a note it can see in the index.
/// * **`[[name]]` means `@kb/<name>.md`.** Links are the point of a vault, and
///   a model that reads one as decoration will not follow it.
/// * **What belongs here versus the docspace.** This is the sentence that
///   keeps the two stores from collapsing into one. Without it, "shared notes"
///   and "knowledge" are two folders with indistinguishable descriptions, and
///   the model will write to whichever it saw last — at which point neither is
///   trustworthy, because neither is reliably about what it claims.
///
/// **Grouped by folder, by name within each** (item 1076, 2026-12-02; it
/// was most recently edited first within each until then, and the recency
/// argument below is kept as history — recency now rides in the turn,
/// `layer_note::recent_line`, because an order that moves with every edit
/// rewrote this cached block on each one), with an
/// exact count beside every folder — and this is the shape rather than one
/// flat recency list because a flat list stops being true at scale while a
/// map does not. Run the arithmetic: an entry is ~55 bytes, so 4 KiB lists
/// about 75 notes. Against a vault of 2,000 that is 4%, and there is no
/// version of "list more" that fixes it — the proposal to add a first-line
/// snippet to each entry takes it to ~130 bytes, so *four times* the budget
/// would list 6% instead of 4%. Both designs fail at that size; what separates
/// them is that a flat 4% still *reads* like a catalogue, and a model that
/// finds no hit in one concludes the vault does not cover the subject. A
/// folder line with a count cannot mislead that way however hard it is cut,
/// and grouping is not merely cheap but **negative** cost: the repeated path
/// prefix is factored out of every line beneath it.
///
/// Recency survives *within* a folder and is deliberately no longer the
/// top-level order. It is a good proxy for "what am I working on" and a poor
/// one for "what does a stranger need to see", and this index is read by a
/// stranger at the start of every chat: in a vault, unedited means **settled**
/// rather than stale, so a decision that is supposed to never change again
/// sorts below a typo fix in an archived note. The original objection to name
/// order was that it makes the end of the alphabet the part nobody sees — that
/// objection was about *hiding*, and an exact count per folder hides nothing.
/// Budget is handed out **round-robin across folders** for the same reason, so
/// every folder shows one note before any folder shows five.
///
/// Past the cap the index **leads with the fact that it is a sample** rather
/// than appending a footnote to a listing that already read as authoritative.
/// The count and the way to search were there before and were in the wrong
/// place: underneath ~75 plausible-looking entries, which is precisely where a
/// reader who has stopped looking will not reach.
///
/// Two limits sit under this and they are not the same one. The **byte
/// budget** decides how much of the listing survives, and is what round-robin
/// divides. [`crate::project::list_notes`]'s own cap decides how many notes
/// were ever materialized, stopping mid-walk in filesystem order — so past it
/// there are folders with nothing to list, whatever the budget says. That is
/// why the counts come from [`crate::project::note_counts`] and not from the
/// listing: the map stays true above both limits (`zzz/ (3 notes, 0 shown)`),
/// and only the sample beneath it thins out.
///
/// Deliberately **no link counts per note**, though the data is there — it
/// would mean reading every note in full at assembly, where listing costs a
/// stat and a 512-byte probe. Re-examined and kept: asked to justify the field,
/// a model instead recovered the entire link structure of a test vault with one
/// `grep` mid-conversation. That is the whole case — a per-turn cost paid by
/// the one chat that needs it beats a per-chat prompt cost paid by every chat
/// that does not.
pub fn knowledge_segment(knowledge: &KnowledgeContext) -> Segment {
    // Item 1076: by name, never by recency — see `project_notes_segment`.
    let mut notes = crate::project::list_notes(&knowledge.dir);
    notes.sort_by(|a, b| a.name.cmp(&b.name));
    let dir = knowledge.dir.display();
    let alias = crate::tools::VAULT_ALIAS;

    let mut text = format!("<knowledge dir=\"{dir}\">\n");
    text.push_str(&format!(
        "The user's own knowledge base — what *they* know, kept across every project and \
         available in every conversation, including ones with no project open. It is theirs \
         rather than yours: treat what is written here as something they rely on, revise \
         carefully, and say when you have changed something.\n\n\
         A note is at {alias}/<name>: the vault is outside the workspace and the file tools \
         address it by that prefix — read_file, write_file / edit_file, and glob or grep with \
         path \"{alias}\" to search it. Only this index is loaded; the contents are not.\n\n\
         Notes link to each other with [[name]], which means {alias}/<name>.md. Follow one by \
         reading that path. Writing [[name]] for a note that does not exist yet is normal — it \
         is how the user plans one.\n\n\
         What belongs here: something that stays true after this folder is closed — a decision \
         and why it was made, a person, a technique, a conclusion reached the hard way, a \
         standing preference. What does not: anything about the code in front of you, which \
         goes in the project's own notes instead. The distinction is the whole value of having \
         both, so put a note where it belongs rather than where it is convenient.\n"
    ));
    // Item 472 (his ask on 457: could he ask Claude to organise a heap of
    // notes): the organisers, by the names the API engine calls them; the
    // Claude Code engine's note maps them to their MCP names.
    text.push('\n');
    text.push_str(&crate::tools::notes::prompt_sentence(|n| n.to_string()));
    text.push('\n');

    if notes.is_empty() {
        text.push_str("\nThe knowledge base is currently empty.\n");
    } else {
        // `BTreeMap` for the folder order, so the *shape* of the vault is
        // stable between chats and only the notes inside a folder reorder as
        // they are edited. The root's empty prefix sorts first for free.
        //
        // Seeded from `note_counts` rather than from the listing, so a folder
        // the listing never reached is still on the map with a true count.
        // `list_notes` stops mid-walk at its own cap, which makes its length
        // and its folder set both smaller than the vault's.
        let (counts, exhaustive) = crate::project::note_counts(&knowledge.dir);
        let mut by_folder: BTreeMap<&str, Vec<&crate::project::Note>> = BTreeMap::new();
        for prefix in counts.keys() {
            by_folder.entry(prefix.as_str()).or_default();
        }
        for note in &notes {
            let prefix = match note.name.rfind('/') {
                Some(cut) => &note.name[..=cut],
                None => "",
            };
            by_folder.entry(prefix).or_default().push(note);
        }
        let folders: Vec<(&str, Vec<&crate::project::Note>)> = by_folder.into_iter().collect();
        let held = |prefix: &str, listed: usize| counts.get(prefix).copied().unwrap_or(listed);
        let total: usize = counts.values().sum::<usize>().max(notes.len());

        // Folder headers are reserved before any note is listed: they are the
        // map, and a map with folders missing is the failure this shape exists
        // to avoid. Reserved at the *cut* spelling, which is the longer of the
        // two, so the budget can only be undershot.
        let mut used: usize = folders
            .iter()
            .filter(|(prefix, _)| !prefix.is_empty())
            .map(|(prefix, group)| folder_header(prefix, held(prefix, group.len()), 0).len())
            .sum();

        // Round-robin, so a folder late in the alphabet is not starved by one
        // early in it. A refused line does not end the walk, but it does not
        // advance its folder's cursor either: the same entry is offered again
        // next pass and the folder makes no further progress, while the other
        // folders carry on until every one of them is stuck. Wanted both ways
        // — the budget is spent by the time anything is refused, so scanning
        // ahead for a shorter note would buy a line or two at the cost of
        // listing a folder out of recency order, which is the one ordering
        // that makes a truncated listing worth reading.
        let mut shown = vec![0usize; folders.len()];
        let mut total_shown = 0usize;
        loop {
            let mut progressed = false;
            for (i, (prefix, group)) in folders.iter().enumerate() {
                let Some(note) = group.get(shown[i]) else {
                    continue;
                };
                // Backlog 217: the name cap binds here too, whatever the
                // byte budget has left.
                if total_shown >= LIST_NAME_CAP {
                    break;
                }
                let line = note_entry(prefix, note);
                if used + line.len() > VAULT_INDEX_BUDGET && total_shown > 0 {
                    continue;
                }
                used += line.len();
                shown[i] += 1;
                total_shown += 1;
                progressed = true;
            }
            if !progressed {
                break;
            }
        }

        if total_shown < total {
            // "over N" rather than a bare number when the counting walk hit
            // its own ceiling: a floor stated as a floor is usable, and the
            // one thing this sentence must never do is understate the vault
            // while sounding exact.
            let scale = if exhaustive {
                format!("{total} notes")
            } else {
                format!("over {total} notes")
            };
            text.push_str(&format!(
                "\nThe vault holds {scale}. What follows is a sample of {total_shown} of them \
                 and not the whole vault: the count beside each folder is exact, the listing \
                 under it is not. To reach anything not listed, glob \"{alias}/**\" or grep \
                 with path \"{alias}\" — do that before concluding the vault is silent on \
                 something.\n\n"
            ));
        } else {
            text.push_str("\nNotes, by folder, by name within each:\n");
        }
        // Said rather than left to convention. The folder prefix is factored
        // out of the lines beneath it, which is where the grouping pays for
        // itself, and the cost of that is one composition step the model has
        // to make: `async.md` under `rust/` is a note whose name is
        // `rust/async.md`. Ten words is cheap against a wrong path.
        if folders.iter().any(|(prefix, _)| !prefix.is_empty()) {
            text.push_str(&format!(
                "A note's name is its folder plus the line beneath it — async.md listed under \
                 rust/ is {alias}/rust/async.md.\n"
            ));
        }

        for (i, (prefix, group)) in folders.iter().enumerate() {
            let in_folder = held(prefix, group.len());
            if !prefix.is_empty() {
                text.push_str(&folder_header(prefix, in_folder, shown[i]));
            }
            for note in group.iter().take(shown[i]) {
                text.push_str(&note_entry(prefix, note));
            }
            // The root has no header to carry its count, so a cut there would
            // otherwise be the one omission this format does not admit to.
            if prefix.is_empty() && shown[i] < in_folder {
                text.push_str(&format!(
                    "  … {} more at the vault root, not listed\n",
                    in_folder - shown[i]
                ));
            }
        }
    }
    text.push_str(&not_text_note(&notes, None));
    text.push_str("</knowledge>");

    Segment::new(SegmentKind::Knowledge, "knowledge", text)
}

/// `  people/ (34 notes, 6 shown)` — exact whatever the budget did to the
/// listing beneath it, which is the whole reason a folder line is worth more
/// than the six entries it displaces.
fn folder_header(prefix: &str, total: usize, shown: usize) -> String {
    let notes = if total == 1 { "note" } else { "notes" };
    if shown < total {
        format!("  {prefix} ({total} {notes}, {shown} shown)\n")
    } else {
        format!("  {prefix} ({total} {notes})\n")
    }
}

/// One note, with its folder factored out — `people/rowan-vasquez.md` under
/// `people/` is listed as `rowan-vasquez.md`. The saving is why grouping costs
/// less than the flat list it replaces rather than more.
///
/// No size (item 1076): a size moves with every edit, and this line sits in
/// the cached system prompt, so one appended sentence in one note made the
/// next request re-write the chat's whole history at full price.
fn note_entry(prefix: &str, note: &crate::project::Note) -> String {
    let base = &note.name[prefix.len()..];
    let indent = if prefix.is_empty() { "  " } else { "    " };
    match (&note.kind, &note.summary) {
        // Not text (backlog 307): name and kind, never its bytes.
        (Some(kind), _) => format!("{indent}{base} ({kind}) — not text\n"),
        (None, Some(summary)) => format!("{indent}{base} — {summary}\n"),
        (None, None) => format!("{indent}{base}\n"),
    }
}

/// Said once under a listing that holds a non-text file (backlog 307): what
/// "not text" means for reading it. Empty when every file listed is text, so
/// a folder of notes reads exactly as it did.
///
/// `dir`, for the project's docspace (item 306): the folder the listed names
/// are inside, said with a worked path — a live Haiku turn read a kept PDF
/// at `files/x.pdf` beside the workspace's root, missing the `.agents/`.
fn not_text_note(notes: &[crate::project::Note], dir: Option<&str>) -> String {
    let Some(first) = notes.iter().find(|n| n.kind.is_some()) else {
        return String::new();
    };
    let path = match dir {
        Some(dir) => format!(
            " A listed name is inside {dir}/, so its path is {dir}/<name> — here, {dir}/{}.",
            first.name
        ),
        None => String::new(),
    };
    format!(
        "Files marked \"not text\" are binary: read_file returns nothing useful from them. \
         Read one with a tool that takes its kind if you have one (a PDF by page range), \
         look for a text copy beside it, or ask the user.{path}\n"
    )
}

/// A missing, unreadable, or non-UTF-8 instruction file is the normal case,
/// not an error — the walk visits far more directories than have one.
/// `pub(crate)` for the capture pass, which quotes the user's `AGENTS.md`
/// to its model under the same cap the preamble reads it with.
pub(crate) fn read_capped(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let text = truncate(text);
    (!text.trim().is_empty()).then_some(text)
}

fn truncate(text: String) -> String {
    if text.len() <= FILE_LIMIT {
        return text;
    }
    let mut cut = FILE_LIMIT;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}… (truncated)", &text[..cut])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    /// `uuid` isn't a dependency here, so name temp dirs by pid + counter.
    fn temp_dir(label: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("nightloom-test-{label}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn bare(cwd: PathBuf) -> PromptConfig {
        PromptConfig {
            identity: false,
            environment: false,
            project_instructions: false,
            user_memory: false,
            model: None,
            chat_instructions: false,
            practices: false,
            project: None,
            knowledge: None,
            thread: None,
            cwd,
            custom: None,
            edits: BTreeMap::new(),
        }
    }

    /// Plant a model's instruction file under a config dir the test owns.
    ///
    /// The override is process-wide and first-set-wins (`tools::test_dir`
    /// and `project`'s tests set the same path), so the file is written
    /// under whatever `config_dir()` answers after the call rather than
    /// under the path this test asked for. Ids are unique per test so the
    /// shared folder never has two tests reading one file.
    fn plant_model_file(model: &str, content: &str) -> PathBuf {
        crate::project::set_config_dir(
            std::env::temp_dir().join(format!("nightloom-home-{}", std::process::id())),
        );
        let path = model_instruction_path(model).expect("a config dir is set");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn the_notes_layer_indexes_names_and_summaries_but_never_contents() {
        let dir = temp_dir("notes-index");
        let notes = dir.join("notes");
        crate::project::write_note(
            &notes,
            "TASKS.md",
            "# Auth rewrite
the body text",
        )
        .unwrap();

        let mut cfg = bare(dir.clone());
        cfg.project = Some(ProjectContext {
            name: "Nightloom".into(),
            notes_dir: notes,
        });

        let segs = assemble(&cfg).segments().to_vec();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].kind, SegmentKind::ProjectNotes);
        let text = &segs[0].text;
        assert!(text.contains("project=\"Nightloom\""), "{text}");
        assert!(text.contains("TASKS.md"), "{text}");
        assert!(text.contains("Auth rewrite"), "{text}");
        // The index is an index. A note's body reaching the prompt would make
        // the facility cost more the more it was used.
        assert!(!text.contains("the body text"), "{text}");
    }

    /// A docspace of `n` notes, each with `body`, rendered.
    fn notes_listing(label: &str, n: usize, body: &str) -> String {
        let dir = temp_dir(label).join("notes");
        for i in 0..n {
            crate::project::write_note(&dir, &format!("n{i:03}.md"), body).unwrap();
        }
        project_notes_segment(&ProjectContext {
            name: "P".into(),
            notes_dir: dir,
        })
        .text
    }

    fn listed(text: &str) -> usize {
        text.lines().filter(|l| l.starts_with("  n")).count()
    }

    /// Backlog 217: the notes list stops at 60 names, and says how many it
    /// left out and how to reach them; at or under 60 it says nothing.
    #[test]
    fn the_notes_list_is_capped_at_sixty_names() {
        for n in [59, 60] {
            let text = notes_listing("cap", n, "# short\n");
            assert_eq!(listed(&text), n, "{text}");
            assert!(!text.contains("more (use the tools"), "{text}");
        }
        let text = notes_listing("cap", 61, "# short\n");
        assert_eq!(listed(&text), 60, "{text}");
        assert!(
            text.contains("  …and 1 more (use the tools to list them)\n"),
            "{text}"
        );
    }

    /// The token cap binds before the name cap when the lines are long.
    #[test]
    fn the_notes_list_is_capped_at_fifteen_hundred_tokens() {
        let body = format!("# {}\n", "word ".repeat(40));
        let text = notes_listing("tokens", 55, &body);
        let shown = listed(&text);
        assert!(shown > 0 && shown < 55, "{shown}");
        let listing: String = text
            .lines()
            .filter(|l| l.starts_with("  n"))
            .map(|l| format!("{l}\n"))
            .collect();
        assert!(
            nightloom_core::estimate_tokens(&listing) <= LIST_TOKEN_CAP,
            "{listing}"
        );
        assert!(
            text.contains(&format!("…and {} more (use the tools", 55 - shown)),
            "{text}"
        );
    }

    /// The how-to is the path and what reaches it, not a paragraph.
    #[test]
    fn the_notes_how_to_is_trimmed_to_the_path() {
        let text = notes_listing("howto", 1, "# one\n");
        assert!(
            text.contains(".agents/<name>") || text.contains("notes/<name>"),
            "{text}"
        );
        assert!(
            !text.contains("a note can be found without being read first"),
            "{text}"
        );
        assert!(!text.contains("Read one with read_file"), "{text}");
        assert!(text.contains("Only this index is loaded"), "{text}");
    }

    /// The vault's name cap: 150 short notes would fit its byte budget, but
    /// only 60 are listed, and the root line counts the rest.
    #[test]
    fn the_vault_list_is_capped_at_sixty_names() {
        let dir = temp_dir("vault-cap").join("vault");
        for i in 0..150 {
            crate::project::write_note(&dir, &format!("v{i:03}.md"), "x").unwrap();
        }
        let text = knowledge_segment(&KnowledgeContext { dir }).text;
        let shown = text.lines().filter(|l| l.starts_with("  v")).count();
        assert_eq!(shown, 60, "{text}");
        assert!(text.contains("… 90 more at the vault root"), "{text}");
        assert!(!text.contains("Reach a note at"), "{text}");
    }

    /// No note renders as `— ---` (his vault: every note opens with front
    /// matter).
    #[test]
    fn front_matter_never_renders_as_the_description() {
        let text = notes_listing(
            "fm",
            2,
            "---\ndescription: The real description\n---\n# H\n",
        );
        assert!(!text.contains("— ---"), "{text}");
        assert!(text.contains("— The real description"), "{text}");
    }

    #[test]
    fn an_empty_docspace_still_tells_the_model_it_exists() {
        let dir = temp_dir("notes-empty");
        let mut cfg = bare(dir.clone());
        cfg.project = Some(ProjectContext {
            name: "Fresh".into(),
            notes_dir: dir.join("notes"),
        });

        let segs = assemble(&cfg).segments().to_vec();
        assert_eq!(segs.len(), 1);
        assert!(segs[0].text.contains("currently empty"), "{}", segs[0].text);
    }

    /// The segment tells the model how to reach a note; `Root` is what
    /// decides whether that is true. It said "outside the workspace, give the
    /// full path" for thirteen commits after the docspace moved back inside
    /// one, and no call ever failed over it — an absolute path resolves too.
    /// So the claim went untested while being wrong. This is that test: the
    /// path the segment names, resolved the way every file tool resolves a
    /// path argument, is the note on disk.
    #[test]
    fn the_notes_segment_names_a_path_the_file_tools_resolve() {
        let dir = temp_dir("notes-reachable");
        let notes = dir.join(crate::project::AGENTS_DIR);
        crate::project::write_note(&notes, "plan.md", "# Plan").unwrap();

        let mut cfg = bare(dir.clone());
        cfg.project = Some(ProjectContext {
            name: "Reach".into(),
            notes_dir: notes,
        });
        let text = assemble(&cfg).segments()[0].text.clone();

        assert!(text.contains(".agents/<name>"), "{text}");
        assert!(!text.contains("outside the workspace"), "{text}");

        let resolved = crate::tools::Root::new(&dir)
            .resolve(".agents/plan.md")
            .expect("the relative path the segment names must resolve");
        assert!(resolved.is_file(), "{resolved:?}");
    }

    /// The same test the docspace segment gets, and for the same reason: the
    /// segment tells the model how to reach a note, and `Root` is what decides
    /// whether that is true. Here it matters more, not less — the vault really
    /// *is* outside the workspace, so the alias is the only way in and a wrong
    /// sentence would not merely lose an affordance, it would lose the vault.
    #[test]
    fn the_knowledge_segment_names_a_path_the_file_tools_resolve() {
        let dir = temp_dir("vault-reachable");
        let vault = dir.join("vault");
        crate::project::write_note(&vault, "rust/async.md", "# Cancellation is a parameter")
            .unwrap();

        let mut cfg = bare(dir.clone());
        cfg.knowledge = Some(KnowledgeContext { dir: vault.clone() });

        let segs = assemble(&cfg).segments().to_vec();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].kind, SegmentKind::Knowledge);
        let text = &segs[0].text;
        assert!(text.contains("@kb/<name>"), "{text}");
        // The folder is factored out of the entry, so the name the model has
        // to build is the header plus the line under it. Both halves have to
        // be there, and the composition has to be stated rather than assumed.
        assert!(text.contains("rust/ (1 note)"), "{text}");
        assert!(text.contains("    async.md"), "{text}");
        assert!(text.contains("folder plus the line beneath it"), "{text}");
        assert!(text.contains("Cancellation is a parameter"), "{text}");

        let resolved = crate::tools::Root::new(&dir)
            .with_vault(&vault)
            .resolve("@kb/rust/async.md")
            .expect("the aliased path the segment names must resolve");
        assert!(resolved.is_file(), "{resolved:?}");
    }

    /// Item 472: the knowledge section says a chat can organise the notes,
    /// by the API engine's names; the Claude Code engine's note maps them
    /// to the MCP names the CLI resolves.
    #[test]
    fn the_prompt_says_a_chat_can_sort_the_notes_into_folders() {
        let dir = temp_dir("vault-organise");
        let vault = dir.join("vault");
        crate::project::write_note(&vault, "a.md", "# a").unwrap();
        let k = KnowledgeContext { dir: vault };
        let text = knowledge_segment(&k).text;
        assert!(text.contains("use list_notes"), "{text}");
        assert!(text.contains("make_note_folder to make a folder"), "{text}");
        assert!(text.contains("move_notes to move or rename"), "{text}");
        let note = engine_note_segment(Some(&k), false).text;
        assert!(note.contains("mcp__nightloom__move_notes"), "{note}");
        assert!(!engine_note_segment(None, false).text.contains("move_notes"));
    }

    /// The sentence that stops the two stores collapsing into one. If it goes
    /// missing, both indexes describe "shared notes" and the model writes to
    /// whichever it read last.
    #[test]
    fn the_knowledge_segment_says_what_belongs_in_it_rather_than_the_docspace() {
        let dir = temp_dir("vault-distinct");
        let mut cfg = bare(dir.clone());
        cfg.knowledge = Some(KnowledgeContext {
            dir: dir.join("vault"),
        });
        let text = assemble(&cfg).segments()[0].text.clone();

        assert!(text.contains("currently empty"), "{text}");
        assert!(text.contains("after this folder is closed"), "{text}");
        assert!(text.contains("project's own notes"), "{text}");
        // And the link syntax, which is the other thing only this segment says.
        assert!(text.contains("[[name]]"), "{text}");
    }

    /// A vault is meant to grow for years, so the listing is capped. What has
    /// to be true is that the cut *says so* — a listing that stops silently
    /// reads as a vault that ends there, and a model that believes it has seen
    /// everything will not search for the rest.
    #[test]
    fn a_large_vault_is_cut_and_says_how_much_it_did_not_list() {
        let dir = temp_dir("vault-budget");
        let vault = dir.join("vault");
        for i in 0..150 {
            crate::project::write_note(
                &vault,
                &format!("note-{i:03}-with-a-reasonably-long-name.md"),
                &format!("# Heading {i} on a note whose summary line is deliberately wordy"),
            )
            .unwrap();
        }

        let mut cfg = bare(dir.clone());
        cfg.knowledge = Some(KnowledgeContext { dir: vault });
        let text = assemble(&cfg).segments()[0].text.clone();

        // Leading with the sample, not appending a footnote to a listing that
        // already read as authoritative: the exact total, an explicit "not the
        // whole vault", and the way to reach the rest — all above the entries
        // rather than under seventy of them.
        assert!(text.contains("The vault holds 150 notes"), "{text}");
        assert!(text.contains("not the whole vault"), "{text}");
        assert!(text.contains("grep with path \"@kb\""), "{text}");
        assert!(
            text.contains("more at the vault root, not listed"),
            "{text}"
        );
        let (lead, listing) = text.split_once("note-").expect("some note is listed");
        assert!(lead.contains("not the whole vault"), "the warning leads");
        assert!(
            !listing.contains("not the whole vault"),
            "and is not repeated"
        );
        // The cap is on the listing, and the prose above it is not a licence
        // to blow the budget many times over.
        assert!(text.len() < 3 * VAULT_INDEX_BUDGET, "{} bytes", text.len());
    }

    /// No folder may go unmentioned, and no count may be a guess — even when
    /// the note *listing* never reached the folder at all.
    ///
    /// This is the property that makes a cut index a map rather than a
    /// truncated catalogue, and it cannot come from the listing: `list_notes`
    /// stops at its own cap mid-walk, in filesystem order, so on this fixture
    /// it returns two hundred notes all from `aaa/` and has never heard of
    /// `zzz/`. Seeded from the listing, the index would have said the vault
    /// holds 200 notes in one folder. It holds 204 in three.
    #[test]
    fn a_folder_the_listing_never_reached_is_still_on_the_map() {
        let dir = temp_dir("vault-folders");
        let vault = dir.join("vault");
        crate::project::write_note(&vault, "at-the-root.md", "# At the root").unwrap();
        for i in 0..200 {
            crate::project::write_note(
                &vault,
                &format!("aaa/crowded-{i:03}-with-a-long-name.md"),
                &format!("# Crowded note {i} with a deliberately wordy summary line"),
            )
            .unwrap();
        }
        for i in 0..3 {
            crate::project::write_note(
                &vault,
                &format!("zzz/rare-{i}.md"),
                &format!("# Rare note {i}"),
            )
            .unwrap();
        }
        // The premise: the listing really is blind to `zzz/`, so the map is
        // not merely duplicating what it could have read off `notes`.
        let listed = crate::project::list_notes(&vault);
        assert_eq!(listed.len(), 200);
        assert!(!listed.iter().any(|n| n.name.starts_with("zzz/")));

        let mut cfg = bare(dir.clone());
        cfg.knowledge = Some(KnowledgeContext { dir: vault });
        let text = assemble(&cfg).segments()[0].text.clone();

        assert!(text.contains("The vault holds 204 notes"), "{text}");
        assert!(text.contains("  aaa/ (200 notes,"), "{text}");
        // Named, counted truthfully, and honest that it showed nothing.
        assert!(text.contains("  zzz/ (3 notes, 0 shown)"), "{text}");
        assert!(text.len() < 3 * VAULT_INDEX_BUDGET, "{} bytes", text.len());
    }

    /// Budget is shared across folders rather than spent front-to-back, so a
    /// folder late in the alphabet still shows something.
    ///
    /// Kept under `list_notes`'s own cap deliberately: this is a claim about
    /// how the *byte budget* is divided, and above that cap the listing is
    /// already short of notes to divide. The two limits are separate and only
    /// this one is round-robin's to answer.
    #[test]
    fn the_budget_is_shared_across_folders_rather_than_first_come() {
        let dir = temp_dir("vault-fair");
        let vault = dir.join("vault");
        for i in 0..150 {
            crate::project::write_note(
                &vault,
                &format!("aaa/crowded-{i:03}-with-a-deliberately-long-name.md"),
                &format!("# Crowded note {i} with a summary line that is also wordy"),
            )
            .unwrap();
        }
        for i in 0..3 {
            crate::project::write_note(
                &vault,
                &format!("zzz/rare-{i}.md"),
                &format!("# Rare note {i}"),
            )
            .unwrap();
        }

        let mut cfg = bare(dir.clone());
        cfg.knowledge = Some(KnowledgeContext { dir: vault });
        let text = assemble(&cfg).segments()[0].text.clone();

        // `aaa/` is cut by the budget, and `zzz/` — which front-to-back would
        // never have been reached — is listed whole.
        assert!(text.contains("  aaa/ (150 notes,"), "{text}");
        assert!(text.contains("  zzz/ (3 notes)"), "{text}");
        assert!(text.contains("rare-0.md"), "{text}");
        assert!(text.contains("rare-2.md"), "{text}");
        assert!(text.len() < 3 * VAULT_INDEX_BUDGET, "{} bytes", text.len());
    }

    /// Two stores, two segments, in a fixed order — so a reader of the context
    /// panel can tell what each cost, and neither can be mistaken for the
    /// other.
    #[test]
    fn the_docspace_and_the_vault_are_separate_segments() {
        let dir = temp_dir("vault-and-docspace");
        crate::project::write_note(&dir.join(".agents"), "plan.md", "# Plan").unwrap();
        crate::project::write_note(&dir.join("vault"), "ada.md", "# Ada").unwrap();

        let mut cfg = bare(dir.clone());
        cfg.project = Some(ProjectContext {
            name: "Both".into(),
            notes_dir: dir.join(".agents"),
        });
        cfg.knowledge = Some(KnowledgeContext {
            dir: dir.join("vault"),
        });

        let segs = assemble(&cfg).segments().to_vec();
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].kind, SegmentKind::ProjectNotes);
        assert_eq!(segs[1].kind, SegmentKind::Knowledge);
        assert!(segs[0].text.contains("plan.md"), "{}", segs[0].text);
        assert!(!segs[0].text.contains("ada.md"), "{}", segs[0].text);
        assert!(segs[1].text.contains("ada.md"), "{}", segs[1].text);
        assert!(!segs[1].text.contains("plan.md"), "{}", segs[1].text);
    }

    #[test]
    fn custom_only_yields_one_anchored_segment() {
        let mut cfg = bare(PathBuf::from("."));
        cfg.custom = Some("hi".into());

        let prompt = assemble(&cfg);
        let segs = prompt.segments();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].kind, SegmentKind::Custom);
        assert_eq!(segs[0].text, "hi");
        assert!(segs[0].cache_anchor);
        assert_eq!(prompt.cache_anchors(4), vec![0]);
    }

    #[test]
    fn defaults_lead_with_identity_and_anchor_only_the_end() {
        let dir = temp_dir("defaults");
        let cfg = PromptConfig {
            cwd: dir.clone(),
            ..PromptConfig::default()
        };

        let prompt = assemble(&cfg);
        let segs = prompt.segments();
        assert_eq!(segs[0].kind, SegmentKind::Identity);
        assert_eq!(segs[0].text, DEFAULT_IDENTITY);
        assert!(segs.len() >= 2, "identity + environment at minimum");
        assert_eq!(prompt.cache_anchors(4), vec![segs.len() - 1]);
        assert!(segs[..segs.len() - 1].iter().all(|s| !s.cache_anchor));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn environment_is_free_of_the_clock() {
        let seg = environment_segment(Path::new("/some/where"));
        assert_eq!(seg.kind, SegmentKind::Environment);
        assert!(seg.text.starts_with("<environment>"));
        assert!(seg.text.ends_with("</environment>"));
        assert!(seg.text.contains("os: "));
        for banned in ["time:", "date:", "now:", "today"] {
            assert!(
                !seg.text.contains(banned),
                "{banned} leaked into {}",
                seg.text
            );
        }
    }

    #[test]
    fn head_parses_branches_and_detached_shas() {
        assert_eq!(
            parse_head("ref: refs/heads/feature/x\n").as_deref(),
            Some("feature/x")
        );
        assert_eq!(parse_head("ref: refs/heads/main").as_deref(), Some("main"));
        assert_eq!(
            parse_head("9f0a1b2c3d4e5f60718293a4b5c6d7e8f9012345\n"),
            None
        );
    }

    /// Only the segments this test planted. The walk now runs all the way to
    /// the filesystem root, so whatever the machine happens to have above the
    /// temp directory is legitimately included — and an assertion on the
    /// total count would fail on any box that has one.
    fn planted_in(root: &Path, cwd: &Path) -> Vec<Segment> {
        let prefix = root.display().to_string();
        project_instruction_segments(cwd)
            .into_iter()
            .filter(|s| s.name.starts_with(&prefix))
            .collect()
    }

    #[test]
    fn instructions_are_outermost_first_and_do_not_stop_at_the_repo_root() {
        let root = temp_dir("walk");
        let repo = root.join("repo");
        let sub = repo.join("sub");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join("AGENTS.md"), "above the repo").unwrap();
        std::fs::write(repo.join("AGENTS.md"), "repo rules").unwrap();
        std::fs::write(sub.join("AGENTS.md"), "sub rules").unwrap();

        let segs = planted_in(&root, &sub);
        assert_eq!(segs.len(), 3, "found: {segs:?}");
        // Outermost first, most specific last.
        assert!(segs[0].text.contains("above the repo"));
        assert!(segs[1].text.contains("repo rules"));
        assert!(segs[2].text.contains("sub rules"));
        assert!(segs[2].text.contains("<project-instructions path=\""));
        assert!(
            segs.iter()
                .all(|s| s.kind == SegmentKind::ProjectInstructions)
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// A directory with no `AGENTS.md` is skipped rather than ending the
    /// walk — the file two levels up still applies.
    #[test]
    fn gaps_in_the_tree_do_not_end_the_walk() {
        let root = temp_dir("gaps");
        let deep = root.join("a").join("b").join("c");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(root.join("AGENTS.md"), "top").unwrap();
        std::fs::write(deep.join("AGENTS.md"), "bottom").unwrap();

        let segs = planted_in(&root, &deep);
        assert_eq!(segs.len(), 2, "found: {segs:?}");
        assert!(segs[0].text.contains("top"));
        assert!(segs[1].text.contains("bottom"));

        std::fs::remove_dir_all(&root).ok();
    }

    /// The old second name is no longer read. Left as a test rather than a
    /// deletion because it is the whole of the migration: a project carrying
    /// only `NIGHTLOOM.md` now silently contributes nothing.
    #[test]
    fn the_old_nightloom_md_name_is_not_read() {
        let root = temp_dir("legacy");
        std::fs::write(root.join("NIGHTLOOM.md"), "legacy rules").unwrap();

        assert!(planted_in(&root, &root).is_empty());

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_git_file_worktree_pointer_is_a_root_without_a_branch() {
        let root = temp_dir("worktree");
        std::fs::write(root.join(".git"), "gitdir: /elsewhere/.git/worktrees/w\n").unwrap();

        let info = find_git_repo(&root).expect("repo found");
        assert_eq!(info.root, root);
        assert!(info.branch.is_none());

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn oversized_files_are_capped() {
        let root = temp_dir("cap");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("AGENTS.md"), "é".repeat(FILE_LIMIT)).unwrap();

        let segs = planted_in(&root, &root);
        assert_eq!(segs.len(), 1);
        assert!(segs[0].text.contains("… (truncated)"));
        // The cap is on the file, not the wrapper; a multi-byte cut must land
        // on a char boundary rather than panicking.
        assert!(segs[0].text.len() < FILE_LIMIT * 2);

        std::fs::remove_dir_all(&root).ok();
    }

    /// The bridge carries everything the API engine's preamble would — the
    /// instructions walk, the notes index — then the engine note, then the
    /// library prompt last, and never identity or environment.
    /// Backlog 307, as he hit it: a PDF and a .pptx in the project's
    /// `files/` folder made every chat in the project fail to start ("nul
    /// byte found in provided data"), because the listing read each file's
    /// first bytes as its summary and the CLI takes the prompt on argv.
    /// Listed by name and kind now (no size since item 1076); no NUL
    /// reaches the spawn.
    #[test]
    fn binary_project_files_list_by_kind_and_put_no_nul_on_argv() {
        let dir = temp_dir("binary-files");
        let notes = dir.join(".agents");
        let slides = notes.join("files/slides");
        std::fs::create_dir_all(&slides).unwrap();
        // The heads of the real files, byte for byte: a PDF's header with
        // its binary-comment line, and a .pptx's zip local-file header.
        std::fs::write(
            slides.join("1.3-assembly.pdf"),
            b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n1 0 obj\n<<>>\nstream\n\x00\x01\xff\nendstream\n",
        )
        .unwrap();
        let mut pptx = b"PK\x03\x04\x14\x00\x06\x00\x08\x00\x00\x00!\x00".to_vec();
        pptx.extend_from_slice(b"[Content_Types].xml");
        pptx.extend(std::iter::repeat_n(0u8, 64));
        std::fs::write(slides.join("1.3-assembly.pptx"), &pptx).unwrap();
        std::fs::write(slides.join("blob.bin"), b"\x00\x01\x02 not text").unwrap();
        std::fs::write(slides.join("1.3-assembly.txt"), "=== slide 1 ===\nbody").unwrap();
        let config = PromptConfig {
            project: Some(ProjectContext {
                name: "ICS 51".into(),
                notes_dir: notes.clone(),
            }),
            ..bare(dir.clone())
        };
        let text = agent_preamble(&config, None).expect("something to send");
        assert!(!text.contains('\0'), "{text:?}");
        assert!(!text.contains('\u{FFFD}'), "{text:?}");
        assert!(!text.contains("PK"), "{text}");
        assert!(!text.contains("%PDF"), "{text}");
        assert!(
            text.contains("files/slides/1.3-assembly.pdf (PDF) — not text"),
            "{text}"
        );
        assert!(
            text.contains("files/slides/1.3-assembly.pptx (slide deck) — not text"),
            "{text}"
        );
        assert!(
            text.contains("files/slides/blob.bin (binary file) — not text"),
            "{text}"
        );
        assert!(text.contains("— not text"), "{text}");
        assert!(text.contains("a PDF by page range"), "{text}");
        // Text is listed as it always was.
        assert!(
            text.contains("files/slides/1.3-assembly.txt — === slide 1 ==="),
            "{text}"
        );

        let mut spec = crate::agent::AgentSpec::new(&dir);
        spec.append_system_prompt = Some(text);
        assert!(spec.args("hi").iter().all(|a| !a.contains('\0')));
    }

    /// A folder of text notes gets no "not text" sentence: the listing reads
    /// exactly as it did before backlog 307.
    #[test]
    fn a_text_only_listing_has_no_not_text_note() {
        let dir = temp_dir("text-only");
        let notes = dir.join(".agents");
        crate::project::write_note(&notes, "plan.md", "# Plan\n").unwrap();
        let seg = project_notes_segment(&ProjectContext {
            name: "p".into(),
            notes_dir: notes,
        });
        assert!(seg.text.contains("plan.md — Plan\n"), "{}", seg.text);
        assert!(!seg.text.contains("not text"), "{}", seg.text);
    }

    /// Item 1047: the lift's `memory/threads.md` rides inline after the
    /// listing; without it the segment is unchanged.
    #[test]
    fn thread_conclusions_ride_inline_after_the_listing_only_when_present() {
        let dir = temp_dir("thread-conclusions");
        let notes = dir.join(".agents");
        crate::project::write_note(&notes, "plan.md", "# Plan\n").unwrap();
        let ctx = || ProjectContext {
            name: "p".into(),
            notes_dir: notes.clone(),
        };
        let before = project_notes_segment(&ctx()).text;
        assert!(!before.contains("<thread-conclusions"), "{before}");

        let threads = "# Thread conclusions\n\nHeader.\n\n## poc — Proof\n- a subject — live [user_stated] (thread poc C-1)\n";
        crate::project::write_note(&notes, "memory/threads.md", threads).unwrap();
        let text = project_notes_segment(&ctx()).text;
        let open = text
            .find("<thread-conclusions file=\".agents/memory/threads.md\">")
            .expect("inlined");
        assert!(open > text.find("Notes now, by name:").unwrap(), "{text}");
        assert!(open < text.find("</project-notes>").unwrap(), "{text}");
        assert!(
            text.contains("- a subject — live [user_stated] (thread poc C-1)"),
            "{text}"
        );
        // The file is still listed by name, as any note is.
        assert!(
            text.contains("memory/threads.md — Thread conclusions\n"),
            "{text}"
        );

        crate::project::write_note(&notes, "memory/threads.md", "  \n").unwrap();
        assert!(
            !project_notes_segment(&ctx())
                .text
                .contains("<thread-conclusions")
        );
    }

    /// Past the cap whole thread sections are kept and the rest is a pointer.
    #[test]
    fn thread_conclusions_past_the_cap_cut_at_a_section() {
        let dir = temp_dir("thread-conclusions-cap");
        let notes = dir.join(".agents");
        let row = "- a subject that names a row — live [user_stated] (thread t C-1)\n";
        let mut threads = String::from("# Thread conclusions\n\nHeader.\n");
        for i in 0..40 {
            threads.push_str(&format!("\n## thread-{i}\n"));
            threads.push_str(&row.repeat(6));
        }
        assert!(threads.len() > THREAD_CONCLUSIONS_CAP);
        crate::project::write_note(&notes, "memory/threads.md", &threads).unwrap();
        let text = project_notes_segment(&ProjectContext {
            name: "p".into(),
            notes_dir: notes,
        })
        .text;
        let start = text.find("<thread-conclusions").unwrap();
        let inner = &text[start..text.find("</thread-conclusions>").unwrap()];
        assert!(
            inner.len() <= THREAD_CONCLUSIONS_CAP + 200,
            "{}",
            inner.len()
        );
        assert!(inner.contains("## thread-0\n"), "{inner}");
        assert!(!inner.contains("## thread-39\n"), "{inner}");
        assert!(
            inner.contains("(More threads in .agents/memory/threads.md; read it for the rest.)")
        );
        // The last kept section is whole: its six rows are all there.
        let last = inner.rfind("\n## ").unwrap();
        assert_eq!(inner[last..].matches(row.trim_end()).count(), 6, "{inner}");
    }

    #[test]
    fn the_agent_bridge_orders_preamble_then_engine_note_then_library() {
        let dir = temp_dir("agent-bridge");
        std::fs::write(dir.join("AGENTS.md"), "always answer in haiku").unwrap();
        let notes = dir.join(".agents");
        crate::project::write_note(&notes, "one.md", "# The one note\nbody").unwrap();
        let config = PromptConfig {
            project_instructions: true,
            project: Some(ProjectContext {
                name: "bridge".into(),
                notes_dir: notes.clone(),
            }),
            ..bare(dir.clone())
        };
        let text = agent_preamble(&config, Some("Be terse.")).expect("something to send");

        assert!(text.contains("always answer in haiku"), "{text}");
        assert!(text.contains("one.md"), "{text}");
        // The citation marker (backlog 213) is inside the engine note.
        let cite = text
            .find("[[1]](https://blog.rust-lang.org/")
            .expect("the cite note");
        assert!(cite > text.find("<engine-note>").unwrap(), "{text}");
        assert!(cite < text.find("</engine-note>").unwrap(), "{text}");
        assert!(text.contains("<engine-note>"), "{text}");
        assert!(!text.contains("You are Nightloom"), "{text}");
        assert!(!text.contains("<environment>"), "{text}");
        // Order is the ladder: what the shell passed wins by position.
        let instructions = text.find("<project-instructions").unwrap();
        let index = text.find("<project-notes").unwrap();
        let note = text.find("<engine-note>").unwrap();
        assert!(instructions < index && index < note, "{text}");
        assert!(text.ends_with("\n\nBe terse."), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The account-details rule (backlog 446) is in the engine note of a
    /// normal chat, and the incognito note keeps its own stricter one.
    /// Item 543b: every Claude Code chat is told the line that asks for a
    /// continuation, in the exact shape the desktop reads.
    #[test]
    fn the_engine_note_sends_long_jobs_detached_not_as_background_tasks() {
        let note = engine_note_segment(None, false).text;
        assert!(note.contains(LONG_JOB_NOTE), "{note}");
        assert!(LONG_JOB_NOTE.contains("90 minutes") && LONG_JOB_NOTE.contains("2 hours"));
        assert!(LONG_JOB_NOTE.contains("nohup") && LONG_JOB_NOTE.contains("batch_llm"));
        // Ahead of the ask rule, which stays last in the note.
        assert!(note.find(LONG_JOB_NOTE).unwrap() < note.find(ASK_NOTE).unwrap());
    }

    /// Item 1333: waits over a minute go to the background, beside the
    /// long-job rule and before the ask rule.
    #[test]
    fn the_engine_note_sends_long_waits_to_the_background() {
        let note = engine_note_segment(None, false).text;
        assert!(note.contains(BACKGROUND_WAIT_NOTE), "{note}");
        assert!(BACKGROUND_WAIT_NOTE.contains("run_in_background: true"));
        assert!(
            BACKGROUND_WAIT_NOTE.contains("a minute") && BACKGROUND_WAIT_NOTE.contains("Monitor")
        );
        assert!(BACKGROUND_WAIT_NOTE.contains("holds every message the user sends"));
        assert!(note.find(LONG_JOB_NOTE).unwrap() < note.find(BACKGROUND_WAIT_NOTE).unwrap());
        assert!(note.find(BACKGROUND_WAIT_NOTE).unwrap() < note.find(ASK_NOTE).unwrap());
    }

    #[test]
    fn the_engine_note_says_how_to_ask_to_be_continued_later() {
        let note = engine_note_segment(None, false).text;
        assert!(note.contains(r#"<continue-later at="reset">"#));
        assert!(note.contains("</continue-later>"));
        assert!(note.contains("instead of CronCreate or ScheduleWakeup"));
    }

    #[test]
    fn the_engine_note_says_not_to_publish_his_account_details() {
        let dir = temp_dir("agent-bridge-personal");
        std::fs::write(dir.join("AGENTS.md"), "a rule").unwrap();
        let text = agent_preamble(
            &PromptConfig {
                project_instructions: true,
                ..bare(dir.clone())
            },
            None,
        )
        .unwrap();
        let at = text
            .find(PERSONAL_DATA_NOTE)
            .expect("the personal-data note");
        assert!(at > text.find("<engine-note>").unwrap(), "{text}");
        assert!(at < text.find("</engine-note>").unwrap(), "{text}");
        assert!(PERSONAL_DATA_NOTE.contains("email"));
        assert!(PERSONAL_DATA_NOTE.contains("school"));
        assert!(PERSONAL_DATA_NOTE.contains("unless they ask"));
        let incognito = agent_prompt_with(
            &PromptConfig {
                project_instructions: true,
                ..bare(dir.clone())
            },
            None,
            EngineLayers {
                engine_note: true,
                incognito: true,
                ..EngineLayers::NONE
            },
        )
        .render_flat()
        .unwrap();
        assert!(!incognito.contains(PERSONAL_DATA_NOTE), "{incognito}");
        assert!(incognito.contains(INCOGNITO_NOTE), "{incognito}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The engine note names the vault's real directory only when there is
    /// a vault: an `@kb` gloss with nowhere to point would be an alias for
    /// nothing.
    #[test]
    fn the_engine_note_spells_out_the_vault_only_when_there_is_one() {
        let dir = temp_dir("agent-bridge-vault");
        std::fs::write(dir.join("AGENTS.md"), "a rule").unwrap();
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let with = agent_preamble(
            &PromptConfig {
                project_instructions: true,
                knowledge: Some(KnowledgeContext { dir: vault.clone() }),
                ..bare(dir.clone())
            },
            None,
        )
        .unwrap();
        let alias = crate::tools::VAULT_ALIAS;
        assert!(
            with.contains(&format!(
                "{alias}/<name> means the file {}/<name>",
                vault.display()
            )),
            "{with}"
        );
        assert!(
            with.contains(&format!("[[name]] means {alias}/<name>.md")),
            "{with}"
        );

        let without = agent_preamble(
            &PromptConfig {
                project_instructions: true,
                ..bare(dir.clone())
            },
            None,
        )
        .unwrap();
        assert!(without.contains("<engine-note>"), "{without}");
        assert!(!without.contains(alias), "{without}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// No project, no vault, no instructions on the walk: the user's own
    /// `AGENTS.md` is the only layer left, and the note follows it — or, when
    /// that is absent too, the library prompt goes alone and there is no note
    /// for it, since there is nothing above it to gloss.
    #[test]
    fn the_agent_bridge_with_only_user_memory_or_nothing() {
        let dir = temp_dir("agent-bridge-empty");
        let text = agent_preamble(
            &PromptConfig {
                user_memory: true,
                ..bare(dir.clone())
            },
            Some("Be terse."),
        )
        .unwrap();
        // Whether the machine running the tests has a `~/.nightloom/AGENTS.md`
        // is not the test's to decide, so both outcomes are asserted exactly.
        if user_memory_segment().is_some() {
            assert!(text.starts_with("<user-instructions>"), "{text}");
            assert!(text.contains("<engine-note>"), "{text}");
            assert!(text.ends_with("\n\nBe terse."), "{text}");
        } else {
            assert_eq!(text, "Be terse.");
        }

        assert_eq!(
            agent_preamble(&bare(dir.clone()), Some("Be terse.")).as_deref(),
            Some("Be terse.")
        );
        assert_eq!(agent_preamble(&bare(dir.clone()), Some("   ")), None);
        assert_eq!(agent_preamble(&bare(dir.clone()), None), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The thread layer (nightshift backlog 271, step 1): after the notes
    /// index, carrying the thread's Start here and not the rest of the
    /// file; dropped by its switch without touching the notes index; the
    /// chat's own text stands in for the file's; and it rides the Claude
    /// Code bridge like the other layers.
    #[test]
    fn the_thread_layer_loads_start_here_only_and_switches_like_a_layer() {
        let dir = temp_dir("thread-layer");
        let notes = dir.join(".agents");
        let tdir = notes.join("threads").join("stuart");
        std::fs::create_dir_all(&tdir).unwrap();
        std::fs::write(
            tdir.join("thread.md"),
            "# Thread: S

## Start here
As of now — the front.

## Queue
| T-01 | deep queue item | live | ev 1 |
",
        )
        .unwrap();
        let config = PromptConfig {
            project: Some(ProjectContext {
                name: "p".into(),
                notes_dir: notes.clone(),
            }),
            thread: crate::thread::ThreadContext::new(&notes, "stuart"),
            ..bare(dir.clone())
        };
        let kinds = |p: &SystemPrompt| p.segments().iter().map(|s| s.kind).collect::<Vec<_>>();
        let all = assemble(&config);
        assert_eq!(
            kinds(&all),
            vec![SegmentKind::ProjectNotes, SegmentKind::Thread]
        );
        let text = all.render_flat().unwrap();
        assert!(text.contains("As of now — the front."), "{text}");
        assert!(text.contains(".agents/threads/stuart/thread.md"), "{text}");
        assert!(
            !text.contains("deep queue item"),
            "only Start here is loaded"
        );

        let off = assemble(&config.clone().without(&[SegmentKind::Thread]));
        assert_eq!(kinds(&off), vec![SegmentKind::ProjectNotes]);
        // The notes index off leaves the thread on: two switches.
        let notes_off = assemble(&config.clone().without(&[SegmentKind::ProjectNotes]));
        assert_eq!(kinds(&notes_off), vec![SegmentKind::Thread]);

        let mut edited = config.clone();
        edited
            .edits
            .insert(SegmentKind::Thread, "this chat's own front".into());
        let text = assemble(&edited).render_flat().unwrap();
        assert!(
            text.contains("this chat's own front") && !text.contains("As of now"),
            "{text}"
        );

        let bridged = agent_prompt(&config, None, true);
        assert!(
            bridged
                .segments()
                .iter()
                .any(|s| s.kind == SegmentKind::Thread)
        );
        assert!(SegmentKind::LAYERS.contains(&SegmentKind::Thread));
        assert!(SegmentKind::EDITABLE.contains(&SegmentKind::Thread));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A chat's exclusions, applied through `without`, drop exactly the
    /// named layers and nothing beside them — and drop them at assembly,
    /// so the file is never read rather than read and hidden.
    #[test]
    fn layers_switched_off_are_omitted_and_nothing_else_is() {
        let dir = temp_dir("layers-off");
        std::fs::write(dir.join("AGENTS.md"), "a project rule").unwrap();
        let notes = dir.join(".agents");
        crate::project::write_note(&notes, "one.md", "# The one note\nbody").unwrap();
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let config = PromptConfig {
            identity: true,
            environment: true,
            project_instructions: true,
            project: Some(ProjectContext {
                name: "layers".into(),
                notes_dir: notes.clone(),
            }),
            knowledge: Some(KnowledgeContext { dir: vault.clone() }),
            custom: Some("typed".into()),
            ..bare(dir.clone())
        };
        let kinds = |p: &SystemPrompt| p.segments().iter().map(|s| s.kind).collect::<Vec<_>>();

        let all = assemble(&config);
        assert_eq!(
            kinds(&all),
            vec![
                SegmentKind::Identity,
                SegmentKind::Environment,
                SegmentKind::ProjectInstructions,
                SegmentKind::ProjectNotes,
                SegmentKind::Knowledge,
                SegmentKind::Custom,
            ]
        );

        let off = [SegmentKind::ProjectInstructions, SegmentKind::ProjectNotes];
        let some = assemble(&config.clone().without(&off));
        assert_eq!(
            kinds(&some),
            vec![
                SegmentKind::Identity,
                SegmentKind::Environment,
                SegmentKind::Knowledge,
                SegmentKind::Custom,
            ]
        );
        let text = some.render_flat().unwrap();
        assert!(!text.contains("a project rule"), "{text}");
        assert!(!text.contains("one.md"), "{text}");
        assert!(text.contains("typed"), "{text}");

        // `Custom` is not a layer: naming it changes nothing.
        let custom = assemble(&config.clone().without(&[SegmentKind::Custom]));
        assert_eq!(kinds(&custom), kinds(&all));

        // Everything off leaves the shell's text and the anchor on it.
        let none = assemble(&config.clone().without(&SegmentKind::LAYERS));
        assert_eq!(kinds(&none), vec![SegmentKind::Custom]);
        assert_eq!(none.cache_anchors(4), vec![0]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The bridge takes the same exclusions, plus its own: the engine note
    /// is a layer there and nowhere else. And the flag is the segments
    /// rendered, so what a view itemizes and what the CLI receives cannot
    /// differ by a byte.
    #[test]
    fn the_agent_bridge_honours_layers_off_and_renders_what_it_itemizes() {
        let dir = temp_dir("agent-layers-off");
        std::fs::write(dir.join("AGENTS.md"), "a project rule").unwrap();
        let notes = dir.join(".agents");
        crate::project::write_note(&notes, "one.md", "# The one note\nbody").unwrap();
        let config = PromptConfig {
            project_instructions: true,
            project: Some(ProjectContext {
                name: "bridge".into(),
                notes_dir: notes.clone(),
            }),
            ..bare(dir.clone())
        };
        let kinds = |p: &SystemPrompt| p.segments().iter().map(|s| s.kind).collect::<Vec<_>>();

        let full = agent_prompt(&config, Some("Be terse."), true);
        assert_eq!(
            kinds(&full),
            vec![
                SegmentKind::ProjectInstructions,
                SegmentKind::ProjectNotes,
                SegmentKind::EngineNote,
                SegmentKind::Custom,
            ]
        );
        // No anchors on this engine: the CLI does its own caching.
        assert!(full.segments().iter().all(|s| !s.cache_anchor));
        assert_eq!(
            full.render_flat(),
            agent_preamble(&config, Some("Be terse.")),
            "the flag is the segments rendered, nothing else"
        );

        let off = [SegmentKind::ProjectNotes, SegmentKind::EngineNote];
        let engine_note = !off.contains(&SegmentKind::EngineNote);
        let some = agent_prompt(
            &config.clone().without(&off),
            Some("Be terse."),
            engine_note,
        );
        assert_eq!(
            kinds(&some),
            vec![SegmentKind::ProjectInstructions, SegmentKind::Custom]
        );
        let text = some.render_flat().unwrap();
        assert!(text.contains("a project rule"), "{text}");
        assert!(!text.contains("one.md"), "{text}");
        assert!(!text.contains("<engine-note>"), "{text}");
        assert!(text.ends_with("\n\nBe terse."), "{text}");

        // The note switched off on its own leaves the rest intact.
        let no_note = agent_prompt(&config, None, false);
        assert_eq!(
            kinds(&no_note),
            vec![SegmentKind::ProjectInstructions, SegmentKind::ProjectNotes]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Nightshift 575: a chat's first request carries a project's
    /// `AGENTS.md` once. Counted as the request is built: Nightloom's append
    /// (this prompt, rendered as `--append-system-prompt` carries it) plus
    /// the files the CLI loads itself (`start_context::instruction_files`
    /// under the same decision), the file's text searched in both.
    #[test]
    fn a_project_agents_md_reaches_the_first_request_once() {
        use crate::start_context::{cli_reads_agents_md, instruction_files};
        let root = temp_dir("agent-agents-once");
        let claude = root.join("home").join(".claude");
        let parent = root.join("home").join("projects");
        let proj = parent.join("p");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&proj).unwrap();
        let rule = "RULE-575: cite every claim";
        let outer = "OUTER-575: the parent's rule";
        std::fs::write(proj.join("AGENTS.md"), rule).unwrap();
        std::fs::write(parent.join("AGENTS.md"), outer).unwrap();
        let config = PromptConfig {
            project_instructions: true,
            ..bare(proj.clone())
        };
        let copies = |version: Option<&str>, safe: bool| {
            let cli = cli_reads_agents_md(version, !safe, &proj, Some(&claude));
            let append = agent_prompt_with(
                &config,
                None,
                EngineLayers {
                    engine_note: true,
                    pacing: true,
                    cli_agents_md: cli,
                    ..EngineLayers::NONE
                },
            )
            .render_flat()
            .unwrap_or_default();
            let loaded: String = instruction_files(&proj, Some(&claude), !safe, cli)
                .iter()
                .map(|f| f.text.clone())
                .collect();
            let n = |t: &str| append.matches(t).count() + loaded.matches(t).count();
            (n(rule), n(outer), append)
        };
        // Before: 2.1.322 got each file from both (the 574 finding).
        let both = {
            let append = agent_prompt_with(&config, None, EngineLayers::NONE)
                .render_flat()
                .unwrap();
            let loaded: String = instruction_files(&proj, Some(&claude), true, true)
                .iter()
                .map(|f| f.text.clone())
                .collect();
            append.matches(rule).count() + loaded.matches(rule).count()
        };
        assert_eq!(both, 2);
        // Now: once each, the CLI's copy, and the engine layers stay.
        let (r, o, append) = copies(Some("2.1.322"), false);
        assert_eq!((r, o), (1, 1), "{append}");
        assert!(!append.contains("<project-instructions path="), "{append}");
        assert!(append.contains("<pacing>"), "{append}");
        // An older CLI, or safe mode: Nightloom's copy, still once.
        let (r, o, append) = copies(Some("2.1.263"), false);
        assert_eq!((r, o), (1, 1));
        assert!(append.contains(rule));
        let (r, o, _) = copies(Some("2.1.322"), true);
        assert_eq!((r, o), (1, 1));
        // A CLAUDE.md on the path: the CLI reads none, Nightloom sends both.
        std::fs::write(parent.join("CLAUDE.md"), "claude rules").unwrap();
        let (r, o, append) = copies(Some("2.1.322"), false);
        assert_eq!((r, o), (1, 1));
        assert!(append.contains(rule) && append.contains(outer));
        // A chat's own text for the layer is his, not the file's: it stays.
        std::fs::remove_file(parent.join("CLAUDE.md")).unwrap();
        let edited = PromptConfig {
            edits: [(SegmentKind::ProjectInstructions, "my own rules".to_string())]
                .into_iter()
                .collect(),
            ..config.clone()
        };
        let text = agent_prompt_with(
            &edited,
            None,
            EngineLayers {
                cli_agents_md: true,
                ..EngineLayers::NONE
            },
        )
        .render_flat()
        .unwrap();
        assert!(text.contains("my own rules"), "{text}");
        std::fs::remove_dir_all(&root).ok();
    }

    /// Nightshift 573: `<pacing>` follows the limit switches the rules layer
    /// follows — the defaults keep [`PACING_NOTE`] byte for byte, one switch
    /// off drops every sentence about it, both off drops the layer.
    #[test]
    fn the_pacing_layer_names_only_the_limits_that_are_on() {
        use crate::agent::brief::SubagentLimits;
        let dir = temp_dir("agent-pacing-switches");
        std::fs::write(dir.join("AGENTS.md"), "a project rule").unwrap();
        let config = PromptConfig {
            project_instructions: true,
            ..bare(dir.clone())
        };
        let pacing = |limits: Option<SubagentLimits>| {
            agent_prompt_with(
                &config,
                None,
                EngineLayers {
                    pacing: true,
                    limits,
                    ..EngineLayers::NONE
                },
            )
            .segments()
            .iter()
            .find(|s| s.kind == SegmentKind::Pacing)
            .map(|s| s.text.clone())
        };
        let with_off = |budget: bool, stop: bool| {
            let mut l = SubagentLimits::default();
            l.off.budget_pct = budget;
            l.off.stop_at = stop;
            pacing(Some(l))
        };
        // Both on, by the defaults or by a chat that says so: unchanged.
        assert_eq!(pacing(None).as_deref(), Some(PACING_NOTE));
        assert_eq!(with_off(false, false).as_deref(), Some(PACING_NOTE));
        // The budget alone: no stop line named.
        let budget = with_off(false, true).unwrap();
        assert!(
            budget.contains("usage budget") && budget.contains("Past about 70%"),
            "{budget}"
        );
        assert!(budget.contains("past half the budget"), "{budget}");
        assert!(!budget.contains("stop line"), "{budget}");
        // The stop line alone: no budget named anywhere.
        let stop = with_off(true, false).unwrap();
        assert!(stop.contains("stop line"), "{stop}");
        assert!(!stop.contains("budget"), "{stop}");
        assert!(!stop.contains("70%"), "{stop}");
        // A budget of 0 is no budget, as `usage_line` reads it.
        let zero = SubagentLimits {
            budget_pct: 0,
            ..Default::default()
        };
        assert_eq!(pacing(Some(zero)), Some(stop.clone()));
        // Both off: no layer, and nothing else moves.
        assert_eq!(with_off(true, true), None);
        for text in [&budget, &stop] {
            assert!(text.starts_with("<pacing>\n") && text.ends_with("\n</pacing>"));
            assert!(
                text.contains("An earlier message's line is stale"),
                "{text}"
            );
            assert!(text.contains("weekly figure is information"), "{text}");
            assert!(text.split_whitespace().count() <= 145, "{text}");
        }
        // The rules layer and the pacing layer agree on each pair.
        for (b, s) in [(false, true), (true, false), (true, true)] {
            let mut l = SubagentLimits::default();
            l.off.budget_pct = b;
            l.off.stop_at = s;
            let rules = subagent_rules_body(&SubagentRules {
                words: "",
                limits: l,
                fork_mode: false,
            });
            assert_eq!(rules.contains("No stop line"), s, "{rules}");
            assert_eq!(rules.contains("No per-message share"), b, "{rules}");
            let text = pacing(Some(l)).unwrap_or_default();
            assert_eq!(text.contains("stop line"), !s, "{text}");
            assert_eq!(text.contains("budget"), !b, "{text}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Item 770: every chat is told a page fence exists, the four kit
    /// names it may load, and when a page beats a picture — in the engine
    /// note (incognito's too) and the API engine's identity.
    #[test]
    fn every_chat_is_told_how_to_write_a_page_and_what_the_kit_holds() {
        assert!(PAGE_NOTE.contains("```html page"));
        for name in ["kit:vega-lite", "kit:mermaid", "kit:katex", "kit:three"] {
            assert!(PAGE_NOTE.contains(name), "{name}");
        }
        assert!(PAGE_NOTE.contains("no network"));
        assert!(PAGE_NOTE.contains("picture file"));
        // Item 1261: the API engine's identity keeps the pre-1261 wording (no
        // hold there yet, blocker 2698): the fence and the kit, not the trigger.
        assert!(
            DEFAULT_IDENTITY.contains("```html page"),
            "{DEFAULT_IDENTITY}"
        );
        assert!(DEFAULT_IDENTITY.contains("kit:three"), "{DEFAULT_IDENTITY}");
        for seg in [
            engine_note_segment(None, false),
            engine_note_segment(
                Some(&KnowledgeContext {
                    dir: PathBuf::from("/kb"),
                }),
                false,
            ),
            incognito_engine_note_segment(),
        ] {
            assert!(seg.text.contains(PAGE_NOTE), "{}", seg.text);
        }
        // Its size shows on the new-chat dial.
        assert!(PAGE_NOTE.split_whitespace().count() <= 190);
        // Item 1248: the note names the colours, so the reply's prose matches the page.
        assert!(PAGE_NOTE.contains("--accent amber") && PAGE_NOTE.contains("sky blue"));
    }

    /// Item 821: every chat is told the two diagram fences, beside the page note.
    #[test]
    fn every_chat_is_told_the_two_diagram_fences() {
        assert!(DIAGRAM_NOTE.contains("```mermaid"));
        assert!(DIAGRAM_NOTE.contains("```svg"));
        // Item 879: svg drawn in the theme's colour, not black on a dark card.
        assert!(DIAGRAM_NOTE.contains("currentColor"));
        // Item 1261: the identity keeps the pre-1261 wording (blocker 2698).
        assert!(
            DEFAULT_IDENTITY.contains("```mermaid") && DEFAULT_IDENTITY.contains("currentColor"),
            "{DEFAULT_IDENTITY}"
        );
        for seg in [
            engine_note_segment(None, false),
            engine_note_segment(
                Some(&KnowledgeContext {
                    dir: PathBuf::from("/kb"),
                }),
                false,
            ),
            incognito_engine_note_segment(),
        ] {
            assert!(seg.text.contains(DIAGRAM_NOTE), "{}", seg.text);
        }
        assert!(DIAGRAM_NOTE.split_whitespace().count() <= 100);
    }

    /// Item 822: every chat is told the drawing toolchain and that an
    /// absolute path to the output is what shows it under the reply.
    #[test]
    fn every_chat_is_told_the_drawing_toolchain() {
        for name in [
            "dot -Tpng",
            "~/.nightloom/draw-env/bin/python",
            "/bin/manim",
            "absolute path",
        ] {
            assert!(DRAW_NOTE.contains(name), "{name}");
        }
        // Item 1261: the identity keeps the pre-1261 wording (blocker 2698).
        assert!(DEFAULT_IDENTITY.contains("dot -Tpng"), "{DEFAULT_IDENTITY}");
        for seg in [
            engine_note_segment(None, false),
            engine_note_segment(
                Some(&KnowledgeContext {
                    dir: PathBuf::from("/kb"),
                }),
                false,
            ),
            incognito_engine_note_segment(),
        ] {
            assert!(seg.text.contains(DRAW_NOTE), "{}", seg.text);
        }
        assert!(DRAW_NOTE.split_whitespace().count() <= 70);
    }

    /// Item 1070b: every chat is told, in its own note, to place a file it points
    /// him to with `![name](path)` under the sentence about it — not in the
    /// drawing note, where no model read it as being about files.
    #[test]
    fn every_chat_is_told_to_place_files_where_it_talks_about_them() {
        for name in [
            "![short name](absolute path)",
            "own line",
            "Never gather files",
        ] {
            assert!(FILE_NOTE.contains(name), "{name}");
        }
        assert!(!DRAW_NOTE.contains("file"), "{DRAW_NOTE}");
        assert!(DEFAULT_IDENTITY.contains(FILE_NOTE), "{DEFAULT_IDENTITY}");
        for seg in [
            engine_note_segment(None, false),
            engine_note_segment(
                Some(&KnowledgeContext {
                    dir: PathBuf::from("/kb"),
                }),
                false,
            ),
            incognito_engine_note_segment(),
        ] {
            assert!(seg.text.contains(FILE_NOTE), "{}", seg.text);
        }
        assert!(FILE_NOTE.split_whitespace().count() <= 60);
    }

    /// Item 1261: each widget note leads with when to use it, unasked, and
    /// a new email he asks for is the 1259 card's block — in every
    /// non-incognito engine note, away from the line just before the ask
    /// rule (993b), and never in the identity, which has no hold (2698).
    #[test]
    fn every_widget_note_leads_with_when_to_use_it() {
        for (name, note) in [
            ("page", PAGE_NOTE),
            ("diagram", DIAGRAM_NOTE),
            ("draw", DRAW_NOTE),
            ("email", DRAFT_EMAIL_NOTE),
        ] {
            let head: String = note.chars().take(70).collect();
            assert!(
                head.contains("unasked") || head.contains("whenever"),
                "{name}: {head}"
            );
        }
        for name in [
            "<draft-email to=",
            "<version label=",
            "</draft-email>",
            "no markdown",
            "sends nothing",
        ] {
            assert!(DRAFT_EMAIL_NOTE.contains(name), "{name}");
        }
        for connectors in [false, true] {
            let text = engine_note_segment(None, connectors).text;
            let email = text.find(DRAFT_EMAIL_NOTE).expect("the email note");
            assert!(email > text.find(FILE_NOTE).unwrap());
            assert!(email < text.find(HANDOFF_NOTE).unwrap());
            assert!(text.find(ASK_NOTE).unwrap() > email);
        }
        assert!(
            !incognito_engine_note_segment()
                .text
                .contains("<draft-email")
        );
        assert!(!DEFAULT_IDENTITY.contains("<draft-email"));
    }

    /// Item 583: the <handoff> rule stands in every chat's prompt — the
    /// engine note (incognito's too) and the API engine's identity — so a
    /// hand-off asked for in words is tagged, not only Nightloom's wrap-up.
    #[test]
    fn every_chat_is_told_where_a_next_chat_prompt_goes() {
        assert!(
            HANDOFF_NOTE.contains(
                "between a line holding only <handoff> and a line holding only </handoff>"
            )
        );
        assert!(HANDOFF_NOTE.contains("no code fence"));
        assert!(
            DEFAULT_IDENTITY.ends_with(HANDOFF_NOTE),
            "{DEFAULT_IDENTITY}"
        );
        for seg in [
            engine_note_segment(None, false),
            engine_note_segment(
                Some(&KnowledgeContext {
                    dir: PathBuf::from("/kb"),
                }),
                false,
            ),
            incognito_engine_note_segment(),
        ] {
            assert!(seg.text.contains(HANDOFF_NOTE), "{}", seg.text);
        }
        // Short: its size shows on the new-chat dial.
        assert!(HANDOFF_NOTE.split_whitespace().count() <= 60);
    }

    /// Item 753: every chat is told how a turn-end question is written — the
    /// engine notes and the API engine's identity carry the same sentence.
    #[test]
    fn every_chat_is_told_how_to_end_a_turn_on_a_question() {
        assert!(ASK_NOTE.contains("\n<ask>\n") && ASK_NOTE.contains("\n</ask>\n"));
        assert!(ASK_NOTE.contains("do not end on a plain-text question"));
        assert!(DEFAULT_IDENTITY.contains(ASK_NOTE), "{DEFAULT_IDENTITY}");
        for seg in [
            engine_note_segment(None, false),
            incognito_engine_note_segment(),
        ] {
            assert!(seg.text.contains(ASK_NOTE), "{}", seg.text);
        }
        assert!(ASK_NOTE.split_whitespace().count() <= 90);
    }

    /// Item 993b (blocker 2307's default): a chat with his connectors on is
    /// told the typed tags, last in its note, after the ask rule (Haiku
    /// followed it only there; a chat without connectors keeps the ask
    /// rule last); one
    /// without them, an incognito one and the API engine's identity are
    /// not. The sentence names every kind and the attributes `REF_ATTRS`
    /// reads, and stays short — it rides every turn of such a chat.
    #[test]
    fn a_chat_with_connectors_is_told_the_item_tags_and_only_then() {
        for tag in [
            "<event id=",
            "</event>",
            "<email id=",
            "</email>",
            "<doc id=",
            "</doc>",
        ] {
            assert!(REF_NOTE.contains(tag), "{tag}");
        }
        for attr in [
            "src",
            "start",
            "end",
            "rsvp",
            "where",
            "organizer",
            "thread",
            "from",
            "gist",
            "type",
            "owner",
            "edited",
            "link",
        ] {
            assert!(REF_NOTE.contains(attr), "{attr}");
        }
        assert!(REF_NOTE.contains("never invent"));
        assert!(REF_NOTE.contains("claude.ai Gmail"));
        assert!(
            REF_NOTE.split_whitespace().count() <= 120,
            "{}",
            REF_NOTE.split_whitespace().count()
        );
        let on = engine_note_segment(None, true).text;
        let (ref_at, ask_at) = (on.find(REF_NOTE).unwrap(), on.find(ASK_NOTE).unwrap());
        assert!(ask_at < ref_at);
        assert!(
            on.trim_end()
                .ends_with(&format!("{ASK_NOTE} {REF_NOTE}\n</engine-note>"))
        );
        let off = engine_note_segment(None, false).text;
        assert!(
            off.trim_end()
                .ends_with(&format!("{ASK_NOTE}\n</engine-note>"))
        );
        assert!(!engine_note_segment(None, false).text.contains(REF_NOTE));
        assert!(!incognito_engine_note_segment().text.contains(REF_NOTE));
        assert!(!DEFAULT_IDENTITY.contains(REF_NOTE));
        // Through the layers: the switch reaches the note, and only there.
        let dir = temp_dir("agent-ref-note");
        std::fs::write(dir.join("AGENTS.md"), "a project rule").unwrap();
        let config = PromptConfig {
            project_instructions: true,
            ..bare(dir.clone())
        };
        let with = |connectors| {
            agent_prompt_with(
                &config,
                None,
                EngineLayers {
                    engine_note: true,
                    connectors,
                    ..EngineLayers::NONE
                },
            )
            .render_flat()
            .unwrap_or_default()
        };
        assert!(with(true).contains(REF_NOTE));
        assert!(!with(false).contains(REF_NOTE));
    }

    /// Nightshift 573: under `Choose`, both layers keep Fable for a
    /// multi-file systems build or hard research that is a hard reasoning
    /// problem. ~~Both name gathering — search, survey, read-and-summarise —
    /// as Opus work~~ — 1024: both give 918's table by kind (haiku lookups
    /// and searches, sonnet small edits and reviews, opus builds and
    /// research, the default).
    #[test]
    fn the_choose_wording_gives_the_model_table_by_kind() {
        use crate::agent::brief::{SubagentLimits, SubagentModel};
        let dir = temp_dir("agent-choose-wording");
        std::fs::write(dir.join("AGENTS.md"), "a project rule").unwrap();
        let config = PromptConfig {
            project_instructions: true,
            ..bare(dir.clone())
        };
        let text = agent_prompt_with(
            &config,
            None,
            EngineLayers {
                subagents: true,
                subagent_model: SubagentModel::Choose,
                subagent_rules: Some(SubagentRules {
                    words: "",
                    limits: SubagentLimits::default(),
                    fork_mode: true,
                }),
                ..EngineLayers::NONE
            },
        )
        .render_flat()
        .unwrap();
        let sub = &text[text.find("<subagents>").unwrap()..text.find("</subagents>").unwrap()];
        for kind in [
            "haiku (Haiku 5.5) for lookups and searches",
            "sonnet (Sonnet 5.5) for a small edit",
            "or a small review",
            "opus (Opus 5.5) for builds, research",
            "the default when none is named",
        ] {
            assert!(sub.contains(kind), "{kind}: {sub}");
        }
        assert!(
            !sub.contains("read-and-summarise helpers run on opus"),
            "{sub}"
        );
        assert!(!sub.contains("only if the user asked"), "{sub}");
        assert!(
            sub.contains("only for a multi-file systems build or hard research that is a hard reasoning problem"),
            "{sub}"
        );
        assert!(!sub.contains("the very hardest tasks"), "{sub}");
        let rules =
            &text[text.find("<subagent-rules>").unwrap()..text.find("</subagent-rules>").unwrap()];
        for kind in [
            "haiku for lookups and searches",
            "sonnet for small edits and small reviews",
            "opus for builds, research and the review before anything ships",
        ] {
            assert!(rules.contains(kind), "{kind}: {rules}");
        }
        assert!(!rules.contains("only if the user asked"), "{rules}");
        assert!(
            rules.contains("fable only for a multi-file systems build or hard research that is a hard reasoning problem"),
            "{rules}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The pacing rule (nightshift backlog 250) and the subagent practices
    /// (251) are the engine's own layers after the engine note, each on its
    /// own switch; the subagents layer names `reusable` only when the chat's
    /// roster has it. Neither carries a figure, so neither moves the prefix.
    #[test]
    fn the_pacing_and_subagents_layers_follow_the_note_and_switch_off_alone() {
        let dir = temp_dir("agent-pacing");
        std::fs::write(dir.join("AGENTS.md"), "a project rule").unwrap();
        let config = PromptConfig {
            project_instructions: true,
            ..bare(dir.clone())
        };
        let kinds = |p: &SystemPrompt| p.segments().iter().map(|s| s.kind).collect::<Vec<_>>();
        let all = EngineLayers {
            engine_note: true,
            pacing: true,
            subagents: true,
            reusable: true,
            subagent_model: crate::agent::brief::SubagentModel::Choose,
            subagent_rules: None,
            limits: None,
            cli_agents_md: false,
            incognito: false,
            connectors: false,
        };
        let full = agent_prompt_with(&config, Some("Be terse."), all);
        assert_eq!(
            kinds(&full),
            vec![
                SegmentKind::ProjectInstructions,
                SegmentKind::EngineNote,
                SegmentKind::Pacing,
                SegmentKind::Subagents,
                SegmentKind::Custom,
            ]
        );
        let text = full.render_flat().unwrap();
        assert!(
            text.contains("<pacing>") && text.contains("Past about 70%"),
            "{text}"
        );
        assert!(text.contains("usage line"), "{text}");
        // Nightshift 561: an earlier message's line is stale.
        assert!(
            text.contains("comes with each user message")
                && text.contains("An earlier message's line is stale"),
            "{text}"
        );
        assert!(text.contains("weekly figure is information"), "{text}");
        assert!(
            text.contains("SendMessage") && text.contains("subagent_type reusable"),
            "{text}"
        );
        // Under 120 and 250 words, as the items ask.
        let words = |k: SegmentKind| {
            full.segments()
                .iter()
                .find(|s| s.kind == k)
                .map(|s| s.text.split_whitespace().count())
                .unwrap()
        };
        // ~~125~~ — 145 since 2026-11-10 (nightshift 561): the line now
        // comes with each user message, and an earlier message's is stale.
        assert!(
            words(SegmentKind::Pacing) <= 145,
            "{}",
            words(SegmentKind::Pacing)
        );
        // ~~250~~ — 350 since 2026-11-10 (nightshift 553 + 540): the size
        // rule and his Fable rule had to be in it; 338 measured with
        // `reusable` on. ~~350~~ — 360 since 2026-11-10 (nightshift 573):
        // gathering named as Opus work; 353 measured with `reusable` on.
        // ~~360~~ — 385 since 2026-11-25 (nightshift 965): "launch one
        // helper of a kind, then the rest" (practices §3, blocker 2018).
        // ~~385~~ — 1024 (2026-11-27): 918's table by kind replaced the
        // Opus-floor sentence; 391 measured with `reusable` on.
        assert!(
            words(SegmentKind::Subagents) <= 400,
            "{}",
            words(SegmentKind::Subagents)
        );
        assert!(
            full.segments()
                .iter()
                .any(|s| s.kind == SegmentKind::Subagents
                    && s.text
                        .contains("launch one, then the rest after its first reply")),
            "the staggered-launch rule (965)"
        );

        // Each switches off alone.
        let no_pacing = agent_prompt_with(
            &config,
            None,
            EngineLayers {
                pacing: false,
                ..all
            },
        );
        assert_eq!(
            kinds(&no_pacing),
            vec![
                SegmentKind::ProjectInstructions,
                SegmentKind::EngineNote,
                SegmentKind::Subagents,
            ]
        );
        let no_sub = agent_prompt_with(
            &config,
            None,
            EngineLayers {
                subagents: false,
                ..all
            },
        );
        assert!(!kinds(&no_sub).contains(&SegmentKind::Subagents));
        assert!(kinds(&no_sub).contains(&SegmentKind::Pacing));
        // Without `reusable` on the roster, the layer does not offer it.
        let safe = agent_prompt_with(
            &config,
            None,
            EngineLayers {
                reusable: false,
                ..all
            },
        );
        let text = safe.render_flat().unwrap();
        assert!(!text.contains("reusable"), "{text}");
        assert!(text.contains("5-minute cache"), "{text}");
        // The model sentence follows the rail (257, blocker 584): under
        // `choose` his rule and a stated reason; `same` and `sonnet` say
        // Nightloom sets it. Never the old "haiku, sonnet or opus" menu.
        {
            use crate::agent::brief::SubagentModel;
            let say = |m| {
                agent_prompt_with(
                    &config,
                    None,
                    EngineLayers {
                        subagent_model: m,
                        ..all
                    },
                )
                .render_flat()
                .unwrap()
            };
            let choose = say(SubagentModel::Choose);
            // ~~"fable only after", "only for mechanical work", "which and
            // why"~~ — 2026-11-10 (540, blocker 1732): Opus the default,
            // Fable with a written reason, ~~nothing below Opus unasked~~
            // (1024: 918's table, haiku and sonnet by kind).
            assert!(choose.contains("opus (Opus 5.5) for builds"), "{choose}");
            assert!(choose.contains("Why Fable: <reason>"), "{choose}");
            assert!(choose.contains("haiku (Haiku 5.5) for lookups"), "{choose}");
            let same = say(SubagentModel::Same);
            assert!(
                same.contains("Every subagent runs this chat's model"),
                "{same}"
            );
            assert!(!same.contains("Why Fable"), "{same}");
            let sonnet = say(SubagentModel::Sonnet);
            assert!(sonnet.contains("Subagents run on sonnet"), "{sonnet}");
            for text in [&choose, &same, &sonnet] {
                assert!(!text.contains("haiku, sonnet or opus"), "{text}");
            }
        }
        // The old entry point sends neither, and the switches by kind reach them.
        assert!(!kinds(&agent_prompt(&config, None, true)).contains(&SegmentKind::Pacing));
        assert!(SegmentKind::LAYERS.contains(&SegmentKind::Pacing));
        assert!(SegmentKind::LAYERS.contains(&SegmentKind::Subagents));
        // A preamble with nothing in it sends none of Nightloom's layers.
        let empty = agent_prompt_with(&bare(dir.clone()), None, all);
        assert!(empty.segments().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Backlog 291 + 293: the subagent rules layer comes after the
    /// subagent practices and before the library prompt, states his words,
    /// every limit as the rail has it (a switched-off one said to be off),
    /// the model, and each helper kind with why to pick it; fork mode off
    /// says the forks are not on the roster. Same settings, same bytes.
    #[test]
    fn the_subagent_rules_layer_is_built_from_the_rail_settings() {
        use crate::agent::brief::{SubagentLimits, SubagentModel};
        let dir = temp_dir("agent-subagent-rules");
        std::fs::write(dir.join("AGENTS.md"), "a project rule").unwrap();
        let config = PromptConfig {
            project_instructions: true,
            ..bare(dir.clone())
        };
        let limits = SubagentLimits::default();
        let rules = SubagentRules {
            words: "  Never more than two scans at once; ask before a third.  ",
            limits,
            fork_mode: true,
        };
        let layers = EngineLayers {
            subagents: true,
            subagent_rules: Some(rules),
            ..EngineLayers::NONE
        };
        let p = agent_prompt_with(&config, Some("Be terse."), layers);
        let kinds: Vec<_> = p.segments().iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![
                SegmentKind::ProjectInstructions,
                SegmentKind::Subagents,
                SegmentKind::SubagentRules,
                // The budget layer (item 538): the rules' kind, their switch.
                SegmentKind::SubagentRules,
                SegmentKind::Custom,
            ]
        );
        let budget = &p.segments()[3];
        assert_eq!(budget.name, "budget");
        assert!(budget.text.starts_with("<budget>"), "{}", budget.text);
        assert!(budget.text.ends_with("</budget>"), "{}", budget.text);
        for want in [
            "mcp__nightloom__set_budget",
            "work_to_cap_then_continue",
            "finish_within",
            "[Nightloom, not from Swaraag:",
        ] {
            assert!(budget.text.contains(want), "{want} missing");
        }
        // Static: no figure of the window in it but the example's.
        assert_eq!(budget.text.matches('%').count(), 1, "{}", budget.text);
        // The warm note for the group (rules, then budget) keeps the budget's
        // own tags and drops the rules'.
        let grouped = format!("{}\n\n{}", p.segments()[2].text, budget.text);
        let note = subagent_rules_update_note(&grouped);
        assert!(
            note.contains("<budget>") && note.contains("</budget>"),
            "{note}"
        );
        assert!(!note.contains("</subagent-rules>"), "{note}");
        let text = &p.segments()[2].text;
        assert!(text.starts_with("<subagent-rules>"), "{text}");
        assert!(text.ends_with("</subagent-rules>"), "{text}");
        assert!(
            text.contains("in their words. Follow them:\nNever more than two scans at once; ask before a third.\n"),
            "{text}"
        );
        for want in [
            "At most 6 subagent launches per message.",
            "At most 4 running at once.",
            "Nesting at most 3 deep",
            "No daily cap.",
            "From 70% of the five-hour usage window, at most 4 launches per message.",
            "At 85% of the five-hour window every launch is refused",
            "may spend 35% of the five-hour",
            "Subagents' model: yours to choose",
            CHECKPOINT_WHY,
            FORK_WHY,
            GENERAL_WHY,
            "priors stay independent",
        ] {
            assert!(text.contains(want), "{want} missing from {text}");
        }
        // The same settings render the same bytes (the cached prefix).
        assert_eq!(
            agent_prompt_with(&config, Some("Be terse."), layers).render_flat(),
            p.render_flat()
        );
        // A switched-off limit is said to be off; fork mode off says so;
        // no words says so; the model follows the rail.
        let mut off = limits;
        off.off.stop_at = true;
        off.off.per_turn = true;
        off.model = SubagentModel::Same;
        let seg = subagent_rules_segment(&SubagentRules {
            words: "",
            limits: off,
            fork_mode: false,
        });
        assert!(seg.text.contains("No stop line"), "{}", seg.text);
        assert!(
            seg.text.contains("No cap on launches per message."),
            "{}",
            seg.text
        );
        assert!(!seg.text.contains("At 85%"), "{}", seg.text);
        assert!(
            seg.text.contains("written no subagent rules"),
            "{}",
            seg.text
        );
        assert!(
            seg.text
                .contains("checkpoint and fork are not on the roster"),
            "{}",
            seg.text
        );
        assert!(!seg.text.contains(CHECKPOINT_WHY), "{}", seg.text);
        assert!(seg.text.contains("always this chat's"), "{}", seg.text);
        // Switched off (None): no layer. With the preamble empty: none.
        let none = agent_prompt_with(&config, None, EngineLayers::NONE);
        assert!(
            !none
                .segments()
                .iter()
                .any(|s| s.kind == SegmentKind::SubagentRules)
        );
        assert!(
            agent_prompt_with(&bare(dir.clone()), None, layers)
                .segments()
                .is_empty()
        );
        assert!(SegmentKind::LAYERS.contains(&SegmentKind::SubagentRules));
        // The warm note carries the new rules and his sentence, untagged.
        let note = subagent_rules_update_note(text);
        assert!(note.starts_with("<subagent-rules-update>"), "{note}");
        assert!(note.contains("These are the new rules"), "{note}");
        assert!(note.contains("enforces the limits either way"), "{note}");
        assert!(note.contains("Never more than two scans"), "{note}");
        assert!(!note.contains("</subagent-rules>\n"), "{note}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn edits(pairs: &[(SegmentKind, &str)]) -> BTreeMap<SegmentKind, String> {
        pairs.iter().map(|(k, t)| (*k, t.to_string())).collect()
    }

    /// A chat's own text takes the file's place — the same wrapper, the
    /// same position in the ladder — and only where the layer is on: an
    /// override for a layer that is switched off is dormant, and one for a
    /// kind that is not editable is ignored.
    #[test]
    fn a_chats_own_text_stands_in_for_the_file_and_only_where_the_layer_is_on() {
        let dir = temp_dir("layer-edits");
        std::fs::write(dir.join("AGENTS.md"), "a project rule").unwrap();
        let config = PromptConfig {
            user_memory: true,
            model: Some("test-model".into()),
            project_instructions: true,
            edits: edits(&[
                (SegmentKind::UserMemory, "Be terse."),
                (SegmentKind::ModelInstructions, "Short answers."),
                (SegmentKind::ProjectInstructions, "the chat's rule"),
                // Not a file the user wrote; the assembler must not invent a
                // segment for it.
                (SegmentKind::Knowledge, "not a thing"),
            ]),
            ..bare(dir.clone())
        };
        let prompt = assemble(&config);
        let segs = prompt.segments();
        assert_eq!(
            segs.iter().map(|s| s.kind).collect::<Vec<_>>(),
            vec![
                SegmentKind::UserMemory,
                SegmentKind::ModelInstructions,
                SegmentKind::ProjectInstructions,
            ]
        );
        assert_eq!(
            segs[0].text,
            "<user-instructions>\nBe terse.\n</user-instructions>"
        );
        assert_eq!(
            segs[1].text,
            "<model-instructions model=\"test-model\">\nShort answers.\n</model-instructions>"
        );
        // The walk is replaced as one text, and the tag carries no path: the
        // text is the chat's, not a file's.
        assert_eq!(
            segs[2].text,
            "<project-instructions>\nthe chat's rule\n</project-instructions>"
        );
        assert_eq!(segs[2].name, "project-instructions");
        assert!(!prompt.render_flat().unwrap().contains("a project rule"));

        // Off wins: the override waits, it does not work round the switch.
        let off = assemble(
            &config
                .clone()
                .without(&[SegmentKind::ProjectInstructions, SegmentKind::UserMemory]),
        );
        assert_eq!(
            off.segments().iter().map(|s| s.kind).collect::<Vec<_>>(),
            vec![SegmentKind::ModelInstructions]
        );

        // No override: the file, as before.
        let file = assemble(&PromptConfig {
            edits: BTreeMap::new(),
            ..config.clone()
        });
        let text = file.render_flat().unwrap();
        assert!(text.contains("a project rule"), "{text}");
        assert!(!text.contains("the chat's rule"), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The cap is the file's: a runaway override costs tokens, not the
    /// window.
    #[test]
    fn a_chats_own_text_is_capped_like_the_file() {
        let dir = temp_dir("layer-edits-cap");
        let prompt = assemble(&PromptConfig {
            user_memory: true,
            edits: edits(&[(SegmentKind::UserMemory, &"x".repeat(FILE_LIMIT + 10))]),
            ..bare(dir.clone())
        });
        let text = &prompt.segments()[0].text;
        assert!(text.contains("… (truncated)"), "{}", text.len());
        assert!(text.len() < FILE_LIMIT + 100);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The bridge carries the chat's text the way it carries the chat's
    /// exclusions: through the same config, into the same flag.
    #[test]
    fn the_agent_bridge_carries_a_chats_own_text() {
        let dir = temp_dir("agent-layer-edits");
        std::fs::write(dir.join("AGENTS.md"), "a project rule").unwrap();
        let config = PromptConfig {
            project_instructions: true,
            edits: edits(&[(SegmentKind::ProjectInstructions, "the chat's rule")]),
            ..bare(dir.clone())
        };
        let text = agent_preamble(&config, Some("Be terse.")).unwrap();
        assert!(text.contains("the chat's rule"), "{text}");
        assert!(!text.contains("a project rule"), "{text}");
        assert!(text.contains("<engine-note>"), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The seed for a first edit is what the prompt reads, joined the way
    /// the model reads it: outermost first, a blank line between.
    #[test]
    fn layer_source_reads_the_walk_outermost_first() {
        let dir = temp_dir("layer-source");
        let inner = dir.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(dir.join("AGENTS.md"), "outer rule\n").unwrap();
        std::fs::write(inner.join("AGENTS.md"), "inner rule").unwrap();
        let source = layer_source(SegmentKind::ProjectInstructions, None, &inner).unwrap();
        assert!(source.ends_with("outer rule\n\ninner rule"), "{source}");
        // Not editable: no seed, whatever is on disk.
        assert_eq!(layer_source(SegmentKind::Knowledge, None, &inner), None);
        // A model with no id has no file to seed from.
        assert_eq!(
            layer_source(SegmentKind::ModelInstructions, None, &inner),
            None
        );
        assert_eq!(
            layer_source(SegmentKind::ModelInstructions, Some("  "), &inner),
            None
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Identity and environment are refused whatever the caller asked for:
    /// on this engine both would contradict the host's own.
    #[test]
    fn the_agent_bridge_never_sends_identity_or_environment() {
        let dir = temp_dir("agent-bridge-identity");
        let text = agent_preamble(
            &PromptConfig {
                identity: true,
                environment: true,
                ..bare(dir.clone())
            },
            Some("Be terse."),
        )
        .unwrap();
        assert_eq!(text, "Be terse.");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The Chat instructions layer (nightshift backlog 102) is a switch:
    /// off, nothing is read; on, the chat's own text is wrapped as the
    /// file would be and sits after the model's file and before the
    /// project's rules. Through the override path, so the test owns no
    /// file under the config dir; `without` turns it off by kind like the
    /// rest.
    #[test]
    fn chat_instructions_are_a_switch_between_the_model_and_the_project() {
        let dir = temp_dir("chat-layer");
        let mut edits = BTreeMap::new();
        edits.insert(
            SegmentKind::ChatInstructions,
            "Talk, don't build.".to_string(),
        );
        edits.insert(SegmentKind::ModelInstructions, "Short.".to_string());
        edits.insert(SegmentKind::ProjectInstructions, "The rules.".to_string());
        let config = PromptConfig {
            chat_instructions: true,
            model: Some("test-model-chat".into()),
            project_instructions: true,
            edits,
            ..bare(dir.clone())
        };
        let on = assemble(&config);
        let kinds: Vec<SegmentKind> = on.segments().iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![
                SegmentKind::ModelInstructions,
                SegmentKind::ChatInstructions,
                SegmentKind::ProjectInstructions
            ]
        );
        let chat = &on.segments()[1];
        assert_eq!(chat.name, "chat-instructions");
        assert_eq!(
            chat.text,
            "<chat-instructions>\nTalk, don't build.\n</chat-instructions>"
        );

        let off = assemble(&PromptConfig {
            chat_instructions: false,
            ..config.clone()
        });
        assert!(
            !off.segments()
                .iter()
                .any(|s| s.kind == SegmentKind::ChatInstructions)
        );
        let switched = assemble(&config.without(&[SegmentKind::ChatInstructions]));
        assert!(
            !switched
                .segments()
                .iter()
                .any(|s| s.kind == SegmentKind::ChatInstructions)
        );
        assert!(SegmentKind::EDITABLE.contains(&SegmentKind::ChatInstructions));
        assert_eq!(
            chat_instruction_path().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()),
            crate::project::config_dir().map(|_| "CHAT.md".to_string())
        );
    }

    /// The file reaches the prompt for the model it is named after and no
    /// other — the whole reason the layer exists beside user memory.
    #[test]
    fn model_instructions_reach_only_the_named_model() {
        let dir = temp_dir("model-file");
        let path = plant_model_file("test-model-a", "never open with a summary");

        let with = assemble(&PromptConfig {
            model: Some("test-model-a".into()),
            ..bare(dir.clone())
        });
        let segs = with.segments();
        assert_eq!(segs.len(), 1, "{segs:?}");
        assert_eq!(segs[0].kind, SegmentKind::ModelInstructions);
        assert_eq!(segs[0].name, "model-instructions");
        assert!(
            segs[0]
                .text
                .starts_with("<model-instructions model=\"test-model-a\">"),
            "{}",
            segs[0].text
        );
        assert!(segs[0].text.contains("never open with a summary"));

        let other = assemble(&PromptConfig {
            model: Some("test-model-b-without-a-file".into()),
            ..bare(dir.clone())
        });
        assert!(other.is_empty(), "{:?}", other.segments());
        assert!(assemble(&bare(dir.clone())).is_empty());

        std::fs::remove_file(path).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Emptying the file is how the layer is switched off from the editor,
    /// so an empty (or whitespace) file must read as no file at all.
    #[test]
    fn an_empty_model_file_is_absent() {
        let dir = temp_dir("model-empty");
        let path = plant_model_file("test-model-empty", "  \n\t\n");
        let prompt = assemble(&PromptConfig {
            model: Some("test-model-empty".into()),
            ..bare(dir.clone())
        });
        assert!(prompt.is_empty(), "{:?}", prompt.segments());
        std::fs::remove_file(path).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// After user memory, before the project's rules: the ladder reads each
    /// layer as refining the one above it, and the model's file is narrower
    /// than memory and broader than any one folder.
    #[test]
    fn model_instructions_sit_between_memory_and_project_instructions() {
        let dir = temp_dir("model-order");
        std::fs::write(dir.join("AGENTS.md"), "the project's rule").unwrap();
        let path = plant_model_file("test-model-order", "the model's rule");
        let prompt = assemble(&PromptConfig {
            user_memory: true,
            project_instructions: true,
            model: Some("test-model-order".into()),
            custom: Some("the shell's rule".into()),
            ..bare(dir.clone())
        });
        let kinds: Vec<SegmentKind> = prompt.segments().iter().map(|s| s.kind).collect();
        let at = |k: SegmentKind| kinds.iter().position(|x| *x == k);
        let model = at(SegmentKind::ModelInstructions).expect("the model layer is present");
        let project = at(SegmentKind::ProjectInstructions).expect("the walk found AGENTS.md");
        assert!(model < project, "{kinds:?}");
        assert!(model < at(SegmentKind::Custom).unwrap(), "{kinds:?}");
        // Whether the machine has a `~/.nightloom/AGENTS.md` is not the
        // test's to decide; when it does, memory comes first.
        if let Some(memory) = at(SegmentKind::UserMemory) {
            assert!(memory < model, "{kinds:?}");
        }
        std::fs::remove_file(path).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A router id like `deepseek/deepseek-v4-flash` is one file, not a
    /// folder holding one; a `:` is left alone.
    #[test]
    fn a_model_id_with_a_slash_is_one_file() {
        assert_eq!(
            model_instruction_file("deepseek/deepseek-v4-flash"),
            "deepseek__deepseek-v4-flash.md"
        );
        assert_eq!(
            model_instruction_file("openrouter:deepseek/deepseek-v4-flash"),
            "openrouter:deepseek__deepseek-v4-flash.md"
        );
        assert_eq!(
            model_instruction_file(" claude-opus-5 "),
            "claude-opus-5.md"
        );
        let path = model_instruction_path("a/b").expect("a config dir");
        assert!(
            path.ends_with(Path::new("models").join("a__b.md")),
            "{path:?}"
        );

        // And the mapped name is the one the segment reads.
        let dir = temp_dir("model-slash");
        let file = plant_model_file("test-vendor/test-model-slash", "slash rule");
        assert!(
            file.ends_with("test-vendor__test-model-slash.md"),
            "{file:?}"
        );
        let prompt = assemble(&PromptConfig {
            model: Some("test-vendor/test-model-slash".into()),
            ..bare(dir.clone())
        });
        assert_eq!(prompt.segments().len(), 1);
        assert!(prompt.segments()[0].text.contains("slash rule"));
        std::fs::remove_file(file).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The bridge carries the model's file like every other layer that is
    /// ours to know, looked up by the alias the rail sent.
    #[test]
    fn the_agent_bridge_carries_model_instructions() {
        let dir = temp_dir("model-bridge");
        let path = plant_model_file("test-alias-bridge", "bridge rule");
        let text = agent_preamble(
            &PromptConfig {
                model: Some("test-alias-bridge".into()),
                ..bare(dir.clone())
            },
            Some("Be terse."),
        )
        .expect("something to send");
        assert!(
            text.contains("<model-instructions model=\"test-alias-bridge\">"),
            "{text}"
        );
        assert!(text.contains("bridge rule"), "{text}");
        let model = text.find("<model-instructions").unwrap();
        let note = text.find("<engine-note>").unwrap();
        assert!(model < note, "{text}");
        assert!(text.ends_with("\n\nBe terse."), "{text}");
        std::fs::remove_file(path).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Backlog 553: the size, reuse and model rules reach a chat in a
    /// project with no CLAUDE.md or AGENTS.md at all (the College project
    /// has only a 3-line AGENTS.md, and practices.md never reached it) —
    /// the subagents layer and the rules layer are Nightloom's own, built
    /// from the settings, not from a file in the project.
    #[test]
    fn the_size_and_model_rules_reach_a_chat_in_a_project_without_a_practices_file() {
        let dir = temp_dir("agent-553");
        let notes = dir.join("notes");
        std::fs::create_dir_all(&notes).unwrap();
        assert!(!dir.join("CLAUDE.md").exists() && !dir.join("AGENTS.md").exists());
        let config = PromptConfig {
            project_instructions: true,
            project: Some(ProjectContext {
                name: "College".into(),
                notes_dir: notes,
            }),
            ..bare(dir.clone())
        };
        let limits = crate::agent::brief::SubagentLimits::default();
        let prompt = agent_prompt_with(
            &config,
            None,
            EngineLayers {
                engine_note: true,
                pacing: true,
                subagents: true,
                reusable: false,
                subagent_model: crate::agent::brief::SubagentModel::Choose,
                subagent_rules: Some(SubagentRules {
                    words: "",
                    limits,
                    fork_mode: true,
                }),
                limits: Some(limits),
                cli_agents_md: false,
                incognito: false,
                connectors: false,
            },
        );
        assert!(
            !prompt
                .segments()
                .iter()
                .any(|s| s.kind == SegmentKind::ProjectInstructions),
            "no project file was there to send"
        );
        let text = prompt.render_flat().unwrap();
        assert!(
            text.contains("<subagents>") && text.contains("<subagent-rules>"),
            "{text}"
        );
        assert!(text.contains("Estimated context: ~150k"), "{text}");
        assert!(
            text.contains("under 250k") && text.contains("Retire one past 300k"),
            "{text}"
        );
        assert!(
            text.contains("Why Fable:") && text.contains("opus (Opus 5.5)"),
            "{text}"
        );
        assert!(text.contains("refused: split it"), "{text}");
        // 707: no budgets in a helper's task; Nightloom's own 285k stop.
        assert!(
            text.contains("removed before the helper sees the task")
                && text.contains("do not write budgets or tool-call caps")
                && text.contains("past 285k"),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    // ---- the practices layer (item 738) ----

    /// After the user's own texts and before the project's rules, in the
    /// ladder every view and the prompt hold order by.
    #[test]
    fn the_practices_layer_sits_between_the_chat_and_the_project() {
        let at = |k| SegmentKind::LAYERS.iter().position(|x| *x == k).unwrap();
        assert_eq!(
            at(SegmentKind::Practices),
            at(SegmentKind::ChatInstructions) + 1
        );
        assert!(at(SegmentKind::Practices) < at(SegmentKind::ProjectInstructions));
        assert!(!SegmentKind::EDITABLE.contains(&SegmentKind::Practices));
    }

    #[test]
    fn the_practices_segment_wraps_the_file_and_switches_off() {
        let seg = practices_segment_from("- **Rule one.**\n");
        assert_eq!(seg.kind, SegmentKind::Practices);
        assert_eq!(seg.text, "<practices>\n- **Rule one.**\n</practices>");
        let config = PromptConfig {
            practices: true,
            ..bare(temp_dir("practices-off"))
        };
        assert!(!config.clone().without(&[SegmentKind::Practices]).practices);
        // Off by default: an eval reads nothing from the home folder.
        assert!(!PromptConfig::default().practices);
        // Off assembles nothing of it, whatever the file says.
        let off = assemble(&config.without(&[SegmentKind::Practices]));
        assert!(
            off.segments()
                .iter()
                .all(|s| s.kind != SegmentKind::Practices)
        );
    }

    #[test]
    fn the_settings_switch_is_on_until_turned_off() {
        let dir = temp_dir("practices-switch");
        assert!(practices_layer_on_in(&dir), "no file is on");
        save_practices_layer(&dir, false).unwrap();
        assert!(!practices_layer_on_in(&dir));
        save_practices_layer(&dir, true).unwrap();
        assert!(practices_layer_on_in(&dir));
        std::fs::write(dir.join(PRACTICES_SWITCH_FILE), "not json").unwrap();
        assert!(practices_layer_on_in(&dir), "unreadable is the default");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A folder whose CLAUDE.md imports practices.md already gives the
    /// model the full rules: the chat-sized copy is left out there.
    #[test]
    fn a_folder_that_imports_practices_is_seen() {
        let root = temp_dir("practices-import");
        let inner = root.join("a").join("b");
        std::fs::create_dir_all(&inner).unwrap();
        let user = root.join("user-CLAUDE.md");
        std::fs::write(&user, "# mine\n").unwrap();
        assert!(!practices_imported_in(&inner, Some(&user)));
        // A mention in prose is not an import.
        std::fs::write(root.join("CLAUDE.md"), "see practices/practices.md\n").unwrap();
        assert!(!practices_imported_in(&inner, Some(&user)));
        std::fs::write(
            root.join("a").join("CLAUDE.md"),
            "# Project\n\n@~/.claude/practices/practices.md\n",
        )
        .unwrap();
        assert!(practices_imported_in(&inner, Some(&user)));
        assert!(
            !practices_imported_in(&root, Some(&user)),
            "only from cwd up"
        );
        std::fs::write(&user, "@~/.claude/practices/practices.md\n").unwrap();
        assert!(practices_imported_in(&root, Some(&user)));
        std::fs::remove_dir_all(&root).ok();
    }

    /// The notes index no longer tells the model to overwrite a stale
    /// claim: it says to strike it with the date (item 738, his supersede
    /// rule).
    #[test]
    fn the_notes_index_says_strike_with_a_date() {
        let dir = temp_dir("strike-note");
        let seg = project_notes_segment(&ProjectContext {
            name: "P".into(),
            notes_dir: dir.join(".agents"),
        });
        assert!(
            seg.text
                .contains("strike the old claim through with the date"),
            "{}",
            seg.text
        );
        assert!(!seg.text.contains("Revise a stale note rather than"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
