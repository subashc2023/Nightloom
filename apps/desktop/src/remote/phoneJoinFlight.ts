/**
 * Item 1311: the Mac's send flight for a message the running turn takes mid-reply (items 924, 1084, 1286), on the
 * phone. A message the host answers `queued` (its turn was running) waits as a dimmed bubble under the live reply,
 * flown into from the box (`PHONE_QUEUED`, sendMotion's thread). When the turn takes it (`message_delivered` in the
 * live stream), it is drawn where the model read it (`LiveTurn.joined`), and that bubble lands the way the Mac's
 * delivered bubble does (`MidTurnBubble`'s `landMid`): the flight handed on if the waiting bubble left mid-flight
 * (a reply only waiting on a background step reads it at once), else the brighten from the waiting dim.
 */
import { fly, reducedMotion, takeHandOff, type Launch } from "../lib/sendMotion";
import { brighten, peekLeft, takeLeft } from "../lib/midBrighten";

/** The channel of a phone message the host took into its running turn: its waiting bubble takes the launch. */
export const PHONE_QUEUED = "phone-queued";

/** His waiting messages on the phone: drawn under the live reply until the turn takes them or ends. */
export interface MidSent {
  id: number;
  chat: string;
  text: string;
  /** How many of the live reply's joined messages had these words when it was sent (a later one is it). */
  joinedBefore: number;
  /** How many of the chat's logged messages had these words then: a later one (the turn's end read, or it went as
   *  the next turn) means it is drawn in the transcript now. */
  loggedBefore: number;
  /** The short state line, as the Mac's waiting bubble's (`pendingHead`). */
  line: string;
  /** Item 1316: when it was sent (ms), and whether a live turn was drawn then (else the turn it went into had not
   *  reached the phone yet: its first event is that turn's, not a later one). */
  at?: number;
  liveSeen?: boolean;
  /** Item 1316 (3): its turn ended without taking it (ms) — the Mac keeps it queued (it goes next, or waits there
   *  after a Stop); `stopped` when the Stop pressed here came after it was sent (the Mac's "held" words). */
  ended?: number;
  stopped?: boolean;
}

const norm = (t: string) => t.replace(/\s+/g, " ").trim();

/** How many messages with these words the live reply has taken so far. */
export function joinedCount(joined: readonly { text: string }[] | undefined, text: string): number {
  const t = norm(text);
  return (joined ?? []).filter((j) => norm(j.text) === t).length;
}

/** The waiting messages still waiting: one the live reply has taken (more joined with its words than at its send),
 *  or the chat's log now holds (`logged`, the shown chat's count of his messages with those words), goes. */
export function stillWaiting(
  list: readonly MidSent[],
  chat: string | null,
  joined: readonly { text: string }[] | undefined,
  logged: (text: string) => number,
): MidSent[] {
  return list.filter((m) => m.chat !== chat || (joinedCount(joined, m.text) <= m.joinedBefore && logged(m.text) <= m.loggedBefore));
}

/** The waiting bubble's line, by the chat's engine (the phone's `queuedNote` words, short). */
export function midLine(engine: string | null | undefined): string {
  return engine === "codex" || engine === "gemini" ? "queued · goes when this reply ends" : "queued · Claude reads it at its next step";
}

/**
 * The joined bubble in the live reply lands as the Mac's delivered bubble does. Watched for a few frames, since the
 * waiting bubble leaving and this one drawn come in the same redraw in either order. Reduced motion: nothing moves.
 */
export function landJoined(node: HTMLElement, text: string) {
  let raf = 0;
  let tries = 0;
  let cancel: (() => void) | null = null;
  let dimmed = false;
  const bubble = () => node.querySelector<HTMLElement>(".bubble") ?? node;
  const undim = () => {
    if (!dimmed) return;
    bubble().style.removeProperty("opacity");
    bubble().style.removeProperty("filter");
  };
  const look = () => {
    raf = 0;
    if (reducedMotion()) return;
    const h = takeHandOff(text);
    if (h) {
      undim();
      takeLeft(text);
      const w = window as unknown as { __sendMotionHold?: number };
      cancel = fly(node, node, h.launch, typeof w.__sendMotionHold === "number" ? w.__sendMotionHold : null, h.elapsed);
      return;
    }
    // Item 1084's brighten: the waiting bubble had landed — this one eases up from its dim instead of snapping.
    if (!dimmed && peekLeft(text)) {
      dimmed = true;
      bubble().style.opacity = "0.55";
      bubble().style.filter = "saturate(0.5)";
    }
    if (dimmed && tries >= 2 && takeLeft(text)) {
      undim();
      brighten(bubble());
      return;
    }
    if (++tries < 12 && typeof requestAnimationFrame === "function") raf = requestAnimationFrame(look);
  };
  if (typeof requestAnimationFrame === "function") raf = requestAnimationFrame(look);
  return {
    destroy() {
      if (raf && typeof cancelAnimationFrame === "function") cancelAnimationFrame(raf);
      cancel?.();
    },
  };
}

/**
 * The turn took it before the host's answer came back (no waiting bubble was ever drawn): the joined bubble already
 * in the reply flies from the box itself. The newest joined bubble with these words in `root`; nothing when none.
 */
export function flyJoinedFrom(root: ParentNode | null, text: string, l: Launch | null): (() => void) | null {
  if (!root || !l || reducedMotion()) return null;
  const t = norm(text);
  const all = [...root.querySelectorAll<HTMLElement>("[data-joined]")].filter((el) => norm(el.dataset.joined ?? "") === t);
  const node = all[all.length - 1];
  if (!node) return null;
  const w = window as unknown as { __sendMotionHold?: number };
  return fly(node, node, l, typeof w.__sendMotionHold === "number" ? w.__sendMotionHold : null);
}
