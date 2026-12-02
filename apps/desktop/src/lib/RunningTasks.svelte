<script lang="ts">
  import { tip } from "./tip";
  import { tabPlace } from "./tabPlace"; // Item 715: the view keeps its scroll across close and reopen.
  /**
   * Running tasks (nightshift backlog 152, 2026-09-17): the subagents of
   * the open chat, one row each, like the Claude app's panel — type,
   * model, running or done, elapsed, tokens, tool uses — and *View
   * transcript*, which opens the child's calls, results and words as a
   * tab (`tabs.ts`, kind `subagent`). Live while a child runs: the rows
   * are `app.subagents`, replaced by the translator's `subagent_status`
   * event on every change. Opened from the top bar's agents chip; the
   * overlay in `App.svelte` closes it like the Context page.
   *
   * Redesign (backlog 267, 2026-09-30): ~~one table of every send's agents
   * under `18 agents · 3 running · 18 of 6`~~ — grouped lists whose counts
   * add up to the header's (`taskGroups.ts`): the chats running, then
   * the agents running, then the latest send's finished ones (with Running,
   * the top bar chip's `N agents`), then the earlier sends, folded. One
   * line per row, the same columns in every group, a wider sheet.
   *
   * The figures, and what each is (the translator's doc has the
   * measurement): *tokens* is the CLI's own number for the agent — the
   * latest round's whole request and response, the same figure the
   * `Agent` tool's result and the Claude app show; the hover breaks it
   * down as the sum over the child's rounds (prompt, output, cache read,
   * cache write). *tool uses* is the CLI's count. *elapsed* is the CLI's
   * `duration_ms` once it has reported one, the window's clock until then.
   *
   * Everywhere (backlog 309, 2026-10-04): ~~"Chats running", the turns
   * alone~~ — the first group is every run in every project (`allRunning`,
   * the list the quit guard reads too): turns, councils, subagents, asides,
   * note edits, the dream and capture, Nightshift. A row with a chat opens
   * it — in its own project, at the running turn (`openRun`). Opened from
   * the badge at the tab strip's end as well as the agents chip.
   *
   * By project (item 558, 2026-11-10; his "doesn't [sort] by project so I
   * can't easily see … the tasks that are running within the project that
   * I'm in", "way too wide"): ~~one flat "Running everywhere" list~~ under
   * Filament IV — project → chat → its agents and asides (`runGroups.ts`),
   * the open project first and open, the others folded to a count (each
   * fold kept, `viewState`), and the sheet narrowed from 68rem to 50rem.
   * Classic keeps its flat list and width (item 542: the backup layout as
   * it was; blocker 1754).
   */
  import {
    app,
    liveChats,
    openChatSubagents,
    openContent,
    openRun,
    subagentRunning,
    type LiveChat,
    type SubagentRow,
  } from "./state.svelte";
  import { fmtTokens } from "./tokens";
  import { budgetChip, budgetTitle } from "./budget";
  import { wrapAsk, wrapTarget, wrapUp } from "./budgetWrap.svelte";
  import { runsLine, shortModel } from "./subagentRows";
  import { capsLine, fmtElapsed, groupAgents, rowElapsedMs, rowState, stateLabel, summaryLine } from "./taskGroups";
  import Icon from "./Icon.svelte";
  import SilentHelper from "./SilentHelper.svelte";
  import { allRunning } from "./running.svelte";
  import type { RunEntry } from "./running";
  import { tasksFocus } from "./tasksFocus.svelte";
  import { onDestroy } from "svelte";
  import { viewGet, viewSet } from "./viewState";
  import { classic } from "./layout.svelte";
  import { groupRuns, projectSummary, type ChatRuns, type ProjectRuns } from "./runGroups";

  // Opened on one agent (backlog 357: a name on the still-running line):
  // its row is marked and scrolled into view; the mark goes with the panel.
  function focusRow(el: HTMLElement, id: string) {
    if (tasksFocus.id === id) requestAnimationFrame(() => el.scrollIntoView({ block: "nearest" }));
  }
  onDestroy(() => (tasksFocus.id = null));

  /** A ticking clock for the elapsed column while any child or chat runs. */
  let now = $state(Date.now());
  $effect(() => {
    if (!mine.some(subagentRunning) && runs.length === 0) return;
    const t = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(t);
  });

  /** The chats whose turns run now (nightshift backlog 159, A4): the
   *  chat on screen's and each one off screen — the header's count and the
   *  turn rows' tokens. */
  const chats = $derived(liveChats());
  /** Everything running, in every project (backlog 309), live: re-read
   *  each second with the clock, and on every start and end. */
  const runs = $derived(allRunning(now));
  function usageOf(r: RunEntry): string {
    if (r.kind !== "turn" && r.kind !== "council") return "";
    const c: LiveChat | undefined = chats.find((x) => x.session === r.session);
    return c?.usage ? fmtTokens(c.usage.input_tokens + c.usage.output_tokens) : "";
  }
  function runElapsed(r: RunEntry): string {
    return r.startedAt === null ? "" : fmtElapsed(now - r.startedAt);
  }
  /** Item 558: the runs by project, the open one first. */
  const byProject = $derived(groupRuns(runs, app.project?.id ?? null));
  /** Each project's fold, kept past the panel closing (practices §7): the
   *  open project open, the rest folded, until he says otherwise. */
  let foldTick = $state(0);
  function projectOpen(p: ProjectRuns): boolean {
    void foldTick;
    return viewGet(`tasks.proj.${p.key}`, p.here);
  }
  function toggleProject(p: ProjectRuns): void {
    viewSet(`tasks.proj.${p.key}`, !projectOpen(p), p.here);
    foldTick++;
  }
  /** A chat's line: what its turn does, else its first part's. */
  function chatHead(c: ChatRuns): RunEntry {
    return c.turn ?? c.parts[0];
  }
  /** A row with a chat opens it, in its project, at the running turn. */
  function canOpen(r: RunEntry): boolean {
    return r.session !== null;
  }

  /** The open chat's rows (backlog 160: the store holds every chat's). */
  const mine = $derived(openChatSubagents());
  /** Running · finished in the latest send · earlier sends (267). */
  const groups = $derived(groupAgents(mine));
  /** Earlier sends fold by default: history, a click away. */
  // Item 495: past the overlay closing and opening again.
  let earlierOpen = $state(viewGet("tasks.earlier", false));
  $effect(() => viewSet("tasks.earlier", earlierOpen, false));

  /** The caps in force (backlog 165): this send's spawns of the per-send
   *  cap — lowered past `slow_at` of the window — the window itself, and
   *  (pass 2) the message's budget meter: `spent 4% of 35%`. */
  const caps = $derived(
    capsLine(
      app.draft.agentLimits,
      app.planUsage?.five_hour ?? null,
      mine.filter((r) => r.turn === app.turnSeq).length,
      app.turnBudget ? budgetChip(app.turnBudget) : null,
    ),
  );

  function elapsed(r: SubagentRow): string {
    return fmtElapsed(rowElapsedMs(r, now));
  }
  function sum(rs: SubagentRow[]): string {
    const n = rs.reduce((t, r) => t + r.tokens, 0);
    return n > 0 ? `${fmtTokens(n)} tokens` : "";
  }

  // Item 1077 (his "is that 87k this run, or the total?"): neither — its size now, the latest request's whole
  // context, which a continued helper carries from its earlier runs. Said on the hover, numbers first.
  function usageTitle(r: SubagentRow): string {
    const u = r.usage;
    const parts = [`${r.tokens.toLocaleString()} tokens — its size now: the latest request, whole context`];
    if ((r.runs?.length ?? 0) > 1) parts.push("Earlier runs' reading included; not a sum of runs");
    if (r.rounds > 0) {
      parts.push(`summed over ${r.rounds} round${r.rounds === 1 ? "" : "s"}: ${u.input_tokens.toLocaleString()} prompt · ${u.output_tokens.toLocaleString()} output`);
    }
    if (u.cache_read_tokens != null || u.cache_write_tokens != null) {
      parts.push(`cache read ${(u.cache_read_tokens ?? 0).toLocaleString()} · cache write ${(u.cache_write_tokens ?? 0).toLocaleString()}`);
    }
    return parts.join("\n");
  }

  /** Item 1077: each run of a continued helper, numbers first. */
  function runsTitle(r: SubagentRow): string {
    return runsLine(r.runs ?? [], fmtElapsed);
  }

  /** What the row's name hovers: the type, the task given, the prompt. */
  function nameTitle(r: SubagentRow): string {
    return [r.subagent_type || "agent", r.description, r.prompt].filter(Boolean).join("\n\n");
  }

  function sendLabel(i: number): string {
    return i === 0 ? "The send before" : `${i + 1} sends before`;
  }

  async function view(r: SubagentRow) {
    if (!app.activeSessionId) return;
    app.showTasks = false;
    await openContent({
      kind: "subagent",
      session: app.activeSessionId,
      toolUseId: r.tool_use_id,
      name: r.description || r.subagent_type || "subagent",
    });
  }

  function close() {
    app.showTasks = false;
  }

  /** *Wrap up* on the meter (nightshift backlog 192): the running chat
   *  finishes and writes its hand-off now; with nothing running, the open
   *  chat gets it as a message. */
  const wrapFor = $derived(app.turnBudget ? wrapTarget() : null);
  const wrapAsked = $derived(
    wrapFor !== null && app.busy && (wrapAsk.session === wrapFor || !!app.turnBudget?.wrap_at_ms),
  );
  let wrapping = $state(false);
  async function wrap(): Promise<void> {
    if (!wrapFor) return;
    wrapping = true;
    try {
      await wrapUp(wrapFor);
    } finally {
      wrapping = false;
    }
  }
</script>

{#snippet runCells(r: RunEntry)}
  <span class="state"><span class="dot"></span>{r.kind}</span>
  <span class="name" use:tip={[r.where, r.chat, r.doing].filter(Boolean).join("\n")}>
    {#if r.chat}<span class="desc">{r.chat}</span>{/if}
    <span class="doing">{r.doing}</span>
    {#if r.waiting}<span class="ask">waiting on you</span>{/if}
    {#if r.onScreen}<span class="tag">on screen</span>{/if}
  </span>
  <span class="model" use:tip={r.survivesQuit ? "Keeps running if the app quits" : ""}>{r.where}</span>
  <span class="num">{runElapsed(r)}</span>
  <span class="num" use:tip={"Tokens so far this turn: the latest request and reply"}>{usageOf(r)}</span>
  <span class="num"></span>
  <span class="act">
    {#if canOpen(r)}<span class="ns-btn ghost small" aria-hidden="true">Open <Icon name="chevr" size={11} /></span>{/if}
  </span>
{/snippet}

{#snippet chatCells(c: ChatRuns, h: RunEntry)}
  <span class="dot" class:wait={c.waiting}></span>
  <span class="cname">
    <span class="desc">{c.chat}</span>
    {#if c.onScreen}<span class="tag">on screen</span>{/if}
  </span>
  <span class="cdoing">{c.waiting ? "waiting on you" : h.doing}</span>
  <span class="num">{runElapsed(h)}</span>
  <span class="num">{usageOf(h)}</span>
  <span class="act">{#if canOpen(h)}<Icon name="chevr" size={12} />{/if}</span>
{/snippet}

{#snippet agentRow(r: SubagentRow)}
  {@const st = rowState(r)}
  <div class="row {st}" class:focus={tasksFocus.id === r.tool_use_id} use:focusRow={r.tool_use_id}>
    <span class="state">
      <span class="dot"></span>{stateLabel(r)}
    </span>
    <span class="name" use:tip={nameTitle(r)}>
      <span class="desc">{r.description || r.subagent_type || "agent"}</span>
      {#if r.description && r.subagent_type}<span class="type">{r.subagent_type}</span>{/if}
      {#if r.restored}<span class="tag" use:tip={r.fromTranscript ? "Rebuilt from the chat's log\nFigures read from the helper's own transcript" : "Rebuilt from the chat's log: the figures are what the CLI wrote into the result, the transcript is the recorded narrative"}>from the log</span>{/if}
      <!-- Item 1077: a helper continued after it finished (SendMessage) shows its runs apart. -->
      {#if (r.runs?.length ?? 0) > 1}<span class="tag runs" use:tip={runsTitle(r)}>{r.runs?.length} runs</span>{/if}
    </span>
    <span class="model">{shortModel(r.model)}</span>
    <span class="num" use:tip={(r.runs?.length ?? 0) > 1 ? "Time over every run\nThe waits between not counted" : ""}>{elapsed(r)}</span>
    <span class="num" use:tip={usageTitle(r)}>{r.tokens > 0 ? fmtTokens(r.tokens) : "–"}</span>
    <span class="num dim" use:tip={(r.runs?.length ?? 0) > 1 ? "Tool uses over every run" : "Tool uses: the CLI's count"}>{r.tool_uses}</span>
    <span class="act">
      <button class="ns-btn ghost small" onclick={() => void view(r)} use:tip={"Open this agent's calls, results and words as a tab"}>
        Transcript <Icon name="chevr" size={11} />
      </button>
    </span>
    <!-- Item 752 (blocker 2345): silent 15 min → the notice and Restart, on
         a line of its own under the row; nothing while it talks. -->
    <span class="silent-line"><SilentHelper row={r} /></span>
  </div>
{/snippet}

<div class="modal" role="dialog" aria-label="Running tasks">
  <div class="pane-head">
    <div class="titles">
      <h2 class="pane-title">Running tasks</h2>
      <span class="slug" use:tip={budgetTitle(app.turnBudget)}>{summaryLine(groups.counts, chats.length)}</span>
    </div>
    <span class="spacer"></span>
    {#if wrapFor}
      <button
        class="ns-btn outline small wrap"
        disabled={wrapping || wrapAsked}
        use:tip={app.busy
          ? "Tell the running chat to finish what is half-done, write its hand-off and stop — its next tool call carries it; no new subagents"
          : "Send this chat its wrap-up as a message: finish, write the hand-off, stop"}
        onclick={() => void wrap()}>{wrapAsked ? "Wrapping up…" : "Wrap up"}</button
      >
    {/if}
    <button class="close" use:tip={"Close"} aria-label="Close running tasks" onclick={close}><Icon name="x" size={14} /></button>
  </div>
  {#if mine.length > 0 || app.turnBudget}
    <div class="caps" use:tip={budgetTitle(app.turnBudget)}>{caps}</div>
  {/if}
  <div class="pane" use:tabPlace={"tasks:" + (app.activeSessionId ?? "new")}>
    {#if !classic() && runs.length > 0}
      <!-- Item 558: by project, then chat, then what runs inside it. -->
      {#each byProject as p (p.key)}
        {@const open = projectOpen(p)}
        <section class="proj" class:here={p.here} class:open data-project={p.where}>
          <button class="proj-head" aria-expanded={open} onclick={() => toggleProject(p)}>
            <span class="chev"><Icon name={open ? "chev" : "chevr"} size={12} /></span>
            <span class="proj-name">{p.where}</span>
            {#if p.here}<span class="here-tag">this project</span>{/if}
            <span class="spacer"></span>
            {#if p.waiting}<span class="ask">waiting on you</span>{/if}
            {#if !open}<span class="aside">{projectSummary(p)}</span>{/if}
            <span class="count live">{p.count}</span>
          </button>
          {#if open}
            <div class="proj-body">
              {#each p.chats as c (c.key)}
                {@const h = chatHead(c)}
                <div class="chat-run" class:waiting={c.waiting}>
                  {#if canOpen(h)}
                    <div
                      class="crow clickable"
                      role="button"
                      tabindex="0"
                      data-run={h.kind}
                      use:tip={[c.chat, h.doing, h.onScreen ? "on screen" : ""].filter(Boolean).join("\n") + "\nClick to open it"}
                      onclick={() => void openRun(h)}
                      onkeydown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          void openRun(h);
                        }
                      }}
                    >
                      {@render chatCells(c, h)}
                    </div>
                  {:else}
                    <div class="crow" data-run={h.kind} use:tip={h.doing}>{@render chatCells(c, h)}</div>
                  {/if}
                  {#each c.turn ? c.parts : c.parts.slice(1) as r (r.id)}
                    <div class="prow" data-run={r.kind} use:tip={r.doing}>
                      <span class="pkind">{r.kind}</span>
                      <span class="pdoing">{r.doing}</span>
                      <span class="num">{runElapsed(r)}</span>
                    </div>
                  {/each}
                </div>
              {/each}
            </div>
          {/if}
        </section>
      {/each}
    {/if}

    {#if classic() && (runs.length > 0 || mine.length > 0)}
      <!-- One column head for every group below: they share the columns. -->
      <div class="cols" aria-hidden="true">
        <span>state</span><span>{mine.length > 0 ? "agent" : "chat"}</span><span>{mine.length > 0 ? "model" : ""}</span><span class="num">elapsed</span><span class="num">tokens</span><span class="num">{mine.length > 0 ? "tools" : ""}</span><span></span>
      </div>
    {/if}
    {#if classic() && runs.length > 0}
      <section class="group chats" data-group="everywhere">
        <header class="group-head">
          <span class="ns-k">Running everywhere</span><span class="count live">{runs.length}</span>
          <span class="spacer"></span><span class="aside">every project · click a row to open it</span>
        </header>
        <div class="rows">
          {#each runs as r (r.id)}
            {#if canOpen(r)}
              <!-- The whole row opens its chat (a div: it holds the Open mark). -->
              <div
                class="row running clickable"
                role="button"
                tabindex="0"
                data-run={r.kind}
                onclick={() => void openRun(r)}
                onkeydown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    void openRun(r);
                  }
                }}
              >
                {@render runCells(r)}
              </div>
            {:else}
              <div class="row running" data-run={r.kind}>{@render runCells(r)}</div>
            {/if}
          {/each}
        </div>
      </section>
    {/if}

    {#if mine.length === 0}
      <p class="note">
        No subagents in this chat yet. When the model spawns one (its Agent tool), it is listed here with
        its tokens and tool uses as it runs, and its transcript opens as a tab.
      </p>
    {:else}
      {#if !classic()}
        <!-- Item 558: the open chat's own agents, under their own head and
             columns, below every project's runs. -->
        <h3 class="sub">This chat's subagents</h3>
        <div class="cols" aria-hidden="true">
          <span>state</span><span>agent</span><span>model</span><span class="num">elapsed</span><span class="num">tokens</span><span class="num">tools</span><span></span>
        </div>
      {/if}

      {#if groups.running.length > 0}
        <section class="group" data-group="running">
          <header class="group-head">
            <span class="ns-k">Running</span><span class="count live">{groups.running.length}</span>
            <span class="spacer"></span><span class="aside">{sum(groups.running)}</span>
          </header>
          <div class="rows">
            {#each groups.running as r (r.tool_use_id)}{@render agentRow(r)}{/each}
          </div>
        </section>
      {/if}

      {#if groups.latest.rows.length > 0}
        <section class="group" data-group="latest">
          <header class="group-head">
            <span class="ns-k">Finished · latest send</span><span class="count">{groups.latest.rows.length}</span>
            <span class="spacer"></span>
            <span class="aside" use:tip={"The latest send that spawned agents — the top bar chip's count is this send's, running and finished"}>
              {groups.latest.total} spawned in this send{sum(groups.latest.rows) ? ` · ${sum(groups.latest.rows)}` : ""}
            </span>
          </header>
          <div class="rows">
            {#each groups.latest.rows as r (r.tool_use_id)}{@render agentRow(r)}{/each}
          </div>
        </section>
      {/if}

      {#if groups.earlier.length > 0}
        <section class="group earlier" data-group="earlier" class:open={earlierOpen}>
          <button class="group-head fold" aria-expanded={earlierOpen} onclick={() => (earlierOpen = !earlierOpen)}>
            <span class="chev"><Icon name={earlierOpen ? "chev" : "chevr"} size={12} /></span>
            <span class="ns-k">Earlier sends</span><span class="count">{groups.counts.earlier}</span>
            <span class="spacer"></span>
            <span class="aside">
              {groups.earlier.length} send{groups.earlier.length === 1 ? "" : "s"}{sum(groups.earlier.flatMap((b) => b.rows)) ? ` · ${sum(groups.earlier.flatMap((b) => b.rows))}` : ""}
            </span>
          </button>
          {#if earlierOpen}
            {#each groups.earlier as b, i (b.turn)}
              <div class="send-label">{sendLabel(i)} · {b.rows.length}</div>
              <div class="rows">
                {#each b.rows as r (r.tool_use_id)}{@render agentRow(r)}{/each}
              </div>
            {/each}
          {/if}
        </section>
      {/if}

      <p class="note small">
        Tokens are the CLI's figure per agent — its latest request and reply
        together, what the Claude app shows; hover one for the sum over its
        rounds. A subagent's tokens are not in the context gauge, which is the
        main conversation's window alone.
      </p>
    {/if}
  </div>
</div>

<style>
  /* The Context page's frame: same tokens, same radius. ~~clamp(30rem,
     54vw, 48rem)~~ — too narrow for one line per agent (267). */
  .modal {
    background: var(--sheet);
    border: 1px solid var(--line2);
    border-radius: 12px;
    /* Item 558: ~~min(68rem, …)~~ — "way too wide": 50rem under Filament
       IV, the columns tightened to fit; Classic keeps 68rem (below). */
    width: min(50rem, calc(100vw - 4rem));
    max-height: calc(100vh - 3rem);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5);
    /* One column set for every group, so the figures line up down the page. */
    --cols: 5.75rem minmax(0, 1fr) 5.25rem 4.25rem 3.75rem 2.75rem 6.75rem;
  }
  :global([data-layout="classic"]) .modal {
    width: min(68rem, calc(100vw - 4rem));
    --cols: 7.25rem minmax(0, 1fr) 6.5rem 4.75rem 4.25rem 3.25rem 7.25rem;
  }
  .pane-head {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: none;
    padding: 20px 24px 4px;
  }
  .titles {
    display: flex;
    align-items: baseline;
    gap: 14px;
    min-width: 0;
    flex-wrap: wrap;
  }
  .pane-title {
    margin: 0;
    font-family: var(--serif);
    font-size: 26px;
    font-weight: 500;
    letter-spacing: -0.01em;
  }
  .slug {
    font-size: 13px;
    color: var(--ink2);
  }
  .caps {
    padding: 0 24px 12px;
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--dim);
  }
  .spacer {
    flex: 1;
  }
  .wrap {
    flex: none;
  }
  .close {
    width: 28px;
    height: 28px;
    border-radius: 6px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    cursor: pointer;
    flex: none;
  }
  .close:hover {
    color: var(--ink);
    border-color: var(--dim);
  }
  .pane {
    padding: 4px 24px 20px;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  /* The pane scrolls; its groups never shrink to fit it. */
  .pane > :global(*) {
    flex: none;
  }
  .note {
    color: var(--dim);
    font-size: 13px;
    margin: 4px 0;
  }
  .note.small {
    font-size: 12px;
    margin-top: 0;
  }

  /* ---- groups ---- */
  .group {
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--paper);
    overflow: hidden;
  }
  .group-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    background: var(--well);
    border-bottom: 1px solid var(--line);
    width: 100%;
    box-sizing: border-box;
    font: inherit;
    color: inherit;
    text-align: left;
  }
  .fold {
    border: 0;
    cursor: pointer;
  }
  .fold:hover {
    background: var(--line);
  }
  .earlier:not(.open) .group-head {
    border-bottom: 0;
  }
  .chev {
    display: inline-flex;
    color: var(--dim);
    margin-right: -2px;
  }
  .count {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--ink2);
    background: var(--sheet);
    border: 1px solid var(--line2);
    border-radius: 999px;
    padding: 0 7px;
    line-height: 17px;
  }
  .count.live {
    color: var(--live);
    background: var(--live-soft);
    border-color: transparent;
  }
  .aside {
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--dim);
  }
  .send-label {
    padding: 6px 12px 4px 36px;
    font-size: 11.5px;
    color: var(--dim);
    border-top: 1px solid var(--line);
    background: var(--sheet);
  }
  .group-head + .send-label {
    border-top: 0;
  }

  /* ---- rows: one line each, the same columns everywhere ---- */
  .cols,
  .row {
    display: grid;
    grid-template-columns: var(--cols);
    column-gap: 12px;
    align-items: center;
  }
  /* Item 752: the silent helper's line spans the row; empty, it takes no room. */
  .silent-line {
    grid-column: 1 / -1;
    display: flex;
    justify-content: flex-end;
  }
  .silent-line:not(:empty) {
    padding-bottom: 6px;
  }
  .cols {
    padding: 0 13px;
    margin-bottom: -8px;
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .row {
    padding: 0 12px;
    min-height: 36px;
    font-size: 13px;
    color: var(--ink2);
    border-top: 1px solid var(--line);
    box-shadow: inset 2px 0 0 transparent;
  }
  .rows .row:first-child {
    border-top: 0;
  }
  .row:hover {
    background: var(--sheet);
  }
  .row.running {
    color: var(--ink);
    box-shadow: inset 2px 0 0 var(--live);
  }
  /* The agent he opened the panel on (357). */
  .row.focus {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }
  .num {
    text-align: right;
    font-family: var(--mono);
    font-size: 12px;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .dim {
    color: var(--dim);
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    white-space: nowrap;
    font-size: 12.5px;
  }
  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--done);
  }
  .row.running .state {
    color: var(--live);
  }
  .row.running .dot {
    background: var(--live);
    box-shadow: 0 0 0 3px var(--live-soft);
  }
  .row.done .state {
    color: var(--dim);
  }
  .row.failed .state {
    color: var(--failed);
  }
  .row.failed .dot {
    background: var(--failed);
  }
  /* Item 700: an Agent call the harness did not run — amber, not a failure. */
  .row.soft .state {
    color: var(--partial);
  }
  .row.soft .dot {
    background: var(--partial);
  }
  .name {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
  .desc {
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .row.running .desc,
  .chats .desc {
    color: var(--ink);
  }
  /* The everywhere group (309): what it is doing, dim beside the chat; the
     whole row opens it. */
  .doing {
    min-width: 0;
    flex: 1 1 auto;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .row.clickable {
    cursor: pointer;
  }
  .row.clickable:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .desc {
    flex: 0 1 auto;
  }
  .type,
  .tag {
    flex: none;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
  }
  .tag {
    font-family: var(--sans);
    font-style: italic;
  }
  .ask {
    flex: none;
    font-size: 11.5px;
    color: var(--accent-ink);
    background: var(--accent-soft);
    border-radius: 999px;
    padding: 1px 8px;
  }
  .model {
    font-family: var(--mono);
    font-size: 12px;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .act {
    text-align: right;
    white-space: nowrap;
  }
  .act .ns-btn {
    gap: 2px;
  }

  /* Item 558: at 50rem the agent's name needs the room; its type is in
     the name's hover. Classic (68rem) keeps it on the line. */
  .type {
    display: none;
  }
  :global([data-layout="classic"]) .type {
    display: inline;
  }

  /* ---- item 558: by project (Filament IV) ---- */
  .proj {
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--paper);
    overflow: hidden;
  }
  .proj.here {
    border-color: color-mix(in srgb, var(--live) 35%, var(--line));
  }
  .proj-head {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    box-sizing: border-box;
    padding: 9px 12px;
    border: 0;
    background: var(--well);
    font: inherit;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .proj-head:hover {
    background: var(--line);
  }
  .proj.open .proj-head {
    border-bottom: 1px solid var(--line);
  }
  .proj-name {
    font-weight: 600;
    font-size: 13.5px;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .here-tag {
    flex: none;
    font-size: 11px;
    color: var(--live);
    background: var(--live-soft);
    border-radius: 999px;
    padding: 1px 8px;
  }
  .proj-body {
    display: flex;
    flex-direction: column;
  }
  .chat-run + .chat-run {
    border-top: 1px solid var(--line);
  }
  /* A chat's line: dot, name, what it does, elapsed, tokens, open mark. */
  .crow {
    display: grid;
    grid-template-columns: 7px minmax(0, 0.9fr) minmax(0, 1.1fr) 3.75rem 3.5rem 1rem;
    column-gap: 10px;
    align-items: center;
    min-height: 36px;
    padding: 0 12px;
    font-size: 13px;
    color: var(--ink);
    box-shadow: inset 2px 0 0 var(--live);
  }
  .chat-run.waiting .crow {
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .crow .dot {
    background: var(--live);
    box-shadow: var(--glow-live);
  }
  .crow .dot.wait {
    background: var(--accent);
    box-shadow: none;
  }
  .crow.clickable {
    cursor: pointer;
  }
  .crow.clickable:hover {
    background: var(--sheet);
  }
  .crow.clickable:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .cname {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
  .cdoing,
  .pdoing {
    min-width: 0;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .chat-run.waiting .cdoing {
    color: var(--accent-ink);
  }
  .crow .act {
    color: var(--dim);
    display: inline-flex;
    justify-content: flex-end;
  }
  /* What runs inside the chat: indented under its name, one line each. */
  .prow {
    display: grid;
    grid-template-columns: 6.5rem minmax(0, 1fr) 3.75rem;
    column-gap: 10px;
    align-items: center;
    min-height: 28px;
    padding: 0 12px 0 29px;
    font-size: 12.5px;
    color: var(--ink2);
    border-top: 1px dashed var(--line);
  }
  .pkind {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--live);
    white-space: nowrap;
  }
  .sub {
    margin: 6px 0 -6px;
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--dim);
  }
</style>
