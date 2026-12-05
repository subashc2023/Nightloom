// @vitest-environment happy-dom
/*
 * Item 1176: a ChatGPT (Codex) or Gemini chat's question is Claude Code's question card — the same component,
 * the same Answer / Skip / X / own answer — and its answer goes to `approve_call` with the answers map, which the
 * backend's gate hands to the turn that asked (`CodexApprover::ask_user`). The engine tests prove the rest:
 * codex/engine.rs and gemini/tests.rs ("…shows_the_card_and_the_turn_goes_on_with_his_answer").
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
const calls: { cmd: string; args: Record<string, unknown> }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    return null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { FORM_UNDO_MS } = await import("./askFormDismiss");
const { formDismissed } = await import("./askFormDismiss.svelte");
const ApprovalPrompt = (await import("./ApprovalPrompt.svelte")).default;

// The card input `crate::question::from_codex` / `from_gemini` build (Claude Code's shape).
const req = (id: string) =>
  ({
    id,
    name: "AskUserQuestion",
    effect: "mutating",
    chat: "chat-1176",
    input: {
      questions: [
        {
          question: "Which color do you prefer?",
          header: "Color",
          options: [
            { label: "Red", description: "warm" },
            { label: "Blue", description: "calm" },
          ],
          multiSelect: false,
        },
      ],
    },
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
const approvals = () => calls.filter((c) => c.cmd === "approve_call");

beforeEach(() => {
  vi.useFakeTimers();
  calls.length = 0;
  app.activeSessionId = "chat-1176";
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

describe.each(["codex", "gemini"])("1176: the question card on %s", (engine) => {
  it("draws Claude Code's question card, not the permission prompt", async () => {
    app.connection = { engine } as never;
    const r = req(`${engine}-q1`);
    app.pendingApprovals = [r];
    const host = await card(r);
    expect(host.querySelector(".qcard"), "the question card").toBeTruthy();
    expect(host.textContent).toContain("Which color do you prefer?");
    expect(host.querySelector("[data-form-x]"), "its X").toBeTruthy();
    expect(host.querySelector(".aq-other"), "its own-answer field").toBeTruthy();
  });

  it("a pick and Answer send the answers map with the allow", async () => {
    app.connection = { engine } as never;
    const r = req(`${engine}-q2`);
    app.pendingApprovals = [r];
    const host = await card(r);
    const blue = [...host.querySelectorAll<HTMLElement>(".aq-opt")].find((b) => b.textContent?.includes("Blue"));
    expect(blue).toBeTruthy();
    blue!.click();
    flushSync();
    const answer = [...host.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Answer");
    expect(answer?.disabled).toBe(false);
    answer!.click();
    await vi.advanceTimersByTimeAsync(10);
    const sent = approvals();
    expect(sent).toHaveLength(1);
    expect(sent[0].args.id).toBe(`${engine}-q2`);
    expect(sent[0].args.decision).toBe("allow");
    expect((sent[0].args.answer as { answers: Record<string, string> }).answers).toEqual({
      "Which color do you prefer?": "Blue",
    });
  });

  it("Skip refuses with the reason the model reads", async () => {
    app.connection = { engine } as never;
    const r = req(`${engine}-q3`);
    app.pendingApprovals = [r];
    const host = await card(r);
    const skip = [...host.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes("Skip"));
    skip!.click();
    await vi.advanceTimersByTimeAsync(10);
    const sent = approvals();
    expect(sent).toHaveLength(1);
    expect(sent[0].args.decision).toBe("deny");
    expect(String(sent[0].args.reason)).toMatch(/skipped/);
  });

  it("X, after Undo's window, answers 'dismissed' so the turn goes on", async () => {
    app.connection = { engine } as never;
    const r = req(`${engine}-q4`);
    app.pendingApprovals = [r];
    const host = await card(r);
    host.querySelector<HTMLButtonElement>("[data-form-x]")!.click();
    flushSync();
    expect(approvals()).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(FORM_UNDO_MS + 10);
    const sent = approvals();
    expect(sent).toHaveLength(1);
    expect(sent[0].args.decision).toBe("deny");
    expect(String(sent[0].args.reason)).toMatch(/dismissed/);
  });
});

describe("1176: other calls on Codex keep their prompt", () => {
  it("a Codex command approval is not drawn as a question", async () => {
    app.connection = { engine: "codex" } as never;
    const r = { id: "cmd-1", name: "shell", effect: "mutating", input: { command: "ls" } } as never;
    app.pendingApprovals = [r];
    const host = await card(r);
    expect(host.querySelector(".qcard")).toBeNull();
  });
});
