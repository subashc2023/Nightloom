// Item 1228 (second half): an aside asked on the Mac shows on the phone too — its start, its words, its end and its
// waiting card — so the phone's Ask sheet sees every aside of the chat, not only the ones the phone asked.
import { readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";

const emitted: [string, unknown][] = [];
vi.mock("@tauri-apps/api/event", () => ({
  emit: async (name: string, payload: unknown) => void emitted.push([name, payload]),
  listen: async () => () => {},
}));

import { phoneAsideEnd, phoneAsideStart, tellPhoneAside } from "../lib/asidePhone";
import { askingFromList, foldAside, parseAsideEvent, parseAsideStart, takeAsideStart, type Aside } from "./client";

const wire = (v: unknown) => JSON.stringify(v);

describe("item 1228: the Mac tells the phone every aside exchange", () => {
  it("its start goes out on the relayed aside-event stream, and the phone reads it as a live aside asked on the Mac", async () => {
    emitted.length = 0;
    tellPhoneAside(phoneAsideStart("chat-1", 4, { seq: 9, question: "what does this do?" }));
    await new Promise((r) => setTimeout(r, 0));
    expect(emitted).toEqual([["aside-event", { kind: "start", chat: "chat-1", thread: 4, seq: 9, question: "what does this do?" }]]);
    expect(parseAsideStart(wire(emitted[0][1]))).toEqual({
      chat: "chat-1",
      seq: 9,
      thread: 4,
      question: "what does this do?",
      answer: "",
      state: "asking",
      mac: true,
    });
    // Nothing else reads as a start.
    expect(parseAsideStart(wire({ kind: "delta", seq: 9, text: "x" }))).toBeNull();
    expect(parseAsideStart(wire({ kind: "start", seq: 9 }))).toBeNull();
  });

  it("its words and its end fold into that aside as the phone's own do", () => {
    let a = parseAsideStart(wire(phoneAsideStart("c", 1, { seq: 5, question: "q" })))!;
    a = foldAside(a, parseAsideEvent(wire({ seq: 5, text: "Half" }))!);
    const done = phoneAsideEnd("c", 1, 5, { seq: 5, question: "q", partial: "Half", answer: "Half done.", error: null, cancelled: false });
    a = foldAside(a, parseAsideEvent(wire(done))!);
    expect([a.state, a.answer]).toEqual(["done", "Half done."]);
    const gone = phoneAsideEnd("c", 1, 6, null);
    expect(gone).toMatchObject({ kind: "error", cancelled: true, answer: "" });
  });
});

describe("item 1228: the phone's one live aside per chat", () => {
  const own: Aside = { chat: "c", seq: 3, thread: 1, question: "mine", answer: "", state: "asking" };
  const mac: Aside = { chat: "c", seq: 4, thread: 2, question: "his at the Mac", answer: "", state: "asking", mac: true };
  it("a start takes the slot unless the slot's aside still answers, or is this exchange already", () => {
    expect(takeAsideStart(undefined, mac)).toBe(mac);
    expect(takeAsideStart({ ...own, state: "done" }, mac)).toBe(mac);
    expect(takeAsideStart(own, mac)).toBe(own);
    const same = { ...mac, mac: false };
    expect(takeAsideStart(same, mac)).toBe(same);
  });

  it("opening the sheet finds an aside the Mac is still answering (asked before the page was told)", () => {
    const rows = [
      { seq: 1, question: "old", answer: "a", thread: 1, asking: false },
      { seq: 7, question: "now", answer: "par", thread: 2, asking: true },
    ];
    expect(askingFromList("c", rows)).toEqual({ chat: "c", seq: 7, thread: 2, question: "now", answer: "par", state: "asking", mac: true });
    const threads = [{ id: 3, open: true, turns: [{ seq: 8, question: "t", answer: "", asking: true }] }];
    expect(askingFromList("c", threads)?.seq).toBe(8);
    expect(askingFromList("c", [rows[0]])).toBeNull();
  });
});

describe("item 1228: wired where every Mac exchange runs", () => {
  it("runAside tells its start and its end; the phone-asked end reads the same way", () => {
    const run = readFileSync(new URL("../lib/state/asides.svelte.ts", import.meta.url), "utf8");
    const body = run.slice(run.indexOf("async function runAside("), run.indexOf("async function runAsideInner("));
    expect(body).toContain("tellPhoneAside(phoneAsideStart(");
    expect(body).toContain("tellPhoneAside(phoneAsideEnd(");
    const handlers = readFileSync(new URL("../lib/remoteHandlers.ts", import.meta.url), "utf8");
    // Item 1297c: the end also passes when the Mac continues it (a limit-stopped answer's Continue) — the exact call
    // again (the full review's should-fix 3), with the one reading the rows share.
    expect(handlers).toContain("return phoneAsideEnd(chat, thread, seq, t ?? null, asideGoesAt(a ?? null, t ?? null));");
    const page = readFileSync(new URL("./Remote.svelte", import.meta.url), "utf8");
    expect(page).toContain("parseAsideStart(data)");
    expect(page).toContain("askingFromList(chat, list)");
  });
});
