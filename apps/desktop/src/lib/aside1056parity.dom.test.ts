// @vitest-environment happy-dom
/*
 * Item 1056 (his words: "for what possible fucking reason should it be that you are not able to schedule a message
 * in an aside … This is maybe the thirtieth fucking time"). Two guards:
 *
 * 1. MAIN_CONTROLS: the chat's composer controls, each found in the REAL Composer mounted as the chat's box AND as
 *    an aside's. A control missing from the aside's box fails here. WHEN YOU ADD A CONTROL TO THE CHAT'S COMPOSER,
 *    ADD ITS ROW HERE — an aside must draw it too (enabled, or disabled naming the blocker that asks him).
 * 2. ASIDE_HIDDEN's guard is asideHidden1056.test.ts.
 * 3. Item 1192 (his "what happened to making sure asides have the same functionality as main chats … for the trillionth
 *    time"): the TRANSCRIPT, mounted — the chat's (`Transcript` on `chatSource()`) and an aside's (`AsideTranscript`,
 *    tab and card frames) on the same exchange (his question with a picture and a file; a reply with a link, code,
 *    maths, a table). Every control drawn in the chat must be drawn in the aside, and each ASIDE_PROBES behaviour must
 *    act the same — or name an ASIDE_GAPS entry (ASIDE_CONTROL_GAPS) or his answered blocker (APPROVED_BY).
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
const { ASIDE_PENDING, ASIDE_GAPS, ASIDE_CONTROL_GAPS, ASIDE_CONTROL_SAME, APPROVED_BY, ASIDE_PROBES, controlSignatures } = await import("./asideControls");
const { attachmentBytes } = await import("./attachments.svelte");
const Composer = (await import("./Composer.svelte")).default;
const Transcript = (await import("./Transcript.svelte")).default;
const AsideTranscript = (await import("./AsideTranscript.svelte")).default;

/** The chat's composer controls: name → how to find it in a mounted box. */
const MAIN_CONTROLS: Record<string, (root: HTMLElement) => Element | null | undefined> = {
  send: (r) => r.querySelector("button.fil-send"),
  scheduleSend: (r) => r.querySelector(".sched-caret"),
  askAside: (r) => [...r.querySelectorAll("button")].find((b) => /Ask aside/.test(b.textContent ?? "")),
  council: (r) => r.querySelector('[aria-label="Council"]'),
  attach: (r) => r.querySelector('[aria-label="Attach files"]'),
};

// happy-dom rejects a cancelled animation's `finished` (the ⋯ menu's hudIn, cut short by unmount); nobody reads it.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const thread = { id: 31, uid: "uid-1056", quote: null, draft: false, anchor: null, turns: [] } as never;
let mounted: Record<string, unknown>[] = [];
async function box(props: Record<string, unknown>): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(Composer, { target: host, props: props as never }));
  flushSync();
  await tick();
  flushSync();
  return host;
}

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.activeSessionId = "chat-1056";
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

describe("1056: every main-chat composer control is in an aside's box", () => {
  for (const [name, find] of Object.entries(MAIN_CONTROLS)) {
    it(`${name}: in the chat's box and in the aside's`, async () => {
      const main = await box({});
      expect(find(main), `${name} missing from the chat's box (fix the finder)`).toBeTruthy();
      const side = await box({ aside: thread });
      expect(find(side), `${name} missing from the aside's box — asides mirror the chat`).toBeTruthy();
    });
  }

  // test-change: item 1056b (2026-12-01) — ~~a control drawn disabled in an aside names its blocker~~: blocker 2392's
  // default built Council (and Fork) in asides, so nothing is pending and the aside's Council opens the chat's popover.
  it("the aside's Council works: enabled, the chat's popover; nothing left pending", async () => {
    // The live thread (the store's proxy), as the card passes it: its chat is open, so its Send and Council ask.
    const side = await box({ aside: app.asides[0] });
    const council = side.querySelector<HTMLButtonElement>("[data-aside-council]")!;
    expect(council.disabled).toBe(false);
    expect(ASIDE_PENDING).toEqual({});
    council.click();
    flushSync();
    await tick();
    flushSync();
    expect(document.querySelector(".council-menu"), "the council popover opens from the aside's box").toBeTruthy();
    expect(side.querySelector("[data-aside-ask-aside]")).not.toBeNull();
  });
});

// Item 1055: a small aside folds its controls into a ⋯ menu — each MAIN_CONTROL must still be REACHABLE there (in
// the box, or in the ⋯ menu once opened), never removed. A control added to MAIN_CONTROLS is checked here too.
describe("1055: every main-chat control is reachable in a small aside's box", () => {
  for (const fitRows of [1, 0] as const) {
    for (const [name, find] of Object.entries(MAIN_CONTROLS)) {
      it(`${name}: reachable at fit ${fitRows}`, async () => {
        const side = await box({ aside: thread, fitRows });
        if (find(side)) return;
        const more = side.querySelector<HTMLButtonElement>("[data-aside-more]");
        expect(more, `${name} is not in the small box and there is no ⋯ menu`).toBeTruthy();
        more!.click();
        flushSync();
        await tick();
        flushSync();
        const menu = document.querySelector<HTMLElement>(".more-menu");
        expect(menu && find(menu), `${name} missing from the small aside's box and its ⋯ menu`).toBeTruthy();
      });
    }
  }
});

describe("1056: a scheduled message in an aside's box goes into that aside", () => {
  it("due with the aside idle in the open chat: asked in the aside; closed: waits, saying why", async () => {
    const { deliverAside, isAsideKey } = await import("./scheduleRuntime");
    const { asideDraftKey } = await import("./asides");
    const a = { id: 32, uid: "uid-1056b", quote: null, draft: false, anchor: null, turns: [] as { question: string }[] };
    const key = asideDraftKey(a);
    expect(isAsideKey(key)).toBe(true);
    expect(isAsideKey("chat-1056")).toBe(false);
    const entry = { key, text: "check the logs again", kind: "time", at: Date.now(), state: "waiting", attachments: [] } as never;
    app.asides = [];
    const closed = await deliverAside(entry);
    expect(closed.ok).toBe(false);
    app.asides = [a as never];
    const r = await deliverAside(entry);
    expect(r.ok).toBe(true);
    // The live aside (the store's proxy) has the new exchange with his words.
    expect(app.asides[0]!.turns.at(-1)?.question).toBe("check the logs again");
  });
});

const CHAT = "chat-1192";
const env = (globalThis as unknown as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};
const PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
const QUESTION = "what does this show?";
const ANSWER = [
  "It shows **one pixel** — see [the docs](https://example.com/docs) and $e^{i\\pi}+1=0$.",
  "",
  "```sh",
  "echo hello",
  "```",
  "",
  "| a | b |",
  "|---|---|",
  "| 1 | 2 |",
].join("\n");
const IMG = { media_type: "image/png", data: PNG };
const DOC = { media_type: "text/plain", name: "notes.txt", data: "aGVsbG8=" };

function chatEvents() {
  return [
    { event: "user_message", text: QUESTION, images: [IMG], documents: [DOC], at: 1 },
    {
      event: "assistant_message",
      blocks: [{ type: "text", text: ANSWER }],
      model: "claude-opus-5",
      usage: { input_tokens: 10, output_tokens: 3 },
      at: 2,
    },
    { event: "turn_end", at: 3 },
  ] as never[];
}
function asideOf() {
  return {
    id: 1192,
    uid: "uid-1192",
    quote: null,
    draft: false,
    anchor: null,
    turns: [
      {
        seq: 119_200,
        question: QUESTION,
        attachments: [
          { kind: "image", name: "image.png", ...IMG },
          { kind: "document", ...DOC },
        ],
        partial: ANSWER,
        answer: ANSWER,
        error: null,
        cancelled: false,
        cacheRead: 0,
        startedAt: 1,
        model: "claude-opus-5",
        // Item 1192b: a landed exchange keeps its tokens and when it landed (state/asides.svelte.ts t.usage / t.at).
        usage: { input_tokens: 10, output_tokens: 3 },
        at: "1970-01-01T00:00:00.002Z",
      },
    ],
  } as never;
}

let mounted1192: ReturnType<typeof mount>[] = [];
async function settle(): Promise<void> {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await tick();
  }
  flushSync();
}
// The chat drawn with no asides open: its AsideLayer would draw the aside's own card (an aside's controls) over it.
let parked: typeof app.asides = [];
async function drawChat(): Promise<HTMLElement> {
  parked = app.asides.length ? app.asides : parked;
  app.asides = [];
  const host = document.createElement("div");
  host.className = "host-chat";
  document.body.appendChild(host);
  mounted1192.push(mount(Transcript, { target: host, props: {} }));
  await settle();
  return host;
}
async function drawAside(frame: "full" | "compact"): Promise<HTMLElement> {
  const host = document.createElement("div");
  host.className = `host-aside-${frame}`;
  document.body.appendChild(host);
  if (!app.asides.length) app.asides = parked;
  const aside = app.asides[0]!;
  mounted1192.push(mount(AsideTranscript, { target: host, props: { aside, open: true, owner: CHAT, frame, scrollKey: `t-1192-${frame}` } }));
  await settle();
  return host;
}

describe("1192: the chat's transcript and an aside's, mounted on the same exchange", () => {
beforeEach(() => {
  localStorage.clear();
  document.body.innerHTML = "";
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = chatEvents();
  app.busy = false;
  app.toasts = [];
  app.asides = [asideOf()];
  app.tabs.floating = null;
});
afterEach(() => {
  for (const m of mounted1192) unmount(m);
  mounted1192 = [];
  app.asides = [];
  app.events = [];
  app.tabs.floating = null;
});

  for (const frame of ["full", "compact"] as const) {
    it(`frame ${frame}: no control drawn in the chat is missing from the aside`, async () => {
      const chat = controlSignatures(await drawChat());
      const asideSigs = controlSignatures(await drawAside(frame));
      const aside = new Set(asideSigs);
      if (env.DUMP_1192) console.log(JSON.stringify({ frame, chat, aside: asideSigs }));
      expect(chat.length, "the chat's drawing has controls (the mount worked)").toBeGreaterThan(3);
      const missing = [...new Set(chat)].filter((s) => !aside.has(s) && !aside.has(ASIDE_CONTROL_SAME[s] ?? "\u0000") && !((ASIDE_CONTROL_GAPS[s] ?? "") in ASIDE_GAPS) && !(s in APPROVED_BY));
      expect(missing, "drawn in the chat and not in the aside — give the aside the same control (asideControls.ts)").toEqual([]);
    }, 30_000); // The first mount of the whole transcript is slow on a loaded Mac.
  }

  for (const [name, probe] of Object.entries(ASIDE_PROBES)) {
    it(`probe: ${name}`, async () => {
      const chat = await probe(await drawChat(), { app, attachmentBytes });
      app.tabs.floating = null;
      document.body.innerHTML = "";
      const aside = await probe(await drawAside("full"), { app, attachmentBytes });
      expect(chat, `${name}: the chat's own result (the probe works)`).toBeTruthy();
      expect(aside, `${name}: the aside must do what the chat does`).toEqual(chat);
    }, 30_000); // The first mount of the whole transcript is slow on a loaded Mac.
  }
});

/*
 * Item 1192b: what the chat DRAWS beside its controls — each one set up the same way for both, then looked for in the
 * chat's drawing and the aside tab's. A gap closed here cannot drift back: the same component draws both.
 */
type Drawn = { setup: () => void | Promise<void>; find: string; card?: boolean };
const DRAWN: Record<string, Drawn> = {
  "the reply's footer: its tokens and when it landed": {
    setup: () => {},
    find: ".footer .meta.when",
    card: true,
  },
  "the keep-warm line under the latest message": {
    setup: async () => {
      const { keepWarm } = await import("./keepWarm.svelte");
      keepWarm.byChat[CHAT] = { chat: CHAT, mode: "off", warm_until_ms: Date.now() + 3_600_000 } as never;
    },
    find: ".keep-warm-notice",
    card: true,
  },
  "the checkpoint line on the exchange helpers fork from": {
    setup: () => {
      app.checkpoint = { index: 0, uuid: "u-1", set_by: "user", at_ms: 1 } as never;
      (app.asides[0] as unknown as { forkAt: number }).forkAt = 0;
    },
    find: ".checkpoint-mark",
    card: true,
  },
  "a subagent's rows under the call that spawned it (a landed answer)": {
    setup: () => {
      const SUB = "Look at the logs\n▸ Read {\"file_path\":\"/tmp/a.log\"}\n  ↳ 12 lines\nThe logs are clean.";
      app.events = [
        { event: "user_message", text: QUESTION, at: 1 },
        {
          event: "assistant_message",
          blocks: [
            { type: "tool_use", id: "toolu_1", name: "Agent", input: { description: "check logs", prompt: "Look at the logs" } },
            { type: "text", text: `<subagent parent="toolu_1">\n${SUB}\n</subagent>` },
            { type: "text", text: "Done." },
          ],
          model: "claude-opus-5",
          usage: { input_tokens: 10, output_tokens: 3 },
          at: 2,
        },
        { event: "tool_result", tool_use_id: "toolu_1", name: "Agent", content: "clean", at: 2 },
        { event: "turn_end", at: 3 },
      ] as never;
      const t = (app.asides[0] as unknown as { turns: Record<string, unknown>[] }).turns[0]!;
      t.segments = [
        {
          kind: "tool",
          call: {
            id: "toolu_1",
            name: "Agent",
            input: { description: "check logs", prompt: "Look at the logs" },
            result: { content: "clean", is_error: false },
            children: [
              { kind: "text", text: "Look at the logs" },
              { kind: "tool", call: { id: "toolu_2", name: "Read", input: { file_path: "/tmp/a.log" }, result: { content: "12 lines", is_error: false } } },
              { kind: "text", text: "The logs are clean." },
            ],
          },
        },
        { kind: "text", text: "Done." },
      ];
    },
    find: "details.sub",
    card: true,
  },
  "the 85% budget stop card (tab)": {
    setup: () => {
      app.busy = true;
      app.budgetSession = CHAT;
      app.turnBudget = { pending_since_ms: Date.now() } as never;
    },
    find: ".stop-card",
  },
};

describe("1192b: what the chat draws, an aside draws", () => {
  beforeEach(() => {
    localStorage.clear();
    document.body.innerHTML = "";
    app.activeSessionId = CHAT;
    app.connection = { engine: "claude-code" } as never;
    app.events = chatEvents();
    app.busy = false;
    app.toasts = [];
    app.asides = [asideOf()];
    app.tabs.floating = null;
    app.checkpoint = null;
    app.budgetSession = null;
    app.turnBudget = null;
  });
  afterEach(async () => {
    for (const m of mounted1192) unmount(m);
    mounted1192 = [];
    app.asides = [];
    app.events = [];
    app.busy = false;
    app.checkpoint = null;
    app.budgetSession = null;
    app.turnBudget = null;
    const { keepWarm } = await import("./keepWarm.svelte");
    for (const k of Object.keys(keepWarm.byChat)) delete keepWarm.byChat[k];
  });

  for (const [name, d] of Object.entries(DRAWN)) {
    for (const frame of d.card ? (["full", "compact"] as const) : (["full"] as const)) {
      it(`${name} — frame ${frame}`, async () => {
        await d.setup();
        const chat = await drawChat();
        expect(chat.querySelector(d.find), `${name}: drawn in the chat (the setup works)`).toBeTruthy();
        const side = await drawAside(frame);
        expect(side.querySelector(d.find), `${name}: drawn in the chat, missing from the aside`).toBeTruthy();
      }, 30_000);
    }
  }

  it("the reply's footer says the same tokens in both", async () => {
    const chat = (await drawChat()).querySelector(".footer .meta")?.textContent?.trim();
    const side = (await drawAside("full")).querySelector(".footer .meta")?.textContent?.trim();
    expect(chat).toMatch(/token/);
    expect(side).toBe(chat);
  }, 30_000);

  it("the model name under a live answer, as the chat's (the aside's pick while it runs)", async () => {
    const a = asideOf() as unknown as { turns: Record<string, unknown>[]; model: string };
    a.model = "claude-opus-5";
    a.turns.push({ seq: 119_201, question: "and now?", partial: "Working on it", segments: [{ kind: "text", text: "Working on it" }], answer: null, error: null, cancelled: false, cacheRead: 0, startedAt: 3, heardAt: 4 });
    app.asides = [a as never];
    const side = await drawAside("full");
    const heads = [...side.querySelectorAll(".assistant-turn, [data-nav-live]")].map((e) => e.textContent ?? "");
    expect(heads.at(-1), "the live answer's header names its model").toMatch(/opus-5|Opus 5/);
  }, 30_000);

  it("‹ n/N › on a question asked again in place: each version with its answer, kept across a relaunch (item 1192c)", async () => {
    const { keepAsideVersion } = await import("./state/asides.svelte");
    const { saveAsides, loadAsides } = await import("./asides");
    const a = app.asides[0] as unknown as { turns: Record<string, unknown>[] };
    const old = a.turns[0]!;
    // Ask again in place: the old exchange leaves (as rewindAside returns it), the new one lands at its place.
    const gone = a.turns.splice(0) as never[];
    a.turns.push({ ...old, seq: 119_299, question: "the same, again", partial: "A NEWER ANSWER", answer: "A NEWER ANSWER" });
    keepAsideVersion(app.asides[0]!, 0, gone);
    const side = await drawAside("full");
    const count = () => side.querySelector(".versions .ver-count")?.textContent;
    expect(count(), "the aside draws the chat's ‹ n/N ›").toBe("2/2");
    side.querySelector<HTMLButtonElement>('.versions [aria-label="Previous version"]')!.click();
    await settle();
    expect(count()).toBe("1/2");
    expect(side.textContent, "the earlier version's answer is shown").toContain("It shows one pixel");
    expect(side.textContent).not.toContain("A NEWER ANSWER");
    // Stored and read back: the versions survive a relaunch.
    const store = new Map<string, string>();
    saveAsides(new Map([[CHAT, app.asides]]), { setItem: (k, v) => void store.set(k, v) });
    const back = loadAsides({ getItem: (k) => store.get(k) ?? null }).get(CHAT)![0]!;
    expect(back.turns[0]!.versions?.n).toBe(1);
    expect(back.turns[0]!.versions?.tails[0]?.[0]?.answer).toBe("A NEWER ANSWER");
  }, 30_000);

  it("a ChatGPT chat's aside: the plan-limit line and the greyed Remove / Fork helpers, as the chat's (item 1192c)", async () => {
    const { setCodexLimit } = await import("./codexState.svelte");
    app.connection = { engine: "codex" } as never;
    setCodexLimit(CHAT, "ChatGPT plan limit reached");
    try {
      const chat = await drawChat();
      expect(chat.querySelector("[data-codex-limit]")?.textContent, "the chat draws its line (the setup works)").toContain("ChatGPT plan limit reached");
      for (const m of mounted1192) unmount(m);
      mounted1192 = [];
      document.body.innerHTML = "";
      const a = parked[0] as unknown as { turns: Record<string, unknown>[] };
      a.turns[a.turns.length - 1]!.planLimit = "ChatGPT plan limit reached";
      app.asides = parked;
      const side = await drawAside("full");
      expect(side.querySelector("[data-codex-limit]")?.textContent, "the aside draws the same line").toContain("ChatGPT plan limit reached");
      const rm = side.querySelector<HTMLButtonElement>("[data-aside-remove]");
      expect(rm?.disabled, "Remove one exchange greyed, as the chat's").toBe(true);
      expect(rm?.getAttribute("data-why")).toMatch(/cut from its end/);
      expect(side.querySelector('[data-off="fork"]'), "Fork helpers greyed with the reason, as the chat's").toBeTruthy();
    } finally {
      setCodexLimit(CHAT, null);
      app.connection = { engine: "claude-code" } as never;
    }
  }, 30_000);

  it("the chat's asides pill (☾ n) over an aside's tab, as over the chat", async () => {
    // The chat's own: its AsideLayer draws it while the chat has asides.
    const host = document.createElement("div");
    document.body.appendChild(host);
    mounted1192.push(mount(Transcript, { target: host, props: {} }));
    await settle();
    expect(host.ownerDocument.querySelector(".asides-pill"), "the chat draws its pill (the setup works)").toBeTruthy();
    for (const m of mounted1192) unmount(m);
    mounted1192 = [];
    document.body.innerHTML = "";
    await drawAside("full");
    expect(document.querySelector(".asides-pill"), "the aside's tab draws the chat's pill").toBeTruthy();
  }, 30_000);
});

// Item 1192c: what the chat's box draws above and under it, an aside's box draws too (the composerChips gap).
describe("1192c: the chat's box chips, in an aside's box", () => {
  it("the 'continued from the earlier chat' note: under the chat's box and under an aside's", async () => {
    const { handoff } = await import("./handoff.svelte");
    handoff.noStartPromptChat = "chat-1056";
    try {
      const said = (r: HTMLElement) => [...r.querySelectorAll(".hint")].some((h) => /continued from the earlier chat/.test(h.textContent ?? ""));
      expect(said(await box({})), "the chat's box says it (the setup works)").toBe(true);
      expect(said(await box({ aside: thread })), "the aside's box says it too").toBe(true);
    } finally {
      handoff.noStartPromptChat = null;
    }
  });

  it("the message's usage-cap chip: in the chat's box, and read-only in an aside's (blocker 2501)", async () => {
    app.busy = true;
    app.budgetSession = "chat-1056";
    app.turnBudget = { cap: { percent: 60, mode: "finish_within", source: "model" }, latest_pct: 40, start_pct: 30 } as never;
    try {
      const main = (await box({})).querySelector<HTMLButtonElement>(".cap-chip");
      expect(main, "the chat's box draws the cap chip (the setup works)").toBeTruthy();
      const side = (await box({ aside: thread })).querySelector<HTMLButtonElement>(".cap-chip");
      expect(side, "the aside's box draws the chat's cap chip").toBeTruthy();
      expect(side!.textContent).toBe(main!.textContent);
      expect(side!.hasAttribute("data-readonly")).toBe(true);
      side!.click();
      flushSync();
      await tick();
      expect(side!.parentElement!.querySelector(".cap-pop"), "read-only: no popover in the aside").toBeNull();
    } finally {
      app.busy = false;
      app.budgetSession = null;
      app.turnBudget = null;
    }
  });

  it("prewarm: a draft in the chat's box starts the chat's next process; one in an aside's, the aside's", async () => {
    const { prewarmer, asidePrewarmer } = await import("./prewarm");
    const chatPoke = vi.spyOn(prewarmer, "poke").mockImplementation(() => {});
    const asidePoke = vi.spyOn(asidePrewarmer, "poke").mockImplementation(() => {});
    const type = async (r: HTMLElement) => {
      const ta = r.querySelector("textarea")!;
      ta.value = "a draft";
      ta.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
      await tick();
      flushSync();
    };
    try {
      await type(await box({}));
      expect(chatPoke, "the chat's box warms (the setup works)").toHaveBeenCalled();
      await type(await box({ aside: thread }));
      expect(asidePoke, "the aside's box warms the aside's process").toHaveBeenCalled();
    } finally {
      chatPoke.mockRestore();
      asidePoke.mockRestore();
    }
  });
});
