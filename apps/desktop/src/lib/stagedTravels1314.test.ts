import { beforeEach, describe, expect, it, vi } from "vitest";
import { drafts, enqueueMessage, markInjected, readDraft, takeBackQueued } from "./drafts.svelte";
import { cancelPending } from "./pendingBubble.svelte";
import { app, frontQueued, runToastAction } from "./state.svelte";
import { takeOwed, type StagedAnswer } from "./stagedAnswers.svelte";

/**
 * Item 1314: a queued message's staged answers (item 1160: question-card answers added to the reply, filed as
 * answered blockers when the message goes) travel with it on every way it leaves its place in the queue — Send
 * now / Send next (`frontQueued`), Cancel's Undo (`cancelPending`), Edit / take back (`takeBackQueued`) — so no UI
 * mechanic loses his work (practices §7).
 */

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  takeBackInjected: vi.fn(async () => "cancelled" as const),
}));

const answer = (id: number): StagedAnswer => ({
  id,
  whose: "chat-1",
  index: 3,
  question: "Which way?",
  options: ["A", "B"],
  answer: "A",
  picks: ["A"],
  other: "",
  notes: {},
  files: [],
  file: { chat: "chat-1", name: "Chat", project: "p1", projectName: "P" },
});

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.toasts.length = 0;
  takeOwed("k");
});

describe("1314: staged answers travel with a queued message", () => {
  it("Send now / Send next (frontQueued) keeps the staged answers and the compaction hold, drops only the hand-in", () => {
    enqueueMessage("k", "first", []);
    const q = enqueueMessage("k", "> Which way?\nA", [], [answer(7)], true);
    markInjected("k", q.id, { id: "u1", turn: "t1" });
    expect(frontQueued("k", q.id)).toBe(true);
    const head = readDraft("k").queue[0]!;
    expect(head.id).toBe(q.id);
    expect(head.text).toBe("> Which way?\nA");
    expect(head.staged?.map((a) => a.id)).toEqual([7]);
    expect(head.compactWait).toBe(true);
    expect(head.inject).toBeUndefined();
  });

  it("Cancel's Undo puts the row back with its staged answers", async () => {
    const q = enqueueMessage("k", "> Which way?\nA", [], [answer(8)]);
    expect(await cancelPending("k", q.id)).toBe(true);
    runToastAction(app.toasts.at(-1)!.id);
    const back = readDraft("k").queue[0]!;
    expect(back.id).toBe(q.id);
    expect(back.staged?.map((a) => a.id)).toEqual([8]);
  });

  it("Edit / take back owes the staged answers to the box, so the resend files them", () => {
    const q = enqueueMessage("k", "> Which way?\nA", [], [answer(9)]);
    expect(takeBackQueued("k", q.id)?.id).toBe(q.id);
    expect(readDraft("k").text).toBe("> Which way?\nA");
    expect(takeOwed("k").map((a) => a.id)).toEqual([9]);
  });
});
