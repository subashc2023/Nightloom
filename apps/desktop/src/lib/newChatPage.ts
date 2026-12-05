/**
 * The new-chat page's readings (item 563, Filament IV stage 4; 521 report
 * §2 "The new-chat page"), pure so the suite can pin them without a DOM.
 * Each reading comes from what the app already holds; one it does not hold
 * is left out or says so, never drawn from a guess (521 §8): the folder's
 * git branch and clean state, and the last dream's time, are not on the
 * frontend (blocker 1766), so the Folder reading shows the folder only.
 */
import { shortTokens } from "./contextDial";

export interface Reading {
  /** The key the page renders by, and the read-out's caption. */
  key: "engine" | "folder" | "memory" | "plan" | "nightshift" | "model";
  label: string;
  /** The calm row's short value. */
  short: string;
  /** The lit read-out's value and its mono line under it. */
  value: string;
  sub: string;
  /** A tick before the short value: the thing is there and working. */
  ok: boolean;
  /** Something is wrong (not connected, the folder is missing). */
  warn: boolean;
  /** More for the hover (item 714: where the Model's window came from). */
  title?: string;
}

export interface ReadingsInput {
  engine: string | null;
  /** The provider's display name, for the API engine. */
  provider: string;
  connected: boolean;
  connecting: boolean;
  subscription: boolean | null;
  cliVersion: string | null;
  model: string | null;
  limit: number | null;
  /** Where `limit` came from when no turn reported it (item 714): the
   *  model it is of, named, and the source in full for the hover. */
  windowName?: string | null;
  windowFrom?: string | null;
  project: { root: string | null; exists: boolean } | null;
  notes: number;
  vault: number;
  chats: number;
  plan: { five: number; week: number | null; resets: string | null } | null;
  /** Item 1182: on a ChatGPT or Gemini chat, that plan's windows by their own length (`codexPlan.ts`). */
  enginePlan?: {
    name: string;
    windows: { label: string; mark: string; pct: number; resets: string | null; pace: string | null }[];
    limit: boolean;
  } | null;
  nightshift: {
    enabled: boolean;
    live: boolean;
    /** A held launch's time, already as a clock ("11:00 PM"). */
    armedAt: string | null;
    items: number;
    blockers: number;
  } | null;
}

/** `/Users/you/research/vg` → `~/research/vg`; other paths as they are. */
export function tildePath(p: string): string {
  return p.replace(/^\/(?:Users|home)\/[^/]+(?=\/|$)/, "~");
}

/** The last segment of a path: what the calm row has room for. */
export function leafOf(p: string): string {
  const t = p.replace(/\/+$/, "");
  const i = t.lastIndexOf("/");
  return i >= 0 ? t.slice(i + 1) || t : t;
}

/** `claude-opus-5-5` → `Opus 5.5`; anything else as it is, `claude-` dropped. */
export function modelName(id: string | null | undefined): string {
  if (!id) return "";
  const x = /^claude-([a-z]+)-(\d+)-(\d+)/.exec(id);
  if (x) return `${x[1][0].toUpperCase()}${x[1].slice(1)} ${x[2]}.${x[3]}`;
  return id.replace(/^claude-/, "");
}

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

export function readings(i: ReadingsInput): Reading[] {
  const out: Reading[] = [];
  const cc = i.engine === "claude-code";

  // Engine.
  const engineName = cc ? "Claude Code" : i.provider || "API";
  const how = cc ? (i.subscription === false ? "API key" : "subscription") : "API";
  out.push({
    key: "engine",
    label: "Engine",
    short: engineName,
    value: `${engineName} · ${how}`,
    sub: i.connected
      ? [cc ? "signed in" : "connected", i.cliVersion ? `CLI ${i.cliVersion}` : ""].filter(Boolean).join(" · ")
      : i.connecting
        ? "connecting…"
        : "not connected",
    ok: i.connected,
    warn: !i.connected && !i.connecting,
  });

  // Folder.
  if (i.project) {
    const root = i.project.root;
    out.push({
      key: "folder",
      label: "Folder",
      short: root ? (i.project.exists ? leafOf(root) : "missing") : "none",
      value: root ? tildePath(root) : "No folder",
      sub: root ? (i.project.exists ? "the model's workspace" : "folder missing") : "notes and chats only",
      ok: !!root && i.project.exists,
      warn: !!root && !i.project.exists,
    });
  } else {
    out.push({
      key: "folder",
      label: "Folder",
      short: "none",
      value: "No project",
      sub: "open one for a workspace",
      ok: false,
      warn: false,
    });
  }

  // Memory.
  out.push({
    key: "memory",
    label: "Memory",
    short: plural(i.notes, "note"),
    value: `${plural(i.notes, "note")} · ${plural(i.chats, "chat")}`,
    sub: i.vault > 0 ? `${i.vault} in the knowledge base` : "no knowledge base notes",
    ok: i.notes + i.vault > 0,
    warn: false,
  });

  // Plan use: the subscription engine's account-wide windows only.
  if (i.plan) {
    const week = i.plan.week != null ? `${Math.round(i.plan.week)}%` : null;
    out.push({
      key: "plan",
      label: "Plan use",
      short: week ? `${Math.round(i.plan.five)}% · ${week}` : `${Math.round(i.plan.five)}%`,
      value: `5 hours ${Math.round(i.plan.five)}%${week ? ` · week ${week}` : ""}`,
      sub: i.plan.resets ? `resets ${i.plan.resets}` : "account-wide",
      ok: false,
      warn: false,
    });
  }

  // Item 1182: a ChatGPT or Gemini chat's own plan, each window by its own length; the tightest's reset and pace below.
  const ep = i.enginePlan;
  if (!i.plan && ep && ep.windows.length > 0) {
    const top = ep.windows.reduce((a, w) => (w.pct > a.pct ? w : a), ep.windows[0]);
    out.push({
      key: "plan",
      label: `${ep.name} plan`,
      short: ep.limit ? "limit" : ep.windows.map((w) => `${w.pct}% ${w.mark}`).join(" · "),
      value: ep.windows.map((w) => `${w.label} ${w.pct}%`).join(" · "),
      sub: ep.limit
        ? `limit reached${top.resets ? ` · resets ${top.resets}` : ""}`
        : top.pace ?? (top.resets ? `resets ${top.resets}` : "account-wide"),
      ok: false,
      warn: ep.limit,
      title: [top.resets ? `${top.label} resets ${top.resets}` : null, top.pace].filter(Boolean).join("\n") || undefined,
    });
  }

  // Nightshift.
  const ns = i.nightshift;
  if (ns) {
    let short: string;
    let value: string;
    if (!ns.enabled) {
      short = value = "Off";
    } else if (ns.live) {
      short = value = "Running";
    } else if (ns.armedAt) {
      short = `Armed ${ns.armedAt}`;
      value = `Armed for ${ns.armedAt}`;
    } else {
      short = value = "Ready";
    }
    out.push({
      key: "nightshift",
      label: "Nightshift",
      short,
      value,
      sub: ns.enabled
        ? `${plural(ns.items, "item")} · ${plural(ns.blockers, "held blocker")}`
        : "not set up for this project",
      ok: false,
      warn: false,
    });
  }

  // Model: the lit read-outs' sixth.
  const m = modelName(i.model);
  if (m) {
    out.push({
      key: "model",
      label: "Model",
      short: m,
      value: m,
      // ~~"window unknown" whenever no turn had reported one~~ (item 714): the
      // alias's known model gives it, and the line names that source.
      sub: i.limit
        ? `${shortTokens(i.limit)} window${i.windowName ? ` · ${i.windowName}` : ""} · cache cold`
        : "window unknown until the first turn",
      ...(i.limit && i.windowFrom
        ? { title: `The ${shortTokens(i.limit)} window is Nightloom's limits table's figure for ${i.windowFrom}; the first turn's own report replaces it.` }
        : {}),
      ok: false,
      warn: false,
    });
  }
  return out;
}

/** Who the new-chat page greets (nightshift item 679, his "Good ___, Swaraag"). */
export const GREET_NAME = "Swaraag";

type DayPart = "morning" | "afternoon" | "evening" | "night";

/**
 * ~~5–12, 12–17, else evening~~ (until item 679, 2026-11-12: every hour from
 * 5 PM to 5 AM read "evening") — morning 5–12, afternoon 12–17, evening
 * 17–22, night 22–5.
 */
export function dayPart(hour: number): DayPart {
  if (hour >= 5 && hour < 12) return "morning";
  if (hour >= 12 && hour < 17) return "afternoon";
  if (hour >= 17 && hour < 22) return "evening";
  return "night";
}

const USUAL: Record<DayPart, string> = {
  morning: `Good morning, ${GREET_NAME}.`,
  afternoon: `Good afternoon, ${GREET_NAME}.`,
  evening: `Good evening, ${GREET_NAME}.`,
  night: `Up late, ${GREET_NAME}.`,
};

/** The now-and-then variety (his "or other greetings"). */
const OTHERS: Record<DayPart, string[]> = {
  morning: [`Morning, ${GREET_NAME}.`, `Rise and shine, ${GREET_NAME}.`, `Fresh start, ${GREET_NAME}.`],
  afternoon: [`Hey, ${GREET_NAME}.`, `Afternoon, ${GREET_NAME}.`, `Welcome back, ${GREET_NAME}.`],
  evening: [`Evening, ${GREET_NAME}.`, `Welcome back, ${GREET_NAME}.`, `Winding down, ${GREET_NAME}?`],
  night: [`Still up, ${GREET_NAME}?`, `Hello, night owl.`, `Burning the midnight oil, ${GREET_NAME}?`],
};

/**
 * The greeting for an hour. With `on` (the page's clock), one day part in
 * four picks one of the other greetings instead of the usual one; the pick
 * is fixed by the date and the day part, so it does not change while the
 * page is open, or from one new chat to the next within the same part.
 */
export function greeting(hour: number, on?: Date): string {
  const part = dayPart(hour);
  if (!on) return USUAL[part];
  const key = `${on.getFullYear()}-${on.getMonth()}-${on.getDate()}-${part}`;
  let h = 2166136261;
  for (let i = 0; i < key.length; i++) h = Math.imul(h ^ key.charCodeAt(i), 16777619) >>> 0;
  if (h % 4 !== 0) return USUAL[part];
  const pool = OTHERS[part];
  return pool[(h >>> 2) % pool.length]!;
}

/** The four quarter labels around the dial, for a window: 0, ¼, ½, ¾. */
export function quarterLabels(limit: number | null): string[] {
  if (!limit || limit <= 0) return [];
  return [0, 0.25, 0.5, 0.75].map((q) => (q === 0 ? "0" : shortTokens(limit * q)));
}

/**
 * Where a label at share `s` of the way round sits, centred on a circle of
 * radius `r` about (`mid`, `mid`): 0 at twelve o'clock, clockwise.
 */
export function aroundAt(s: number, r: number, mid: number): { x: number; y: number } {
  const a = s * 2 * Math.PI;
  return { x: mid + r * Math.sin(a), y: mid - r * Math.cos(a) };
}

/**
 * The dial's diameter for the page: the mockup's 330 when the pane has room
 * for it over everything under it (`below`: the column's measured height
 * plus the page's padding and the dial's own margin, in the same px as
 * `paneH`, so a zoom changes both alike), smaller on a short pane, and none
 * (0) below a floor — the page is then the column alone, as the old page
 * was below its rings' floor, and the message box stays in view.
 */
export const DIAL_MAX = 330;
export const DIAL_MIN = 150;
export function dialSize(paneH: number, below: number): number {
  const fit = Math.floor(paneH - below);
  if (fit < DIAL_MIN) return 0;
  return Math.min(DIAL_MAX, fit);
}

/** The lit read-outs need the dial plus two columns of ~250 px either side. */
export function readoutsFit(paneW: number, size: number): boolean {
  return size >= 260 && paneW >= size + 2 * 270;
}

/**
 * The column under the dial without the calm row of readings (w4 review).
 * Lit hides that row while the read-outs show, so deciding the read-outs on
 * the measured column flipped the choice every frame in a band of widths a
 * row tall: row shown → a smaller dial → the read-outs fit → row hidden →
 * a larger dial → they no longer fit → row shown. Deciding on the column
 * without the row gives the same answer either way. `rowH` 0 is a hidden
 * or absent row; `gap` is `.colw`'s gap, which a hidden row does not take.
 */
export function columnWithoutRow(colH: number, rowH: number, gap = 10): number {
  return rowH > 0 ? Math.max(0, colH - rowH - gap) : colH;
}

/**
 * Item 839 (his bug, 2026-11-18: the page kept "getting more zoomed out"):
 * the column the dial is sized against, with the message box at rest. The
 * box grows with his text (to its cap) and with each attachment; sizing
 * the dial on the measured column shrank the dial, its title and the
 * ground's camera with every line he typed — 382 px to 211 px over four
 * lines at 1440 × 900. The box's growth past the smallest height it has
 * had on this page is taken back out, so typing never rescales the hero;
 * the page scrolls instead (`.page` is the scroller). `slotMin` is the
 * smallest box height seen (Infinity before the first measure).
 */
export function columnAtRest(colH: number, slotH: number, slotMin: number): number {
  if (!(slotH > 0) || !Number.isFinite(slotMin) || slotMin > slotH) return colH;
  return Math.max(0, colH - (slotH - slotMin));
}

/**
 * Item 1046 (his bug, 2026-11-30: the dial at a third of its size): 839's
 * `slotMin` was the least box height *seen*, so a page that opened with a
 * long draft already in the box (a restored draft, a prefill, attachments)
 * never saw the box at rest and sized the dial against the grown box. The
 * slot's height at rest is now worked out from its geometry as it stands:
 * the slot less the text box's growth past one line (`boxH` − `oneLineH`)
 * and less the rows that come and go with what it holds (`extrasH`: the
 * attachment strip, a long paste's offer, a lost-paste note). Pure.
 */
export function slotAtRest(slotH: number, boxH: number, oneLineH: number, extrasH: number): number {
  if (!(slotH > 0)) return slotH;
  const growth = boxH > 0 && oneLineH > 0 ? Math.max(0, boxH - oneLineH) : 0;
  return Math.max(0, slotH - growth - Math.max(0, extrasH));
}

/** The rows in the composer that come and go with what the box holds (1046). */
export const SLOT_EXTRAS = ".attachments, .pick-detail, .lost-paste, .paste-offer";

/** A px length from a computed style ("23.25px"); `fallback` for "normal" or "". */
function px(v: string, fallback = 0): number {
  const n = parseFloat(v);
  return Number.isFinite(n) ? n : fallback;
}

/**
 * The composer slot's height at rest, read off the DOM (1046): the text
 * box is the plain textarea or the formatted editor (`.cm-editor`, whose
 * `.cm-content` carries the line height and padding); one line is its
 * line height plus its vertical padding and border, as `autogrow` sizes
 * the box (border-box, no floor on the floating composer).
 */
export function slotRestHeight(
  slot: Element,
  slotH: number,
  style: (e: Element) => CSSStyleDeclaration = (e) => getComputedStyle(e),
): number {
  const box = slot.querySelector<HTMLElement>("textarea[data-own-undo]") ?? slot.querySelector<HTMLElement>(".cm-editor");
  let boxH = 0;
  let oneLine = 0;
  if (box) {
    const lineEl = box.tagName === "TEXTAREA" ? box : (box.querySelector(".cm-content") ?? box);
    const s = style(lineEl);
    const lh = px(s.lineHeight, px(s.fontSize, 15) * 1.2);
    // Rounded as `autogrow` sizes the box: to its whole-px scrollHeight
    // (23.25 + 4 → 27; unrounded, the dial came out a pixel short).
    oneLine = Math.round(lh + px(s.paddingTop) + px(s.paddingBottom) + px(s.borderTopWidth) + px(s.borderBottomWidth));
    boxH = box.getBoundingClientRect().height;
  }
  let extras = 0;
  for (const el of Array.from(slot.querySelectorAll(SLOT_EXTRAS))) {
    const s = style(el);
    if (s.display === "none") continue;
    extras += el.getBoundingClientRect().height + px(s.marginTop) + px(s.marginBottom);
  }
  return slotAtRest(slotH, boxH, oneLine, extras);
}

/** A thread's `touched` (YYYY-MM-DD) as the list's right-hand date: "today", "Nov 8". */
export function threadWhen(touched: string | null, now: Date = new Date()): string {
  if (!touched) return "";
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(touched);
  if (!m) return touched;
  const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  if (d.toDateString() === now.toDateString()) return "today";
  const opts: Intl.DateTimeFormatOptions =
    d.getFullYear() === now.getFullYear() ? { month: "short", day: "numeric" } : { month: "short", day: "numeric", year: "numeric" };
  return d.toLocaleDateString("en-US", opts);
}

/** "Mon, Nov 9 · 8:14 PM": the clock line inside the dial (12-hour). */
export function clockLine(now: Date): string {
  const day = now.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" });
  const time = now.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  return `${day} · ${time}`;
}

/** An ISO time as "9:40 PM", or null for none or an unreadable one. */
export function shortClock(iso: string | null | undefined): string | null {
  if (!iso) return null;
  const d = new Date(iso);
  if (isNaN(d.getTime())) return null;
  return d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
}
