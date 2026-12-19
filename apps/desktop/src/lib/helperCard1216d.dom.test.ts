// @vitest-environment happy-dom
/*
 * Item 1216d review: a write helper's card (id `helper:…`, drawn by ApprovalPrompt in a Claude chat's look and in a
 * ChatGPT/Gemini chat's look) offers no Always — the app takes "always" on it as this one call — and says which
 * helper asks. Any other call's card keeps its Always.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const ApprovalPrompt = (await import("./ApprovalPrompt.svelte")).default;

const req = (id: string) =>
  ({ id, name: "Bash", effect: "mutating", chat: "chat-1216", input: { command: "touch a.txt", helper: "chatgpt" } }) as never;

let mounted: Record<string, unknown>[] = [];
async function card(r: unknown): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(ApprovalPrompt, { target: host, props: { req: r } as never }));
  flushSync();
  await tick();
  flushSync();
  return host;
}
const labels = (host: HTMLElement) => [...host.querySelectorAll("button")].map((b) => b.textContent?.trim() ?? "");

afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.connection = null;
  document.body.innerHTML = "";
});

describe("a write helper's card", () => {
  for (const engine of ["claude-code", "codex"]) {
    it(`offers no Always and names the helper (${engine} chat)`, async () => {
      app.connection = { engine } as never;
      const host = await card(req("helper:r-1:item_1"));
      expect(labels(host).some((l) => /^Always/.test(l))).toBe(false);
      expect(labels(host)).toContain("Allow once");
      expect(host.querySelector("[data-card-helper]")?.textContent).toContain("A ChatGPT helper asks for this");
    });

    it(`keeps Always on any other call (${engine} chat)`, async () => {
      app.connection = { engine } as never;
      const host = await card(req("item_1"));
      expect(labels(host).some((l) => /^Always/.test(l))).toBe(true);
      expect(host.querySelector("[data-card-helper]")).toBeNull();
    });
  }
});
