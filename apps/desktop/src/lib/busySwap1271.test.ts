import { describe, expect, it } from "vitest";
import { offerKey, swapDetail, swapDoneToast, swapTip, swapTitle, type BusyFigures } from "./busySwap";
import { asideCompactToast, autoCompactNotice } from "./autoCompact";
import { offerOf, readSwap, answerSwap } from "../remote/busySwapPhone";

const f: BusyFigures = {
  context: 262_400,
  sends: 5,
  ledger_usd: 0.52,
  rewrite_usd: 0.36,
  seed_tokens: 45_000,
  pace: 2.7,
  save_per_send: 0.117,
  payback_sends: 4,
};

describe("item 1271: the busy-stretch card's words", () => {
  it("names the size, the sends, the saving and the pay-back", () => {
    expect(swapTitle(f)).toBe("Chat at 262k, 5 sends this stretch — your next message continues from a summary");
    expect(swapTitle(f, true)).toMatch(/^Aside at 262k/);
    expect(swapDetail(f)).toBe("saves ≈ $0.12/send · pays back in 4 sends");
    expect(swapDetail({ ...f, payback_sends: 1 })).toBe("saves ≈ $0.12/send · pays back next send");
  });

  it("tooltip is two short lines, numbers first, with the summary marked as already made", () => {
    const lines = swapTip(f).split("\n");
    expect(lines).toHaveLength(2);
    expect(lines[0]).toBe("Swap ≈ $0.88: summary $0.52 (made) + rewrite $0.36");
    expect(lines[1]).toBe("Then ≈ $0.12 less a send at 2.7 requests a send");
  });

  it("keys a chat and its pinned aside apart", () => {
    expect(offerKey("c1")).toBe("c1");
    expect(offerKey("c1", "t1")).not.toBe(offerKey("c1"));
  });

  it("an accepted swap reloads the chat and says where Undo is; a failed one says nothing here", () => {
    expect(autoCompactNotice("done", "busy-stretch", null)).toEqual({ reload: true, toast: swapDoneToast(null) });
    expect(autoCompactNotice("done", "busy-stretch", "Some chat")?.toast).toContain("“Some chat” continued from the summary");
    expect(autoCompactNotice("failed", "busy-stretch", null)).toBeNull();
    // The clock's own compaction keeps its words.
    expect(autoCompactNotice("done", "auto-cold", null)?.toast).toMatch(/while idle/);
  });

  it("a pinned aside's swap has its own toast", () => {
    expect(asideCompactToast("done", "Fix the build", "busy-stretch")).toBe('The aside "Fix the build" continues from a summary from its next message');
    expect(asideCompactToast("done", "Fix the build")).toMatch(/before its cache went cold/);
  });
});

describe("item 1271: the phone's card through the act route", () => {
  const offer = { chat: "c1", thread: null, figures: f };

  it("reads the card from the note, and none from an older Mac", () => {
    expect(offerOf({ note: JSON.stringify(offer) })).toEqual(offer);
    expect(offerOf({ note: "none" })).toBeNull();
    expect(offerOf({ note: "auto 175000" })).toBeNull();
    expect(offerOf({})).toBeNull();
  });

  it("asks with op busy_swap and answers accept / dismiss", async () => {
    const sent: unknown[] = [];
    const via = {
      act: async (_chat: string, action: unknown) => {
        sent.push(action);
        return { chat: "c1", events: [], note: (action as { answer?: string }).answer === "accept" ? "Continued from the summary at turn 41" : JSON.stringify(offer) };
      },
    };
    expect(await readSwap(via as never, "c1", null)).toEqual(offer);
    expect(await answerSwap(via as never, "c1", null, "accept")).toBe("Continued from the summary at turn 41");
    expect(await answerSwap(via as never, "c1", null, "dismiss")).toBeNull();
    expect(sent).toEqual([{ op: "busy_swap" }, { op: "busy_swap", answer: "accept" }, { op: "busy_swap", answer: "dismiss" }]);
    // A host that cannot say: no card, never a throw.
    expect(await readSwap({ act: async () => Promise.reject(new Error("offline")) } as never, "c1", null)).toBeNull();
  });
});

import { compactHead } from "./home";
describe("item 1271: the swap's divider", () => {
  it("says it was his Continue from summary", () => {
    expect(compactHead("busy-stretch")).toBe("Continued from a summary mid-stretch");
    expect(compactHead("auto-cold")).toBe("Compacted automatically while idle");
  });
});

import { newestContext, SWAP_AT } from "./busySwap";
describe("item 1271: the phone asks only past the card's size", () => {
  it("reads the newest reply's context", () => {
    const u = (n: number) => ({ input_tokens: n, output_tokens: 1000 });
    expect(newestContext([])).toBe(0);
    expect(newestContext([{ event: "assistant_message", usage: u(100_000) }, { event: "user_message" }, { event: "assistant_message", usage: u(259_000) }])).toBe(260_000);
    expect(newestContext([{ event: "assistant_message", usage: u(259_000) }]) >= SWAP_AT).toBe(true);
  });
});
