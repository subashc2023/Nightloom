// Item 1170: a message sent from the phone is never dropped — the page's half of "i dont even see my own msg. its' jus gone".
import { describe, expect, it } from "vitest";
import type { SessionEvent } from "../lib/types";
import { UNSETTLED_GRACE_MS, loadUnsettled, saveUnsettled, settle, withOut, type Unsettled } from "./unsettled";

const um = (text: string) => ({ event: "user_message", text, at: "2026-12-04T22:00:00Z" }) as SessionEvent;
const mine = (text: string, before = 0, at = 1000): Unsettled => ({ chat: "c1", text, host: "away", project: null, before, at });

describe("his sent message against the log read back (1170)", () => {
  it("is forgotten once the log has it", () => {
    const r = settle([mine("hi")], "c1", [um("old"), um("hi")], { ended: true, running: false, now: 2000 });
    expect(r).toEqual({ keep: [], out: [], failed: [] });
  });

  it("stays drawn while its turn runs and the log lacks it", () => {
    const r = settle([mine("hi")], "c1", [um("old")], { ended: false, running: true, now: 999999 });
    expect(r.out).toHaveLength(1);
    expect(r.keep).toHaveLength(1);
    expect(withOut([um("old")], r.out).map((e) => (e as { text: string }).text)).toEqual(["old", "hi"]);
  });

  it("fails — never vanishes — when the turn ended without it (Away's dead turn, Dec 4)", () => {
    const r = settle([mine("hi")], "c1", [um("old")], { ended: true, running: false, now: 2000 });
    expect(r.failed.map((u) => u.text)).toEqual(["hi"]);
    expect(r.keep).toEqual([]);
  });

  it("fails after the grace when nothing runs and no end was seen", () => {
    const f = { ended: false, running: false };
    expect(settle([mine("hi")], "c1", [], { ...f, now: 1000 + UNSETTLED_GRACE_MS - 1 }).out).toHaveLength(1);
    expect(settle([mine("hi")], "c1", [], { ...f, now: 1000 + UNSETTLED_GRACE_MS + 1 }).failed).toHaveLength(1);
  });

  it("counts, not clocks: the same words sent again need a second landing", () => {
    // "hi" was in the log once already when he sent it again.
    const r = settle([mine("hi", 1)], "c1", [um("hi")], { ended: true, running: false, now: 2000 });
    expect(r.failed).toHaveLength(1);
    // Two sends of "hi", only one landed.
    const two = settle([mine("hi"), mine("hi")], "c1", [um("hi")], { ended: true, running: false, now: 2000 });
    expect(two.failed).toHaveLength(1);
  });

  it("leaves other chats' messages alone", () => {
    const other = { ...mine("x"), chat: "c2" };
    const r = settle([other], "c1", [], { ended: true, running: false, now: 99999 });
    expect(r.keep).toEqual([other]);
    expect(r.failed).toEqual([]);
  });

  it("survives a reload", () => {
    saveUnsettled([mine("kept")]);
    expect(loadUnsettled().map((u) => u.text)).toEqual(["kept"]);
    saveUnsettled([]);
    expect(loadUnsettled()).toEqual([]);
  });
});
