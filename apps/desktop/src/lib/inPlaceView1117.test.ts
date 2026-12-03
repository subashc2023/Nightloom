import { describe, expect, it } from "vitest";
import { inPlaceShown, shownVersion, showVersion } from "./inPlaceView.svelte";

// Item 1117: ‹ › on a message replaced in place picks which words the bubble
// shows; kept per chat and message, so leaving and coming back keeps it.
describe("1117 — the version a bubble shows", () => {
  it("is the newest until ‹ picks another, and stays per chat and message", () => {
    expect(shownVersion([3, 6, 8], "a", 8)).toBe(8);
    showVersion("a", 8, 3);
    expect(shownVersion([3, 6, 8], "a", 8)).toBe(3);
    expect(shownVersion([3, 6, 8], "b", 8)).toBe(8);
    expect(inPlaceShown["a:8"]).toBe(3);
  });
  it("falls back to the newest when the stored one is no longer a version", () => {
    showVersion("a", 9, 1);
    expect(shownVersion([4, 9], "a", 9)).toBe(9);
  });
});
