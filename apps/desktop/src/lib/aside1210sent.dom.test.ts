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
function shape(root: HTMLElement): { blocks: string[]; cells: string[][] } {
  const text = root.querySelector(".user-bubble .user-text");
  expect(text, "his sent bubble is drawn").toBeTruthy();
  const blocks: string[] = [];
  for (const el of text!.querySelectorAll("[data-user-table], blockquote.user-quote, .user-code, .user-math")) {
    blocks.push(el.matches("[data-user-table]") ? "table" : el.matches("blockquote") ? "quote" : el.matches(".user-code") ? "code" : "math");
  }
  const cells = [...text!.querySelectorAll("[data-user-table] tr")].map((tr) => [...tr.querySelectorAll("th,td")].map((c) => c.textContent?.trim() ?? ""));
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
    expect(s.cells).toEqual([
      ["Name", "Status", "Due"],
      ["Lab3", "Submitted", "Dec 07"],
      ["Homework 7", "10.0 / 10.0", "Nov 24"],
    ]);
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
