/*
 * Item 1284 (his "If I highlight some text, it doesn't give me an option to click reply, comment, or any of those
 * things"): an aside's selection pill — Reply, Comment, Ask aside — whether or not its chat is the open one; a
 * passage's new aside lands in the aside's OWN chat (finishing 1274's "needs the chat open").
 */
import { beforeEach, describe, expect, it } from "vitest";
import { app, asideStash, switchAside, type Aside } from "./state.svelte";
import { draftAsideIn } from "./state/asides.svelte";
import transcriptSrc from "./AsideTranscript.svelte?raw";
import logicSrc from "./transcript/logic.svelte.ts?raw";

const parent = (): Aside => ({ id: 1, uid: "uid-1284", quote: null, draft: false, anchor: null, turns: [{ seq: 1, question: "q", partial: "a", answer: "a", error: null, cancelled: false, cacheRead: 0 }] }) as Aside;

describe("1284: an aside's selection pill off the open chat", () => {
  beforeEach(() => {
    switchAside(null);
    app.activeSessionId = "open-chat";
    app.asides = [];
    asideStash.clear();
  });
  it("Reply and Ask aside are not gated on the chat being open", () => {
    expect(transcriptSrc).toContain("reply: !aside.draft,");
    expect(transcriptSrc).not.toMatch(/reply: open && !aside\.draft/);
    expect(transcriptSrc).toMatch(/\.\.\.\(onClaudeCode && !aside\.draft && owner/);
    // The aside's own chat's engine decides Ask aside (askFrom is set only there), never the open chat's.
    expect(logicSrc).toContain('const canAsk = $derived(isChat ? offReason(app.connection?.engine, "asides") === null : inAside && !!src.askFrom && !!src.draftKey);');
  });
  it("a passage's new aside goes into the parent's own (stashed) chat, not the open one", () => {
    const p = parent();
    asideStash.set("other-chat", [p]);
    const child = draftAsideIn("other-chat", { text: "a", role: "assistant", ordinal: 1 } as never, p);
    expect(child).not.toBeNull();
    expect(app.asides).toHaveLength(0);
    expect(asideStash.get("other-chat")!.map((a) => a.id)).toEqual([1, child!.id]);
    expect(child!.draft).toBe(true);
    expect(child!.parent).toBeTruthy();
  });
  it("on the open chat it is the ordinary draft", () => {
    const p = parent();
    app.asides = [p];
    app.connection = { engine: "claude-code" } as typeof app.connection;
    const child = draftAsideIn("open-chat", { text: "a", role: "assistant", ordinal: 1 } as never, app.asides[0]!);
    expect(child).not.toBeNull();
    expect(app.asides.map((a) => a.id)).toContain(child!.id);
  });
});
