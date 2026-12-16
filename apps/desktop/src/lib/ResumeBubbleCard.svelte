<script lang="ts">
  /**
   * Item 1294b: the limit card's Continue as his message — a Nightloom card on his side (as the hand-off's, item 706):
   * what it was ("Continued after the 5-hour limit" / "Continued when it asked"), the subagents it picks up, and the
   * whole message folded under it, the fold kept. The turn's own buttons stay under the bubble.
   */
  import Icon from "./Icon.svelte";
  import { keptOpen } from "./keptFolds.svelte";
  import type { ResumeMessage } from "./resumeBubble";

  let { resume, keep = null, classic = false }: {
    resume: ResumeMessage;
    /** The bubble's fold key: equal messages in two chats keep their own fold. */
    keep?: string | null;
    /** Classic's language (the well, the soft accent line) rather than Jarvis's. */
    classic?: boolean;
  } = $props();

  const key = $derived(`${keep ?? "resume"}|resume|${resume.text.length}`);
  const title = $derived(resume.kind === "limit" ? "Continue after the limit" : "Continue, as it asked");
  const headline = $derived(
    resume.kind === "limit"
      ? resume.agents > 0
        ? `Go on where it stopped · picks up ${resume.agents === 1 ? "1 subagent" : `${resume.agents} subagents`}`
        : "Go on where it stopped · everything before the limit stands"
      : resume.next || "Go on from where it stopped",
  );
</script>

<div class="rb-card" class:classic data-resume-bubble data-find-text={resume.text}>
  <div class="rb-head">
    <Icon name="play" size={11} />
    <span class="rb-title">{title}</span>
    <span class="rb-sub">sent for you by Nightloom</span>
  </div>
  <div class="rb-headline">{headline}</div>
  <details class="rb-fold" use:keptOpen={{ key }}>
    <summary>The message</summary>
    <pre class="rb-text">{resume.text}</pre>
  </details>
</div>

<style>
  .rb-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: min(360px, 100%);
    max-width: 100%;
    border: 1px solid var(--line2);
    border-left: 3px solid var(--signal, var(--accent));
    border-radius: var(--r2);
    background: var(--term);
    padding: 8px 10px;
  }
  .rb-card.classic {
    border-color: var(--accent-soft);
    border-left-color: var(--accent);
    border-radius: 8px;
    background: var(--well);
  }
  .rb-head {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--signal-ink, var(--accent-ink));
  }
  .rb-title {
    font-weight: 600;
    letter-spacing: 0.02em;
  }
  .rb-sub {
    margin-left: auto;
    font-size: 11px;
    color: var(--dim);
  }
  .rb-headline {
    font-size: 13px;
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  .rb-fold summary {
    font-size: 12px;
    color: var(--dim);
    cursor: pointer;
  }
  .rb-fold summary:hover {
    color: var(--ink2);
  }
  .rb-text {
    margin: 6px 0 0;
    font-family: inherit;
    font-size: 12.5px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 320px;
    overflow: auto;
    color: var(--ink2);
  }
</style>
