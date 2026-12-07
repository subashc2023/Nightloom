// @vitest-environment happy-dom
/*
 * Item 1210 (his words: "i send an aside w a talbe in it and as usual the fuckign thing doesn't work in asides as it
 * does in regular chats"): his SENT message — a table, a quote, a code block, maths — is drawn the same way in the
 * chat's transcript and in an aside's (tab and card), by the one renderer (`UserBubble` → `UserWords`). The guard
 * fails if an aside's question goes back to plain text, or if the table is drawn as raw pipes anywhere.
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
const Transcript = (await import("./Transcript.svelte")).default;
const AsideTranscript = (await import("./AsideTranscript.svelte")).default;
const { splitTables } = await import("./userTables");

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1210";
const SENT = [
  "Here are my grades so far:",
  "| Name | Status | Due |",
  "|---|---|---|",
  "| Lab3 | Submitted | Dec 07 |",
  "| Homework 7 | 10.0 / 10.0 | Nov 24 |",
  "",
  "> a passage I quoted with **bold** in it",
  "what about this?",
  "",
  "```py",
  "print('hi')",
  "```",
  "and $x^2$ too",
].join("\n");

function chatEvents() {
  return [
    { event: "user_message", text: SENT, at: 1 },
    { event: "assistant_message", blocks: [{ type: "text", text: "ok" }], model: "claude-opus-5", at: 2 },
    { event: "turn_end", at: 3 },
  ] as never[];
}
function asideOf() {
  return {
    id: 1210,
    uid: "uid-1210",
    quote: null,
    draft: false,
    anchor: null,
    turns: [
      {
        seq: 121_000,
        question: SENT,
        attachments: [],
        partial: "ok",
        answer: "ok",
        error: null,
        cancelled: false,
        cacheRead: 0,
        startedAt: 1,
        model: "claude-opus-5",
        usage: { input_tokens: 1, output_tokens: 1 },
        at: "1970-01-01T00:00:00.002Z",
      },
    ],
  } as never;
}

let mounted: ReturnType<typeof mount>[] = [];
async function settle(): Promise<void> {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await tick();
  }
  flushSync();
}
async function drawChat(): Promise<HTMLElement> {
  const keep = app.asides;
  app.asides = [];
  const host = document.createElement("div");
  document.body.appendChild(host);
  mounted.push(mount(Transcript, { target: host, props: {} }));
  await settle();
  app.asides = keep;
  return host;
}
async function drawAside(frame: "full" | "compact"): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const aside = app.asides[0]!;
  mounted.push(mount(AsideTranscript, { target: host, props: { aside, open: true, owner: CHAT, frame, scrollKey: `t-1210-${frame}` } }));
  await settle();
  return host;
}

/** The structure of his sent bubble: each block's kind, in order, and the table's cells. */
function shape(root: HTMLElement): { blocks: string[]; cells: string } {
  const text = root.querySelector(".user-bubble .user-text");
  expect(text, "his sent bubble is drawn").toBeTruthy();
  const blocks: string[] = [];
  for (const el of text!.querySelectorAll("[data-user-table], blockquote.user-quote, .user-code, .user-math")) {
    blocks.push(el.matches("[data-user-table]") ? "table" : el.matches("blockquote") ? "quote" : el.matches(".user-code") ? "code" : "math");
  }
  // happy-dom's DOMPurify drops the <table> wrapper (WebKit keeps it: the 1210 harness stills), so the cells are read
  // as the drawn table's words, in order, rather than by row.
  const cells = [...text!.querySelectorAll("[data-user-table]")].map((t) => (t.textContent ?? "").replace(/\s+/g, " ").trim()).join(" / ");
  return { blocks, cells };
}

beforeEach(() => {
  localStorage.clear();
  document.body.innerHTML = "";
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = chatEvents();
  app.busy = false;
  app.asides = [asideOf()];
  app.tabs.floating = null;
});
afterEach(() => {
  for (const m of mounted) unmount(m);
  mounted = [];
  app.asides = [];
  app.events = [];
});

describe("1210: his sent message, the same in the chat and in an aside", () => {
  it("splitTables keeps every character and finds the table", () => {
    const parts = splitTables(SENT.split("\n").slice(0, 5).join("\n"));
    expect(parts.map((p) => p.kind)).toEqual(["text", "table"]);
    expect(parts.map((p) => p.text).join("\n")).toBe(SENT.split("\n").slice(0, 5).join("\n"));
    expect(splitTables("a | b, no rule")).toEqual([{ kind: "text", text: "a | b, no rule" }]);
  });

  it("the chat draws the table as a table, the quote, the code and the maths", async () => {
    const s = shape(await drawChat());
    expect(s.blocks).toEqual(["table", "quote", "code", "math"]);
    expect(s.cells).toBe("Name Status Due Lab3 Submitted Dec 07 Homework 7 10.0 / 10.0 Nov 24");
  }, 30_000);

  for (const frame of ["full", "compact"] as const) {
    it(`an aside (${frame === "full" ? "tab" : "card"}) draws it with the same structure; no raw pipes`, async () => {
      const chat = shape(await drawChat());
      const side = await drawAside(frame);
      expect(shape(side)).toEqual(chat);
      expect(side.querySelector(".user-bubble .user-text")!.textContent).not.toContain("|---|");
    }, 30_000);
  }
});

/*
 * The guard on the renderer itself: every place that draws his sent words goes through `UserWords` (Mac) or
 * `PhoneUserText` (phone, which itself uses UserWords). Swapping one back to bare `MathText` or plain text fails here.
 */
import { readFileSync } from "node:fs";
// The dom environment's import.meta.url is not a file URL; vitest runs from apps/desktop.
const SRC = `${(globalThis as unknown as { process: { cwd(): string } }).process.cwd()}/src/`;
const SENT_RENDERERS: [file: string, must: RegExp][] = [
  ["lib/UserBubble.svelte", /<UserWords text=\{seg\.text\}/],
  ["lib/UserBubbleClassic.svelte", /<UserWords text=\{seg\.text\}/],
  ["remote/PhoneUserText.svelte", /<UserWords text=\{seg\.text\}/],
  ["remote/AsideSheet.svelte", /class="as-q"><PhoneUserText text=\{aside\.question\}/],
  ["lib/UserWords.svelte", /renderReply\(part\.text\)/],
];
describe("1210 guard: his sent words have one renderer", () => {
  for (const [file, must] of SENT_RENDERERS) {
    it(`${file} draws his words through the shared renderer`, () => {
      expect(readFileSync(SRC + file, "utf8")).toMatch(must);
    });
  }
});

describe("1210: a pasted table in a box keeps whole words", () => {
  it("each grid column is at least its longest word wide when the box has the room", async () => {
    const { columnPx, gridValues, parseTable } = await import("./mdTable");
    const values = gridValues(parseTable("| Name | Status | Due |\n|---|---|---|\n| Homework 8 | Submitted | Nov 24 at 12:00PM Dec 08 at 11:59PM |")!);
    const px = columnPx(values, 640);
    expect(px[0]).toBeGreaterThanOrEqual("Homework".length * 9.5 + 20);
    expect(px[1]).toBeGreaterThanOrEqual("Submitted".length * 9.5 + 20);
    expect(px.reduce((a, b) => a + b, 0)).toBeLessThanOrEqual(640);
  });
});

describe("1210 guard: the aside box's layout rule", () => {
  it("a small aside's box gives a multi-line draft or a table the full width (no right padding down its height)", () => {
    const src = readFileSync(SRC + "lib/Composer.svelte", "utf8");
    expect(src).toMatch(/const lineAbove = \$derived\(fit < 2 && \(gridBox \|\| hasTable\(text\) \|\| text\.includes\("\\n"\)\)\)/);
    expect(src).toMatch(/style:padding-right=\{fit < 2 && !lineAbove \?/);
    expect(src).toMatch(/\.composer\.aside\.fit-inline \.ta-wrap\.line-above \{\s*padding-right: 0;/);
    // The card's box grows into the card (cardRoom), never held at the old 120px strip alone.
    expect(src).toMatch(/if \(compact\) return Math\.max\(Math\.min\(300, Math\.max\(CAP_MIN, floorPx \?\? ASIDE_CARD_MAX\)\), cardRoom\(\)\?\.max \?\? 0\);/);
  });
});
