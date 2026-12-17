// @vitest-environment happy-dom
// Item 1310: the phone's waiting line names the Mac busy, from the load the Mac now sends in `/api/state`.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import AsideSheet from "./AsideSheet.svelte";
import { ASIDE_LOAD_POLL_CAP_MS, asideLoadPoll, chatLineHost, phoneLoad, phoneWhere, startingNote } from "../lib/startingNote";
import type { Aside } from "./client";

describe("1310: the phone's load", () => {
  it("a Mac's load, for its own chat only; none on Away, from an older Mac, or for another host's chat", () => {
    expect(phoneLoad({ host: "mac", load: 190.4 }, true)).toBe(190.4);
    expect(phoneLoad({ load: 30 }, true)).toBe(30);
    expect(phoneLoad({ host: "serve", load: 190 }, true)).toBeNull();
    expect(phoneLoad({ host: "mac" }, true)).toBeNull();
    expect(phoneLoad({ host: "mac", load: null }, true)).toBeNull();
    expect(phoneLoad({ host: "mac", load: Number.NaN }, true)).toBeNull();
    expect(phoneLoad({ host: "mac", load: 190 }, false)).toBeNull();
  });
  it("the phone chat's line says the Mac is busy above the Mac's threshold, nothing more below it", () => {
    const t0 = 1_000_000;
    const line = (load: number | undefined) =>
      startingNote({ since: t0, now: t0 + 9_000, started: null, load: phoneLoad({ host: "mac", load }, true), on: "phone" });
    expect(line(190.4)).toBe("Waiting for Claude Code on the Mac — the Mac is busy (load 190)");
    expect(line(16)).toBe("Waiting for Claude Code on the Mac — the Mac is busy (load 16)");
    expect(line(15.9)).toBe("Waiting for Claude Code on the Mac");
    expect(line(undefined)).toBe("Waiting for Claude Code on the Mac");
  });
});

describe("1310: the phone aside's line", () => {
  let app: ReturnType<typeof mount> | null = null;
  afterEach(() => {
    if (app) unmount(app);
    app = null;
    document.body.innerHTML = "";
    localStorage.clear();
    vi.useRealTimers();
  });

  function sheet(load: number | null, host = "mac", waitHost: string | undefined = undefined) {
    vi.useFakeTimers();
    const target = document.createElement("div");
    document.body.append(target);
    const aside: Aside = { chat: "c1", seq: 2, thread: 1, question: "q", answer: "", state: "asking" };
    app = mount(AsideSheet, {
      target,
      props: { chat: "c1", title: "T", available: true, host, load, waitHost, aside, past: [], problem: null, onask: async () => true, onstop: () => {}, oncopy: () => {} },
    });
    flushSync();
    vi.advanceTimersByTime(9_000);
    flushSync();
    return target.querySelector("[data-aside-starting]")?.textContent ?? null;
  }

  it("names the Mac busy with the load it was given", () => {
    expect(sheet(190)).toBe("Waiting for Claude Code on the Mac — the Mac is busy (load 190)");
  });
  it("without a load (Away, an older Mac) says only what it waits on", () => {
    expect(sheet(null)).toBe("Waiting for Claude Code on the Mac");
  });
  it("on Away (the Mac closed, Away runs the turn) names no Mac", () => {
    expect(sheet(null, "serve")).toBe("Waiting for Claude Code");
  });
  it("a chat on Away while the Mac is the active host: the chat's own host's wording", () => {
    expect(sheet(null, "mac", "serve")).toBe("Waiting for Claude Code");
  });
});

describe("1310: Away's chat line names no Mac", () => {
  it("serve waits for Claude Code itself; a Mac host, or one before `host`, says on the Mac", () => {
    const t0 = 1_000_000;
    const line = (host: string | undefined, load?: number) =>
      startingNote({ since: t0, now: t0 + 9_000, started: null, load: phoneLoad({ host, load }, true), on: phoneWhere(host) });
    expect(line("serve", 190)).toBe("Waiting for Claude Code");
    expect(line("mac")).toBe("Waiting for Claude Code on the Mac");
    expect(line(undefined)).toBe("Waiting for Claude Code on the Mac");
  });
});

describe("1310 review: the chat's own host words the line", () => {
  it("its state's host first, then its role, then the active host", () => {
    expect(chatLineHost({ host: "serve" }, "mac", "mac")).toBe("serve");
    expect(chatLineHost(null, "away", "mac")).toBe("serve");
    expect(chatLineHost({}, "mac", "serve")).toBe("mac");
    expect(chatLineHost(null, null, "serve")).toBe("serve");
  });
});

describe("1310 review: the aside's load poll is bounded", () => {
  const on = { sheetOpen: true, asking: true, visible: true, since: 1_000, now: 4_000 };
  it("runs only for the open sheet's asking aside, the page visible", () => {
    expect(asideLoadPoll(on)).toBe(true);
    expect(asideLoadPoll({ ...on, sheetOpen: false })).toBe(false);
    expect(asideLoadPoll({ ...on, asking: false })).toBe(false);
    expect(asideLoadPoll({ ...on, visible: false })).toBe(false);
    expect(asideLoadPoll({ ...on, since: null })).toBe(false);
  });
  it("stops at the cap even if the aside never ends", () => {
    expect(asideLoadPoll({ ...on, now: on.since + ASIDE_LOAD_POLL_CAP_MS - 1 })).toBe(true);
    expect(asideLoadPoll({ ...on, now: on.since + ASIDE_LOAD_POLL_CAP_MS })).toBe(false);
  });
});
