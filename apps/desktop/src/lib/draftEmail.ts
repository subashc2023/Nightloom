/*
 * A new email the model drafts for him (nightshift item 1259; his pick G3 "Bus terminal", 2026-12-14). The reply writes it
 * between a line holding `<draft-email …>` and a line holding `</draft-email>`; inside, each version between
 * `<version label="…">` and `</version>` (none: the whole inside is one version). Plain text, no markdown —
 * it is what goes in the mail.
 *
 *     <draft-email to="stuart@uw.edu" cc="priya@uw.edu" subject="Harness results for Thursday">
 *     <version label="Direct">
 *     Hi Stuart, …
 *     </version>
 *     <version label="Warmer">
 *     …
 *     </version>
 *     </draft-email>
 *
 * The reply's HTML holds a placeholder (`md-draft-email`, the draft as JSON in `data-draft`) with the plain mail
 * inside it, so a surface that mounts no card (a quote, Copy of the reply) still shows the words;
 * `draftEmails.ts` mounts the card into it. Same rules as the other tags: a tag in a code fence is text (the
 * fence's tokenizer owns it); a tag still arriving at the end of a streaming reply is a "writing" placeholder,
 * never raw markup. Nothing here sends anything.
 */
import type { MarkedExtension, Tokens } from "marked";

export interface DraftVersion {
  label: string;
  body: string;
}
export interface DraftEmail {
  to: string;
  cc: string;
  subject: string;
  /** The account it goes from, when the model named one (`from="you@uci.edu"`); the card's pick otherwise. */
  from?: string;
  versions: DraftVersion[];
  /** The closing tag has not arrived yet (a streaming reply). */
  partial?: boolean;
}

export const DRAFT_CLASS = "md-draft-email";
export const DRAFT_MOUNT_CLASS = "md-draft-mount";
const VALUE_MAX = 600;
const BODY_MAX = 20000;

const START = /^ {0,3}<draft-email[\s>]/m;
const BLOCK = /^ {0,3}<draft-email((?:\s+[a-z]+="[^"\n]*")*)\s*>[ \t]*\n([\s\S]*?)\n {0,3}<\/draft-email>[ \t]*(?:\n+|$)/;
// Still arriving: the opening line (maybe half-written), then whatever of the inside has come.
const OPEN_AT_END = /^ {0,3}<draft-email([^\n]*)(?:\n([\s\S]*))?$/;
const HEAD_DONE = /^((?:\s+[a-z]+="[^"\n]*")*)\s*>\s*$/;
const WHOLE_ATTRS = /^(?:\s+[a-z]+="[^"\n]*")*/;
const OPEN_VERSION = /<version(?:\s+label="([^"\n]*)")?\s*>[ \t]*\n?([\s\S]*)$/;
const VERSION = /<version(?:\s+label="([^"\n]*)")?\s*>[ \t]*\n?([\s\S]*?)<\/version>/g;
const ONE_ATTR = /([a-z]+)="([^"\n]*)"/g;

const unescape = (s: string) =>
  s.replace(/&quot;/g, '"').replace(/&#39;|&apos;/g, "'").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");
const one = (s: string | undefined) => unescape(s ?? "").replace(/\s+/g, " ").trim().slice(0, VALUE_MAX);
const escapeHtml = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

function attrsOf(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of text.matchAll(ONE_ATTR)) if (!(m[1] in out)) out[m[1]] = m[2];
  return out;
}

/** A body as kept: the model's indentation and the blank lines round it dropped, at most BODY_MAX. */
const bodyOf = (s: string) => s.replace(/^\s*\n/, "").replace(/\s+$/, "").slice(0, BODY_MAX);

/** The draft a tag's parts stand for. Versions: each `<version>`; none closed, the whole inside. */
export function parseDraft(attrs: string, inner: string, partial = false): DraftEmail {
  const a = attrsOf(attrs);
  const versions: DraftVersion[] = [];
  const label = (l: string | undefined) => one(l) || `Version ${String.fromCharCode(65 + versions.length)}`;
  let lastEnd = 0;
  for (const m of inner.matchAll(VERSION)) {
    versions.push({ label: label(m[1]), body: bodyOf(m[2]) });
    lastEnd = (m.index ?? 0) + m[0].length;
  }
  if (partial) {
    // A streaming reply: a half-written tag at the very end is not words yet, and the version still being written
    // (opened, not closed) shows as far as it has come.
    const rest = inner.slice(lastEnd).replace(/<\/?[a-z-]*(?:\s[^>\n]*)?$/, "");
    const open = OPEN_VERSION.exec(rest);
    if (open) versions.push({ label: label(open[1]), body: bodyOf(open[2]) });
    else if (versions.length === 0) versions.push({ label: "Draft", body: bodyOf(rest.replace(/<\/?version[^>]*>?/g, "")) });
  } else if (versions.length === 0) {
    const whole = inner.replace(/<\/?version[^>]*>?/g, "");
    versions.push({ label: "Draft", body: bodyOf(whole) });
  }
  const from = one(a.from);
  return { to: one(a.to), cc: one(a.cc), subject: one(a.subject), ...(from ? { from } : {}), versions: versions.slice(0, 4), ...(partial ? { partial: true } : {}) };
}

/** A draft still arriving at the end of `src` (from its opening tag), or null when `src` holds none. */
export function partialDraft(src: string): DraftEmail | null {
  const p = OPEN_AT_END.exec(src);
  if (!p) return null;
  const done = HEAD_DONE.exec(p[1]);
  // The opening line still being written: only the attributes already closed count, and nothing is inside yet.
  if (!done) return parseDraft(WHOLE_ATTRS.exec(p[1])?.[0] ?? "", "", true);
  return parseDraft(done[1], p[2] ?? "", true);
}

/** The draft's identity across redraws, a tab switch and a restart: its words as the model wrote them. */
export function draftKey(d: DraftEmail): string {
  const s = JSON.stringify([d.to, d.cc, d.subject, d.versions.map((v) => [v.label, v.body])]);
  let h = 5381;
  for (let i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) | 0;
  return `de-${(h >>> 0).toString(36)}`;
}

/** The mail as plain words (a surface without the card, Copy of the whole). */
export function draftPlain(d: DraftEmail, v = 0): string {
  const head = [d.to && `To: ${d.to}`, d.cc && `Cc: ${d.cc}`, `Subject: ${d.subject || "(no subject)"}`].filter(Boolean).join("\n");
  return `${head}\n\n${d.versions[v]?.body ?? ""}`;
}

export function draftHtml(d: DraftEmail): string {
  const data = encodeURIComponent(JSON.stringify(d));
  const plain = d.partial ? "Writing an email draft…" : draftPlain(d);
  return `<div class="${DRAFT_CLASS}" data-draft="${data}"${d.partial ? " data-draft-partial" : ""}><pre class="md-draft-plain"><code>${escapeHtml(plain)}</code></pre></div>\n`;
}

/** The draft a placeholder holds, read back and checked again from nothing (a reply can write the div itself). */
export function draftFromEl(el: Element): DraftEmail | null {
  try {
    const raw = JSON.parse(decodeURIComponent(el.getAttribute("data-draft") ?? "")) as Partial<DraftEmail>;
    const versions = Array.isArray(raw.versions)
      ? raw.versions.slice(0, 4).map((v, i) => ({ label: one(String(v?.label ?? "")) || `Version ${i + 1}`, body: String(v?.body ?? "").slice(0, BODY_MAX) }))
      : [];
    if (versions.length === 0) return null;
    const from = one(String(raw.from ?? ""));
    return { to: one(String(raw.to ?? "")), cc: one(String(raw.cc ?? "")), subject: one(String(raw.subject ?? "")), ...(from ? { from } : {}), versions, ...(raw.partial ? { partial: true } : {}) };
  } catch {
    return null;
  }
}

interface DraftToken extends Tokens.Generic {
  type: "draftEmail";
  raw: string;
  draft: DraftEmail;
}

export const draftEmailTag: MarkedExtension = {
  extensions: [
    {
      name: "draftEmail",
      level: "block",
      start(src: string): number | undefined {
        const i = src.search(START);
        return i < 0 ? undefined : i;
      },
      tokenizer(src: string): DraftToken | undefined {
        const m = BLOCK.exec(src);
        if (m) return { type: "draftEmail", raw: m[0], draft: parseDraft(m[1], m[2]) };
        // Still arriving: everything to the end is the draft being written (no later block can close it).
        if (src.includes("</draft-email>")) return undefined;
        const d = partialDraft(src);
        if (!d) return undefined;
        return { type: "draftEmail", raw: src, draft: d };
      },
      renderer(token: Tokens.Generic): string {
        return draftHtml((token as DraftToken).draft);
      },
    },
  ],
};
