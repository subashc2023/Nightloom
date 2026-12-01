/**
 * Settings → Phone's one sentence (item 588): what the switch does, in
 * the state it is in. Pure, so it is under `phoneSettings.test.ts`.
 */
import type { RemoteStatus } from "./types";
import type { AwayStatus } from "./awaySettings";

/** The switch as he set it; an older backend without `wanted` reports the listener. */
export function phoneWanted(st: RemoteStatus | null): boolean {
  return !!(st?.wanted ?? st?.on);
}

export function phoneLine(st: RemoteStatus | null): string {
  if (!st) return "Reading the phone switch…";
  if (!phoneWanted(st)) return "Off — your phone cannot reach Nightloom. Turn it on to get the code to scan.";
  const kind = st.phone_kind ?? null;
  const waiting = !st.on;
  if (kind === "both")
    return waiting
      ? "On, waiting for Tailscale on this Mac — it comes up by itself. Scan this once and keep the page: it uses this Mac when it answers and the away server when the lid is closed."
      : "On. Scan this once with your phone's camera and keep the page: it uses this Mac while it is awake and the away server when the lid is closed — by itself.";
  if (kind === "away")
    return "On. Scan this once and keep the page: it talks to the away server, which answers with the lid closed (this Mac's own address is not HTTPS, so the page cannot also call it).";
  if (waiting)
    return "On, waiting for Tailscale on this Mac — it comes up by itself. Set up the away server (Settings → Phone → Advanced) so the phone works with the lid closed.";
  return "On. Scan this with your phone's camera. It reaches this Mac only while it is awake; set up the away server for the lid closed.";
}

/** The link as the card prints it: the tokens stay the QR's. */
export function maskedLink(url: string | null | undefined): string {
  return (url ?? "").replace(/#.*$/, "#…");
}

// Item 1060 (his words, 2026-11-30: "I just don't actually even know what
// like the away server situation like means"): Settings → Phone is one page
// that says, one sentence per path, how the phone reaches his things.

/** Whether the away server is on Fly (`*.fly.dev`, as `remote/hosts.ts` reads it). */
function onFly(url: string): boolean {
  try {
    return /\.fly\.dev$/i.test(new URL(url.trim()).hostname);
  } catch {
    return false;
  }
}

/** The away server named with its one-clause gloss. */
export function awayName(s: AwayStatus | null): string {
  return `Away server (Nightloom on a rented always-on computer${s && onFly(s.url) ? ", Fly" : ""})`;
}

/** Whether the phone reaches this Mac now. */
export function macPathOk(st: RemoteStatus | null): boolean {
  return !!st?.on;
}

/** Whether the away server is set, has its token and its last sync went through. */
export function awayPathOk(s: AwayStatus | null): boolean {
  return !!s && !!s.url.trim() && s.token_found && !s.last_error && !!s.last_push;
}

/** The status card's first line: phone → this Mac. */
export function macPathLine(st: RemoteStatus | null): string {
  const head = "Phone → this Mac:";
  if (!st) return `${head} reading…`;
  if (!phoneWanted(st)) return `${head} off. Turn the switch on to reach Nightloom from your phone.`;
  if (!st.on) return `${head} on, waiting for Tailscale on this Mac — it comes up by itself.`;
  return `${head} on, works while the Mac is awake${st.keep_awake ? " (kept awake while this is on)" : ""}.`;
}

/** The status card's second line: phone → away server. */
export function awayPathLine(s: AwayStatus | null): string {
  if (!s) return "Phone → Away server: reading…";
  const head = `Phone → ${awayName(s)}:`;
  if (!s.url.trim()) return `${head} off — add its address under Advanced. Until then the phone works only while the Mac is awake.`;
  if (!s.token_found) return `${head} no token yet, so nothing syncs — see Advanced.`;
  const n = s.projects.filter((p) => p.available).length;
  const along = n === 0 ? "no projects go along, only memory and the vault" : `${n} project${n === 1 ? " goes" : "s go"} along`;
  if (s.last_error) return `${head} the last sync failed — Sync now tries again; ${along}.`;
  if (s.running) return `${head} on, syncing now; ${along}.`;
  if (!s.last_push) return `${head} on, not synced yet; ${along}.`;
  return `${head} on, works when the Mac sleeps; ${along}.`;
}

/** The nav row's word for the page: which paths are on. */
export function remoteNavLine(st: RemoteStatus | null, s: AwayStatus | null): string {
  const mac = st?.on ? "Mac" : phoneWanted(st) ? "waiting" : "";
  const away = s?.url.trim() ? "away" : "";
  if (mac && away) return `${mac} + away`;
  return mac || away || "off";
}

/** What the one "Add a phone" code pairs, in the state it is in. */
export function addPhoneLine(st: RemoteStatus | null): string {
  if (!st) return "Reading the phone switch…";
  if (!phoneWanted(st)) return "Turn the switch above on to get the code.";
  if (!st.phone_qr_svg) return "The code needs Tailscale on this Mac — open the Tailscale app and sign in.";
  const kind = st.phone_kind ?? null;
  if (kind === "both")
    return "Scan once with your phone's camera and keep the page. It pairs both: this Mac while it is awake, the away server when it sleeps.";
  if (kind === "away")
    return "Scan once and keep the page. It pairs the away server only — this Mac's address is not HTTPS, so the page cannot also call it.";
  return "Scan once with your phone's camera. It pairs this Mac only; add the away server's address under Advanced and this code pairs both.";
}
