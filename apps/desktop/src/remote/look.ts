/**
 * The phone page's look (item 572, Filament IV stage 11): Filament IV, the
 * default, or Classic — the page as it was before, kept so a Filament IV bug
 * never blocks his work (item 542's rule, his words 2026-11-09).
 *
 * The desktop's choice (`lib/layout.svelte.ts`, `nightloom.look`) lives in
 * the Mac's webview. ~~The phone cannot read it, so the page has its own,
 * chosen in Model and settings~~ (struck 2026-12-01, item 1066): the window
 * sends it to `remote.rs` and `/api/state.look` carries it; the page follows
 * it and keeps the last one heard in the phone's localStorage
 * (`nightloom.remote.look`) so the first paint matches before the host answers.
 * Classic stamps `data-layout="classic"` on <html>, the same attribute the
 * desktop uses, so every Filament IV rule sits behind
 * `:where(:root:not([data-layout="classic"]))`.
 *
 * Also here, pure so the suite pins them: the header's context line (the
 * newest reply's prompt size, the prompt cache's time left) — what the
 * Filament IV header reads from the chat's log.
 */
import type { SessionEvent } from "../lib/types";
import { liveCompaction } from "../lib/autoCompact";
import { knownPrefix, seededContext, type Prefix } from "../lib/prefixEstimate";

export type Look = "filament" | "classic";
export const LOOK_KEY = "nightloom.remote.look";

export function loadLook(store: Pick<Storage, "getItem"> | null = safeStore()): Look {
  try {
    return store?.getItem(LOOK_KEY) === "classic" ? "classic" : "filament";
  } catch {
    return "filament";
  }
}

export function saveLook(l: Look, store: Pick<Storage, "setItem" | "removeItem"> | null = safeStore()): void {
  try {
    if (l === "classic") store?.setItem(LOOK_KEY, "classic");
    else store?.removeItem(LOOK_KEY);
  } catch {
    // No storage (a private window): the choice holds for this visit.
  }
}

/** Item 1066: the look the Mac's window sent (`/api/state.look`), or null when the host said none (serve, an older
 *  Mac) — then the phone keeps the one it has. */
export function hostLook(v: unknown): Look | null {
  return v === "classic" ? "classic" : v === "filament" ? "filament" : null;
}

/** Stamp the look on <html>, and the dark bar colour Safari draws with. */
export function applyLook(l: Look): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  if (l === "classic") root.dataset.layout = "classic";
  else delete root.dataset.layout;
  const bar = document.querySelector<HTMLMetaElement>('meta[name="theme-color"][media*="dark"]');
  if (bar) bar.content = l === "classic" ? "#1b1916" : "#0b0d10";
}

/** Item 1065: how the dock leaves as the drawer opens — a dev-only switch (no control on the page), read from the
 *  phone's storage and stamped on <html> for phoneR2.css. "lockon" is the default (his pick 2026-12-01 1:15 PM, after
 *  "morph" at 12:49 PM); "ride" stamps nothing; ride, sink and morph stay on the switch. */
export type DrawerMotion = "ride" | "sink" | "morph" | "lockon";
export const DRAWER_MOTION_KEY = "nightloom.remote.drawerMotion";
export function loadDrawerMotion(store: Pick<Storage, "getItem"> | null = safeStore()): DrawerMotion {
  try {
    const v = store?.getItem(DRAWER_MOTION_KEY);
    return v === "sink" || v === "ride" || v === "morph" ? v : "lockon";
  } catch {
    return "lockon";
  }
}
export function applyDrawerMotion(m: DrawerMotion = loadDrawerMotion()): void {
  if (typeof document === "undefined") return;
  if (m === "ride") delete document.documentElement.dataset.drawerMotion;
  else document.documentElement.dataset.drawerMotion = m;
}

function safeStore(): Storage | null {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

/** The newest reply's figures: what the next request carries (input plus
 *  output, as the desktop's `contextUsed`), and the cache's expiry. */
export interface ContextLine {
  /** Tokens in context, or null before the first reply that reported usage. */
  used: number | null;
  /** When the prompt cache expires, ms epoch; null when the log has no clock. */
  warmUntil: number | null;
  /** Item 1252: `used` is the live compaction seed's estimate (no reply since reported usage). */
  estimated?: boolean;
  /** Item 1300: the measured fixed prefix the estimate adds to the seed. */
  prefix?: Prefix;
  /** Item 1300: no prefix reading anywhere — no figure; measured on the next reply. */
  pending?: boolean;
}

const TTL_MS: Record<string, number> = { "5m": 5 * 60_000, "1h": 60 * 60_000 };

export function contextLine(events: readonly SessionEvent[], live: readonly boolean[], chat: string | null = null): ContextLine {
  // Item 1252: a reply before the live compaction measured the full chat, not what the next request
  // carries — stop there and read the seed's size, as the desktop's `contextUsed` does.
  // ~~`brief.length / SEED_CHARS_PER_TOKEN`~~ — item 1300: the seed alone left out the fixed prefix (system prompt,
  // tools, CLAUDE.md — "~15k", his "this has to be a lie"): the measured prefix plus the seed, or no figure
  // (`pending`: measured on the next reply).
  const compacted = liveCompaction(events);
  for (let i = events.length - 1; i >= 0; i--) {
    if (compacted && i === compacted.index) {
      const s = seededContext(events, knownPrefix(chat, events));
      if (s && "used" in s) return { used: s.used, warmUntil: null, estimated: true, prefix: s.prefix };
      return { used: null, warmUntil: null, estimated: true, pending: true };
    }
    if (live[i] === false) continue;
    const e = events[i] as SessionEvent & {
      usage?: { input_tokens: number; output_tokens: number } | null;
      sent_at?: string;
      cache_ttl?: string;
    };
    if (e.event !== "assistant_message") continue;
    const u = e.usage;
    if (!u || (u.input_tokens <= 0 && u.output_tokens <= 0)) continue;
    const sent = e.sent_at ? Date.parse(e.sent_at) : NaN;
    const ttl = e.cache_ttl ? TTL_MS[e.cache_ttl] : undefined;
    return { used: u.input_tokens + u.output_tokens, warmUntil: Number.isFinite(sent) && ttl ? sent + ttl : null };
  }
  return { used: null, warmUntil: null };
}

/** 212400 → "212k", 1_000_000 → "1M", 950 → "950". */
export function kTokens(n: number): string {
  if (n >= 1_000_000) return `${parseFloat((n / 1_000_000).toFixed(1))}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}k`;
  return String(Math.round(n));
}

/** The cache's time left as m:ss (floored, never a second it lacks), or
 *  null once cold. An hour's cache over ten minutes reads in minutes. */
export function cacheLeft(warmUntil: number | null, now: number): string | null {
  if (warmUntil === null) return null;
  const ms = warmUntil - now;
  if (ms <= 0) return null;
  const s = Math.floor(ms / 1000);
  if (s >= 600) return `${Math.floor(s / 60)} min`;
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** Item 1352 (17): each chat's context window as last read, kept on this phone so the strip says "of 1M" from a
 *  chat's first paint (the window is read from the host's context page, which answers after the chat is drawn). */
export const CTX_LIMITS_KEY = "nightloom.phone.ctxLimits.v1";
const CTX_LIMITS_KEEP = 200;

export function loadCtxLimits(): Record<string, number> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(CTX_LIMITS_KEY) ?? "{}");
    if (!v || typeof v !== "object" || Array.isArray(v)) return {};
    const out: Record<string, number> = {};
    for (const [k, n] of Object.entries(v)) if (typeof n === "number" && n > 0) out[k] = n;
    return out;
  } catch {
    return {};
  }
}

export function saveCtxLimits(all: Record<string, number>): void {
  try {
    const keys = Object.keys(all);
    // The newest are last (each read spreads the old ones first); keep those.
    const kept = keys.length > CTX_LIMITS_KEEP ? Object.fromEntries(keys.slice(-CTX_LIMITS_KEEP).map((k) => [k, all[k]])) : all;
    localStorage.setItem(CTX_LIMITS_KEY, JSON.stringify(kept));
  } catch {
    // Storage off: the window is read again at the next open.
  }
}
