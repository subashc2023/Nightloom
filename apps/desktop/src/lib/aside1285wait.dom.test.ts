// @vitest-environment happy-dom
/*
 * Item 1285, full review 2026-12-16 (mac-ui nit 6): a reply waiting on a background step. In the chat it is the
 * lit-edge card in place of the working row. In an aside the card is the aside's own (AsideTranscript, beside its
 * Stop): the reply draws none — before, it drew a hidden one (whose Stop was the chat's) and hid its working row, so
 * for the seconds before the aside's card came the reply showed nothing at all.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const AssistantMessage = (await import("./AssistantMessage.svelte")).default;

const BG = "Command running in background with ID: b7xk2q. Output is being written to: /tmp/claude-501/x/tasks/b7xk2q.output";
const segs = [
  { kind: "tool", call: { id: "t3", name: "Bash", input: { command: "python3 gloss.py", description: "Gloss actions", run_in_background: true }, result: { content: BG, is_error: false } } },
  { kind: "text", text: "Glossing in the background." },
];

let c: Record<string, unknown> | null = null;
afterEach(() => {
  if (c) unmount(c);
  c = null;
  vi.useRealTimers();
});

function draw(runFrom: { chat: string; aside?: number } | null): HTMLElement {
  vi.useFakeTimers();
  const target = document.createElement("div");
  document.body.append(target);
  c = mount(AssistantMessage, { target, props: { segs, streaming: true, headed: false, since: Date.now(), motion: "combo", runFrom } as never });
  flushSync();
  vi.advanceTimersByTime(5000);
  flushSync();
  return target;
}

describe("1285: the background wait in a reply", () => {
  it("in the chat: the card, in place of the working row", () => {
    const el = draw({ chat: "c1" });
    expect(el.querySelector("[data-bg-wait]")).not.toBeNull();
    expect(el.querySelector(".working")).toBeNull();
  });

  it("in an aside: no card of the reply's own (its Stop would be the chat's), the working row names the wait", () => {
    const el = draw({ chat: "c1", aside: 4 });
    expect(el.querySelector("[data-bg-wait]")).toBeNull();
    expect(el.querySelector(".working")).not.toBeNull();
  });
});
