// Item 1203, second bug (his words: "clicking these thre butons do fuckin nothing bro" / "entering a new url into the
// url thing dos nothing too"): after a reboot the browser tab kept the old picture while a new browser ran elsewhere,
// and nothing he did reached it. A browser that comes up is a new one: the old picture goes, the tab says it
// restarted, and a tab already watching says so again to the backend.
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "./api";
import { applyFrame, applyStatus, browsers, frames, resetBrowsers, watch } from "./claudeBrowser.svelte";
import { INPUT_KINDS, NOT_RUNNING, emptyText, phaseText, refusal } from "./claudeBrowser";
import type { BrowserStatus } from "./api";

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  claudeBrowserWatch: vi.fn(async () => null),
}));

const LIVE: BrowserStatus = { live: true, url: "https://www.pensive.com/login", title: "Sign in", held_by: "model", width: 1280, height: 800, pages: 1, in_use: true };
const S = "chat-reboot";
const frame = (seq: number) => ({ session: S, seq, jpeg: "AAAA", w: 1280, h: 800 });

beforeEach(() => {
  resetBrowsers();
  vi.mocked(api.claudeBrowserWatch).mockClear();
});

describe("item 1203: a restarted browser", () => {
  it("a tab watching before the browser existed re-attaches the moment it comes up", () => {
    watch(S, true);
    expect(api.claudeBrowserWatch).toHaveBeenCalledTimes(1);
    applyStatus(S, LIVE);
    expect(api.claudeBrowserWatch).toHaveBeenCalledTimes(2);
    expect(api.claudeBrowserWatch).toHaveBeenLastCalledWith(S, true);
    // Status updates of the same browser send nothing more.
    applyStatus(S, { ...LIVE, url: "https://www.pensive.com/2" });
    expect(api.claudeBrowserWatch).toHaveBeenCalledTimes(2);
    watch(S, false);
  });

  it("the old picture is never shown as the new browser's, and the tab says it restarted", () => {
    applyStatus(S, LIVE);
    applyFrame(frame(900));
    expect(frames[S]?.seq).toBe(900);
    applyStatus(S, { ...LIVE, live: false, in_use: false });
    // A picture from a browser that is not running is not taken in.
    applyFrame(frame(901));
    expect(frames[S]?.seq).toBe(900);
    applyStatus(S, LIVE);
    expect(frames[S]).toBeUndefined();
    expect(browsers.restarted[S]).toBe(true);
    // The new browser counts its pictures from 1: taken, not dropped as older.
    applyFrame(frame(1));
    expect(frames[S]?.seq).toBe(1);
    expect(browsers.restarted[S]).toBe(false);
  });

  it("the tab says it restarted, and input or navigation with no browser running shows an error", () => {
    // Item 980: the view draws emptyText and sets its error line from refusal (ClaudeBrowserView.svelte).
    expect(emptyText("live", false, true).title).toBe("Browser restarted — reloading…");
    expect(emptyText("live", true, true)).toEqual(phaseText("live"));
    expect(emptyText("live", false, false)).toEqual(phaseText("live"));
    expect(emptyText("ended", false, true)).toEqual(phaseText("ended"));
    // No browser: the nav buttons and every input but a bare move say so; a live browser takes them.
    expect(refusal(false, "nav")).toBe(NOT_RUNNING);
    for (const k of INPUT_KINDS) expect(refusal(false, k)).toBe(k === "move" ? null : NOT_RUNNING);
    expect(refusal(true, "nav")).toBeNull();
    for (const k of INPUT_KINDS) expect(refusal(true, k)).toBeNull();
  });
});
