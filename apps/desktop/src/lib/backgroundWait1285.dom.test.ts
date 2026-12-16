// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import src from "./BackgroundWait.svelte?raw";
import msg from "./AssistantMessage.svelte?raw";
import BackgroundWait from "./BackgroundWait.svelte";

const w = { label: "Gloss actions 48 to 110 with GLM 5.3", background: true, since: 1_000_000, more: 0, command: "uv run label" };

describe("item 1285: the background-step card", () => {
  it("names the step, runs Reply → the step with its clock → Goes on, and its Stop calls back", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const onstop = vi.fn();
    const c = mount(BackgroundWait, { target, props: { w, now: 1_000_000 + 246_000, onstop } });
    flushSync();
    const card = target.querySelector("[data-bg-wait]")!;
    expect(card.querySelector(".bw-k")!.textContent).toBe("Background");
    expect(card.querySelector(".bw-label")!.textContent).toBe(w.label);
    expect([...card.querySelectorAll(".bw-stn")].map((e) => e.textContent!.replace(/\s+/g, " ").trim())).toEqual(["1Reply", "2Running4:06", "3Goes on"]);
    (card.querySelector(".bw-stop") as HTMLButtonElement).click();
    expect(onstop).toHaveBeenCalledOnce();
    unmount(c);
  });
  it("is full width (no email card cap) and shows once in an aside", () => {
    expect(src).toMatch(/\.bw\.dcr \{[^}]*max-width: none;[^}]*width: 100%;[^}]*margin: 6px 0;/s);
    // Full review (mac-ui nit 6): the reply draws no card in an aside (aside1285wait.dom.test.ts); the working row
    // gives way to the aside's own card.
    expect(src).toMatch(/:global\(\.of-aside:has\(\.bw\.aside\) \.working\) \{\s*display: none;/);
    expect(msg).toMatch(/\{#if last && !T\.bgWait\}/);
    expect(msg).toMatch(/\{#if T\.moonAlone && !T\.bgWait\}/);
  });
});

describe("item 1285b: the phone's one-line card", () => {
  it("is the step, the clock and an icon Stop — no tag, no stations — with a thin track along the bottom", () => {
    const target = document.createElement("div");
    document.body.append(target);
    const onstop = vi.fn();
    const c = mount(BackgroundWait, { target, props: { w, now: 1_000_000 + 131_000, compact: true, onstop } });
    flushSync();
    const card = target.querySelector("[data-bg-wait]")!;
    expect(card.classList.contains("compact")).toBe(true);
    expect(card.querySelector(".bw-k")).toBeNull();
    expect(card.querySelectorAll(".bw-stn").length).toBe(0);
    expect(card.querySelector(".bw-label")!.textContent).toBe(w.label);
    expect(card.querySelector(".bw-clock")!.textContent).toBe("2:11");
    expect(card.querySelector(".bw-track")).not.toBeNull();
    const stop = card.querySelector(".bw-stop") as HTMLButtonElement;
    expect(stop.getAttribute("aria-label")).toBe("Stop");
    expect(stop.textContent!.trim()).toBe("");
    stop.click();
    expect(onstop).toHaveBeenCalledOnce();
    unmount(c);
  });
});
