// Item 1086 harness — see notes1086.html. The real NotesPanel with a project (folders lectures/, files/, inbox/)
// and a knowledge vault; the caption lists each add control's label and tooltip as the page draws them.
import "../src/app.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import { mount, flushSync, tick } from "svelte";
import { app } from "../src/lib/state.svelte";
import { applyLayout, layout } from "../src/lib/layout.svelte";

const q = new URLSearchParams((window as unknown as { __h9q?: string }).__h9q ?? location.hash.slice(1));
const cap = document.getElementById("cap")!;
const say = (l: string) => (cap.textContent += (cap.textContent ? "\n" : "") + l);
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke: async () => null, transformCallback: () => 0 };
const note = (name: string) => ({ name, bytes: 1200, modified: "2026-11-30T20:00:00Z", summary: null });

async function main(): Promise<void> {
  if (q.get("classic") === "1") {
    layout.value = "classic";
    applyLayout("classic");
  }
  app.project = { id: "p1", name: "CS 161", root: "/tmp/cs161", notes_dir: "/tmp/cs161/.agents" } as unknown as typeof app.project;
  app.notes = [note("lectures/week-01.md"), note("lectures/week-02.md"), note("files/syllabus.pdf"), note("Inbox/idea.md"), note("plan.md")] as typeof app.notes;
  app.noteFolders = { project: ["lectures", "files", "Inbox"], knowledge: ["people"] };
  app.knowledge = { dir: "/tmp/kb", alias: "@kb", notes: 2, is_default: true } as unknown as typeof app.knowledge;
  app.vault = [note("people/ada.md"), note("decisions.md")] as typeof app.vault;
  const { default: NotesPanel } = await import("../src/lib/NotesPanel.svelte");
  mount(NotesPanel, { target: document.getElementById("notes")!, props: {} });
  flushSync();
  await tick();
  await wait(150);
  // Open the lectures folder so the row and its notes show.
  document.querySelector<HTMLElement>('[data-folder="project:lectures"] button.row')?.click();
  flushSync();
  await wait(100);
  if (q.get("menu") === "1") {
    document.querySelector<HTMLElement>(".head-row .plus")?.click();
    flushSync();
    await wait(200);
  }
  const ctl = [...document.querySelectorAll<HTMLElement>("#notes .head-row button:not(.head), #notes .dir-row button:not(.row)")];
  const rows = new Map<string, string[]>();
  for (const b of ctl) {
    const where = b.closest<HTMLElement>("[data-folder]")?.dataset.folder ?? (b.closest("section")?.querySelector(".title")?.textContent ?? "?");
    const list = rows.get(where) ?? [];
    list.push(b.getAttribute("aria-label") ?? b.textContent?.trim() ?? "?");
    rows.set(where, list);
  }
  for (const [k, v] of rows) say(`${k}: ${v.join(" | ")}`);
  const menu = document.querySelector(".add-menu");
  if (menu) say(`menu: ${[...menu.querySelectorAll("[role=menuitem]")].map((b) => b.textContent?.trim().replace(/\s+/g, " ")).join(" | ")}`);
  for (const g of document.querySelectorAll<HTMLElement>("#notes .adds")) {
    const r = g.getBoundingClientRect();
    say(`adds ${g.getAttribute("aria-label")}: right edge ${Math.round(r.right)}, ${g.children.length} buttons, tips: ${[...g.children].map((b) => (b as HTMLElement).getAttribute("aria-label")).join(" / ")}`);
  }
  const lect = document.querySelector<HTMLElement>('[data-folder="project:lectures"]');
  if (lect) {
    const bs = [...lect.querySelectorAll<HTMLElement>("button:not(.row)")].map((b) => b.getBoundingClientRect());
    say(`lectures row buttons: ${bs.map((r) => `${Math.round(r.width)}x${Math.round(r.height)}@${Math.round(r.left)}`).join(" ")}`);
  }
}
void main();
