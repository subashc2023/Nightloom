/*
 * Email draft cards drawn (item 1259) — the DOM half of `draftEmail.ts`, the same shape as 798's `installEvidence`:
 * run once per window (the Mac's `main.ts`, the phone's `remote/main.ts`), it mounts a card into every
 * `md-draft-email` placeholder anywhere in the document — a reply in either look, an aside docked or floating, Home's
 * strip, the phone's chat and asides — put first inside it; the plain words stay hidden while the card shows.
 * `liveHtml` skips the mount (`DRAFT_MOUNT_CLASS`), so a drawn card stays drawn, focus and caret included, while the
 * rest of a reply streams; a placeholder whose draft changed (more of it streamed in, the closing tag arrived) hands
 * the same card the new draft, so it never redraws or replays its arrival — his kept words are by draft, never by
 * element.
 */
import { mount, unmount } from "svelte";
import { DRAFT_CLASS, DRAFT_MOUNT_CLASS, draftFromEl, draftKey, type DraftEmail } from "./draftEmail";
import type { DraftDeps } from "./draftEmailState.svelte";
import DraftEmailCard from "./DraftEmailCard.svelte";
import "./draftEmail.css";

let deps: DraftDeps | null = null;
const made = new Map<Element, { app: Record<string, unknown>; data: string; props: { draft: DraftEmail; key: string; deps: DraftDeps } }>();

function draw(el: Element): void {
  const data = el.getAttribute("data-draft") ?? "";
  const had = made.get(el);
  const slotted = el.querySelector(`:scope > .${DRAFT_MOUNT_CLASS}`);
  if (had && slotted) {
    if (had.data === data) return;
    // The same placeholder, more of the draft: the card takes it in place.
    const d = draftFromEl(el);
    if (d) {
      had.data = data;
      had.props.draft = d;
      had.props.key = draftKey({ ...d, partial: undefined });
      return;
    }
  }
  if (had) {
    void unmount(had.app);
    made.delete(el);
  }
  el.querySelector(`:scope > .${DRAFT_MOUNT_CLASS}`)?.remove();
  const d = draftFromEl(el);
  if (!d || !deps) return;
  const slot = document.createElement("div");
  slot.className = DRAFT_MOUNT_CLASS;
  el.prepend(slot);
  el.classList.add("md-draft-drawn");
  const props = $state({ draft: d, key: draftKey({ ...d, partial: undefined }), deps });
  const app = mount(DraftEmailCard, { target: slot, props });
  made.set(el, { app, data, props });
}

/** Every placeholder in the document drawn, and the cards of removed ones let go. */
export function sweepDraftEmails(): void {
  for (const [el, m] of made)
    if (!el.isConnected) {
      void unmount(m.app);
      made.delete(el);
    }
  for (const el of Array.from(document.getElementsByClassName(DRAFT_CLASS))) draw(el);
}

let installed = false;
export function installDraftEmails(d: DraftDeps): void {
  deps = d;
  if (installed) return sweepDraftEmails();
  installed = true;
  let queued = false;
  new MutationObserver(() => {
    if (queued) return;
    queued = true;
    queueMicrotask(() => {
      queued = false;
      sweepDraftEmails();
    });
  }).observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-draft"] });
  sweepDraftEmails();
}
