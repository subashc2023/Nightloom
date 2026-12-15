/*
 * The email draft card's state and actions (item 1259; his pick G3 "Bus terminal", 2026-12-14).
 *
 * His words are never lost (practices §7): every edit (To, Cc, Subject, each version's body), the version he is on
 * and the account it goes from are kept per draft (`draftKey`) in app state and in localStorage, so leaving the chat,
 * a redraw, a tab switch or a restart gives the card back as he left it. "Claude's text" puts one version back, on
 * his click. A kept draft untouched for 60 days is let go at load (the only pruning).
 *
 * Nothing goes without his click (memory irreversible-actions-on-others-need-his-click; blocker 2304): Copy and Open
 * in Gmail send nothing; Save as Gmail draft is one connector call; Send opens the confirm (who it goes to, from
 * which account), and only its "Send to …" starts the 5 s hold (993e's `mailHold`) with Undo — the words lock while
 * it counts, and only its end calls `send`. A mail that went is marked sent and kept so; Send stays off for it. One
 * whose end is unknown ("may have gone") holds Send until he says he checked Sent.
 */
import { MAIL_HOLD_MS, isMaybeSent, secondsLeft, startHold } from "./mailHold";
import type { DraftEmail } from "./draftEmail";

/** A Gmail account Home reaches, as the card offers it. */
export interface DraftAccount {
  /** The CLI's connector name (`claude.ai Gmail 2117773e`): what the call goes through. */
  connector: string;
  address: string | null;
  /** How he knows it: the address, else "Gmail 2". */
  label: string;
}

/** What one action needs besides the mail: the draft's key and the account. */
export interface DraftVia {
  key: string;
  connector: string;
}

export interface DraftDeps {
  /** A page in his browser (Chrome). */
  openUrl: (url: string) => Promise<unknown>;
  copy: (text: string) => Promise<unknown>;
  /** The Gmail accounts Home reaches, connected and on (none: Save and Send are off with the reason). */
  accounts: () => Promise<DraftAccount[]>;
  /** Saved to the account's Gmail Drafts (the connector's create_draft); the words back for the stamp. */
  saveDraft: (m: OutMail, via: DraftVia) => Promise<string>;
  /** The phone: its tap for exactly this mail, minted as the hold starts (993f); passed back to `send`. */
  arm?: (m: OutMail, via: DraftVia) => Promise<unknown>;
  /** The phone: his Undo drops the tap. */
  disarm?: (armed: unknown) => void;
  /** The one call that sends (993d/e's refAct path), after the hold; its words back for the stamp. Throws `MaybeSent`
   *  when the call was let through and no answer came. */
  send: (m: OutMail, via: DraftVia, armed?: unknown) => Promise<string>;
  /** The "may have gone" lock both screens share (993f), or null. */
  lockOf?: (via: DraftVia) => Promise<string | null>;
  /** He checked Sent in Gmail: the lock goes for both screens. */
  checked?: (via: DraftVia) => void;
}

export interface OutMail {
  to: string;
  cc: string;
  subject: string;
  body: string;
}

interface Kept {
  v: number;
  to?: string;
  cc?: string;
  subject?: string;
  /** The connector it goes from, once he picked one. */
  from?: string;
  bodies: Record<number, string>;
  sent?: { at: string; to: string; version: number };
  /** A send whose end is unknown: why Send waits. */
  maybe?: string;
  /** Last touched (ms): a draft untouched for 60 days is let go at load. */
  at?: number;
}

const STORE = "nightloom.draftEmails";
export const KEEP_MS = 60 * 24 * 3600 * 1000;
const kept = $state<Record<string, Kept>>(load());

export function pruneKept(all: Record<string, Kept>, now: number = Date.now()): Record<string, Kept> {
  const out: Record<string, Kept> = {};
  for (const [k, v] of Object.entries(all)) if (v && typeof v === "object" && now - (v.at ?? now) < KEEP_MS) out[k] = v;
  return out;
}

function load(): Record<string, Kept> {
  try {
    return pruneKept(JSON.parse(localStorage.getItem(STORE) ?? "{}") ?? {});
  } catch {
    return {};
  }
}
function save(): void {
  try {
    localStorage.setItem(STORE, JSON.stringify(kept));
  } catch {
    /* a full store keeps the edits for this run */
  }
}

/** Addresses as he typed them: split on commas and semicolons. */
export const addressList = (s: string): string[] =>
  s
    .split(/[,;]/)
    .map((a) => a.trim())
    .filter(Boolean);

/** The item a new mail's action is opened on (the service's `ref_action::COMPOSE`). */
export function composeItem(via: DraftVia, subject: string) {
  return { kind: "compose", id: via.key, src: via.connector, name: subject };
}
/** The action, as the service's `Act::NewDraft` / `Act::NewSend` takes it. */
export function newMailAct(m: OutMail, send: boolean) {
  return { type: send ? ("newSend" as const) : ("newDraft" as const), to: addressList(m.to), cc: addressList(m.cc), subject: m.subject, body: m.body };
}
/** The key both screens' "may have gone" lock is kept under (`refTag.ts` refKey's shape). */
export const composeLockKey = (via: DraftVia) => `compose:${via.connector}:${via.key}`;

/** Gmail's compose page with the mail filled in (opens in his browser; Chrome). Null when too long for a link. */
export function gmailComposeUrl(m: OutMail, account?: string | null): string | null {
  const q = new URLSearchParams({ view: "cm", fs: "1", to: m.to, su: m.subject, body: m.body });
  if (m.cc) q.set("cc", m.cc);
  // The account he picked, so Chrome opens that inbox's compose rather than the first signed-in one.
  if (account) q.set("authuser", account);
  const url = `https://mail.google.com/mail/?${q.toString()}`;
  return url.length > 7800 ? null : url;
}

export type Phase = "edit" | "confirm" | "hold" | "sending";
export interface Stamp {
  word: "Copied" | "Opened" | "Saved" | "Sent" | "Undone" | "Failed";
  text: string;
}

export const HOLD_MS = MAIL_HOLD_MS;

/** The card as its markup uses it. */
export interface DraftCard {
  readonly draft: DraftEmail;
  readonly key: string;
  v: number;
  to: string;
  cc: string;
  subject: string;
  body(i?: number): string;
  setBody(s: string, i?: number): void;
  edited(i?: number): boolean;
  reset(i?: number): void;
  readonly accounts: DraftAccount[] | null;
  readonly account: DraftAccount | null;
  /** His pick of the account it goes from (a connector name). */
  from: string | undefined;
  loadAccounts(): Promise<void>;
  readonly mail: OutMail;
  readonly phase: Phase;
  readonly stamp: Stamp | null;
  readonly busy: "save" | null;
  readonly locked: boolean;
  readonly sent: { at: string; to: string; version: number } | null;
  readonly maybe: string | null;
  readonly secondsLeft: number;
  readonly holdDone: number;
  readonly gmailUrl: string | null;
  readonly saveWhy: string | null;
  readonly sendWhy: string | null;
  copy(): Promise<void>;
  openGmail(): Promise<void>;
  saveDraft(): Promise<void>;
  askSend(): void;
  back(): void;
  confirmSend(): Promise<void>;
  undo(): void;
  clearMaybe(): void;
}

export function makeDraftCard(draft: () => DraftEmail, key: () => string, deps: () => DraftDeps, holdMs: number = HOLD_MS): DraftCard {
  const k = (): Kept => {
    const e = (kept[key()] ??= { v: 0, bodies: {} });
    e.at = Date.now();
    return e;
  };
  let phase = $state<Phase>("edit");
  let stamp = $state<Stamp | null>(null);
  let busy = $state<"save" | null>(null);
  let until = $state(0);
  let now = $state(Date.now());
  let accounts = $state<DraftAccount[] | null>(null);
  let accountsWhy = $state<string | null>(null);
  let undoHold: (() => void) | null = null;
  let stampTimer: ReturnType<typeof setTimeout> | undefined;

  const show = (s: Stamp, ms = 3200) => {
    stamp = s;
    clearTimeout(stampTimer);
    if (s.word !== "Sent") stampTimer = setTimeout(() => (stamp = null), ms);
  };
  const via = (): DraftVia | null => {
    const a: DraftAccount | null = card.account;
    return a ? { key: key(), connector: a.connector } : null;
  };

  const card: DraftCard = {
    get draft(): DraftEmail {
      return draft();
    },
    get key(): string {
      return key();
    },
    get v(): number {
      return Math.min(kept[key()]?.v ?? 0, draft().versions.length - 1);
    },
    set v(i: number) {
      if (phase !== "edit") return;
      k().v = i;
      save();
    },
    get to(): string {
      return kept[key()]?.to ?? draft().to;
    },
    set to(s: string) {
      k().to = s;
      save();
    },
    get cc(): string {
      return kept[key()]?.cc ?? draft().cc;
    },
    set cc(s: string) {
      k().cc = s;
      save();
    },
    get subject(): string {
      return kept[key()]?.subject ?? draft().subject;
    },
    set subject(s: string) {
      k().subject = s;
      save();
    },
    body(i: number = card.v): string {
      return kept[key()]?.bodies[i] ?? draft().versions[i]?.body ?? "";
    },
    setBody(s: string, i: number = card.v): void {
      k().bodies[i] = s;
      save();
    },
    edited(i: number = card.v): boolean {
      const b = kept[key()]?.bodies[i];
      return b !== undefined && b !== draft().versions[i]?.body;
    },
    /** His click: this version back to Claude's words (the edit is the only thing dropped). */
    reset(i: number = card.v): void {
      delete k().bodies[i];
      save();
    },
    /** The Gmail accounts it can go from (null while they are read). */
    get accounts(): DraftAccount[] | null {
      return accounts;
    },
    /** The account it goes from: his pick, else the one the model named, else the first. */
    get account(): DraftAccount | null {
      const list = accounts ?? [];
      const picked = kept[key()]?.from;
      const named = draft().from?.toLowerCase();
      return list.find((a) => a.connector === picked) ?? list.find((a) => named && a.address?.toLowerCase() === named) ?? list[0] ?? null;
    },
    get from(): string | undefined {
      return kept[key()]?.from;
    },
    set from(connector: string | undefined) {
      if (!connector) return;
      if (phase !== "edit") return;
      k().from = connector;
      save();
    },
    /** Read the accounts (and the shared lock) once the card is drawn. */
    async loadAccounts(): Promise<void> {
      try {
        accounts = await deps().accounts();
        accountsWhy = null;
      } catch (e) {
        accounts = [];
        accountsWhy = `Could not read your Gmail accounts: ${e instanceof Error ? e.message : String(e)}`;
      }
      const v = via();
      if (v && deps().lockOf && !kept[key()]?.sent) {
        try {
          const why = await deps().lockOf!(v);
          if (why) {
            k().maybe = why;
            save();
          }
        } catch {
          /* the lock is read again next time */
        }
      }
    },
    get mail(): OutMail {
      return { to: card.to, cc: card.cc, subject: card.subject, body: card.body() };
    },
    get phase(): Phase {
      return phase;
    },
    get stamp(): Stamp | null {
      return stamp;
    },
    get busy(): "save" | null {
      return busy;
    },
    get locked(): boolean {
      return phase === "hold" || phase === "sending";
    },
    get sent() {
      return kept[key()]?.sent ?? null;
    },
    get maybe(): string | null {
      return kept[key()]?.maybe ?? null;
    },
    get secondsLeft(): number {
      return secondsLeft(until, now);
    },
    /** 0..1 of the hold gone. */
    get holdDone(): number {
      return until ? Math.min(1, Math.max(0, 1 - (until - now) / holdMs)) : 0;
    },
    get gmailUrl(): string | null {
      return gmailComposeUrl(card.mail, card.account?.address);
    },
    /** Why Save as draft is off, else null. */
    get saveWhy(): string | null {
      if (draft().partial) return "Still being written";
      if (accounts === null) return "Reading your Gmail accounts…";
      if (!card.account) return accountsWhy ?? "No Gmail account is connected and on in Home";
      if (!card.body().trim()) return "The mail is empty";
      return null;
    },
    /** Why Send is off, else null. */
    get sendWhy(): string | null {
      if (draft().partial) return "Still being written";
      if (card.sent) return "Sent already";
      if (card.maybe) return "It may have gone: check Sent in Gmail first";
      const to: string[] = addressList(card.to);
      if (to.length === 0) return "Add who it goes to first";
      if ([...to, ...addressList(card.cc)].some((a) => !/^[^\s@,;<>"]+@[^\s@,;<>"]+\.[^\s@,;<>"]+$/.test(a))) return "Each address must be a full one (name@example.com)";
      if (!card.body().trim()) return "The mail is empty";
      if (accounts === null) return "Reading your Gmail accounts…";
      if (!card.account) return accountsWhy ?? "No Gmail account is connected and on in Home";
      return null;
    },
    async copy(): Promise<void> {
      try {
        await deps().copy(card.body());
        show({ word: "Copied", text: "the body" });
      } catch (e) {
        show({ word: "Failed", text: String(e) });
      }
    },
    async openGmail(): Promise<void> {
      const url: string | null = card.gmailUrl;
      if (!url) return show({ word: "Failed", text: "too long for a Gmail link — save it as a draft instead" }, 5000);
      try {
        await deps().openUrl(url);
        show({ word: "Opened", text: "a Gmail compose in Chrome" });
      } catch (e) {
        show({ word: "Failed", text: String(e) });
      }
    },
    async saveDraft(): Promise<void> {
      const v = via();
      if (busy || card.locked || card.saveWhy || !v) return;
      busy = "save";
      try {
        show({ word: "Saved", text: await deps().saveDraft(card.mail, v) }, 4000);
      } catch (e) {
        show({ word: "Failed", text: e instanceof Error ? e.message : String(e) }, 5000);
      } finally {
        busy = null;
      }
    },
    /** Step one of Send: the confirm, who it goes to on screen. Nothing is called. */
    askSend(): void {
      if (card.sendWhy || phase !== "edit") return;
      phase = "confirm";
    },
    back(): void {
      if (phase === "confirm") phase = "edit";
    },
    /** His "Send to …": the hold, then — unless he undid it — the one call. */
    async confirmSend(): Promise<void> {
      const v = via();
      if (phase !== "confirm" || card.sendWhy || !v) return;
      const mail: OutMail = card.mail;
      const d = deps();
      let armed: unknown;
      if (d.arm) {
        try {
          armed = await d.arm(mail, v);
        } catch (e) {
          show({ word: "Failed", text: `not sent: ${e instanceof Error ? e.message : String(e)}` }, 6000);
          return;
        }
      }
      const h = startHold(holdMs);
      until = h.until;
      now = Date.now();
      phase = "hold";
      undoHold = () => void h.undo();
      const tick = setInterval(() => (now = Date.now()), 100);
      const go = await h.done;
      clearInterval(tick);
      undoHold = null;
      until = 0;
      if (!go) {
        if (armed !== undefined) d.disarm?.(armed);
        phase = "confirm";
        show({ word: "Undone", text: "nothing was sent; your words are kept" }, 4000);
        return;
      }
      phase = "sending";
      try {
        const words = await d.send(mail, v, armed);
        k().sent = { at: new Date().toISOString(), to: mail.to, version: card.v };
        save();
        phase = "edit";
        show({ word: "Sent", text: words });
      } catch (e) {
        const msg = e instanceof Error ? e.message : String(e);
        if (isMaybeSent(e)) {
          k().maybe = msg;
          save();
          phase = "edit";
          show({ word: "Failed", text: msg }, 8000);
          return;
        }
        phase = "confirm";
        show({ word: "Failed", text: `not sent: ${msg}` }, 6000);
      }
    },
    undo(): void {
      undoHold?.();
    },
    /** His "I checked Sent: it did not go": Send comes back, for both screens. */
    clearMaybe(): void {
      const v = via();
      delete k().maybe;
      save();
      if (v) deps().checked?.(v);
    },
  };
  return card;
}


/** For a harness and tests: forget every kept edit. */
export function clearDraftEdits(): void {
  for (const k of Object.keys(kept)) delete kept[k];
  save();
}
