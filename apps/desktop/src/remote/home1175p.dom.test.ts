// @vitest-environment happy-dom
/*
 * Item 1175 (phone half, agent H-P, 2026-12-05): every control on the phone's Home does what it says — a press opens,
 * folds, sends or calls back, and nothing throws — and the place he left (folds, the bell's drop, an open detail,
 * typed words) is there when he comes back. One fixture holds a row of every kind, so each handler is pressed once.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
// Reduced motion: the detail sheet's fly-out is 0 ms (happy-dom rejects a cancelled Web Animation on unmount).
vi.hoisted(() => {
  const real = globalThis.matchMedia?.bind(globalThis);
  globalThis.matchMedia = ((q: string) =>
    q.includes("prefers-reduced-motion")
      ? ({ matches: true, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} } as unknown as MediaQueryList)
      : real
        ? real(q)
        : ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} } as unknown as MediaQueryList)) as typeof matchMedia;
});
import HomeFirst from "./HomeFirst.svelte";
import { ApiError, type Client, type RemoteState } from "./client";

const NOW = Date.now();
const iso = (ago: number) => new Date(NOW - ago).toISOString();
/** A row of every kind Home draws. */
function fixture(over: Record<string, () => Promise<unknown>> = {}) {
  const calls: Record<string, unknown[][]> = {};
  const rec =
    (k: string, v: unknown) =>
    async (...a: unknown[]) => {
      (calls[k] ??= []).push(a);
      return typeof v === "function" ? (v as (...x: unknown[]) => unknown)(...a) : v;
    };
  const base: Record<string, (...a: unknown[]) => Promise<unknown>> = {
    homeToday: rec("homeToday", { points: 0.3, cap: 5, week: 41, five_hour: 12, stop: null }),
    homeFeed: rec("homeFeed", {
      rows: [
        { at: iso(5 * 60_000), kind: "done", label: "Build the dock", chat: "d1", project: "p", line: "Finished — **dock** built" },
        { at: iso(9 * 60_000), kind: "failed", label: "Lint pass", chat: "d2", project: "p", line: "Failed — clippy" },
      ],
      seen_at: null,
      as_of: NOW,
      home: { project: "home", chat: "h" },
    }),
    homeScan: rec("homeScan", { scan: { date: "2026-12-05", text: "## Mail\n- one\n## Calendar\n- two", ran_at: NOW - 3_600_000, today: true, skipped: null } }),
    pushFeed: rec("pushFeed", {
      rows: [
        { what: "approval", chat: "a1", label: "Deploy chat", project: "p", at: NOW - 60_000 },
        { what: "question", chat: "q1", label: "Lease chat", project: "p", at: NOW - 120_000 },
        { what: "stuck", chat: "s1", label: "Stuck chat", project: "p", at: NOW - 180_000 },
      ],
    }),
    jobs: rec("jobs", { jobs: [], now: "" }),
    homeHeld: rec("homeHeld", { blockers: [{ project: "ns", project_name: "Nightshift", id: "2480", item: "1175", question: "Pick a colour?" }] }),
    running: rec("running", { chats: [{ chat: "r1", title: "Long build", project: "q", since: NOW - 90_000, waiting: 0 }], contexts: { r1: 42_000 } }),
    homeRoutes: rec("homeRoutes", { cards: [], held: [], started: [] }),
    homeTasks: rec("homeTasks", { tasks: [] }),
    chats: rec("chats", []),
    send: rec("send", { status: "sent" }),
    approve: rec("approve", {}),
    cancel: rec("cancel", {}),
    homeSeen: rec("homeSeen", { seen_at: new Date(NOW).toISOString() }),
    homeStageFocus: rec("homeStageFocus", {}),
    ...over,
  };
  const client = new Proxy({ token: "t", base: "" } as unknown as Client, {
    get: (t, k: string) => (k in t ? (t as never)[k] : (base[k] ?? (async () => { throw new ApiError(404, "no route"); }))),
  });
  return { client, calls };
}
const remote = {
  project: "home",
  active_chat: "a1",
  busy: false,
  connected: true,
  engine: "claude-code",
  pending: [{ id: "req1", name: "Bash", input: { command: "fly deploy" }, chat: "a1" }],
  host: "mac",
} as unknown as RemoteState;
const recent = [
  { chat: { id: "c1", label: "Recent one", updated_at: iso(60_000) }, pid: "p", project: "Proj" },
  { chat: { id: "c2", label: "Recent two", updated_at: iso(120_000) }, pid: "p", project: "Proj" },
];

let root: ReturnType<typeof mount> | null = null;
const cb: Record<string, unknown[][]> = {};
const errors: unknown[] = [];
const onError = (e: ErrorEvent) => {
  errors.push(e.error ?? e.message);
  e.preventDefault();
};
const on = (k: string) => (...a: unknown[]) => void (cb[k] ??= []).push(a);
function open(client: Client, extra: Record<string, unknown> = {}, fresh = true) {
  for (const k of Object.keys(cb)) delete cb[k];
  errors.length = 0;
  if (fresh) localStorage.clear();
  window.addEventListener("error", onError);
  root = mount(HomeFirst, {
    target: document.body,
    props: {
      client,
      active: "mac" as never,
      macPaired: true,
      remote,
      openLabel: "Deploy chat",
      fil: true,
      resume: { chat: "back1", project: "p", label: "The chat I left" },
      recent,
      onopen: on("open"),
      onjobs: on("jobs"),
      ondrawer: on("drawer"),
      onnew: on("new"),
      onhold: on("hold"),
      onchats: on("chats"),
      onsettings: on("settings"),
      initials: "SS",
      ...extra,
    } as never,
  });
  flushSync();
}
function close() {
  window.removeEventListener("error", onError);
  if (root) unmount(root);
  root = null;
  document.body.innerHTML = "";
}
const settle = async (n = 10) => {
  for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
  flushSync();
};
async function press(el: Element | null | undefined, what = "the button") {
  expect(el, what).toBeTruthy();
  try {
    // A HapticTap is a <label role="button">: Enter is its press, the same `onpress` a tap runs.
    if ((el as HTMLElement).tagName === "LABEL") el!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    else (el as HTMLElement).click();
  } catch (e) {
    errors.push(e);
  }
  flushSync();
  await settle();
}
const q = (sel: string) => document.querySelector(sel);
const byText = (label: string, scope: ParentNode = document) =>
  [...scope.querySelectorAll('button, [role="button"]')].find((b) => (b.textContent ?? "").replace(/\s+/g, " ").trim() === label);
const need = (title: string) => [...document.querySelectorAll(".p2-need")].find((n) => n.textContent?.includes(title));
afterEach(() => {
  close();
  vi.unstubAllGlobals();
});

describe("1175p: every control on the phone's Home answers a press", () => {
  it("the top bar: drawer, Settings, bell opens and closes the drop, Back to the chat he left", async () => {
    const { client } = fixture();
    open(client);
    await settle();
    await press(q('[aria-label="Chats and projects"]'));
    expect(cb.drawer).toHaveLength(1);
    await press(q("[data-home-settings]"));
    expect(cb.settings).toHaveLength(1);
    await press(q("[data-home-handled]"));
    expect(q("[data-home-handled]")?.getAttribute("aria-expanded")).toBe("true");
    await press(q("[data-home-handled]"));
    expect(q("[data-home-handled]")?.getAttribute("aria-expanded")).toBe("false");
    await press(q(".h-resume"));
    expect(cb.open).toEqual([["back1", "p"]]);
    expect(errors).toEqual([]);
  });

  it("Needs you: Allow, Deny and Open on an approval; Send and Open on a question; Open to answer on the rest", async () => {
    const { client, calls } = fixture();
    open(client);
    await settle();
    expect(need("Deploy chat"), "the approval row").toBeTruthy();
    await press(byText("Deny", need("Deploy chat")));
    expect(calls.approve?.[0]?.[0]).toMatchObject({ id: "req1", decision: "deny" });
    await press(byText("Open", need("Deploy chat")));
    expect(cb.open).toContainEqual(["a1", "p"]);
    // The question's reply box: typed words are kept as the chat's draft, Send sends them and empties the box.
    const box = need("Lease chat")?.querySelector("textarea") as HTMLTextAreaElement;
    expect(box, "the reply box").toBeTruthy();
    box.value = "yes, go";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    await press(byText("Send", need("Lease chat")));
    expect(calls.send?.[0]?.slice(0, 2)).toEqual(["q1", "yes, go"]);
    expect((need("Lease chat")?.querySelector("textarea") as HTMLTextAreaElement | null)?.value ?? "").toBe("");
    await press(byText("Open", need("Lease chat")));
    expect(cb.open).toContainEqual(["q1", "p"]);
    await press(byText("Open to answer", need("Stuck chat")));
    expect(cb.open).toContainEqual(["s1", "p"]);
    expect(errors).toEqual([]);
  });

  it("a held blocker: the fold opens, Answer shows that it is reading, and a failed read can be tried again in one tap", async () => {
    let n = 0;
    let fail: (r: Response) => void = () => {};
    const fetchStub = vi.fn(async () => {
      n++;
      if (n === 1) return new Promise<Response>((r) => (fail = r));
      return new Response(JSON.stringify({ id: "2480", title: "Pick a colour", question: "Pick a colour?", status: "open", guess: "Teal", blocks: "the look", answer: "", body: "" }), { status: 200, headers: { "content-type": "application/json" } });
    });
    vi.stubGlobal("fetch", fetchStub);
    const { client } = fixture();
    open(client);
    await settle();
    const fold = q('[data-home-head="held"]');
    expect(fold, "the held line").toBeTruthy();
    const was = fold!.getAttribute("aria-expanded");
    await press(fold);
    expect(q('[data-home-head="held"]')?.getAttribute("aria-expanded")).not.toBe(was);
    if (q('[data-home-head="held"]')?.getAttribute("aria-expanded") !== "true") await press(q('[data-home-head="held"]'));
    const blk = () => [...document.querySelectorAll('[data-need="blocker"]')].at(-1)!;
    await press(byText("Answer", blk()));
    expect(fetchStub).toHaveBeenCalledTimes(1);
    // While it reads, the button says so, and a second tap does not start a second read.
    expect(byText("Reading…", blk()), "Reading…").toBeTruthy();
    await press(byText("Reading…", blk()));
    expect(fetchStub).toHaveBeenCalledTimes(1);
    fail(new Response("boom", { status: 500 }));
    await settle(20);
    // The read failed: the Answer button is back, and ONE tap reads again (it used to close a box that never opened).
    await press(byText("Answer", blk()));
    expect(fetchStub).toHaveBeenCalledTimes(2);
    // The second read came: the answer box opens under the row.
    expect(blk().textContent).toContain("Teal");
    expect(errors).toEqual([]);
  });

  it("Running and Done rows open their detail; the detail's buttons open, stop and go back", async () => {
    const { client, calls } = fixture();
    open(client);
    await settle();
    await press(q('[data-home-section="running"] .p2-r'));
    expect(q('[data-home-detail="run"]')).toBeTruthy();
    await press(byText("Stop"));
    expect(calls.cancel?.[0]).toEqual(["r1"]);
    expect(q("[data-home-detail]")).toBeNull();
    await press(q('[data-home-section="running"] .p2-r'));
    await press(byText("Open chat"));
    expect(cb.open).toContainEqual(["r1", "q"]);
    await press(q('[data-home-section="done"] .p2-r'));
    expect(q('[data-home-detail="done"]')).toBeTruthy();
    await press(q('[data-home-detail] [aria-label="Back"]'));
    expect(q("[data-home-detail]")).toBeNull();
    await press(q('[data-home-section="done"] .p2-r'));
    await press(byText("Open its chat"));
    expect(cb.open).toContainEqual(["d1", "p"]);
    await press(byText("See all"));
    expect(q("[data-home-handled]")?.getAttribute("aria-expanded")).toBe("true");
    expect(errors).toEqual([]);
  });

  it("a need's detail: Allow once, Deny, Open chat", async () => {
    const { client, calls } = fixture();
    open(client);
    await settle();
    await press(need("Deploy chat")?.querySelector(".nd-who"));
    expect(q('[data-home-detail="need"]')).toBeTruthy();
    await press(byText("Allow once"));
    await settle(30);
    expect(calls.approve?.[0]?.[0]).toMatchObject({ id: "req1", decision: "allow" });
    await press(need("Deploy chat")?.querySelector(".nd-who"));
    await press(byText("Open chat"));
    expect(cb.open).toContainEqual(["a1", "p"]);
    expect(errors).toEqual([]);
  });

  it("a job's detail answers the job (it has no chat, so the sheet used to hold nothing but Back)", async () => {
    const job = { id: "j1", title: "Inbox sweep", text: "", every_words: "every day at 8:00 AM", read_only: true, project: null, chat: null, paused: false, next_run: "", running: null, last: null, week: { points: 0, runs: 0 }, note: null, runs: 3, wanted: { at: iso(60_000), what: ["write files"] } };
    const { client, calls } = fixture({ jobs: async () => ({ jobs: [job], now: "" }), jobPatch: async (...a: unknown[]) => void (calls.jobPatch ??= []).push(a) });
    open(client);
    await settle();
    await press(need("Inbox sweep")?.querySelector(".nd-who"));
    const sheet = q('[data-home-detail="need"]');
    expect(sheet).toBeTruthy();
    await press(sheet!.querySelector('[data-act="job-keep-readonly"]'), "Keep read-only in the detail");
    expect(calls.jobPatch?.[0]?.[0]).toBe("j1");
    expect(q("[data-home-detail]")).toBeNull();
    expect(errors).toEqual([]);
  });

  it("Recent chats, All chats, the scan's fold and Open Home's chat, Jobs, Tell Home's Send", async () => {
    const { client, calls } = fixture();
    open(client);
    await settle();
    await press(q('[data-home-section="recent"] .p2-r'));
    expect(cb.open).toContainEqual(["c1", "p"]);
    await press(byText("All chats"));
    expect(cb.chats).toHaveLength(1);
    const scanHead = q('[data-home-head="scan"]');
    const before = scanHead?.getAttribute("aria-expanded");
    await press(scanHead);
    expect(q('[data-home-head="scan"]')?.getAttribute("aria-expanded")).not.toBe(before);
    if (q('[data-home-head="scan"]')?.getAttribute("aria-expanded") !== "true") await press(q('[data-home-head="scan"]'));
    await press(byText("Open Home's chat"));
    expect(cb.open).toContainEqual(["h", "home"]);
    await press(q("[data-home-jobs]"));
    expect(cb.jobs).toHaveLength(1);
    const tell = q("[data-home-tell]") as HTMLTextAreaElement;
    tell.value = "check CI";
    tell.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    await press(byText("Send", q('[data-home-section="tell"]')!));
    expect(calls.send?.at(-1)?.slice(0, 2)).toEqual(["h", "check CI"]);
    expect(errors).toEqual([]);
  });

  it("the tiles jump to their section — also from a task tab, where the sections are not drawn", async () => {
    const seen: string[] = [];
    const proto = (globalThis as unknown as { HTMLElement: typeof HTMLElement }).HTMLElement.prototype;
    const orig = proto.scrollIntoView;
    proto.scrollIntoView = function (this: HTMLElement) {
      seen.push(this.id);
    } as never;
    try {
      const { client } = fixture();
      open(client);
      await settle();
      await press(q(".p2-tile.k-need"));
      await press(q(".p2-tile.k-live"));
      await press(q(".p2-tile.k-done"));
      expect(seen).toEqual(["p2-needs", "p2-running", "p2-done"]);
      // The brief's tab in focus: Home's own sections give way to the brief.
      await press(q('[data-tab="brief"]'));
      expect(q("#p2-needs")).toBeNull();
      seen.length = 0;
      await press(q(".p2-tile.k-need"));
      await settle(20);
      expect(seen).toEqual(["p2-needs"]);
      expect(q('[data-tab="watch"]')?.getAttribute("aria-selected")).toBe("true");
    } finally {
      proto.scrollIntoView = orig;
      const w = q('[data-tab="watch"]') as HTMLElement | null;
      w?.click();
      flushSync();
    }
    expect(errors).toEqual([]);
  });
});

describe("1175p: the place he left is there when he comes back", () => {
  it("folds, the bell's drop and the open detail survive leaving Home and coming back", async () => {
    const { client } = fixture();
    open(client);
    await settle();
    const heldWas = q('[data-home-head="held"]')?.getAttribute("aria-expanded");
    await press(q('[data-home-head="held"]'));
    const heldNow = q('[data-home-head="held"]')?.getAttribute("aria-expanded");
    expect(heldNow).not.toBe(heldWas);
    const scanWas = q('[data-home-head="scan"]')?.getAttribute("aria-expanded");
    await press(q('[data-home-head="scan"]'));
    const scanNow = q('[data-home-head="scan"]')?.getAttribute("aria-expanded");
    expect(scanNow).not.toBe(scanWas);
    await press(q('[data-home-section="running"] .p2-r'));
    expect(q('[data-home-detail="run"]')).toBeTruthy();
    close();
    open(fixture().client, {}, false);
    await settle(20);
    expect(q('[data-home-head="held"]')?.getAttribute("aria-expanded")).toBe(heldNow);
    expect(q('[data-home-head="scan"]')?.getAttribute("aria-expanded")).toBe(scanNow);
    expect(q('[data-home-detail="run"]'), "the detail he had open").toBeTruthy();
    await press(q('[data-home-detail] [aria-label="Back"]'));
    await press(q("[data-home-handled]"));
    close();
    open(fixture().client, {}, false);
    await settle(20);
    expect(q("[data-home-handled]")?.getAttribute("aria-expanded"), "the bell's drop").toBe("true");
    expect(q("[data-home-detail]")).toBeNull();
    expect(errors).toEqual([]);
  });

  it("the stage's Follow switch answers a press and is kept", async () => {
    const { client } = fixture();
    open(client);
    await settle();
    const follow = () => q('[aria-label="Follow Home"]');
    const was = follow()?.getAttribute("aria-pressed");
    await press(follow(), "Follow");
    const now = follow()?.getAttribute("aria-pressed");
    expect(now).not.toBe(was);
    close();
    open(fixture().client, {}, false);
    await settle(20);
    expect(follow()?.getAttribute("aria-pressed")).toBe(now);
    await press(follow());
    expect(errors).toEqual([]);
  });

  it("half-typed words in a question's reply and in Tell Home survive leaving and coming back", async () => {
    const { client } = fixture();
    open(client);
    await settle();
    const box = need("Lease chat")?.querySelector("textarea") as HTMLTextAreaElement;
    box.value = "half a reply";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    const tell = q("[data-home-tell]") as HTMLTextAreaElement;
    tell.value = "half a tell";
    tell.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    close();
    open(fixture().client, {}, false);
    await settle(20);
    expect((need("Lease chat")?.querySelector("textarea") as HTMLTextAreaElement).value).toBe("half a reply");
    expect((q("[data-home-tell]") as HTMLTextAreaElement).value).toBe("half a tell");
  });

  it("1050 row 22 (phone half): Mark all seen in the bell's drop writes the seen mark on the host", async () => {
    const { client, calls } = fixture();
    open(client);
    await settle();
    await press(q("[data-home-handled]"));
    const all = byText("Mark all seen");
    expect(all, "Mark all seen").toBeTruthy();
    await press(all);
    expect(calls.homeSeen).toHaveLength(1);
    expect(errors).toEqual([]);
  });

  it("1050 row 9 (phone half): a failed scan and a quiet Home show as failed rows on the phone", async () => {
    const { client } = fixture({
      homeFeed: async () => ({
        rows: [
          { at: iso(60_000), kind: "job_failed", label: "Morning scan", chat: null, project: null, line: "the run ended with no reply" },
          { at: iso(120_000), kind: "quiet", label: "Home", chat: null, project: null, line: "Home has not written today's page" },
        ],
        seen_at: null,
        as_of: NOW,
        home: { project: "home", chat: "h" },
      }),
    });
    open(client);
    await settle();
    const done = q('[data-home-section="done"]');
    expect(done?.textContent).toContain("the run ended with no reply");
    expect(done?.querySelectorAll(".p2-nd.failed").length).toBe(2);
  });
});
