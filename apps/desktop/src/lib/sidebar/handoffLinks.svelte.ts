/**
 * Item 1051: the hand-off elbows drawn over one list of rows (a thread's rows, or the chats in no thread), and the
 * light on a parent while its child or its elbow is under the pointer.
 *
 * `use:handoffLinks={rows}` on the list: an SVG over the rows draws an elbow from each parent's name into its
 * child's, measured from the rows' own boxes (`data-row-id`, `.snippet`); a child whose parent is not in the list
 * gets a stub arrow whose hover names the parent. A hand-off that lands while the app runs pulses once along its
 * elbow and washes the new row (none under Reduce motion: the CSS drops the animation).
 *
 * The light (his words, blocker 2400: "maybe like a slight lighting ... gets slightly more if i put my cursor over
 * any part of like the elbow"): level 1 while the child row is hovered, level 2 while the elbow or stub is; the rows'
 * CSS brings it in after 0.5 s and eases it over 0.5 s.
 */
import { tip } from "../tip";
import { elbowPath, linkPlan, type LinkRow } from "./handoffLinks";
import type { SidebarRow } from "../forkTree";
import type { SessionMeta } from "../types";
import "./handoffLinks.css";

export const hoLit = $state<{ parent: string | null; level: number }>({ parent: null, level: 0 });

export function litParent(parent: string | null, level: number): void {
  hoLit.parent = parent;
  hoLit.level = parent ? level : 0;
}
export function unlit(level: number): void {
  if (hoLit.level === level) litParent(null, 0);
}

export interface HandoffRow extends LinkRow {
  /** The parent's name as its row shows it, or null when it is gone (deleted, trashed, another project). */
  parentName: string | null;
  /** The child's last use (ISO), for the pulse: only a hand-off this fresh pulses. */
  modified: string;
}

/** The rows of one list as the elbows read them: a top-level row continuing a chat (a hand-off) names its parent;
 *  the parent's name is as its own row shows it, or null when it is gone. */
export function linkRows(rows: readonly SidebarRow[], sessions: readonly SessionMeta[]): HandoffRow[] {
  return rows.map((r) => {
    const f = r.meta.forked_from;
    const parent = f && f.reason === "handoff" && r.depth === 0 ? f.session : null;
    const p = parent ? sessions.find((x) => x.id === parent) : undefined;
    const raw = p ? (p.title ?? p.first_user ?? "").replace(/\s+/g, " ").trim() || p.id.slice(0, 8) : null;
    return { id: r.meta.id, parent, parentName: raw && raw.length > 40 ? raw.slice(0, 39) + "…" : raw, modified: r.meta.modified };
  });
}

/** The chat a row continues, for the light on its parent while the row is hovered. */
export function handoffParent(s: Pick<SessionMeta, "forked_from">): string | null {
  return s.forked_from?.reason === "handoff" ? s.forked_from.session : null;
}

const NS = "http://www.w3.org/2000/svg";
const FRESH_MS = 90_000;
const PULSE_MS = 1600;
/** Every child already drawn once this run: a child seen for the first time after the first drawing pulses. */
const seen = new Set<string>();
let primed = false;

function within(el: HTMLElement, host: HTMLElement): { x: number; y: number } {
  let x = 0;
  let y = 0;
  for (let n: HTMLElement | null = el; n && n !== host; n = n.offsetParent as HTMLElement | null) {
    x += n.offsetLeft;
    y += n.offsetTop;
    if (n.offsetParent === null) break;
  }
  return { x, y };
}

function node<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>): SVGElementTagNameMap[K] {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  return el;
}

export function handoffLinks(host: HTMLElement, initial: HandoffRow[]) {
  let rows = initial;
  let drawn = "";
  let frame = 0;
  const tips: { destroy(): void }[] = [];
  const timers: number[] = [];
  const svg = node("svg", { class: "ho-links", "aria-hidden": "true" });
  host.classList.add("ho-host");
  host.appendChild(svg);

  function onOver(e: Event) {
    const g = (e.target as Element).closest?.("[data-ho-parent]");
    if (g) litParent(g.getAttribute("data-ho-parent"), 2);
  }
  function onOut(e: Event) {
    if ((e.target as Element).closest?.("[data-ho-parent]")) unlit(2);
  }
  svg.addEventListener("pointerover", onOver);
  svg.addEventListener("pointerout", onOut);

  function draw() {
    frame = 0;
    const plan = linkPlan(rows);
    const byId = new Map(rows.map((r) => [r.id, r]));
    const at = new Map<string, { x: number; y: number }>();
    for (const r of rows) {
      const el = host.querySelector<HTMLElement>(`[data-row-id="${CSS.escape(r.id)}"]`);
      const name = el?.querySelector<HTMLElement>(".snippet");
      if (!el || !name) continue;
      const box = within(el, host);
      const nm = within(name, host);
      at.set(r.id, { x: box.x, y: Math.round(nm.y + name.offsetHeight / 2) });
    }
    const key = JSON.stringify([plan, [...at], host.clientWidth]);
    host.classList.toggle("ho-has", plan.elbows.length + plan.stubs.length > 0);
    if (key === drawn) return;
    drawn = key;
    for (const t of tips.splice(0)) t.destroy();
    svg.replaceChildren();
    svg.setAttribute("width", String(host.clientWidth));
    svg.setAttribute("height", String(host.scrollHeight));
    const fresh: string[] = [];
    for (const el of host.querySelectorAll(".ho-origin")) el.classList.remove("ho-origin");
    for (const e of plan.elbows) host.querySelector(`[data-row-id="${CSS.escape(e.parent)}"]`)?.classList.add("ho-origin");
    for (const e of plan.elbows) {
      const c = at.get(e.child);
      const p = at.get(e.parent);
      if (!c || !p) continue;
      const x = c.x + (e.lane === 0 ? 10 : 5);
      const d = elbowPath(x, p.y, c.y, c.x + 14);
      const g = node("g", { class: "ho-elbow", "data-ho-parent": e.parent, "data-ho-child": e.child });
      g.append(
        node("path", { class: "ln", d }),
        node("path", { class: "pulse", d: `${d} L${c.x + 18},${c.y}`, pathLength: 100 }),
        node("path", { class: "hd", d: `M${c.x + 14},${c.y - 3.5} L${c.x + 19},${c.y} L${c.x + 14},${c.y + 3.5} Z` }),
        node("circle", { class: "org", cx: x, cy: p.y, r: 2.5 }),
      );
      const hit = node("path", { class: "hit", d });
      g.append(hit);
      svg.append(g);
      tips.push(tip(hit, `Continues ${byId.get(e.child)?.parentName ?? "a deleted chat"}\nIts row is where the line starts`));
      if (!seen.has(e.child)) {
        seen.add(e.child);
        const r = byId.get(e.child);
        if (primed && r && Date.now() - Date.parse(r.modified) < FRESH_MS) fresh.push(e.child);
      }
    }
    for (const id of plan.stubs) {
      const c = at.get(id);
      const r = byId.get(id);
      if (!c || !r) continue;
      seen.add(id);
      const x = c.x + 10;
      const d = `M${x},${c.y + 9} L${x},${c.y + 5} Q${x},${c.y} ${x + 5},${c.y} L${c.x + 14},${c.y}`;
      const g = node("g", { class: "ho-elbow ho-stub", "data-ho-parent": r.parent ?? "" });
      g.append(
        node("path", { class: "ln", d }),
        node("path", { class: "hd", d: `M${c.x + 14},${c.y - 3.5} L${c.x + 19},${c.y} L${c.x + 14},${c.y + 3.5} Z` }),
      );
      const hit = node("path", { class: "hit", d });
      g.append(hit);
      svg.append(g);
      tips.push(
        tip(hit, r.parentName ? `Continues ${r.parentName}\nIts row is elsewhere in the list` : "Continues a deleted chat"),
      );
    }
    if (rows.length > 0) primed = true;
    for (const id of fresh) {
      svg.querySelector(`[data-ho-child="${CSS.escape(id)}"]`)?.classList.add("fresh");
      const row = host.querySelector(`[data-row-id="${CSS.escape(id)}"]`);
      row?.classList.add("ho-fresh");
      timers.push(
        window.setTimeout(() => {
          svg.querySelector(`[data-ho-child="${CSS.escape(id)}"]`)?.classList.remove("fresh");
          row?.classList.remove("ho-fresh");
        }, PULSE_MS),
      );
    }
  }
  function schedule() {
    if (!frame) frame = requestAnimationFrame(draw);
  }
  const ro = new ResizeObserver(schedule);
  ro.observe(host);
  schedule();
  return {
    update(next: HandoffRow[]) {
      rows = next;
      schedule();
    },
    destroy() {
      if (frame) cancelAnimationFrame(frame);
      ro.disconnect();
      for (const t of tips) t.destroy();
      for (const t of timers) clearTimeout(t);
      svg.removeEventListener("pointerover", onOver);
      svg.removeEventListener("pointerout", onOut);
      svg.remove();
      host.classList.remove("ho-host", "ho-has");
      unlit(2);
    },
  };
}
