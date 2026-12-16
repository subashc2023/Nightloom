//! The Claude Code agents the window holds, one per chat (nightshift
//! backlog 159, pass 2 step A2, 2026-09-25).
//!
//! Until this step there was one `Mutex<Option<ClaudeCodeAgent>>` for the
//! window, and a turn held it from its first line to its last: a second
//! chat's *send* waited for the first chat's turn (A1's report, "What A2
//! must do next"). Here each chat has its own agent behind its own lock,
//! so two chats run turns at once (blocker 196: "yes"; blocker 206:
//! nothing waits):
//!
//! - **The rail's connection is a spec, not an agent.** `connect_agent`
//!   builds the spec for the chat on screen and hands it here with the
//!   agent made from it. That agent becomes the open chat's; every chat
//!   that has no agent yet, or one built by an older connection, gets a
//!   fresh one from the newest spec the next time something asks for it.
//!   A chat whose turn is running keeps the agent it runs on — a connect
//!   never swaps an agent out from under a turn — and is rebuilt after.
//! - **An agent's `--resume` is its own chat's.** A fresh agent is pointed
//!   at its chat's recorded session when it is made; from then on its
//!   turns carry the id forward themselves, as the one agent did. Nothing
//!   re-points one agent between chats any more, so A1's
//!   `agent_readopt` bridge is gone.
//! - **New chat has an agent of its own** (`pending`), made from the spec
//!   like any other; the first turn's chat takes it over (`adopt_new`).
//!
//! The index is a std mutex never held across an `.await`, a leaf under
//! every other lock, like `chats::Chats`. The lock order is unchanged:
//! a chat's agent, then that chat's log.

use nightloom_service::agent::{AgentSpec, ClaudeCodeAgent, Published};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

/// One chat's agent, behind its own lock.
pub type Slot = Arc<AsyncMutex<ClaudeCodeAgent>>;

struct Entry {
    /// The connection generation it was built from.
    generation: u64,
    slot: Slot,
    /// Item 1265: the agent's published settings, readable without its lock.
    published: Published,
}

#[derive(Default)]
struct Inner {
    /// Bumped by every connect and disconnect.
    generation: u64,
    /// The newest connection's spec; `None` is "not on the agent engine".
    spec: Option<AgentSpec>,
    /// The chat that spec was built for (`connect`'s `focus`); `None` is
    /// New chat. Item 893: the keep-warm ping of a chat with no agent of
    /// its own took the newest spec because its chat was focused, and the
    /// newest spec was a New chat's — no thread, the notes index fresh, no
    /// `--system-prompt-snapshot off` — so the ping read 0 of 201,671.
    spec_chat: Option<String>,
    /// New chat's agent, until its first turn names the chat.
    pending: Option<Entry>,
    per_chat: HashMap<String, Entry>,
    /// The spec kept for a chat that has a scheduled message (backlog
    /// 535), by chat: what a send into it off screen runs on when the
    /// chat has no agent left — its own project's, whatever is open.
    reserved: HashMap<String, AgentSpec>,
}

/// See the module docs.
#[derive(Default)]
pub struct Agents {
    inner: Mutex<Inner>,
}

/// A chat's agent, locked — or nothing, off the agent engine. The shape
/// the commands had with `MutexGuard<Option<ClaudeCodeAgent>>`, so
/// `as_ref` / `as_mut` / `is_some` read as they did.
pub struct Guard(Option<OwnedMutexGuard<ClaudeCodeAgent>>);

impl Guard {
    pub fn new(held: OwnedMutexGuard<ClaudeCodeAgent>) -> Self {
        Self(Some(held))
    }

    pub fn none() -> Self {
        Self(None)
    }

    pub fn as_ref(&self) -> Option<&ClaudeCodeAgent> {
        self.0.as_deref()
    }

    pub fn as_mut(&mut self) -> Option<&mut ClaudeCodeAgent> {
        self.0.as_deref_mut()
    }

    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }

    /// The agent's slot, for [`Agents::adopt_new`].
    ///
    /// # Panics
    /// On `Guard::none()`: only a held agent has a slot.
    pub fn slot(&self) -> &Slot {
        OwnedMutexGuard::mutex(self.0.as_ref().expect("a held agent"))
    }
}

/// What [`Agents::slot`] found for a chat.
pub enum Found {
    /// Off the agent engine.
    Off,
    /// The chat's agent: current, or an older one its running turn holds.
    Ready(Slot),
    /// The chat needs an agent made from the newest spec
    /// ([`Agents::make`]), which needs the chat's resume first.
    Make,
}

fn usable(entry: &Entry, generation: u64) -> bool {
    // An older agent is still the chat's while its turn holds it: the
    // command then waits on its own chat's turn, never another's.
    entry.generation == generation || entry.slot.try_lock().is_err()
}

impl Agents {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The rail connected to the agent engine: `agent` is built for the
    /// chat on screen (`focus`, `None` on New chat) and becomes its agent,
    /// unless that chat's turn is running — then the turn keeps its agent
    /// and the chat gets one from this spec after.
    pub fn connect(&self, agent: ClaudeCodeAgent, focus: Option<&str>) {
        let mut inner = self.inner();
        inner.generation += 1;
        let generation = inner.generation;
        inner.spec = Some(agent.spec().clone());
        inner.spec_chat = focus.map(str::to_string);
        let entry = Entry {
            generation,
            published: agent.published(),
            slot: Arc::new(AsyncMutex::new(agent)),
        };
        let place = match focus {
            Some(id) => inner.per_chat.get(id),
            None => inner.pending.as_ref(),
        };
        if place.is_some_and(|e| e.slot.try_lock().is_err()) {
            return;
        }
        match focus {
            Some(id) => {
                inner.per_chat.insert(id.to_string(), entry);
            }
            None => inner.pending = Some(entry),
        }
        prune(&mut inner);
    }

    /// The rail went to a provider: no agent engine. Running turns keep
    /// their agents to the end; nothing new is made.
    pub fn disconnect(&self) {
        let mut inner = self.inner();
        inner.generation += 1;
        inner.spec = None;
        inner.spec_chat = None;
        prune(&mut inner);
    }

    /// Whether a connection to the agent engine is live.
    pub fn connected(&self) -> bool {
        self.inner().spec.is_some()
    }

    /// The agent for `chat` (`None` = New chat), if there is one to use.
    pub fn slot(&self, chat: Option<&str>) -> Found {
        let inner = self.inner();
        let entry = match chat {
            Some(id) => inner.per_chat.get(id),
            None => inner.pending.as_ref(),
        };
        if let Some(e) = entry
            && usable(e, inner.generation)
        {
            return Found::Ready(e.slot.clone());
        }
        if inner.spec.is_none() {
            Found::Off
        } else {
            Found::Make
        }
    }

    /// `chat`'s own agent if one is still here, of any connection — the one
    /// its last turn ran on, built for its own project (blocker 1467: a
    /// queued message sent in the background after a switch to another
    /// project must not run on that project's spec).
    pub fn existing(&self, chat: &str) -> Option<Slot> {
        self.inner().per_chat.get(chat).map(|e| e.slot.clone())
    }

    /// Keep a spec for `chat` (backlog 535): its own agent's when it has an
    /// idle one of the newest connection, else — when it is the chat on
    /// screen (`focused`), which the newest connection was built for — the
    /// newest spec. `false` when there is none to keep; one kept before
    /// then stays.
    pub fn reserve(&self, chat: &str, focused: bool) -> bool {
        let mut inner = self.inner();
        let generation = inner.generation;
        let own = inner
            .per_chat
            .get(chat)
            .filter(|e| e.generation == generation)
            .and_then(|e| e.slot.try_lock().ok().map(|a| a.spec().clone()));
        let spec = match own {
            Some(spec) => Some(spec),
            // Only a spec built for this chat (item 893, as in `spec_of`):
            // a launch can connect New chat first while the chat is on
            // screen, and a send kept on that spec loses its thread and
            // its held prompt.
            None if focused && inner.spec_chat.as_deref() == Some(chat) => inner.spec.clone(),
            None => None,
        };
        match spec {
            Some(spec) => {
                inner.reserved.insert(chat.to_string(), spec);
                true
            }
            None => inner.reserved.contains_key(chat),
        }
    }

    /// The spec `chat` would run on now (backlog 582, keep-warm): its own
    /// idle agent's, else — when it is the chat on screen — the newest
    /// connection's. `None` while its turn holds the agent, or with none.
    pub fn spec_of(&self, chat: &str, focused: bool) -> Option<AgentSpec> {
        let inner = self.inner();
        match inner.per_chat.get(chat) {
            Some(e) => e.slot.try_lock().ok().map(|a| a.spec().clone()),
            // Only a spec built for this chat (item 893): the focus alone
            // does not say the newest connection was — at a launch, the
            // first connect can be New chat's while the chat is on screen.
            None if focused && inner.spec_chat.as_deref() == Some(chat) => inner.spec.clone(),
            None => None,
        }
    }

    /// The newest connection's spec when it runs in `workspace` (item 972):
    /// the base for a restored chat that has no agent of its own yet, as
    /// `reserve_for_job` takes it for a job's chat. `None` before the rail
    /// has connected, or when it runs in another folder.
    pub fn rail_spec(&self, workspace: Option<&std::path::Path>) -> Option<AgentSpec> {
        self.inner()
            .spec
            .clone()
            .filter(|s| workspace.is_none_or(|w| s.workspace == w))
    }

    /// The chat's published settings (item 1265): what a pinned aside runs
    /// on. Read from the index alone — never the agent's lock, so a running
    /// turn neither delays nor is read by it. `None` when the chat has no
    /// agent yet.
    pub fn published(&self, chat: &str) -> Option<Published> {
        self.inner().per_chat.get(chat).map(|e| e.published.clone())
    }

    /// Whether `chat`'s agent is held now: its turn or an aside runs
    /// (backlog 582 — a keep-warm ping waits for it).
    pub fn busy(&self, chat: &str) -> bool {
        self.inner()
            .per_chat
            .get(chat)
            .is_some_and(|e| e.slot.try_lock().is_err())
    }

    /// Keep for chat `to` the spec chat `from` runs on (backlog 544): a
    /// hand-off made off screen starts the next linked chat in the same
    /// project and thread, on its parent's spec — its own idle agent's, or
    /// the one kept for it. `false` when the parent has neither.
    pub fn reserve_like(&self, from: &str, to: &str) -> bool {
        let mut inner = self.inner();
        let spec = inner
            .per_chat
            .get(from)
            .and_then(|e| e.slot.try_lock().ok().map(|a| a.spec().clone()))
            .or_else(|| inner.reserved.get(from).cloned());
        match spec {
            Some(spec) => {
                inner.reserved.insert(to.to_string(), spec);
                true
            }
            None => false,
        }
    }

    /// Whether the newest connection was built for `chat` (item 1095): only
    /// then is its spec the chat's own — its thread, its held prompt.
    pub fn newest_is_for(&self, chat: &str) -> bool {
        self.inner().spec_chat.as_deref() == Some(chat)
    }

    /// Whether `chat` has a spec here: its own agent's, or one kept for it.
    pub fn has_spec_for(&self, chat: &str) -> bool {
        let inner = self.inner();
        inner.per_chat.contains_key(chat) || inner.reserved.contains_key(chat)
    }

    /// Keep `spec` for `chat` (item 763 H4: Home's, built off screen), for
    /// [`Self::reserve_for_job`] to hold to the job's policy.
    pub fn keep_for_job(&self, chat: &str, spec: AgentSpec) {
        let mut inner = self.inner();
        // Item 1094: an idle agent of its own (tools off) gives way to it.
        if inner
            .per_chat
            .get(chat)
            .is_some_and(|e| e.slot.try_lock().is_ok())
        {
            inner.per_chat.remove(chat);
        }
        inner.reserved.insert(chat.to_string(), spec);
    }

    /// Keep for a job's chat the spec its next run goes on (item 746),
    /// held to the job's own policy: `read_only` sets the Chat policy (the
    /// hook that refuses the shell, the file-editing tools and subagents),
    /// whatever the chat on screen may do. The spec is the one the chat
    /// already has (its own idle agent's, or one kept before; item 1095),
    /// else the newest connection's when the job's project is the open one
    /// and that connection runs in the project's folder (`workspace`;
    /// `None` — the unfiled chats — is not checked). An idle agent it has
    /// under the other policy, or of an older connection, is dropped so
    /// the run makes a new one from what is kept here. `Err` is why the
    /// run must wait.
    pub fn reserve_for_job(
        &self,
        chat: &str,
        read_only: bool,
        project_open: bool,
        workspace: Option<&std::path::Path>,
    ) -> Result<(), String> {
        let mut inner = self.inner();
        let generation = inner.generation;
        let own = match inner.per_chat.get(chat) {
            Some(e) => match e.slot.try_lock() {
                Ok(agent) => Some((e.generation == generation, agent.spec().clone())),
                Err(_) => return Err("its chat is running a turn".into()),
            },
            None => None,
        };
        // Item 1094: a chat that may write runs with tools. The newest
        // connection is the chat on screen's, with *its* tools switch; a
        // job's or the door's chat never borrows that switch's off (its
        // replies were `<invoke>` markup as text). `prepare_as` keeps a
        // spec of its own for it then ([`Self::borrows_tools_off`]).
        let fits = |s: &AgentSpec| read_only || tools_on(s);
        let had = match own {
            // Item 1238: an idle agent with the browser on is not reused
            // as is; its spec is kept below with the browser off.
            Some((true, spec)) if spec.chat_policy == read_only && fits(&spec) && !spec.browser => {
                return Ok(());
            }
            Some((_, spec)) => {
                inner.per_chat.remove(chat);
                Some(spec)
                    .filter(fits)
                    .or_else(|| inner.reserved.get(chat).cloned())
            }
            None => inner.reserved.get(chat).cloned(),
        };
        let had = had.filter(fits);
        let newest = inner
            .spec
            .clone()
            .filter(|s| project_open && workspace.is_none_or(|w| s.workspace == w) && fits(s));
        // Item 1095: the chat's own spec first — the one its last turn ran
        // on, its thread and held prompt in it, so the job's turn reads the
        // chat's cache. The newest connection's is another chat's (or New
        // chat's) whenever the window shows another chat: taken only for a
        // chat with no spec of its own (a new job chat, or one this run of
        // the app never connected).
        let mut spec = match had.or(newest) {
            Some(spec) => spec,
            None if inner.spec.is_none() => {
                return Err("Claude Code is not connected on the Mac".into());
            }
            None if inner.spec.as_ref().is_some_and(|s| !fits(s)) && project_open => {
                return Err(
                    "the chat open on the Mac has its tools off, and no other spec is kept for this chat".into(),
                );
            }
            None if !project_open => {
                return Err("its project is not open on the Mac — the job runs when it is".into());
            }
            None => {
                return Err(
                    "the chat open on the Mac does not run in the job's project folder — the job runs when a Claude Code chat of its project is open".into(),
                );
            }
        };
        spec.chat_policy = read_only;
        // Item 1238: a job runs unattended, and with the Browser on each
        // Claude in Chrome call waits for his card — so a job's run never
        // has the browser, whatever the rail it borrowed says.
        spec.browser = false;
        inner.reserved.insert(chat.to_string(), spec);
        Ok(())
    }

    /// Item 1094: whether [`Self::reserve_for_job`] for a chat that may
    /// write (`read_only` false) would find no spec with tools — its own
    /// agent's, the one kept for it and the newest connection (when it
    /// counts: `project_open`, in `workspace`) are each absent or have
    /// their tools off — while one of them exists. The caller then builds
    /// the chat a spec of its own, as Home's is built.
    pub fn borrows_tools_off(
        &self,
        chat: &str,
        project_open: bool,
        workspace: Option<&std::path::Path>,
    ) -> bool {
        let inner = self.inner();
        let own = inner
            .per_chat
            .get(chat)
            .and_then(|e| e.slot.try_lock().ok().map(|a| a.spec().clone()));
        let kept = inner.reserved.get(chat).cloned();
        let newest = inner
            .spec
            .clone()
            .filter(|s| project_open && workspace.is_none_or(|w| s.workspace == w));
        let all: Vec<AgentSpec> = [own, kept, newest].into_iter().flatten().collect();
        !all.is_empty() && !all.iter().any(tools_on)
    }

    /// After [`Self::reserve_for_job`]: the run goes on `model` at `effort`
    /// (item 763, blocker 2041: Home's scan on Opus 5.5 low). An idle agent
    /// the chat has on another model or effort is dropped and its spec kept
    /// with these, so the run makes a new one; a kept spec takes them.
    pub fn pick_for_job(&self, chat: &str, model: &str, effort: &str) -> Result<(), String> {
        let mut inner = self.inner();
        let own = match inner.per_chat.get(chat) {
            Some(e) => match e.slot.try_lock() {
                Ok(agent) => Some(agent.spec().clone()),
                Err(_) => return Err("its chat is running a turn".into()),
            },
            None => None,
        };
        if let Some(spec) = own {
            if spec.model.as_deref() == Some(model) && spec.effort.as_deref() == Some(effort) {
                return Ok(());
            }
            inner.per_chat.remove(chat);
            inner.reserved.insert(chat.to_string(), spec);
        }
        let Some(spec) = inner.reserved.get_mut(chat) else {
            return Err("no spec is kept for the job's chat".into());
        };
        spec.model = Some(model.to_string());
        spec.effort = Some(effort.to_string());
        Ok(())
    }

    /// After [`Self::reserve_for_job`]: the run's chat gets his claude.ai
    /// connectors, less `off` (item 804: Home's scan reads mail and
    /// calendars; its chat is held read-only). As [`Self::pick_for_job`]:
    /// an idle agent without them is dropped and its spec kept with them.
    pub fn connectors_for_job(&self, chat: &str, off: Vec<String>) -> Result<(), String> {
        let mut inner = self.inner();
        let own = match inner.per_chat.get(chat) {
            Some(e) => match e.slot.try_lock() {
                Ok(agent) => Some(agent.spec().clone()),
                Err(_) => return Err("its chat is running a turn".into()),
            },
            None => None,
        };
        if let Some(spec) = own {
            if spec.claude_ai_connectors && spec.claude_ai_blocked == off {
                return Ok(());
            }
            inner.per_chat.remove(chat);
            inner.reserved.insert(chat.to_string(), spec);
        }
        let Some(spec) = inner.reserved.get_mut(chat) else {
            return Err("no spec is kept for the job's chat".into());
        };
        spec.claude_ai_connectors = true;
        spec.claude_ai_blocked = off;
        Ok(())
    }

    /// Let `chat`'s kept spec go (its scheduled message left or was
    /// cancelled).
    pub fn release(&self, chat: &str) {
        self.inner().reserved.remove(chat);
    }

    /// Whether a spec is kept for `chat`.
    pub fn reserved(&self, chat: &str) -> bool {
        self.inner().reserved.contains_key(chat)
    }

    /// Make `chat`'s agent from the spec kept for it, pointed at `resume`;
    /// an agent it already has wins. `None` with no spec kept.
    pub fn make_reserved(&self, chat: &str, resume: Option<String>) -> Option<Slot> {
        let mut inner = self.inner();
        if let Some(e) = inner.per_chat.get(chat) {
            return Some(e.slot.clone());
        }
        let mut agent = ClaudeCodeAgent::new(inner.reserved.get(chat)?.clone());
        agent.set_resume(resume);
        let published = agent.published();
        let slot: Slot = Arc::new(AsyncMutex::new(agent));
        let generation = inner.generation;
        inner.per_chat.insert(
            chat.to_string(),
            Entry {
                generation,
                slot: slot.clone(),
                published,
            },
        );
        Some(slot)
    }

    /// Make `chat`'s agent from `spec` (its own project's, built by the
    /// caller), pointed at `resume`; an agent it already has wins. Unlike
    /// [`Self::keep_for_job`] nothing is kept for a later send: a kept spec
    /// reads as a message waiting (`auto_compact::queued_for`), which held
    /// the chat's automatic compaction off for good (full review
    /// 2026-12-16, M2: item 1295's aside on another project's chat).
    pub fn make_own(&self, chat: &str, spec: AgentSpec, resume: Option<String>) -> Slot {
        let mut inner = self.inner();
        if let Some(e) = inner.per_chat.get(chat) {
            return e.slot.clone();
        }
        let mut agent = ClaudeCodeAgent::new(spec);
        agent.set_resume(resume);
        let published = agent.published();
        let slot: Slot = Arc::new(AsyncMutex::new(agent));
        let generation = inner.generation;
        inner.per_chat.insert(
            chat.to_string(),
            Entry {
                generation,
                slot: slot.clone(),
                published,
            },
        );
        slot
    }

    /// Make `chat`'s agent from the newest spec, pointed at `resume`. If
    /// another command made one meanwhile, that one wins. `None` when the
    /// engine went away meanwhile.
    pub fn make(&self, chat: Option<&str>, resume: Option<String>) -> Option<Slot> {
        let mut inner = self.inner();
        let generation = inner.generation;
        let existing = match chat {
            Some(id) => inner.per_chat.get(id),
            None => inner.pending.as_ref(),
        };
        if let Some(e) = existing
            && usable(e, generation)
        {
            return Some(e.slot.clone());
        }
        let mut agent = ClaudeCodeAgent::new(inner.spec.clone()?);
        agent.set_resume(resume);
        let published = agent.published();
        let slot: Slot = Arc::new(AsyncMutex::new(agent));
        let entry = Entry {
            generation,
            slot: slot.clone(),
            published,
        };
        match chat {
            Some(id) => {
                inner.per_chat.insert(id.to_string(), entry);
            }
            None => inner.pending = Some(entry),
        }
        Some(slot)
    }

    /// New chat's first turn made chat `id`: the agent it runs on is that
    /// chat's now, and the next New chat gets a fresh one.
    pub fn adopt_new(&self, id: &str, slot: &Slot) {
        let mut inner = self.inner();
        let (generation, published) = match inner.pending.take() {
            Some(e) if Arc::ptr_eq(&e.slot, slot) => (e.generation, e.published),
            other => {
                inner.pending = other;
                // Never reached by the window's own paths (its New chat
                // agent is the pending one); a held slot publishes next
                // time its settings change.
                (inner.generation, Published::default())
            }
        };
        inner.per_chat.insert(
            id.to_string(),
            Entry {
                generation,
                slot: slot.clone(),
                published,
            },
        );
    }

    /// Point `chat`'s agent at `resume` when it is idle. A running turn's
    /// agent carries its own; a chat with no agent reads its resume when
    /// one is made.
    pub fn adopt(&self, chat: Option<&str>, resume: Option<String>) {
        let slot = {
            let inner = self.inner();
            let entry = match chat {
                Some(id) => inner.per_chat.get(id),
                None => inner.pending.as_ref(),
            };
            entry.map(|e| e.slot.clone())
        };
        if let Some(slot) = slot
            && let Ok(mut agent) = slot.try_lock()
        {
            agent.set_resume(resume);
        }
    }

    /// Drop a chat's agent (the chat was deleted). Its running turn, if
    /// any, keeps the agent it holds.
    pub fn forget(&self, id: &str) {
        self.inner().per_chat.remove(id);
    }

    /// The chats whose agent is running a turn now, sorted.
    pub fn running(&self) -> Vec<String> {
        let inner = self.inner();
        let mut ids: Vec<String> = inner
            .per_chat
            .iter()
            .filter(|(_, e)| e.slot.try_lock().is_err())
            .map(|(id, _)| id.clone())
            .collect();
        ids.sort();
        ids
    }
}

/// Keep what a later turn can use: agents of the current generation, and
/// any agent a running turn holds.
fn prune(inner: &mut Inner) {
    let generation = inner.generation;
    let live = inner.spec.is_some();
    inner
        .per_chat
        .retain(|_, e| (live && e.generation == generation) || e.slot.try_lock().is_err());
    if inner
        .pending
        .as_ref()
        .is_some_and(|e| !((live && e.generation == generation) || e.slot.try_lock().is_err()))
    {
        inner.pending = None;
    }
}

/// Whether a spec runs with tools: none named is the CLI's whole set; an
/// empty list (`--tools ""`) is none (the cache key's own rule,
/// `record::cache_key`).
fn tools_on(spec: &AgentSpec) -> bool {
    spec.tools.as_ref().is_none_or(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn agent(model: &str) -> ClaudeCodeAgent {
        let mut spec = AgentSpec::new(PathBuf::from("/tmp"));
        spec.model = Some(model.into());
        ClaudeCodeAgent::new(spec)
    }

    /// A connection whose rail has tools off (`--tools ""`).
    fn agent_tools_off(model: &str) -> ClaudeCodeAgent {
        let mut spec = AgentSpec::new(PathBuf::from("/tmp"));
        spec.model = Some(model.into());
        spec.tools = Some(Vec::new());
        ClaudeCodeAgent::new(spec)
    }

    /// A chat's own spec built off screen (`jobs::home_spec`): tools on.
    fn own_spec(model: &str) -> AgentSpec {
        let mut spec = AgentSpec::new(PathBuf::from("/tmp"));
        spec.model = Some(model.into());
        spec
    }

    fn tools_of(slot: &Slot) -> bool {
        tools_on(slot.try_lock().unwrap().spec())
    }

    /// Item 1094, the door's `chat start` and a writable job's first run:
    /// the chat on screen has its tools off. The new chat never borrows
    /// that — `prepare_as` is told to build it a spec of its own, and the
    /// run goes on that one, with tools.
    #[tokio::test]
    async fn a_new_door_or_job_chat_never_borrows_the_screens_tools_off() {
        let agents = Agents::default();
        agents.connect(agent_tools_off("screen"), Some("screen"));
        assert!(agents.borrows_tools_off("door", true, None));
        assert!(
            agents.reserve_for_job("door", false, true, None).is_err(),
            "no spec with tools to run on yet"
        );
        agents.keep_for_job("door", own_spec("own"));
        assert!(!agents.borrows_tools_off("door", true, None));
        agents.reserve_for_job("door", false, true, None).unwrap();
        let made = agents.make_reserved("door", None).expect("the kept spec");
        assert!(tools_of(&made), "runs with tools");
        assert_eq!(
            made.try_lock().unwrap().spec().model.as_deref(),
            Some("own")
        );
        // The chat on screen keeps its switch.
        assert!(!tools_of(&ready(agents.slot(Some("screen")))));
    }

    /// Item 1094, the door's `chat send` into a chat that already ran on a
    /// tools-off agent: that idle agent gives way to a spec with tools.
    #[tokio::test]
    async fn a_door_send_replaces_the_chats_own_tools_off_agent() {
        let agents = Agents::default();
        agents.connect(agent_tools_off("screen"), Some("door"));
        assert!(agents.borrows_tools_off("door", true, None));
        agents.keep_for_job("door", own_spec("own"));
        assert!(
            agents.existing("door").is_none(),
            "the tools-off agent left"
        );
        agents.reserve_for_job("door", false, true, None).unwrap();
        assert!(tools_of(&agents.make_reserved("door", None).unwrap()));
    }

    /// Full review 2026-12-16, M2: item 1295's aside on another project's
    /// chat made its agent through `keep_for_job`, which left the chat
    /// `reserved` — read by `auto_compact::queued_for` as a message waiting,
    /// so the chat never compacted automatically and the away server's
    /// compaction was put off as busy, until a relaunch. Its agent is made
    /// from its own project's spec now, and nothing is kept: the chat reads
    /// as queued only when something is.
    #[tokio::test]
    async fn an_asides_own_project_agent_leaves_its_chat_unqueued() {
        let agents = Agents::default();
        agents.connect(agent("rail"), Some("open"));
        let made = agents.make_own("other", own_spec("its-own"), Some("s-9".into()));
        assert!(!agents.reserved("other"), "nothing waits to go in it");
        let side = agents
            .published("other")
            .expect("its agent")
            .spec()
            .unwrap();
        assert_eq!(side.model.as_deref(), Some("its-own"), "its own project's");
        assert_eq!(side.resume.as_deref(), Some("s-9"));
        // An agent it already has wins.
        let again = agents.make_own("other", own_spec("another"), None);
        assert!(Arc::ptr_eq(&made, &again));
        // A real reservation (a scheduled message) still reads as one.
        agents.keep_for_job("sched", own_spec("x"));
        assert!(agents.reserved("sched"));
    }

    /// Item 1094: with tools on the screen, a writable run borrows the
    /// newest connection as before (no spec is built for it).
    #[tokio::test]
    async fn a_door_chat_borrows_the_newest_connection_when_it_has_tools() {
        let agents = Agents::default();
        agents.connect(agent("screen"), Some("screen"));
        assert!(!agents.borrows_tools_off("door", true, None));
        agents.reserve_for_job("door", false, true, None).unwrap();
        let made = agents.make_reserved("door", None).unwrap();
        assert!(tools_of(&made));
        assert_eq!(
            made.try_lock().unwrap().spec().model.as_deref(),
            Some("screen")
        );
    }

    /// Item 1094: Home's scan and a read-only job (or `chat start
    /// --read-only`) are unchanged — held to the Chat policy, they may run
    /// on whatever the screen has.
    #[tokio::test]
    async fn a_read_only_run_is_unchanged_by_the_tools_rule() {
        let agents = Agents::default();
        agents.connect(agent_tools_off("screen"), Some("screen"));
        agents.reserve_for_job("scan", true, true, None).unwrap();
        assert!(policy_of(&agents.make_reserved("scan", None).unwrap()));
    }

    fn ready(found: Found) -> Slot {
        match found {
            Found::Ready(s) => s,
            _ => panic!("expected an agent"),
        }
    }

    /// Backlog 535: a chat with a scheduled message keeps its spec through
    /// later connects (a project switch reconnects, and prunes every idle
    /// agent), and a send into it off screen runs on that spec.
    #[tokio::test]
    async fn a_reserved_spec_outlives_later_connects_and_makes_the_chats_agent() {
        let agents = Agents::default();
        agents.connect(agent("college-opus"), Some("college"));
        assert!(agents.reserve("college", true), "the chat on screen");
        // He opens another project: a new connection, the old agent pruned.
        agents.connect(agent("value-haiku"), Some("value"));
        assert!(agents.existing("college").is_none());
        assert!(agents.reserved("college"));
        let slot = agents
            .make_reserved("college", Some("resume-c".into()))
            .expect("made from the kept spec");
        let a = slot.try_lock().unwrap();
        assert_eq!(a.spec().model.as_deref(), Some("college-opus"));
        assert_eq!(a.spec().resume.as_deref(), Some("resume-c"));
        drop(a);
        // The one made is the chat's now: asked again, the same agent.
        let again = agents.make_reserved("college", None).unwrap();
        assert!(Arc::ptr_eq(&slot, &again));
        agents.release("college");
        assert!(!agents.reserved("college"));
    }

    #[tokio::test]
    async fn reserve_takes_the_chats_own_idle_agent_else_the_newest_spec_only_for_the_focus() {
        let agents = Agents::default();
        assert!(
            !agents.reserve("a", true),
            "off the agent engine: nothing to keep"
        );
        agents.connect(agent("first"), Some("a"));
        agents.connect(agent("second"), Some("b"));
        // Chat a is not on screen and has no agent of this connection: the
        // newest spec is chat b's, not a's to keep.
        assert!(!agents.reserve("a", false));
        assert!(agents.make_reserved("a", None).is_none());
        // On screen, with its turn holding its agent: the newest spec.
        let b = ready(agents.slot(Some("b")));
        let _turn = b.lock_owned().await;
        assert!(agents.reserve("b", true));
        // One kept before stays when there is nothing newer to take.
        agents.connect(agent("third"), Some("c"));
        assert!(agents.reserve("b", false), "the earlier one stays");
    }

    /// Item 893, the same rule for a scheduled send's kept spec: New
    /// chat's or another chat's spec is never kept for the chat on screen;
    /// one kept before stays.
    #[tokio::test]
    async fn reserve_never_keeps_another_connections_spec() {
        let agents = Agents::default();
        agents.connect(agent("new-chat"), None);
        assert!(!agents.reserve("a", true), "New chat's spec");
        assert!(agents.make_reserved("a", None).is_none());
        agents.connect(agent("a-own"), Some("a"));
        assert!(agents.reserve("a", true), "a's own");
        agents.connect(agent("b-own"), Some("b"));
        assert!(agents.reserve("a", true), "the one kept before stays");
        let slot = agents.make_reserved("a", None).expect("a's kept spec");
        assert_eq!(
            slot.try_lock().unwrap().spec().model.as_deref(),
            Some("a-own")
        );
        assert!(!agents.reserve("c", true), "built for b");
    }

    /// Item 893: a keep-warm ping takes the newest spec for the chat on
    /// screen only when that spec was built for it — never New chat's,
    /// which a launch can connect first while the chat is focused.
    #[tokio::test]
    async fn the_keep_warm_spec_is_never_another_connections() {
        let agents = Agents::default();
        agents.connect(agent("new-chat"), None);
        assert!(agents.spec_of("a", true).is_none(), "New chat's spec");
        agents.connect(agent("a-own"), Some("a"));
        let own = agents.spec_of("a", true).expect("a's own agent");
        assert_eq!(own.model.as_deref(), Some("a-own"));
        agents.connect(agent("b-own"), Some("b"));
        assert!(agents.spec_of("c", true).is_none(), "built for b");
    }

    #[tokio::test]
    async fn two_chats_lock_their_own_agents_at_once() {
        let agents = Agents::default();
        agents.connect(agent("haiku"), Some("a"));
        let a = ready(agents.slot(Some("a")));
        let _turn_a = a.lock_owned().await;
        // Chat B has no agent yet: one is made from the spec, and its lock
        // is free while A's turn holds A's.
        assert!(matches!(agents.slot(Some("b")), Found::Make));
        let b = agents.make(Some("b"), Some("resume-b".into())).unwrap();
        let turn_b = b
            .try_lock_owned()
            .expect("B's agent must not wait on A's turn");
        assert_eq!(turn_b.spec().resume.as_deref(), Some("resume-b"));
        assert_eq!(agents.running(), vec!["a".to_string(), "b".to_string()]);
    }

    /// Items 1265 + 1266 (his rule 2026-12-14): a pinned aside sends while
    /// the chat's turn holds its agent. Its send path reads only the
    /// published settings — no lock taken, nothing awaited — and they are
    /// the last finished turn's, not the running one's.
    #[tokio::test]
    async fn a_pinned_aside_sends_while_the_chats_turn_runs() {
        use nightloom_service::agent::aside_pin::AsidePin;
        let agents = Agents::default();
        agents.connect(agent("opus"), Some("a"));
        {
            let slot = ready(agents.slot(Some("a")));
            let mut idle = slot.lock().await;
            idle.set_resume(Some("finished-1".into()));
        }
        // The turn starts and holds the agent.
        let slot = ready(agents.slot(Some("a")));
        let mut turn = slot.clone().lock_owned().await;
        // A plain, synchronous read: had it touched the agent's lock it
        // could not return while the turn holds it.
        let side = agents
            .published("a")
            .expect("published without the lock")
            .side_agent()
            .expect("a side agent");
        assert_eq!(side.spec().resume.as_deref(), Some("finished-1"));
        assert!(slot.try_lock().is_err(), "the turn still holds its agent");
        // Its process: its own thread's session, nothing of the turn's.
        let mut spec = side.spec().aside().unwrap();
        spec.pin_aside(&AsidePin::Continue {
            session: "aside-1".into(),
        });
        assert_eq!(spec.resume.as_deref(), Some("aside-1"));
        assert!(!spec.fork_session && !spec.no_session_persistence);
        // The turn lands: the next aside reads its settings.
        turn.set_resume(Some("finished-2".into()));
        drop(turn);
        let next = agents.published("a").unwrap().spec().unwrap();
        assert_eq!(next.resume.as_deref(), Some("finished-2"));
    }

    /// The pinned path never reaches for the chat's agent lock or its busy
    /// state (his correctness check, 2026-12-14) — ~~read from its source
    /// text~~ (item 980: a test of spelling, not behaviour; full review
    /// 2026-12-16): `pinned_agent_in` is synchronous, so it returning while
    /// the chat's turn holds its agent and its log is the proof. A chat
    /// compacted in place with no reply since is refused in words then — but
    /// a thread continuing its own saved session is not (aside.rs:1690).
    #[tokio::test]
    async fn the_pinned_send_path_never_waits_on_the_chats_turn() {
        use crate::commands::aside::{NO_SESSION_TURN_RUNS, Placed, pinned_agent_in};
        let agents = Agents::default();
        agents.connect(agent("opus"), Some("a"));
        {
            let slot = ready(agents.slot(Some("a")));
            slot.lock().await.set_resume(Some("finished-1".into()));
        }
        let slot = ready(agents.slot(Some("a")));
        let mut turn = slot.clone().lock_owned().await;
        // The log is held by the turn (`None`), the agent is locked.
        let (side, seed) = pinned_agent_in(&agents, "a", None, Placed::Here, &|_| false)
            .expect("asked while the turn runs");
        assert_eq!(side.spec().resume.as_deref(), Some("finished-1"));
        assert_eq!(seed, None);
        assert!(slot.try_lock().is_err(), "the turn still holds its agent");
        // Compacted in place, its first new reply running: no chat session.
        turn.set_resume(None);
        drop(turn);
        let _turn = slot.clone().lock_owned().await;
        assert_eq!(
            pinned_agent_in(&agents, "a", None, Placed::Here, &|_| false).map(|(_, s)| s),
            Err(NO_SESSION_TURN_RUNS.to_string()),
            "a new thread has nothing to branch from yet"
        );
        let (side, seed) = pinned_agent_in(&agents, "a", None, Placed::Here, &|_| true)
            .expect("a thread on its own session is not refused");
        assert_eq!((side.spec().resume.as_deref(), seed), (None, None));
    }

    /// Item 1274 + 1295: a chat of a project not opened since launch, with no
    /// agent and no kept spec, is refused in words — never asked on the open
    /// project's settings; a spec kept for it is used. ~~Read from source
    /// text~~ (item 980, full review 2026-12-16): by behaviour.
    #[test]
    fn a_closed_projects_chat_is_refused_unless_a_spec_is_kept() {
        use crate::commands::aside::{FOREIGN_PROJECT, Placed, pinned_agent_in};
        let agents = Agents::default();
        agents.connect(agent("rail"), Some("open"));
        assert_eq!(
            pinned_agent_in(&agents, "b", None, Placed::Foreign, &|_| true).err(),
            Some(FOREIGN_PROJECT.to_string())
        );
        assert!(
            agents.published("b").is_none(),
            "no agent made on the rail's settings"
        );
        let mut kept = own_spec("own");
        kept.resume = Some("b-1".into());
        agents.keep_for_job("b", kept);
        let (side, _) = pinned_agent_in(&agents, "b", None, Placed::Foreign, &|_| true)
            .expect("asked on the kept spec");
        assert_eq!(side.spec().model.as_deref(), Some("own"));
    }

    /// Item 1274 (his rule, 2026-12-14): an aside asks of its own chat, never
    /// "whichever chat is open". `ask_aside` takes the chat the window names
    /// (`aside_target` → `chat_target`), as do its warm-up and its session's
    /// trash; the focus is read only when no chat is named (an older call).
    /// Still read from source text: these take the app's whole `AppState`,
    /// which no test here can build (the pinned half above is behaviour).
    #[test]
    fn an_aside_asks_of_its_own_chat_not_the_open_one() {
        let src = include_str!("commands/aside.rs");
        let body = |name: &str| {
            let start = src.find(name).expect(name);
            let rest = &src[start..];
            rest[..rest.find("\n}\n").expect("its end")].to_string()
        };
        let ask = body("pub(crate) async fn ask_aside(");
        assert!(ask.contains("chat: Option<String>") && ask.contains("project: Option<String>"));
        assert!(ask.contains("aside_target(&state, chat.as_deref(), project.as_deref())"));
        assert!(
            !ask.contains("state.chats.target()"),
            "ask_aside reads the focus"
        );
        let target = body("pub(crate) async fn aside_target(");
        assert!(target.contains("chat_target(state, id, project)"));
        let warm = body("pub(crate) async fn prewarm_aside(");
        assert!(warm.contains("state.chats.target_at(id)"));
        let trash = body("pub(crate) async fn trash_aside_session(");
        assert!(trash.contains("state.chats.focus()"));
    }

    #[tokio::test]
    async fn a_connect_never_swaps_a_running_turns_agent() {
        let agents = Agents::default();
        agents.connect(agent("haiku"), Some("a"));
        let a = ready(agents.slot(Some("a")));
        let turn = a.clone().lock_owned().await;
        agents.connect(agent("sonnet"), Some("a"));
        // Still the running turn's agent, so a command waits on its own turn.
        let again = ready(agents.slot(Some("a")));
        assert!(Arc::ptr_eq(&again, &a));
        drop(turn);
        // Idle now and built by an older connection: remade from the new spec.
        assert!(matches!(agents.slot(Some("a")), Found::Make));
        let remade = agents.make(Some("a"), None).unwrap();
        assert_eq!(remade.lock().await.spec().model.as_deref(), Some("sonnet"));
    }

    /// Backlog 205: the window reconnects with chat B's model when B is
    /// opened; chat A's running turn stays on A's model, and B's agent is
    /// B's.
    #[tokio::test]
    async fn another_chats_connect_leaves_a_running_turn_on_its_model() {
        let agents = Agents::default();
        agents.connect(agent("sonnet"), Some("a"));
        let a = ready(agents.slot(Some("a")));
        let turn = a.clone().lock_owned().await;
        agents.connect(agent("haiku"), Some("b"));
        let still = ready(agents.slot(Some("a")));
        assert!(Arc::ptr_eq(&still, &a));
        assert_eq!(turn.spec().model.as_deref(), Some("sonnet"));
        let b = ready(agents.slot(Some("b")));
        assert_eq!(b.lock().await.spec().model.as_deref(), Some("haiku"));
    }

    #[tokio::test]
    async fn new_chats_agent_goes_with_the_chat_it_made() {
        let agents = Agents::default();
        agents.connect(agent("haiku"), None);
        let pending = ready(agents.slot(None));
        agents.adopt_new("made", &pending);
        assert!(Arc::ptr_eq(&ready(agents.slot(Some("made"))), &pending));
        // The next New chat gets its own agent.
        assert!(matches!(agents.slot(None), Found::Make));
    }

    fn policy_of(slot: &Slot) -> bool {
        slot.try_lock().unwrap().spec().chat_policy
    }

    /// Item 759, the Mac's half: the held job's agent refuses connector
    /// Item 763 (blocker 2041): Home's scan runs on Opus 5.5 low — a kept
    /// spec takes them, and an idle agent on another model is replaced.
    #[tokio::test]
    async fn homes_scan_runs_on_the_model_and_effort_it_names() {
        let agents = Agents::default();
        agents.connect(agent("open"), Some("job"));
        agents.reserve_for_job("job", true, true, None).unwrap();
        agents
            .pick_for_job("job", "claude-opus-5-5", "low")
            .unwrap();
        let slot = agents.make_reserved("job", None).expect("a kept spec");
        let spec = slot.try_lock().unwrap().spec().clone();
        assert_eq!(spec.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(spec.effort.as_deref(), Some("low"));
        assert!(spec.chat_policy, "still held read-only");
        // The same pick again keeps the agent it made.
        agents.reserve_for_job("job", true, true, None).unwrap();
        agents
            .pick_for_job("job", "claude-opus-5-5", "low")
            .unwrap();
        assert!(agents.existing("job").is_some());
    }

    /// Item 804: Home's scan gets his connectors, less the ones he turned
    /// off for Home, on an agent that still refuses their writers; the
    /// chat on screen is left without them.
    #[tokio::test]
    async fn homes_scan_gets_the_connectors_and_still_refuses_their_writers() {
        let agents = Agents::default();
        agents.connect(agent("open"), Some("job"));
        agents.connect(agent("open"), Some("other"));
        agents.reserve_for_job("job", true, true, None).unwrap();
        let off = vec!["claude.ai Google Drive".to_string()];
        agents.connectors_for_job("job", off.clone()).unwrap();
        let slot = agents.make_reserved("job", None).expect("a kept spec");
        let spec = slot.try_lock().unwrap().spec().clone();
        assert!(spec.claude_ai_connectors);
        assert_eq!(spec.claude_ai_blocked, off);
        assert!(spec.refuses_mcp_writers(), "still held read-only");
        let other = ready(agents.slot(Some("other")));
        assert!(!other.try_lock().unwrap().spec().claude_ai_connectors);
        // The same again keeps the agent it made; a changed list remakes it.
        agents.reserve_for_job("job", true, true, None).unwrap();
        agents.connectors_for_job("job", off).unwrap();
        assert!(agents.existing("job").is_some());
        agents.connectors_for_job("job", Vec::new()).unwrap();
        assert!(agents.existing("job").is_none());
    }

    /// writes; the open chat's writer agent does not.
    #[tokio::test]
    async fn a_read_only_jobs_agent_refuses_connector_writes() {
        // `refuses_mcp_writers` is what registers the connector-writes
        // deny in `--settings` (the service crate's tests read the JSON).
        let denies =
            |slot: &Slot| -> bool { slot.try_lock().unwrap().spec().refuses_mcp_writers() };
        let agents = Agents::default();
        agents.connect(agent("open"), Some("job"));
        assert!(!denies(&ready(agents.slot(Some("job")))));
        agents.reserve_for_job("job", true, true, None).unwrap();
        let made = agents.make_reserved("job", None).unwrap();
        assert!(denies(&made));
    }

    /// Item 1095: a job into a chat that has a spec of its own runs on it,
    /// not on the newest connection's, which was built for the chat on
    /// screen (its thread, its held prompt): the run would read none of
    /// the job's chat's cache. A chat with no spec of its own still takes
    /// the newest.
    #[tokio::test]
    async fn a_jobs_turn_runs_on_its_chats_own_spec_not_the_newest() {
        let agents = Agents::default();
        agents.connect(agent("own"), Some("job"));
        assert!(agents.newest_is_for("job"));
        agents.connect(agent("shown"), Some("other"));
        assert!(!agents.newest_is_for("job"));
        // The connect let the off-screen chat's agent go: nothing of its own,
        // so `prepare_as` builds and keeps one (here, a kept spec).
        assert!(!agents.has_spec_for("job"));
        let mut own = AgentSpec::new(PathBuf::from("/tmp"));
        own.model = Some("own".into());
        agents.keep_for_job("job", own);
        agents.reserve_for_job("job", false, true, None).unwrap();
        let made = agents.make_reserved("job", None).expect("a kept spec");
        assert_eq!(
            made.try_lock().unwrap().spec().model.as_deref(),
            Some("own"),
            "the chat's own spec, not the newest connection's"
        );
        // Read-only: the same spec, under the Chat policy.
        agents.reserve_for_job("job", true, true, None).unwrap();
        let made = agents.make_reserved("job", None).expect("a kept spec");
        let spec = made.try_lock().unwrap().spec().clone();
        assert_eq!(spec.model.as_deref(), Some("own"));
        assert!(spec.chat_policy);
        // No spec of its own (a new job chat): the newest connection's.
        agents.reserve_for_job("fresh", false, true, None).unwrap();
        let made = agents.make_reserved("fresh", None).expect("a kept spec");
        assert_eq!(
            made.try_lock().unwrap().spec().model.as_deref(),
            Some("shown")
        );
    }

    /// Item 1238: a job runs unattended, so its run never has the Browser
    /// (each Claude in Chrome call would wait for a card) — not from the
    /// newest connection's rail, not from its chat's own idle agent.
    #[tokio::test]
    async fn a_jobs_run_never_has_the_browser() {
        let agents = Agents::default();
        let mut on = AgentSpec::new(PathBuf::from("/tmp"));
        on.model = Some("open".into());
        on.browser = true;
        agents.connect(ClaudeCodeAgent::new(on), Some("job"));
        agents.reserve_for_job("job", false, true, None).unwrap();
        let made = agents.make_reserved("job", None).expect("a kept spec");
        let spec = made.try_lock().unwrap().spec().clone();
        assert_eq!(spec.model.as_deref(), Some("open"));
        assert!(!spec.browser, "the job's own idle agent loses the browser");
        agents.reserve_for_job("fresh", false, true, None).unwrap();
        let made = agents.make_reserved("fresh", None).expect("a kept spec");
        assert!(!made.try_lock().unwrap().spec().browser, "nor the newest's");
    }

    /// Item 746's review: the job's chat is the one on screen, its idle
    /// agent made from the open chat's spec (writers on). A read-only run
    /// drops it and keeps the spec under the Chat policy; the send's
    /// `existing` then finds nothing and `make_reserved` builds the held one.
    #[tokio::test]
    async fn a_read_only_job_never_runs_on_the_open_chats_writers() {
        let agents = Agents::default();
        agents.connect(agent("open"), Some("job"));
        assert!(!policy_of(&ready(agents.slot(Some("job")))));
        agents.reserve_for_job("job", true, true, None).unwrap();
        assert!(
            agents.existing("job").is_none(),
            "the writer agent is dropped"
        );
        let made = agents.make_reserved("job", None).unwrap();
        assert!(policy_of(&made));
        assert_eq!(
            made.try_lock().unwrap().spec().model.as_deref(),
            Some("open")
        );
        // The next run: its own idle agent of this connection, under the
        // policy, is kept as is.
        agents.reserve_for_job("job", true, true, None).unwrap();
        assert!(Arc::ptr_eq(&agents.existing("job").unwrap(), &made));
    }

    /// A second connection (he opens another project) after the run was
    /// prepared keeps the job's spec; an older agent of the job's chat is
    /// pruned, and the run is made from the kept, held spec — never the
    /// new connection's.
    #[tokio::test]
    async fn a_later_connection_keeps_the_jobs_held_spec() {
        let agents = Agents::default();
        agents.connect(agent("college"), Some("other"));
        agents.reserve_for_job("job", true, true, None).unwrap();
        agents.connect(agent("value"), Some("elsewhere"));
        let made = agents.make_reserved("job", None).unwrap();
        assert!(policy_of(&made));
        assert_eq!(
            made.try_lock().unwrap().spec().model.as_deref(),
            Some("college")
        );
        // Prepared again with the project no longer open: the kept spec.
        agents.forget("job");
        agents.reserve_for_job("job", true, false, None).unwrap();
        let again = agents.make_reserved("job", None).unwrap();
        assert!(policy_of(&again));
        assert_eq!(
            again.try_lock().unwrap().spec().model.as_deref(),
            Some("college")
        );
    }

    /// Approving the plan lets the next run write; taking it back holds it
    /// again — the agent under the other policy is dropped each time.
    #[tokio::test]
    async fn approving_and_taking_back_swap_the_jobs_agent() {
        let agents = Agents::default();
        agents.connect(agent("open"), Some("other"));
        agents.reserve_for_job("job", true, true, None).unwrap();
        let ro = agents.make_reserved("job", None).unwrap();
        agents.reserve_for_job("job", false, true, None).unwrap();
        assert!(agents.existing("job").is_none());
        let rw = agents.make_reserved("job", None).unwrap();
        assert!(!Arc::ptr_eq(&ro, &rw));
        assert!(!policy_of(&rw));
        agents.reserve_for_job("job", true, true, None).unwrap();
        assert!(agents.existing("job").is_none());
        assert!(policy_of(&agents.make_reserved("job", None).unwrap()));
    }

    #[tokio::test]
    async fn a_job_waits_rather_than_run_on_a_spec_it_cannot_trust() {
        let agents = Agents::default();
        let off = agents.reserve_for_job("job", true, true, None).unwrap_err();
        assert!(off.contains("not connected"), "{off}");
        agents.connect(agent("open"), Some("other"));
        let shut = agents
            .reserve_for_job("job", true, false, None)
            .unwrap_err();
        assert!(shut.contains("not open"), "{shut}");
        // The open chat runs in /tmp; the job's project is elsewhere.
        let folder = agents
            .reserve_for_job("job", true, true, Some(std::path::Path::new("/elsewhere")))
            .unwrap_err();
        assert!(folder.contains("project folder"), "{folder}");
        assert!(!agents.reserved("job"), "nothing kept on a refusal");
        // Its turn holds its agent: wait, and leave the agent alone.
        agents.connect(agent("open"), Some("job"));
        let slot = ready(agents.slot(Some("job")));
        let _turn = slot.clone().lock_owned().await;
        let busy = agents.reserve_for_job("job", true, true, None).unwrap_err();
        assert!(busy.contains("running a turn"), "{busy}");
        assert!(Arc::ptr_eq(&agents.existing("job").unwrap(), &slot));
    }

    /// Item 763 H4: with another project open (its connection the newest)
    /// and after a relaunch (no connection at all), a Home job's run goes
    /// on Home's own spec, kept off screen, held read-only — never the open
    /// project's.
    #[tokio::test]
    async fn a_home_job_runs_on_homes_own_spec_whatever_project_is_open() {
        let agents = Agents::default();
        let mut home = AgentSpec::new(PathBuf::from("/home-folder"));
        home.model = Some("home-model".into());
        // After a relaunch: nothing connected, only Home's kept spec.
        assert!(!agents.has_spec_for("scan"));
        agents.keep_for_job("scan", home.clone());
        assert!(agents.has_spec_for("scan"));
        agents.reserve_for_job("scan", true, false, None).unwrap();
        let slot = agents.make_reserved("scan", None).unwrap();
        {
            let a = slot.lock().await;
            assert_eq!(a.spec().workspace, PathBuf::from("/home-folder"));
            assert!(a.spec().chat_policy, "held read-only");
        }
        // Another project open: its connection is the newest, and Home's
        // run still goes on Home's spec.
        let agents = Agents::default();
        agents.connect(agent("other-project"), Some("open-chat"));
        agents.keep_for_job("scan", home);
        agents.reserve_for_job("scan", true, false, None).unwrap();
        let slot = agents.make_reserved("scan", None).unwrap();
        let a = slot.lock().await;
        assert_eq!(a.spec().workspace, PathBuf::from("/home-folder"));
        assert_eq!(a.spec().model.as_deref(), Some("home-model"));
    }

    #[test]
    fn off_the_agent_engine_there_is_nothing_to_lock() {
        let agents = Agents::default();
        assert!(matches!(agents.slot(Some("a")), Found::Off));
        agents.connect(agent("haiku"), Some("a"));
        agents.disconnect();
        assert!(matches!(agents.slot(Some("a")), Found::Off));
        assert!(!agents.connected());
    }
}
