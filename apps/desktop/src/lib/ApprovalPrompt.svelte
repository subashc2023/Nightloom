<script lang="ts">
  import { connectorWords } from "../remote/rules";
  import { tip } from "./tip";
  import { tick, untrack } from "svelte";
  import { app, resolveApproval } from "./state.svelte";
  import { draftKey, enqueueMessage } from "./drafts.svelte";
  import { routeNote } from "./askNote";
  import { renderMarkdown } from "./markdown";
  import { inputFields } from "./toolinput";
  import Icon from "./Icon.svelte";
  import { cardBox, MIN_HEIGHT } from "./askSizing";
  import { viewGet, viewSet } from "./viewState";
  import type { ApprovalRequest, AskQuestion, FolderGrant } from "./types";
  import AskQuestions from "./AskQuestions.svelte";
  import AskLock from "./AskLock.svelte";
  import { flyAnswer } from "./askMotion";
  import { answeredRows, buildAnswer } from "./askQuestions";
  import { recordAnswers } from "./askAnswers.svelte";
  import PlaywrightCard from "./PlaywrightCard.svelte";
  import { isPlaywright } from "./playwright";
  // Item 784: the runaway guard's card.
  import StuckCard from "./StuckCard.svelte";
  import { INCOGNITO_READ_NOTE, isIncognitoRead } from "./incognitoRead";
  import { isStuck } from "./stuck";
  import SecretCard from "./SecretCard.svelte";
  import { isSecretRequest } from "./secret";
  // Item 872 step 5: Home asks him to take the page.
  import DriveCard from "./DriveCard.svelte";
  import { isDriveRequest } from "./drive";
  import LoginCard from "./LoginCard.svelte";
  import { isLoginRequest } from "./savedLogins";
  import { trackCard } from "./waitingNotice.svelte";
  // Item 974: a digit focuses button n on the permission and plan cards; Enter presses it.
  import { keyPicks } from "./cardKeys";
  // Item 975: files on a question's free-text answer.
  import { addToast } from "./state.svelte";
  import { readDraft, removeAttachment, setDraftAttachments } from "./drafts.svelte";
  import { acceptFiles } from "./attachFiles.svelte";
  import { saveAnswerFiles } from "./api";
  import { answerFilesKey, filesToSave, withFilesNote } from "./answerFiles";
  import { isSend } from "./sendGuard";
  import { helperNote, helperOf } from "./helperCard";
  // Item 1056 (blocker 2407): the question form's X — folded, then the call answered "dismissed" after Undo's window.
  import { FORM_DISMISSED_REASON } from "./askFormDismiss";
  import { formDismissed, formDismisser } from "./askFormDismiss.svelte";

  let { req }: { req: ApprovalRequest } = $props();

  const fields = $derived(inputFields(req.input));

  // On the Claude Code engine every prompt is a call the CLI *deferred*
  // (nightshift backlog 084): the process has exited on it, the answer is
  // written for the CLI's hook and the session resumed. Three shapes live
  // here for that engine — the permission prompt, the model's question
  // (`AskUserQuestion`), the plan card (`ExitPlanMode`) — with the control
  // set the design fixed: Allow · Allow for this chat · Deny, nothing arming
  // into a second click. Since pass 2 (2026-09-16, the approved boards 2a–2d)
  // each carries one optional note field above its buttons, a chevron that
  // folds it to one line, and — the question form and the plan card — a cap
  // on its height with a drag edge at the foot. The API engine's prompt
  // below them is left exactly as it was.
  // ~~Claude Code alone~~ — item 1176: a ChatGPT or Gemini chat's question (the turn holds open on it; the answer
  // goes through the window gate, `approve_call`) is this same card, every control as on Claude: the note, the X,
  // the own answer, files. No other engine names a call `AskUserQuestion`.
  const deferred = $derived(app.connection?.engine === "claude-code" || req.name === "AskUserQuestion");
  const kind = $derived<"question" | "plan" | "call">(
    !deferred ? "call"
    : req.name === "AskUserQuestion" ? "question"
    : req.name === "ExitPlanMode" ? "plan"
    : "call",
  );

  let denying = $state(false);
  let reason = $state("");
  let box = $state<HTMLDivElement | null>(null);
  let reasonInput = $state<HTMLInputElement | null>(null);
  let denyButton = $state<HTMLButtonElement | null>(null);

  // The turn is parked on this answer, so put keyboard focus on the prompt —
  // but on the box, not on a button: nothing here should be one stray Enter
  // away from granting permission.
  $effect(() => {
    box?.focus();
  });

  // ---- the note (pass 2) ------------------------------------------------
  // One field, the same on all three cards, and one rule for where its text
  // goes (`routeNote`): with the refusing button it is the deny reason the
  // model reads before its next step; with the accepting button nothing the
  // model reads can ride with the call, so it is held as his next message
  // in the composer's queue (backlog 089) and goes when the turn ends. The
  // `?` beside the field says so on hover (blocker 031: hover text, no
  // prose). Nothing arms (blocker 041).
  let note = $state("");
  const NOTE_TIP = {
    call: "Deny — the note is the reason; the model reads it before its next step. Allow, Always — the call runs, and the note is sent as your next message when this turn ends (it joins the queue).",
    question:
      "Skip — the note is the reason the model reads instead of answers. Answer — the answers go back now; the note is sent as your next message when this turn ends.",
    plan: "Keep planning — the note is why; the model reads it and plans again. Approve — the plan starts; the note is sent as your next message when that turn ends.",
  } as const;

  // Item 743 (blocker 2029's default): the phone card's set-aside, on the Mac
  // too, with the phone's note as its hover text.
  // Item 783: the read-only chat's connector card.
  const ALWAYS_READ_TIP = "Runs without asking in every read-only chat, Mac and Away.\nTake it back in Approval rules on the phone.";
  const LATER_TIP = "Later: Claude does the rest of the task without this, then asks you again at the end.";

  function decide(
    decision: "allow" | "always" | "deny" | "later",
    answer?: unknown,
    then?: "ask" | "auto",
    fallback?: string,
    grant?: FolderGrant,
  ) {
    if (!deferred) {
      void resolveApproval(
        req.id,
        req.name,
        decision,
        decision === "deny" ? reason.trim() || undefined : undefined,
        answer,
        then,
      );
      return;
    }
    const route = routeNote(decision, note, fallback);
    // Item 919: an aside's card has no note (it would join the chat's queue).
    if (route.enqueue && req.aside === undefined) {
      // The composer's own key, so the held message shows in its queue
      // with a take-back, like one typed there.
      enqueueMessage(draftKey(app.activeSessionId, app.project?.id, app.pendingMode, app.pendingThread), route.enqueue, []);
    }
    void resolveApproval(req.id, req.name, decision, route.reason, answer, then, grant);
  }

  // The folder entrance (nightshift backlog 143, pass 2): a call whose path
  // is outside every folder the chat may see arrives with that folder, and
  // the card offers to grant it with the allow — for this chat (on its
  // log) or for the project (every chat in it). The resume that runs the
  // call already has the grant, so the next read there asks nothing.
  const outside = $derived(kind === "call" && req.outside ? req.outside : null);
  const outsideLeaf = $derived(outside ? (outside.split(/[\\/]/).filter(Boolean).pop() ?? outside) : "");
  // The model asking for a folder itself (nightshift item 613): the card
  // says so, and *Allow* is the grant at the model's scope — so "Allow for
  // this chat", which would promise every later call runs unasked, is not
  // offered (the gate asks about each folder).
  const addsFolder = $derived(kind === "call" && req.name === "mcp__nightloom__add_folder");
  // Item 993d (blockers 2304, 2346): a send reaches other people and runs only on this card's answer, every time —
  // the service never reads a standing allow for one, so no "for this chat" or "always" is offered.
  const sends = $derived(kind === "call" && isSend(req.name));
  // Item 1059: an incognito chat's read — this one item, once; no standing allow.
  const oneRead = $derived(kind === "call" && isIncognitoRead(req.name, req.once));
  // Item 1216d review: a write helper's call — the app takes "always" there as once, so none is offered.
  const helper = $derived(kind === "call" ? helperOf(req) : null);
  const folderScope = $derived(
    addsFolder && (req.input as { scope?: unknown } | undefined)?.scope === "project" ? "project" : "chat",
  );
  function allowAndGrant(scope: "chat" | "project") {
    if (!outside) return;
    decide("allow", undefined, undefined, undefined, { dir: outside, scope });
  }

  // The permission card's strip says `⏎ allow · esc deny`; the other two
  // strips name no keys, so their fields take none — a plan should not be
  // approved by an Enter in a text box nothing on the board promised.
  // Item 974: the question card focuses its box on arrival; a digit or Enter there is the active question's.
  let asker = $state<{ hostKey(e: KeyboardEvent): boolean } | null>(null);
  function onQuestionBoxKey(e: KeyboardEvent) {
    if (e.target !== box || !asker) return;
    asker.hostKey(e);
  }

  function onNoteKey(e: KeyboardEvent) {
    if (kind !== "call") return;
    if (e.key === "Enter") {
      e.preventDefault();
      decide("allow");
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      decide("deny");
    }
  }

  // ---- fold, cap, drag edge (pass 2; the question card since 314) ---------
  // A chevron folds the card to its header row; it stays inline at the
  // foot of the paused turn (blocker 118's default). The plan card is
  // capped at two thirds of the transcript viewport — "takes up the space
  // of the entire chat and then I can't even see anything anymore" — its
  // body scrolls inside, and the edge at its foot drags a height for this
  // chat, kept in localStorage; double-click forgets it. The question card
  // (backlog 314) grows with its content to 60 % of the window, then the
  // whole card scrolls; it has no drag edge and keeps no height — a third
  // of the transcript left its question one line tall and its options out
  // of sight. The rule is `cardBox` (askSizing.ts).
  // Item 495: collapsed stays collapsed when the chat is drawn again (a chat
  // switch remounts its transcript), per request, for this run.
  const foldedKey = $derived(`approval.folded:${req.id}`);
  let folded = $state(false);
  $effect.pre(() => {
    folded = viewGet(foldedKey, false);
  });
  $effect(() => viewSet(untrack(() => foldedKey), folded, false, { session: true }));
  let viewportH = $state(0);
  let windowH = $state(0);
  let dragged = $state<number | null>(null);

  const heightKey = $derived(`nightloom.ask.height.${app.activeSessionId ?? "pending"}.${kind}`);
  const sized = $derived(cardBox(kind, folded, dragged, viewportH, windowH));

  function loadHeight(key: string): number | null {
    try {
      const raw = localStorage.getItem(key);
      const n = raw === null ? NaN : Number(raw);
      return Number.isFinite(n) && n >= MIN_HEIGHT ? n : null;
    } catch {
      return null;
    }
  }
  function saveHeight(key: string, n: number | null): void {
    try {
      if (n === null) localStorage.removeItem(key);
      else localStorage.setItem(key, String(Math.round(n)));
    } catch {
      // Storage refused; the height holds for this card only.
    }
  }

  // Only the plan card keeps a dragged height; a question's saved one
  // (from before 314) is left in storage and not read.
  $effect(() => {
    dragged = kind === "plan" ? loadHeight(heightKey) : null;
  });

  // The transcript viewport is the scroll region the card sits in, and the
  // window the question card's base; both measured on mount and whenever
  // they resize.
  $effect(() => {
    if (!box || kind === "call") return;
    const vp = box.closest(".transcript") as HTMLElement | null;
    const read = () => {
      viewportH = vp?.clientHeight || window.innerHeight;
      windowH = window.innerHeight;
    };
    read();
    window.addEventListener("resize", read);
    let ro: ResizeObserver | null = null;
    if (vp && typeof ResizeObserver !== "undefined") {
      ro = new ResizeObserver(read);
      ro.observe(vp);
    }
    return () => {
      ro?.disconnect();
      window.removeEventListener("resize", read);
    };
  });

  function clampHeight(n: number): number {
    const max = viewportH > 0 ? viewportH - 24 : Infinity;
    return Math.max(MIN_HEIGHT, Math.min(n, max));
  }

  function onGripDown(e: PointerEvent) {
    if (!box || e.button !== 0) return;
    const grip = e.currentTarget as HTMLElement;
    const startY = e.clientY;
    const startH = box.getBoundingClientRect().height;
    let h = startH;
    grip.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      h = clampHeight(startH + ev.clientY - startY);
      dragged = h;
    };
    const up = () => {
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("pointerup", up);
      grip.removeEventListener("pointercancel", up);
      saveHeight(heightKey, h);
    };
    grip.addEventListener("pointermove", move);
    grip.addEventListener("pointerup", up);
    grip.addEventListener("pointercancel", up);
    e.preventDefault();
  }

  function resetHeight() {
    dragged = null;
    saveHeight(heightKey, null);
  }

  // ---- the model's reason (pass 2, round 2) -----------------------------
  // "Three kinds of text must read as three kinds": the command is code,
  // the note is the one input, and the model's reason — the `description`
  // the Bash tool's input carries — is plain model text in the transcript's
  // face, with room ("that's the important piece") and a "more" when it
  // still overflows.
  const REASON_KEY = "description";
  const codeFields = $derived(kind === "call" ? fields.filter((f) => f.key !== REASON_KEY) : fields);
  const why = $derived(kind === "call" ? (fields.find((f) => f.key === REASON_KEY)?.value ?? null) : null);
  let whyEl = $state<HTMLDivElement | null>(null);
  let whyLong = $state(false);
  const whyOpenKey = $derived(`approval.why:${req.id}`);
  let whyOpen = $state(false);
  $effect.pre(() => {
    whyOpen = viewGet(whyOpenKey, false);
  });
  $effect(() => viewSet(untrack(() => whyOpenKey), whyOpen, false, { session: true }));
  $effect(() => {
    void why;
    if (whyEl && !whyOpen) whyLong = whyEl.scrollHeight > whyEl.clientHeight + 1;
  });

  // ---- the model's question -------------------------------------------
  // `input.questions` as the CLI sends it; the answer goes back as the same
  // input plus `answers`, question text → chosen label (several joined with
  // ", "; "Other" is whatever was typed), which is what the resumed tool
  // echoed on 2026-09-16 ("Your questions have been answered: …").
  const questions = $derived.by<AskQuestion[]>(() => {
    const q = (req.input as { questions?: unknown } | null)?.questions;
    return Array.isArray(q) ? (q as AskQuestion[]) : [];
  });
  let picks = $state<Record<number, string[]>>({});
  let others = $state<Record<number, string>>({});
  // Item 712: his comment on each option, sent with a picked one (`Label (note: …)`).
  let notes = $state<Record<number, Record<string, string>>>({});

  function toggle(i: number, label: string, multi: boolean) {
    const cur = picks[i] ?? [];
    if (multi) {
      picks[i] = cur.includes(label) ? cur.filter((l) => l !== label) : [...cur, label];
    } else {
      picks[i] = [label];
    }
  }

  /*
   * Item 975: files dropped or pasted on a question's Other — chips in the drafts store under this card's key
   * per question, so they outlast a chat switch; the composer's routes and caps. ~~Not on an aside's card~~ —
   * since item 982 an aside's answer carries the answers too (`resolveAsideApproval`), so its card takes files.
   */
  const takesFiles = true;
  const fileChips = $derived(
    Object.fromEntries(questions.map((_, i) => [i, readDraft(answerFilesKey(req.id, i)).attachments])),
  );
  function addFiles(i: number, list: File[]): void {
    void acceptFiles(answerFilesKey(req.id, i), list);
  }
  const hasFiles = (i: number) => (fileChips[i]?.length ?? 0) > 0;
  const openCount = $derived(
    questions.filter((_, i) => (picks[i]?.length ?? 0) === 0 && (others[i] ?? "").trim() === "" && !hasFiles(i)).length,
  );
  const answered = $derived(questions.length > 0 && openCount === 0);
  const questionStatus = $derived(
    openCount > 0 ? `${openCount} of ${questions.length} still open` : `all ${questions.length} answered`,
  );

  let saving = $state(false);
  async function answerQuestions() {
    const payload = buildAnswer(req.input, questions, picks, others, notes) as { answers: Record<string, string> };
    // Item 975: each question's files saved in the chat's folder first; its answer names their paths.
    if (questions.some((_, i) => hasFiles(i))) {
      if (fileChips && Object.values(fileChips).some((l) => l.some((c) => c.pending))) {
        addToast("A file is still converting — answer when it is ready");
        return;
      }
      const ws = app.connection?.workspace;
      const chat = req.chat ?? app.activeSessionId;
      if (!ws || !chat) {
        addToast("This chat has no folder to put the files in — remove them, or answer in words");
        return;
      }
      saving = true;
      try {
        for (const [i, q] of questions.entries()) {
          if (!hasFiles(i)) continue;
          const note = await saveAnswerFiles(ws, chat, filesToSave(fileChips[i]));
          payload.answers[q.question] = withFilesNote(payload.answers[q.question] ?? "", note);
        }
      } catch (e) {
        addToast(`The files were not saved, so nothing was sent: ${String(e)}`);
        return;
      } finally {
        saving = false;
      }
      questions.forEach((_, i) => setDraftAttachments(answerFilesKey(req.id, i), []));
    }
    // Kept by call id for the answered table under the call (354).
    recordAnswers(req.id, answeredRows(questions, payload.answers));
    // Wave K (his pick, blocker 2031): the thread carries the answer down into the message box and the card
    // folds to a receipt — a copy over the page; the real card goes at once, as before.
    const said = Object.values(payload.answers ?? {});
    flyAnswer(box, box?.querySelector<HTMLElement>(".aq-opt.on") ?? null, said.length === 1 ? said[0] : `${said.length} answers`);
    decide("allow", payload);
  }

  // ---- the plan ---------------------------------------------------------
  // `input.plan` is the markdown and `input.planFilePath` the CLI's own
  // copy under `~/.claude/plans/` (verbatim shape, 2026-09-16,
  // `m085-4-resume.jsonl`).
  const plan = $derived.by(() => {
    const p = (req.input as { plan?: unknown } | null)?.plan;
    return typeof p === "string" ? p : null;
  });
  const planFile = $derived.by(() => {
    const p = (req.input as { planFilePath?: unknown } | null)?.planFilePath;
    return typeof p === "string" ? p : null;
  });
  // Where the chat goes once the plan is approved (backlog 085, "his pick
  // on the card"): Ask keeps the prompts, Auto hands the rest to the CLI's
  // classifier. Ask first, since it is the position that keeps asking.
  // The Auto segment's title says "Manual on this account" (the
  // whole-project review of 2026-09-16, F6): every `auto` run of the night
  // came up as the CLI's `default` permission mode — `auto` is not
  // available to this account's headless sessions (blocker 079, open) —
  // and the position then has no hook and no prompt tool, so its first
  // write is refused. The label is honest until 079 answers; the position
  // itself is unchanged.
  let then = $state<"ask" | "auto">("ask");

  function onDeny() {
    if (denying) {
      decide("deny");
      return;
    }
    denying = true;
    void tick().then(() => reasonInput?.focus());
  }

  function onReasonKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      decide("deny");
    } else if (e.key === "Escape") {
      // Back out of the reason, not out of the decision — the call is still
      // waiting either way, so leave the three buttons in reach.
      e.preventDefault();
      e.stopPropagation();
      denying = false;
      reason = "";
      denyButton?.focus();
    }
  }
  // Item 1056 (blocker 2407): the X folds the form; once Undo's window passes the call is answered with the
  // "dismissed" reason (the Skip's deny, in words that say so), so the turn — or the aside's answer — goes on and its
  // hook never sits on the card. Show / Undo first: the card is back with what was typed, nothing sent.
  function dismissForm(): void {
    const id = req.id;
    formDismisser.dismiss(id, () => {
      questions.forEach((_, i) => setDraftAttachments(answerFilesKey(id, i), []));
      decide("deny", undefined, undefined, FORM_DISMISSED_REASON);
    });
    addToast(`Question dismissed — Claude is told${req.aside !== undefined ? " in this aside" : ""} in a few seconds and carries on.`, {
      label: "Undo",
      run: () => {
        if (!formDismisser.undo(id)) addToast("Too late — Claude was already told you dismissed it.");
      },
    });
  }
  function showForm(): void {
    // The answer already went and the call is still drawn (its resolve failed): bring the card back regardless.
    if (!formDismisser.undo(req.id)) delete formDismissed.ids[req.id];
  }
</script>

{#snippet foldButton()}
  <button
    class="fold"
    type="button"
    use:tip={folded ? "expand" : "collapse to one line"}
    aria-label={folded ? "expand the card" : "collapse the card to one line"}
    aria-expanded={!folded}
    onclick={() => (folded = !folded)}
  >
    <span class="chev" class:up={folded}><Icon name="chev" size={14} /></span>
  </button>
{/snippet}

{#snippet dismissX()}
  <!-- Item 1056 (blocker 2407): the turn-end card's X (1032) on the running turn's question form. -->
  <button type="button" class="qx" data-form-x aria-label="Dismiss this question without answering" use:tip={"Dismiss — Claude carries on without an answer\nShow or Undo brings it back first"} onclick={dismissForm}
    ><Icon name="x" size={12} /></button
  >
{/snippet}

{#snippet noteField()}
  <div class="note-row">
    <input
      class="note"
      type="text"
      bind:value={note}
      onkeydown={onNoteKey}
      placeholder="Note for the model — optional"
      aria-label="note for the model, optional"
    />
    <!-- Item 638: a button (the keyboard reaches it) whose click pins the pill. -->
    <button type="button" class="q" use:tip={{ text: NOTE_TIP[kind], click: true }} aria-label={NOTE_TIP[kind]}>?</button>
  </div>
{/snippet}

{#snippet grip()}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="grip"
    use:tip={"drag to resize · double-click resets to two thirds of the transcript"}
    onpointerdown={onGripDown}
    ondblclick={resetHeight}
  >
    <i></i>
  </div>
{/snippet}

{#if isStuck(req.name)}
  <!-- 784: a run nobody watched repeated itself; Continue or Stop. -->
  <StuckCard {req} />
{:else if deferred && isSecretRequest(req.name)}
  <!-- 766: the chat asks for a secret; typed here, never in the chat. -->
  <SecretCard {req} />
{:else if deferred && isDriveRequest(req.name)}
  <!-- 872: Home asks him to take the page in Claude's browser, then hand it back. -->
  <DriveCard {req} />
{:else if deferred && isLoginRequest(req.name)}
  <!-- 1204: the model asks to sign in with one of his saved logins; Nightloom fills it, the model sees the username only. -->
  <LoginCard {req} />
{:else if isPlaywright(req.name)}
  <!-- Playwright, the chat's own browser (backlog 367): its own card — on ChatGPT and Gemini too (item 1323b),
       whose engines name the call by Claude's tool name for this card. -->
  <PlaywrightCard {req} />
{:else if kind === "question" && formDismissed.ids[req.id]}
  <!-- Item 1056 (blocker 2407): the dismissed form's line, 1032's look; Show brings the card back while its answer
       has not gone (Undo's window), half-typed answers kept. -->
  <div class="q-dismissed" data-form-dismissed={req.id}>
    <span>1 question dismissed</span>
    <span aria-hidden="true">·</span>
    <button type="button" class="q-d-show" use:tip={"Show the question again\nNothing was sent"} onclick={showForm}>show</button>
  </div>
{:else if kind === "question"}
  <!-- The question card (backlog 314; redesigned by 354, his pick): the tabs on top, every question inline below
       them in the card's one scroll, a Next after each, the lit tab following the scroll (AskQuestions). The
       card grows to its content up to the cap and then scrolls as one; the strip stays at its top. -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="ask qcard lk-shell"
    class:folded
    bind:this={box}
    use:trackCard={req.id}
    tabindex="-1"
    data-keycard
    onkeydown={onQuestionBoxKey}
    role="group"
    aria-label="the model asks {questions.length} question{questions.length === 1 ? '' : 's'}"
    style:max-height={sized.maxHeight !== null ? `${sized.maxHeight}px` : null}
  >
    <AskLock />
    <AskQuestions
      bind:this={asker}
      {questions}
      idBase={req.id}
      {picks}
      {others}
      ontoggle={toggle}
      onother={(i, v) => (others[i] = v)}
      {notes}
      onnote={(i, label, v) => (notes[i] = { ...(notes[i] ?? {}), [label]: v })}
      onenter={() => {
        if (answered) answerQuestions();
      }}
      {folded}
      files={takesFiles ? fileChips : {}}
      onfiles={takesFiles ? addFiles : undefined}
      onunfile={(i, id) => removeAttachment(answerFilesKey(req.id, i), id)}
    >
      {#snippet tail()}
        {#if folded}<span class="st">{questionStatus} · waits until you answer</span>{/if}
        {@render foldButton()}
        {@render dismissX()}
      {/snippet}
    </AskQuestions>

    {#if !folded}
      {@render noteField()}
      <div class="actions">
        <button class="ns-btn accent" disabled={!answered || saving} onclick={() => void answerQuestions()}>Answer</button>
        <button
          class="ns-btn ghost"
          onclick={() => {
            // Item 975: a skipped card's files go with it.
            questions.forEach((_, i) => setDraftAttachments(answerFilesKey(req.id, i), []));
            decide("deny", undefined, undefined, "the user skipped the question; decide yourself");
          }}
        >
          Skip — let it decide
        </button>
        <span class="keys">{questionStatus} · answers go back as the tool's input</span>
      </div>
    {/if}
  </div>
{:else if kind === "plan"}
  <div
    class="ask"
    class:folded
    bind:this={box}
    use:trackCard={req.id}
    use:keyPicks
    tabindex="-1"
    role="group"
    aria-label="plan approval"
    style:height={sized.height !== null ? `${sized.height}px` : null}
    style:max-height={sized.maxHeight !== null ? `${sized.maxHeight}px` : null}
  >
    <div class="head">
      <span class="mark" aria-hidden="true">⚑</span>
      <span>Plan — nothing has been edited yet</span>
      {#if planFile}
        <span class="effect mono" use:tip={"the CLI keeps the plan here"}>{planFile}</span>
      {:else}
        <span class="effect">ExitPlanMode</span>
      {/if}
      {#if folded}<span class="st">waits until you answer</span>{/if}
      <span class="sp"></span>
      {@render foldButton()}
    </div>

    {#if !folded}
      <div class="scr">
        {#if plan !== null}
          <!-- The plan is model text, in the transcript's face; the rule
               under it keeps it from reading as part of the form. -->
          <!-- data-plan-text (item 754): the transcript's selection pill
               offers Reply and Comment on a passage of the plan. -->
          <div class="planv" data-plan-text>
            <div class="markdown">{@html renderMarkdown(plan)}</div>
          </div>
        {:else}
          <div class="args">
            {#each fields as f, i (i)}
              <div class="arg">
                {#if f.key}<div class="key">{f.key}</div>{/if}
                <pre class="val">{f.value}</pre>
              </div>
            {/each}
          </div>
        {/if}
      </div>
      <div class="rule"></div>

      {@render noteField()}
      <div class="actions">
        <button class="ns-btn accent" data-pick onclick={() => decide("allow", req.input, then)}>Approve</button>
        <button
          class="ns-btn outline"
          data-pick
          onclick={() => decide("deny", undefined, undefined, "keep planning: the user wants changes to the plan")}
        >
          Keep planning
        </button>
        <span class="keys">the note goes with either · kept with this chat</span>
        <span
          class="then"
          role="radiogroup"
          aria-label="after approval"
          use:tip={"After approval: Ask keeps the permission cards; Auto lets the classifier decide (backlog 085)"}
        >
          <span class="then-l">then</span>
          <span class="segs">
            <button
              type="button"
              class="seg"
              class:on={then === "ask"}
              role="radio"
              aria-checked={then === "ask"}
              onclick={() => (then = "ask")}>Ask</button
            >
            <button
              type="button"
              class="seg"
              class:on={then === "auto"}
              role="radio"
              aria-checked={then === "auto"}
              use:tip={"Claude Code's auto mode is not available to this account's headless sessions; the chat starts in Manual, with no prompts, so its first write is refused (blocker 079)"}
              onclick={() => (then = "auto")}>Auto</button
            >
          </span>
        </span>
      </div>
      {@render grip()}
    {/if}
  </div>
{:else if deferred}
  <!-- Item 1073: the permission card is a gate, not a question — a lock-marked band on top, an accent rail down
       its left edge, no glow and no dots (the question card's), so the two are told apart at a glance; answers are
       one or two words, their meaning in the hover. -->
  <div
    class="ask gate"
    class:folded
    bind:this={box}
    use:trackCard={req.id}
    use:keyPicks
    tabindex="-1"
    role="group"
    aria-label="permission required to run {req.name}"
  >
    <div class="head">
      <span class="kick"><Icon name="lock" size={11} />Permission</span>
      {#if addsFolder}
        <span
          >Let {folderScope === "project" ? "the project" : "this chat"} see <code>{outsideLeaf || req.name}</code
          >?</span
        >
      {:else if req.kind === "remember"}
        <!-- Item 783: a read-only chat proposes a memory; he approves it. -->
        <span data-card-kind="remember">Remember this?</span>
      {:else if req.kind === "home_write"}
        <!-- Item 845 (846 §5 #3): one of Home's mail or calendar changes — asked every time, never allowed always. -->
        <span data-card-kind="home_write">Let Home <code>{connectorWords(req.name)}</code>?</span>
      {:else if req.kind === "connector"}
        <!-- Item 783: a connector action that is not a plain read, in a read-only chat. -->
        <span data-card-kind="connector">Let <code>{connectorWords(req.name)}</code> run?</span>
      {:else}
        <span>Run <code>{req.name}</code>?</span>
      {/if}
      <span class="effect" use:tip={req.back ? "Set aside earlier with Later — the turn paused here for your answer" : "The turn paused here for your answer"}>{req.back ? "back · waiting" : "waiting"}</span>
      <span class="sp"></span>
      {@render foldButton()}
    </div>

    {#if !folded}
      <!-- Three kinds of text (round 2): the command as code, the model's
           reason as model text, the note as the one input. -->
      <div class="args">
        {#each codeFields as f, i (i)}
          <div class="arg" data-key={f.key}>
            {#if f.key}<div class="key">{f.key}</div>{/if}
            <pre class="val">{f.value}</pre>
          </div>
        {/each}
      </div>
      {#if why !== null}
        <div class="arg">
          <div class="key">why</div>
          <div class="why" class:open={whyOpen} bind:this={whyEl}>{why}</div>
          {#if whyLong || whyOpen}
            <button class="more" type="button" onclick={() => (whyOpen = !whyOpen)}>
              {whyOpen ? "less" : "more"}
            </button>
          {/if}
        </div>
      {/if}

      {#if req.aside === undefined}{@render noteField()}{/if}
      {#if outside}
        <div class="arg outside">
          <div class="key">outside this chat's folders</div>
          <div class="outside-line">
            <span class="outside-path" use:tip={outside}>{outside}</span>
            <button
              class="ns-btn"
              use:tip={`Allow this call, and let this chat read and edit ${outside} from now on (recorded on the chat's log)`}
              onclick={() => allowAndGrant("chat")}>Allow + keep access</button
            >
            {#if app.project}
              <button
                class="ns-btn"
                use:tip={`Allow this call, and let every chat in the project ${app.project.name} read and edit ${outside}`}
                onclick={() => allowAndGrant("project")}>Allow + whole project</button
              >
            {/if}
          </div>
        </div>
      {/if}
      {#if req.kind}
        <div class="arg">
          <div class="why open" data-card-note>
            {req.kind === "remember"
              ? "This chat is read-only, so Claude asks before it adds to your memory."
              : req.kind === "home_write"
                ? "Home changes your mail, calendar or reminders only on your tap — this one change, once. The next one asks again."
                : "This chat is read-only, and this connector action's name does not say whether it only reads or also changes something."}
          </div>
        </div>
      {/if}
      {#if oneRead && !req.kind}
        <div class="arg">
          <div class="why open" data-card-note data-card-incognito>{INCOGNITO_READ_NOTE}</div>
        </div>
      {/if}
      {#if helper && !req.kind}
        <div class="arg">
          <div class="why open" data-card-note data-card-helper>{helperNote(helper)}</div>
        </div>
      {/if}
      {#if sends && !req.kind}
        <div class="arg">
          <div class="why open" data-card-note data-card-send>This reaches other people, so it asks every time: this one call, once.</div>
        </div>
      {/if}
      <div class="actions">
        <button class="ns-btn accent" data-act="allow" data-pick onclick={() => decide("allow")}
          >{req.kind === "remember" ? "Remember it" : req.kind === "connector" || req.kind === "home_write" ? "Allow once" : sends || helper ? "Allow once" : "Allow"}</button
        >
        {#if req.kind === "connector"}
          <button class="ns-btn" data-act="always" data-pick use:tip={ALWAYS_READ_TIP} onclick={() => decide("always")}>Always</button>
        {:else if !sends && !helper && !oneRead && req.aside === undefined && !addsFolder && req.kind !== "remember" && req.kind !== "home_write"}
          <button
            class="ns-btn"
            data-act="always"
            data-pick
            use:tip={`Always, in this chat: every later ${req.name} here runs unasked`}
            onclick={() => decide("always")}>Always</button
          >
        {/if}
        <button class="ns-btn danger" data-pick bind:this={denyButton} onclick={() => decide("deny")}>Deny</button>
        <!-- Item 743: the phone card's set-aside, same word (item 1073: "Later", was "Not now — carry on"), the `later` reply the window takes. -->
        {#if req.aside === undefined}<button class="ns-btn ghost" data-act="later" data-pick use:tip={LATER_TIP} onclick={() => decide("later")}>Later</button>{/if}
        <span class="keys">1–9 pick · ⏎ press{req.aside === undefined ? " · in the note ⏎ allow, esc deny" : ""}</span>
      </div>
    {/if}
  </div>
{:else}
<div
  class="approval"
  bind:this={box}
  use:trackCard={req.id}
  use:keyPicks
  tabindex="-1"
  role="group"
  aria-label="permission required to run {req.name}"
>
  <div class="head">
    <span class="mark" aria-hidden="true">⚠</span>
    <span>Run <code>{req.name}</code>?</span>
    <span class="effect">{req.effect.replace("_", " ")}</span>
  </div>

  <div class="args">
    {#each fields as f, i (i)}
      <div class="arg">
        {#if f.key}<div class="key">{f.key}</div>{/if}
        <pre class="val">{f.value}</pre>
      </div>
    {/each}
    {#if helper}
      <div class="arg"><pre class="val" data-card-helper>{helperNote(helper)}</pre></div>
    {/if}
  </div>

  <div class="actions">
    <button class="btn allow" data-pick onclick={() => decide("allow")}>Allow once</button>
    {#if !sends && !helper}
      <button class="btn" data-pick onclick={() => decide("always")}>
        Always allow {req.name}
      </button>
    {/if}
    <button class="btn deny" data-pick bind:this={denyButton} onclick={onDeny}>
      {denying ? "Deny" : "Deny…"}
    </button>
    <button class="btn" data-act="later" data-pick use:tip={LATER_TIP} onclick={() => decide("later")}>Later</button>
  </div>

  {#if denying}
    <input
      class="reason"
      type="text"
      bind:this={reasonInput}
      bind:value={reason}
      onkeydown={onReasonKey}
      placeholder="why not? (optional)"
    />
    <p class="hint">
      The model is told this verbatim, so it can try something else. Enter to
      deny · Esc to go back.
    </p>
  {/if}
</div>
{/if}

<style>
  /* Item 1056 (blocker 2407): the form's X and its dismissed line — the turn-end card's (1032) look. */
  .qx {
    flex: none;
    display: inline-grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--dim);
    cursor: pointer;
    transition:
      background 120ms ease,
      border-color 120ms ease,
      color 120ms ease;
  }
  .qx:hover {
    color: var(--ink);
    background: var(--well2, var(--well));
    border-color: var(--line2);
  }
  .qx:active {
    transform: translateY(1px);
    background: var(--well);
  }
  .qx:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .qx:hover {
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line2));
    box-shadow: var(--glow-main, none);
  }
  .q-dismissed {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 10px 0 4px;
    font-size: 12px;
    color: var(--dim);
  }
  .q-d-show {
    font: inherit;
    padding: 2px 8px;
    border: 1px solid var(--line2);
    border-radius: 999px;
    background: transparent;
    color: var(--ink2);
    cursor: pointer;
    transition:
      background 120ms ease,
      border-color 120ms ease,
      color 120ms ease;
  }
  .q-d-show:hover {
    background: var(--well);
    color: var(--ink);
  }
  .q-d-show:active {
    transform: translateY(1px);
  }
  .q-d-show:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  :global(:where(:root:not([data-layout="classic"]))) .q-dismissed {
    font: 11px var(--mono);
  }
  :global(:where(:root:not([data-layout="classic"]))) .q-d-show:hover {
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line2));
  }
  .approval {
    display: flex;
    flex-direction: column;
    gap: 0.55rem;
    background: var(--panel);
    border: 1px solid var(--accent);
    border-radius: 10px;
    padding: 0.7rem 0.8rem;
  }
  .approval:focus {
    outline: none;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 0.45rem;
    font-size: 0.88rem;
  }
  .mark {
    color: var(--accent);
  }
  .head code {
    font-family: var(--mono);
    font-size: 0.85em;
    color: var(--accent);
  }
  .effect {
    margin-left: auto;
    font-size: 0.68rem;
    color: var(--dim);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 0.05rem 0.5rem;
    white-space: nowrap;
  }
  .args {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }
  .key {
    font-family: var(--mono);
    font-size: 0.68rem;
    color: var(--dim);
    margin-bottom: 0.15rem;
  }
  /* Values wrap and scroll rather than being elided: a command you cannot
     read in full is not something you can agree to. */
  .val {
    font-family: var(--mono);
    font-size: 0.78rem;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.45rem 0.6rem;
    margin: 0;
    max-height: 12rem;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.45rem;
  }
  .btn {
    background: transparent;
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.35rem 0.75rem;
    font-size: 0.8rem;
    font-family: inherit;
    cursor: pointer;
  }
  .btn:hover {
    border-color: var(--accent);
  }
  .btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .btn.allow {
    background: var(--accent);
    color: var(--paper);
    border-color: var(--accent);
    font-weight: 600;
  }
  .btn.allow:hover {
    filter: brightness(1.1);
  }
  .btn.deny {
    color: var(--error);
    border-color: rgba(246, 109, 124, 0.4);
  }
  .btn.deny:hover {
    border-color: var(--error);
  }
  .reason {
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.4rem 0.55rem;
    font-size: 0.8rem;
    font-family: inherit;
    width: 100%;
  }
  .reason:focus {
    outline: none;
    border-color: var(--accent);
  }
  .hint {
    margin: 0;
    font-size: 0.68rem;
    line-height: 1.35;
    color: var(--dim);
  }

  /* ---- the three cards of the Claude Code engine (backlog 084 pass 2,
     boards 2a–2d): the sheet with an accent border, a header row, a body
     that scrolls under the cap, the note, the buttons, the drag edge. ---- */
  .ask {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 8px;
    box-sizing: border-box;
    min-height: 0;
    background: var(--sheet);
    border: 1px solid var(--accent);
    border-radius: 10px;
    padding: 10px 14px 14px;
  }
  .ask:focus {
    outline: none;
  }
  .ask.folded {
    padding: 8px 14px;
    gap: 0;
  }
  .ask .head {
    align-items: center;
    gap: 8px;
    font-size: 14px;
    min-height: 22px;
    flex: none;
  }
  .ask .effect {
    margin-left: 0;
    font-size: 11px;
    line-height: 1.5;
    padding: 0 8px;
    border-color: var(--line2);
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 22rem;
  }
  .ask .effect.mono {
    font-family: var(--mono);
  }
  .ask .head .st {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ask .head .sp {
    flex: 1;
  }
  .fold {
    width: 22px;
    height: 22px;
    flex: none;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--dim);
    background: transparent;
    border: 1px solid transparent;
    padding: 0;
    cursor: pointer;
  }
  .fold:hover {
    border-color: var(--line2);
    color: var(--ink);
  }
  .fold:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .chev {
    display: inline-flex;
    transition: transform 0.12s;
  }
  .chev.up {
    transform: rotate(180deg);
  }
  /* The body: what scrolls when the card is capped or dragged shorter. */
  .scr {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-right: 4px;
  }
  .ask .args,
  .ask .arg,
  .note-row,
  .ask .actions,
  .rule {
    flex: none;
  }
  /* The model's reason (round 2): the transcript's face, six lines by
     default, "more" when it still overflows. */
  .why {
    font-family: var(--transcript-font, var(--sans));
    font-size: var(--transcript-size, 16px);
    line-height: 1.55;
    color: var(--ink);
    max-height: 9.4em;
    overflow: hidden;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .why.open {
    max-height: none;
  }
  /* The folder offer (backlog 143, pass 2): the path, then the two grants
     on one wrapping line under it. */
  .outside-line {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
    min-width: 0;
  }
  .outside-path {
    flex: 1 1 100%;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
    font-family: var(--mono);
    font-size: 12px;
    color: var(--ink);
  }
  .more {
    background: transparent;
    border: none;
    padding: 2px 0;
    margin-top: 2px;
    font-family: var(--sans);
    font-size: 12px;
    color: var(--accent);
    cursor: pointer;
  }
  .more:hover {
    color: var(--accent-ink);
    text-decoration: underline;
  }
  /* The note: the composer's field — paper, the line, accent on focus. */
  .note-row {
    position: relative;
    display: flex;
    align-items: center;
  }
  .note {
    flex: 1;
    min-width: 0;
    font-family: var(--sans);
    font-size: 13px;
    color: var(--ink);
    background: var(--paper);
    border: 1px solid var(--line2);
    border-radius: 6px;
    padding: 5px 30px 5px 10px;
    min-height: 32px;
    box-sizing: border-box;
    transition: border-color 0.12s;
  }
  .note::placeholder {
    color: var(--dim);
  }
  .note:focus {
    outline: none;
    border-color: var(--accent);
  }
  .note-row .q {
    position: absolute;
    right: 10px;
    padding: 0;
    background: none;
    border: none;
    font-family: inherit;
    font-size: 12px;
    color: var(--dim);
    cursor: help;
    user-select: none;
  }
  .note-row .q:hover,
  .note-row .q:focus-visible {
    outline: none;
    color: var(--accent);
  }
  .ask .actions {
    align-items: center;
    gap: 8px;
  }
  .ask .actions .keys {
    margin-left: auto;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    white-space: nowrap;
  }
  /* Keep planning: the outline variant the board draws; app.css has none. */
  .ns-btn.outline {
    background: transparent;
    color: var(--accent);
    border-color: var(--accent);
  }
  .ns-btn.outline:hover:not(:disabled) {
    color: var(--accent-ink);
    border-color: var(--accent-ink);
  }
  .ns-btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  /* The drag edge at the foot. */
  .grip {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 12px;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: ns-resize;
    touch-action: none;
  }
  .grip i {
    width: 36px;
    height: 3px;
    border-radius: 2px;
    background: var(--line2);
  }
  .grip:hover i {
    background: var(--accent);
  }
  /* The question card (backlog 314): the card itself scrolls once it
     reaches its cap, so nothing inside it may shrink. Since 354 the
     questions are AskQuestions; its strip runs the card's full width and
     sticks at the card's top edge (the padding is 10px 14px). */
  .ask.qcard {
    overflow-y: auto;
    overscroll-behavior: contain;
    gap: 14px;
    padding-top: 0;
    --aq-bg: var(--sheet);
    --aq-stick: 0px;
    --aq-strip-margin: 0 -14px;
    --aq-strip-pad: 4px 10px 0 14px;
  }
  /* Item 713: the question card in Jarvis — the composer's measures (8 px
     corner, the raised surface), its lit edge (the accent border with
     `--glow-main`), and the chat's dot ground behind the questions. The
     tokens are empty under calm, so calm draws the plain card; Classic
     keeps the rules above. */
  :global(:where(:root:not([data-layout="classic"]))) .ask.qcard {
    border-radius: var(--r2);
    background-color: var(--raised);
    background-image: var(--chat-dots, none);
    background-size: 18px 18px;
    box-shadow: var(--glow-main, none);
    --aq-bg: var(--raised);
  }
  .ask.qcard.folded {
    padding: 0 14px;
    --aq-strip-pad: 2px 10px 2px 14px;
  }
  .ask.qcard > * {
    flex: none;
  }
  .ask.qcard .st {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  /* The status line under the buttons wraps in a narrow pane rather than
     running out of the card — on every card since item 360 (the approval
     card's "⏎ allow · esc deny · the note goes with either" ran past its
     border at the narrowest window and 125 %). */
  .ask .actions {
    flex-wrap: wrap;
  }
  .ask .actions .keys {
    white-space: normal;
    min-width: 0;
  }
  /* The plan: model text in the transcript's face, then a rule before the
     form (round 2: "separate the plan from the note"). */
  .planv {
    background: var(--paper);
    border: 1px solid var(--line2);
    border-radius: 8px;
    padding: 12px 16px;
  }
  .planv :global(.markdown) {
    font-family: var(--transcript-font, var(--sans));
    font-size: calc(var(--transcript-size, 16px) - 1px);
    line-height: 1.55;
    color: var(--ink);
  }
  .rule {
    height: 1px;
    background: var(--line);
    margin: 2px 0;
  }
  /* The "then Ask | Auto" pick (backlog 085), a small selector at the
     right of the actions — the rail's segment idiom at chip size. */
  .then {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--dim);
    margin-left: 8px;
  }
  .segs {
    display: inline-flex;
    gap: 2px;
    padding: 2px;
    background: var(--paper);
    border: 1px solid var(--line);
    border-radius: 7px;
  }
  .seg {
    padding: 1px 8px;
    border: none;
    border-radius: 5px;
    background: transparent;
    font-family: var(--sans);
    font-size: 11px;
    color: var(--dim);
    cursor: pointer;
  }
  .seg.on {
    background: var(--sheet);
    color: var(--ink);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.25);
  }
  .seg:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  /* ---- item 1073: the permission card, a gate (Jarvis; Classic takes the same shape on its own tokens).
     Told from the question card (713: lit accent border, glow, the chat's dots) at a glance: a quiet edge,
     an accent rail down the left, a band on top with a lock-marked PERMISSION tag, the command in the
     terminal's well behind a `$`, and one- or two-word answers. It rises in like the composer's cards. ---- */
  .ask.gate {
    border: 1px solid var(--line2);
    border-left: 3px solid var(--accent);
    border-radius: var(--r2, 8px);
    background: var(--sheet);
    box-shadow: 0 8px 22px rgba(0, 0, 0, 0.28);
    padding: 10px 14px 12px 13px;
    gap: 9px;
  }
  .ask.gate.folded {
    padding: 8px 14px 8px 13px;
  }
  .ask.gate .head {
    margin: -10px -14px 2px -13px;
    padding: 7px 10px 7px 13px;
    background: color-mix(in srgb, var(--accent) 7%, var(--sheet));
    border-bottom: 1px solid var(--line);
    border-top-right-radius: calc(var(--r2, 8px) - 1px);
    font-size: 13.5px;
    font-weight: 500;
    min-height: 26px;
  }
  .ask.gate.folded .head {
    margin: -8px -14px -8px -13px;
    border-bottom: none;
    border-bottom-right-radius: calc(var(--r2, 8px) - 1px);
  }
  .kick {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: none;
    padding: 2px 7px 2px 6px;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--line2));
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent-ink);
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    line-height: 1.4;
  }
  .ask.gate .head code {
    color: var(--accent-ink);
  }
  .ask.gate .effect {
    border: none;
    padding: 0;
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--dim);
    cursor: default;
  }
  .ask.gate .effect::before {
    content: "";
    display: inline-block;
    width: 6px;
    height: 6px;
    margin-right: 6px;
    border-radius: 50%;
    background: var(--accent);
    vertical-align: 1px;
  }
  .ask.gate .key {
    font-size: 10.5px;
    letter-spacing: 0.04em;
  }
  .ask.gate .val {
    background: var(--term);
    border-color: var(--line);
    border-radius: 6px;
    font-size: 12.5px;
    line-height: 1.5;
    padding: 7px 10px;
  }
  .ask.gate .arg[data-key="command"] .val::before {
    content: "$ ";
    color: var(--accent);
  }
  .ask.gate .why {
    font-size: calc(var(--transcript-size, 16px) - 2px);
  }
  .ask.gate .outside-path {
    color: var(--ink2, var(--ink));
  }
  .ask.gate .actions {
    padding-top: 9px;
    border-top: 1px solid var(--line);
    gap: 6px;
  }
  .ask.gate .actions .keys {
    font-size: 10.5px;
  }
  @media (prefers-reduced-motion: no-preference) {
    .ask.gate {
      animation: gate-in 220ms cubic-bezier(0.2, 0.8, 0.2, 1) both;
    }
  }
  @keyframes gate-in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
</style>
