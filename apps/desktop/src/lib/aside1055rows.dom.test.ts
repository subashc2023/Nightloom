// @vitest-environment happy-dom
/*
 * Item 1055 (his words: "when it's this small … all those options as drop down menu … at most, it should be one line
 * being taken up by all those things at the bottom … You can also remove the text saying like answers from this
 * chat's context"). The REAL Composer as an aside's box at each fit (2 full, 1 one row, 0 no row): how many rows it
 * draws, that Send ▾ / Stop stay out of the menu, that every main-chat control is still reachable (in the row or in
 * the ⋯ menu), and that the explainer lines are gone.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { drafts } = await import("./drafts.svelte");
const Composer = (await import("./Composer.svelte")).default;

/** The same finders as aside1056parity's MAIN_CONTROLS, over the whole document (the ⋯ menu is portalled). */
const MAIN_CONTROLS: Record<string, (root: ParentNode) => Element | null | undefined> = {
  send: (r) => r.querySelector("button.fil-send"),
  scheduleSend: (r) => r.querySelector(".sched-caret"),
  askAside: (r) => [...r.querySelectorAll("button")].find((b) => /Ask aside/.test(b.textContent ?? "")),
  council: (r) => r.querySelector('[aria-label="Council"]'),
  attach: (r) => r.querySelector('[aria-label="Attach files"]'),
};
/** The rest of a full aside box: the pickers, the toggles, the format chip. */
const MORE: Record<string, (root: ParentNode) => Element | null | undefined> = {
  model: (r) => r.querySelector(".pick-btn[aria-haspopup='menu']"),
  // Item 1135: "math" stands where "thinking" stood.
  mathToggle: (r) => [...r.querySelectorAll("button.bottom-toggle")].find((b) => /math/.test(b.textContent ?? "")),
  toolsToggle: (r) => [...r.querySelectorAll("button.bottom-toggle")].find((b) => /tools/.test(b.textContent ?? "")),
  format: (r) => [...r.querySelectorAll("button.bottom-toggle")].find((b) => /format/.test(b.textContent ?? "")),
};

// happy-dom rejects a cancelled animation's `finished` (the ⋯ menu's hudIn, cut short by unmount); nobody reads it.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const thread = { id: 41, uid: "uid-1055", quote: null, draft: false, anchor: null, turns: [] } as never;
let mounted: Record<string, unknown>[] = [];
async function box(fitRows: 0 | 1 | 2): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(Composer, { target: host, props: { aside: thread, fitRows } as never }));
  flushSync();
  await tick();
  flushSync();
  return host;
}
async function openMore(host: HTMLElement): Promise<Element> {
  const btn = host.querySelector<HTMLButtonElement>("[data-aside-more]");
  expect(btn, "the ⋯ button").toBeTruthy();
  btn!.click();
  flushSync();
  await tick();
  flushSync();
  const menu = document.querySelector(".more-menu");
  expect(menu, "the ⋯ menu opens").toBeTruthy();
  return menu!;
}
/** The control rows the box draws under its text: the toolbar row (when not laid in the box's line) and chip rows. */
function rowsOf(host: HTMLElement): number {
  const c = host.querySelector<HTMLElement>(".composer")!;
  // test-change: item 1069 — ~~`fit-0`~~ `fit-inline`: at fit 1 too the toolbar sits in the box's own line.
  const toolbar = c.classList.contains("fit-inline") ? 0 : c.querySelectorAll(".card > .row").length;
  return toolbar + c.querySelectorAll(":scope > .bottom-row").length;
}

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.activeSessionId = "chat-1055";
  app.connection = { engine: "claude-code" } as never;
  app.events = [
    { event: "user_message", text: "hi", at: "2026-11-30T23:00:00Z" },
    { event: "assistant_message", blocks: [{ type: "text", text: "hello" }], at: "2026-11-30T23:00:05Z" },
  ] as never;
  app.asides = [thread];
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.connection = null;
  app.asides = [];
});

describe("1055: an aside's control rows by its size", () => {
  it("large (fit 2): the full box — the toolbar and the chip row, every control in place, no ⋯", async () => {
    const host = await box(2);
    expect(rowsOf(host)).toBe(2);
    expect(host.querySelector("[data-aside-more]")).toBeNull();
    for (const [name, find] of Object.entries({ ...MAIN_CONTROLS, ...MORE })) expect(find(host), name).toBeTruthy();
  });

  // test-change: item 1069 — ~~"one row — ⋯ and Send ▾ only"~~: ⋯ and Send ▾ sit in the box's line as at fit 0 (so a
  // resize between the two never moves them); the one row is the transcript switches, which leave the ⋯ menu.
  it("medium (fit 1): ⋯ and Send ▾ in the box's line, one strip of switches; the rest in the ⋯ menu", async () => {
    const host = await box(1);
    expect(rowsOf(host)).toBe(1);
    expect(host.querySelector(".composer")!.classList.contains("fit-inline")).toBe(true);
    const row = host.querySelector(".card > .row")!;
    expect(row.querySelector("button.fil-send")).toBeTruthy();
    expect(row.querySelector(".sched-caret")).toBeTruthy();
    expect(row.querySelector("[data-aside-more]")).toBeTruthy();
    expect(MAIN_CONTROLS.attach!(row)).toBeFalsy();
    expect(MORE.model!(row)).toBeFalsy();
    const strip = host.querySelector(".composer > .bottom-row.aside-strip")!;
    expect(strip, "the one strip").toBeTruthy();
    for (const name of ["mathToggle", "toolsToggle", "format"]) expect(MORE[name]!(strip), `${name} in the strip`).toBeTruthy();
    const menu = await openMore(host);
    for (const name of ["askAside", "council", "attach"]) expect(MAIN_CONTROLS[name]!(menu), `${name} in the ⋯ menu`).toBeTruthy();
    expect(MORE.model!(menu), "model in the ⋯ menu").toBeTruthy();
    expect(menu.querySelector(".more-show"), "the switches are not drawn twice").toBeNull();
  });

  it("small (fit 0): no row — ⋯ and Send ▾ sit in the box's line; every control still reachable", async () => {
    const host = await box(0);
    expect(rowsOf(host)).toBe(0);
    expect(host.querySelector(".composer")!.getAttribute("data-aside-fit")).toBe("0");
    expect(host.querySelector("button.fil-send")).toBeTruthy();
    const menu = await openMore(host);
    for (const [name, find] of Object.entries(MAIN_CONTROLS)) expect(find(menu) ?? find(host), `${name} reachable`).toBeTruthy();
    for (const [name, find] of Object.entries(MORE)) expect(find(menu), `${name} in the ⋯ menu`).toBeTruthy();
  });

  it("the explainer lines are gone at every size", async () => {
    for (const fit of [2, 1, 0] as const) {
      const host = await box(fit);
      const words = host.textContent ?? "";
      expect(words).not.toMatch(/Answers from this chat's context/);
      expect(words).not.toMatch(/holds the next message/);
    }
  });

  it("the chat's own box is never folded, whatever it is given", async () => {
    const host = document.createElement("div");
    document.body.append(host);
    mounted.push(mount(Composer, { target: host, props: { fitRows: 0 } as never }));
    flushSync();
    await tick();
    expect(host.querySelector("[data-aside-more]")).toBeNull();
    expect(host.querySelector(".composer")!.classList.contains("fit-0")).toBe(false);
  });
});
