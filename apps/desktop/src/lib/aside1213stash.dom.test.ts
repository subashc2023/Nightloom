// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
// Svelte's client runtime, as compiled components use it: AsideTranscript's `ev` is a `$derived` of the aside.
// @ts-expect-error -- Svelte ships no type declarations for its internal client runtime.
import * as $ from "svelte/internal/client";
import type { Aside } from "./state.svelte";
import composerSrc from "./Composer.svelte?raw";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app, asideOf, asideStash } = await import("./state.svelte");
const { asideEvents } = await import("./asideTranscript");
const { rewindAsideWithUndo } = await import("./asideRewind.svelte");

// Items 1213 + 1214 (his reports, 2026-12-06): an aside of PoC 7 shown in its tab while another chat was the open
// one. Rewind went through — toast, save — and the exchanges stayed on screen; Send did nothing. The thread came
// from the stash, a plain Map of plain lists read from localStorage at launch, so nothing redrew.

function turn(q: string, seq: number) {
  return { seq, question: q, answer: `answer to ${q}`, error: null, cancelled: false, at: "2026-12-05T21:22:18.111Z" };
}

describe("1213: a stashed aside's thread redraws when it changes", () => {
  it("Rewind in a tab of a chat that is not open drops the exchange from the drawn transcript", () => {
    app.activeSessionId = "chat-open";
    const plain = [{ id: 9213, uid: "u9213", quote: null, turns: [turn("first", 1), turn("second", 2)] }] as unknown as Aside[];
    asideStash.set("chat-poc7", plain);
    let drawn = -1;
    const tearDown = $.effect_root(() => {
      const ev = $.derived(() => asideEvents(asideOf("chat-poc7", 9213)!).events.filter((e) => e.event === "user_message").length);
      $.render_effect(() => {
        drawn = $.get(ev) as number;
      });
    });
    $.flush();
    expect(drawn).toBe(2);
    const a = asideOf("chat-poc7", 9213)!;
    expect(rewindAsideWithUndo(a, 1)).toBe(true);
    $.flush();
    // Before the fix: still 2 — the click "did nothing".
    expect(drawn).toBe(1);
    tearDown();
    asideStash.delete("chat-poc7");
  });

  it("the open chat's live list stays itself when stashed", () => {
    const list = app.asides;
    asideStash.set("chat-x", list);
    expect(asideStash.get("chat-x")).toBe(list);
    asideStash.delete("chat-x");
  });
});

describe("1214: Send in an aside that cannot ask says why", () => {
  it("Send is not greyed by the block, and a blocked send speaks", () => {
    expect(composerSrc).toContain("disabled={!app.connection || boxEmpty}");
    expect(composerSrc).not.toContain("disabled={!app.connection || asideBlock !== null || boxEmpty}");
    expect(composerSrc).toMatch(/if \(asideBlock\) \{\s*sayAsideBlocked\(\);\s*return;/);
    // Item 1274: ~~a not-open block offered "Open chat"~~ — no aside is blocked for its chat not being open.
    expect(composerSrc).not.toMatch(/label: "Open chat"/);
    expect(composerSrc).not.toMatch(/asideBlock === "not-open"/);
  });
});
