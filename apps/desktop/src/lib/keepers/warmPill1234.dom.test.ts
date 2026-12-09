// @vitest-environment happy-dom
/*
 * Item 1234 (his pick, blocker 2603: "the one where it's like above the terminal"): "N warm" in the sidebar's
 * foot, hidden at 0, opening the real KeepersList as a menu. The real WarmPill on a stubbed backend: hidden at 0;
 * the count follows the list; Extend and Stop in the menu go to the backend's own commands; a chat in another
 * project reads its real title (the backend's list now sends it), and a click on it opens the chat there.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";
import type { KeptStatus } from "../keepWarm";

const H = 3_600_000;
const backend: Record<string, KeptStatus> = {};
const calls: string[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: { chat?: string; hours?: number; id?: string } = {}) => {
    calls.push(cmd + (args.chat ? `(${args.chat}${args.hours ? "," + args.hours : ""})` : args.id ? `(${args.id})` : ""));
    if (cmd === "keep_warm_list") return Object.values(backend);
    if (cmd === "keep_warm_hold" && args.chat) {
      const s = backend[args.chat];
      const { title: _t, project: _p, project_name: _n, found: _f, ...st } = s;
      return { ...st, hold_hours: args.hours, cap_ms: (args.hours as number) * H };
    }
    if (cmd === "keep_warm_stop_until_next") return true;
    if (cmd === "keep_warm_sleep") {
      const stopped = Object.values(backend)
        .filter((s) => s.warm_until_ms != null && s.why !== "stopped")
        .map((s) => ({ chat: s.chat, title: s.title ?? "a chat" }));
      for (const c of stopped) backend[c.chat] = { ...backend[c.chat], scheduled: false, why: "stopped", warm_until_ms: null, next_ping_ms: null };
      return { stopped, away: stopped.length ? ["lab4"] : null, away_note: null, by: "app" };
    }
    if (cmd === "keep_warm_wake") return (args as unknown as { chats: string[] }).chats;
    if (cmd === "chat_home") throw new Error("the list carries the title now");
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("../asides.svelte");
const { app } = await import("../state.svelte");
const { toastHistory } = await import("../state/toasts.svelte");
const { keepWarm } = await import("../keepWarm.svelte");
const { keeperName, sleptWords } = await import("../keepWarm");
const { sleepAll } = await import("../keepWarm.svelte");
const WarmPill = (await import("./WarmPill.svelte")).default;
const sidebar = (await import("../Sidebar.svelte?raw")).default;
const list = (await import("../KeepersList.svelte?raw")).default;
const store = (await import("../keepWarm.svelte?raw")).default;

const now = Date.now();
function st(chat: string, o: Partial<KeptStatus> = {}): KeptStatus {
  return {
    chat,
    mode: "on",
    chosen: true,
    scheduled: true,
    warm_until_ms: now + 3 * H,
    touched_ms: now - 5 * 60_000,
    next_ping_ms: now + 50 * 60_000,
    why: null,
    spent: { pings: 0, cache_read: 0, cache_write: 0, output: 0, cost_usd: 0 },
    policy: { every_ms: 55 * 60_000, cap_ms: 6 * H, min_context: 50000 },
    hold_hours: null,
    sleep_cut: false,
    sleep: null,
    found: true,
    title: null,
    project: "p1",
    project_name: "UCI coursework",
    ...o,
  };
}

// happy-dom rejects a cancelled animation's `finished` (the menu's hudIn, cut short by a close); nobody reads it.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

let mounted: Record<string, unknown>[] = [];
async function settle(): Promise<void> {
  for (let i = 0; i < 8; i++) {
    flushSync();
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
}
async function mountPill(): Promise<void> {
  mounted.push(mount(WarmPill, { target: document.body }));
  await settle();
}
// A closed menu is gone, or leaving (its outro runs, inert, no Svelte-owned clicks).
const menuOpen = () => document.querySelector(".warm-pop:not([inert])") !== null;
const pill = () => document.querySelector<HTMLButtonElement>(".warm-pill");
const button = (text: string) => [...document.querySelectorAll<HTMLButtonElement>(".warm-pop button")].find((b) => b.textContent?.trim() === text);

beforeEach(() => {
  document.body.innerHTML = "";
  for (const k of Object.keys(backend)) delete backend[k];
  calls.length = 0;
  keepWarm.byChat = {};
  keepWarm.homes = {};
  app.sessions = [];
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
});

describe("the warm read-out above Terminal (item 1234, option A)", () => {
  it("is mounted in the sidebar's foot, above Terminal, with no placement switch left", () => {
    const foot = sidebar.slice(sidebar.indexOf('<div class="side-foot">'));
    expect(foot.indexOf("<WarmPill />")).toBeGreaterThan(-1);
    expect(foot.indexOf("<WarmPill />")).toBeLessThan(foot.indexOf("<TerminalButton"));
    expect(sidebar).not.toContain("keepersPlace");
    expect(sidebar).not.toContain("WarmNow");
  });

  it("is hidden while no chat is kept warm (a cold or stopped one does not count)", async () => {
    backend.cold = st("cold", { warm_until_ms: now - 1 });
    backend.stopped = st("stopped", { scheduled: false, why: "stopped", warm_until_ms: null, next_ping_ms: null });
    await mountPill();
    expect(calls).toContain("keep_warm_list");
    expect(pill()).toBeNull();
  });

  it("counts the chats the list keeps warm, and follows it", async () => {
    backend.a = st("a");
    backend.b = st("b", { warm_until_ms: now + 1 * H });
    await mountPill();
    expect(pill()?.querySelector(".jr-n")?.textContent).toBe("2");
    expect(pill()?.textContent).toContain("caches kept warm");
    // A third starts keeping (its `keep-warm` event): 3; two stop: 1; the last goes cold: hidden.
    keepWarm.byChat.c = st("c");
    await settle();
    expect(pill()?.querySelector(".jr-n")?.textContent).toBe("3");
    keepWarm.byChat.a = { ...keepWarm.byChat.a, scheduled: false, why: "stopped", warm_until_ms: null };
    keepWarm.byChat.b = { ...keepWarm.byChat.b, scheduled: false, why: "stopped", warm_until_ms: null };
    await settle();
    expect(pill()?.querySelector(".jr-n")?.textContent).toBe("1");
    keepWarm.byChat.c = { ...keepWarm.byChat.c, warm_until_ms: now - 1 };
    await settle();
    expect(pill()).toBeNull();
  });

  it("opens the real list as a menu; Esc closes it", async () => {
    backend.a = st("a", { title: "ICS-51 lab 4" });
    await mountPill();
    pill()!.click();
    await settle();
    expect(menuOpen()).toBe(true);
    expect(document.querySelector(".warm-pop .keepers")).not.toBeNull();
    expect(document.querySelector(".warm-pop .hud-head")?.textContent).toBe("Chats kept warm now");
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await settle();
    expect(menuOpen()).toBe(false);
  });

  it("Extend and Stop in the menu call the backend's own commands", async () => {
    backend.lab4 = st("lab4", { title: "ICS-51 lab 4" });
    backend.lps = st("lps", { title: "Midterm prep for LPS 31", warm_until_ms: now + 5 * H });
    await mountPill();
    pill()!.click();
    await settle();
    const extend = [...document.querySelectorAll<HTMLButtonElement>(".warm-pop li")][0].querySelector<HTMLButtonElement>(".ns-btn:not(.danger)")!;
    expect(extend.textContent?.trim()).toBe("Extend to 12 h");
    extend.click();
    await settle();
    expect(calls).toContain("keep_warm_hold(lab4,12)");
    expect(keepWarm.byChat.lab4.hold_hours).toBe(12);
    const stop = [...document.querySelectorAll<HTMLButtonElement>(".warm-pop li")]
      .find((li) => li.textContent?.includes("Midterm prep"))!
      .querySelector<HTMLButtonElement>(".ns-btn.danger")!;
    stop.click();
    await settle();
    expect(calls).toContain("keep_warm_stop_until_next(lps)");
    expect(pill()?.querySelector(".jr-n")?.textContent).toBe("1");
    expect(button("Stop")).toBeDefined();
  });

  it("a chat in another project reads its real title, never 'a chat in <project>'", async () => {
    app.sessions = [{ id: "lab4", title: "ICS-51 lab 4" } as never];
    backend.lab4 = st("lab4", { title: "ICS-51 lab 4" });
    backend.poc7 = st("poc7", { title: "Nightloom PoC 7", project: "nl", project_name: "Nightloom", hold_hours: 12, cap_ms: 12 * H });
    await mountPill();
    pill()!.click();
    await settle();
    const names = [...document.querySelectorAll(".warm-pop .name")].map((e) => e.textContent?.trim());
    expect(names).toEqual(["ICS-51 lab 4", "Nightloom PoC 7"]);
    expect(document.querySelector(".warm-pop")?.textContent).not.toContain("a chat in");
    expect(calls.some((c) => c.startsWith("chat_home"))).toBe(false);
    expect(keepWarm.homes.poc7).toEqual({ title: "Nightloom PoC 7", project: "nl", project_name: "Nightloom", found: true });
    // The `keep-warm` events carry no title: the status stays clean, the name stays.
    expect("title" in keepWarm.byChat.poc7).toBe(false);
  });

  it("names: the open project's live title, then the backend's, then the project, then 'a chat'", () => {
    expect(keeperName("Renamed just now", { title: "Old name", found: true })).toBe("Renamed just now");
    expect(keeperName(null, { title: "Nightloom PoC 7", project_name: "Nightloom", found: true })).toBe("Nightloom PoC 7");
    expect(keeperName(null, { title: null, project_name: "Nightloom", found: true })).toBe("a chat in Nightloom");
    expect(keeperName(null, { found: false })).toBe("a chat");
    expect(keeperName(null, undefined)).toBe("a chat");
  });

  it("a click on a row's name closes the menu and opens the chat in its own project; Settings' list keeps plain names", async () => {
    backend.poc7 = st("poc7", { title: "Nightloom PoC 7", project: "nl", project_name: "Nightloom" });
    await mountPill();
    pill()!.click();
    await settle();
    const name = document.querySelector<HTMLButtonElement>(".warm-pop button.name")!;
    expect(name.textContent?.trim()).toBe("Nightloom PoC 7");
    name.click();
    await settle();
    expect(menuOpen()).toBe(false);
    // `useProject("nl")` is the project switch's own path (its first call opens the project).
    expect(calls).toContain("open_project(nl)");
    const open = store.slice(store.indexOf("export async function openKeeper"));
    expect(open.slice(0, open.indexOf("\n}"))).toMatch(/useProject\(home\.project \?\? null\)[\s\S]*await openSession\(chat\)/);
    expect(list).toContain("{#if opens}");
    expect(list).toContain('<span class="name">');
  });

  it("Sleep (item 1240) in the menu stops every keeper through the backend's one command, with an Undo toast", async () => {
    backend.lab4 = st("lab4", { title: "ICS-51 lab 4" });
    backend.lps = st("lps", { title: "Midterm prep for LPS 31" });
    await mountPill();
    pill()!.click();
    await settle();
    const sleep = document.querySelector<HTMLButtonElement>(".warm-pop .sleep")!;
    expect(sleep.textContent?.trim()).toBe("☾ Sleep");
    sleep.click();
    await settle();
    expect(calls).toContain("keep_warm_sleep");
    expect(calls.some((c) => c.startsWith("keep_warm_stop_until_next"))).toBe(false);
    // The backend's keep-warm events would mark them stopped; the stub's list does on the next read.
    const { loadAllKeepWarm } = await import("../keepWarm.svelte");
    await loadAllKeepWarm();
    await settle();
    expect(pill()).toBeNull();
    expect(menuOpen()).toBe(false);
    const t = app.toasts.at(-1) as { text: string; action?: { label: string; run: () => void } };
    expect(t.text).toBe("Sleep: stopped keeping 2 chats warm until each one's next message. The away server drops its 1 chat too.");
    expect(t.action?.label).toBe("Undo");
    t.action!.run();
    await settle();
    expect(calls).toContain("keep_warm_wake");
    expect(toastHistory[0].text).toBe("Kept warm again: 2 chats.");
  });

  it("Sleep with nothing warm is a no-op with a short line; Settings' list has Stop all", async () => {
    await sleepAll();
    expect(app.toasts.at(-1)?.text).toBe("Nothing is being kept warm — nothing to stop.");
    expect((app.toasts.at(-1) as { action?: unknown }).action).toBeUndefined();
    expect(sleptWords(1, null, null)).toBe("Sleep: stopped keeping 1 chat warm until its next message.");
    expect(list).toContain("{#if !opens}");
    expect(list).toContain(">Stop all</button>");
  });
});
