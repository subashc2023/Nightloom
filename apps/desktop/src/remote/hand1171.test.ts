// Item 1171: the page never scrolls the transcript under his finger.
import { describe, expect, it } from "vitest";
import { HAND_GRACE_MS, Hand, atEnd } from "./hand";

describe("his hand on the transcript (1171)", () => {
  it("is on while the finger is down, and for the grace after", () => {
    const h = new Hand();
    expect(h.on(0)).toBe(false);
    h.touch(100);
    expect(h.on(100 + 10 * HAND_GRACE_MS)).toBe(true); // held still, long
    h.lift(5000);
    expect(h.on(5000 + HAND_GRACE_MS - 1)).toBe(true);
    expect(h.on(5000 + HAND_GRACE_MS + 1)).toBe(false);
  });

  it("momentum after the lift keeps it on; a scroll the page made does not", () => {
    const h = new Hand();
    h.lift(0);
    h.scrolled(800); // momentum still running
    expect(h.on(800 + HAND_GRACE_MS - 1)).toBe(true);
    const page = new Hand();
    page.scrolled(10_000); // the page's own scroll, hands long off
    expect(page.on(10_001)).toBe(false);
  });

  it("a wheel counts", () => {
    const h = new Hand();
    h.move(50);
    expect(h.on(60)).toBe(true);
  });

  it("at the end is within two pixels", () => {
    expect(atEnd({ scrollHeight: 1000, scrollTop: 400, clientHeight: 600 })).toBe(true);
    expect(atEnd({ scrollHeight: 1000, scrollTop: 398, clientHeight: 600 })).toBe(true);
    expect(atEnd({ scrollHeight: 1000, scrollTop: 390, clientHeight: 600 })).toBe(false);
  });
});
