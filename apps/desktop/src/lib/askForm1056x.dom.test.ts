// @vitest-environment happy-dom
/*
 * Item 1056, blocker 2407 (default "build the X, with the call answered 'dismissed by user' so the hook never
 * blocks"): the AskUserQuestion form — main chat and aside alike (one component, ApprovalPrompt) — gets 1032's X.
 * X folds it to "1 question dismissed · show"; Undo's window later the call is answered with the dismissed reason;
 * Show inside the window brings it back and nothing is sent.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
const calls: { cmd: string; args: unknown }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    return null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

// asides.svelte first: it and state.svelte import each other, and entering at state.svelte runs the
// asides effect before `app` exists (the aside test does the same).
await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { FORM_DISMISSED_REASON, FORM_UNDO_MS, makeFormDismisser } = await import("./askFormDismiss");
const { formDismissed } = await import("./askFormDismiss.svelte");
const ApprovalPrompt = (await import("./ApprovalPrompt.svelte")).default;

const req = (id: string) =>
  ({
    id,
    name: "AskUserQuestion",
    input: { questions: [{ question: "Which file first?", header: "File", options: [{ label: "a.ts" }, { label: "b.ts" }], multiSelect: false }] },
  }) as never;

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
const sentDismissed = () => calls.some((c) => JSON.stringify(c.args ?? "").includes("dismissed this question"));

beforeEach(() => {
  vi.useFakeTimers();
  calls.length = 0;
  app.connection = { engine: "claude-code" } as never;
  app.activeSessionId = "chat-1056x";
  for (const k of Object.keys(formDismissed.ids)) delete formDismissed.ids[k];
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  vi.useRealTimers();
  app.connection = null;
  app.pendingApprovals = [];
});

describe("1056: the AskUserQuestion form's X", () => {
  it("X folds the form; after Undo's window the call is answered 'dismissed', so the turn goes on", async () => {
    const r = req("q-1");
    app.pendingApprovals = [r];
    const host = await card(r);
    const x = host.querySelector<HTMLButtonElement>("[data-form-x]");
    expect(x, "the form has an X").toBeTruthy();
    x!.click();
    flushSync();
    expect(host.querySelector("[data-form-dismissed]")?.textContent).toMatch(/1 question dismissed/);
    expect(sentDismissed()).toBe(false);
    await vi.advanceTimersByTimeAsync(FORM_UNDO_MS + 10);
    expect(sentDismissed(), "the call is answered with the dismissed reason").toBe(true);
  });

  it("show inside the window brings it back and nothing is sent", async () => {
    const r = req("q-2");
    app.pendingApprovals = [r];
    const host = await card(r);
    host.querySelector<HTMLButtonElement>("[data-form-x]")!.click();
    flushSync();
    host.querySelector<HTMLButtonElement>(".q-d-show")!.click();
    flushSync();
    expect(host.querySelector("[data-form-x]")).toBeTruthy();
    await vi.advanceTimersByTimeAsync(FORM_UNDO_MS * 2);
    expect(sentDismissed()).toBe(false);
  });

  it("an aside's form (the same component, `req.aside` set) has the X too", async () => {
    const host = await card({ ...(req("q-3") as object), aside: 7 });
    expect(host.querySelector("[data-form-x]")).toBeTruthy();
  });

  it("the dismisser: send once after the window; undo before it cancels; undo after it says too late", () => {
    const seen: [string, boolean][] = [];
    const d = makeFormDismisser((id, on) => seen.push([id, on]), 1000);
    const send = vi.fn();
    d.dismiss("a", send);
    expect(d.waiting("a")).toBe(true);
    expect(d.undo("a")).toBe(true);
    vi.advanceTimersByTime(2000);
    expect(send).not.toHaveBeenCalled();
    d.dismiss("a", send);
    vi.advanceTimersByTime(1000);
    expect(send).toHaveBeenCalledTimes(1);
    expect(d.undo("a")).toBe(false);
    expect(seen).toEqual([
      ["a", true],
      ["a", false],
      ["a", true],
    ]);
    expect(FORM_DISMISSED_REASON).toMatch(/dismissed/);
  });
});
