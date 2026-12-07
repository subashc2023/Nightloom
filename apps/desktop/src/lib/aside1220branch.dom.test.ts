// @vitest-environment happy-dom
/*
 * Item 1220 (his "Asking asides in an aside doesnt work", 2026-12-06): Ask aside from inside an aside — the aside
 * box's Ask aside, and Ask aside on a passage of the aside's reply (the pill, or the passage held for the aside's
 * box) — opens a NEW aside that starts from the parent aside's context: the chat (the fork's), then the parent's
 * passage and exchanges. Before 1220 the box's Ask aside sent his words bare (or followed up the newest composer
 * thread — possibly the aside itself), the box held no passage, and the pill offered no Ask aside in an aside.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => Promise.reject(new Error("no backend")) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));
const sent: string[] = [];
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  askAside: vi.fn(async (q: string) => {
    sent.push(q);
    return { answer: "child answer", cost_usd: 0, cache_read: 10, is_error: false, notices: [], model: "claude-haiku-4-5", input_tokens: 10, output_tokens: 3 };
  }),
  cancelAside: vi.fn(async () => null),
}));

await import("./asides.svelte");
const { app, askAside, followUpAside, draftAside } = await import("./state.svelte");
const { asideParentOf } = await import("./state/asides.svelte");
const { drafts, setDraftText } = await import("./drafts.svelte");
const { asideDraftKey, serializeAsides, loadAsides, cleanParent } = await import("./asides");
const { asideBranch, asideCarryText, quoteLabel } = await import("./asideQuote");
const { holdPassage, heldPassage, focusIsAsideBox } = await import("./heldPassage.svelte");
const { ASIDE_GAPS, ASIDE_BEHAVIOURS } = await import("./asideControls");
const Composer = (await import("./Composer.svelte")).default;

const CHAT = "chat-1220";
let mounted: Record<string, unknown>[] = [];
async function box(props: Record<string, unknown>): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(Composer, { target: host, props: props as never }));
  flushSync();
  await tick();
  flushSync();
  return host;
}
let seq = 91_000;
const turn = (q: string, a: string) => ({ seq: ++seq, question: q, partial: a, answer: a, error: null, cancelled: false, cacheRead: 0 });
const parentAside = () =>
  ({ id: 501, uid: "uid-parent-1220", quote: null, draft: false, anchor: null, turns: [turn("why is the cache cold?", "Because the TTL ran out.")] }) as never;

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  sent.length = 0;
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code" } as never;
  app.events = [{ event: "user_message", text: "hi" }] as never;
  app.asides = [];
  heldPassage.value = null;
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.connection = null;
  app.asides = [];
  heldPassage.value = null;
});

describe("1220: Ask aside from inside an aside", () => {
  it("the aside box's Ask aside opens a new aside that carries the parent aside's exchanges", async () => {
    app.asides = [parentAside()];
    const parent = app.asides[0]!;
    const host = await box({ aside: parent, asideChat: CHAT });
    setDraftText(asideDraftKey(parent), "and how long is the TTL?");
    flushSync();
    await tick();
    const btn = host.querySelector<HTMLButtonElement>("[data-aside-ask-aside]");
    expect(btn, "the aside box's Ask aside").not.toBeNull();
    expect(btn!.disabled).toBe(false);
    btn!.click();
    await vi.waitFor(() => expect(sent).toHaveLength(1));
    // A new thread, not a follow-up of the parent (before 1220 it followed up the newest composer thread: this one).
    expect(parent.turns).toHaveLength(1);
    expect(app.asides).toHaveLength(2);
    const child = app.asides[1]!;
    expect(child.parent?.label).toBe("why is the cache cold?");
    expect(child.parent?.uid).toBe("uid-parent-1220");
    // Its question carries the parent's exchange first, then his words.
    expect(sent[0]).toContain("It branches from an earlier side conversation");
    expect(sent[0]).toContain("why is the cache cold?");
    expect(sent[0]).toContain("Because the TTL ran out.");
    expect(sent[0]!.trimEnd().endsWith("and how long is the TTL?")).toBe(true);
  });

  it("a passage of the aside's reply held for its box goes with the box's Ask aside", async () => {
    app.asides = [parentAside()];
    const parent = app.asides[0]!;
    const k = asideDraftKey(parent);
    const host = await box({ aside: parent, asideChat: CHAT });
    holdPassage(k, { text: "the TTL ran out", role: "assistant", ordinal: 1, in: "aside" }, null);
    setDraftText(k, "what TTL?");
    flushSync();
    await tick();
    expect(host.textContent, "the held passage's chip in the aside's box").toContain("the TTL ran out");
    host.querySelector<HTMLButtonElement>("[data-aside-ask-aside]")!.click();
    await vi.waitFor(() => expect(sent).toHaveLength(1));
    const child = app.asides[app.asides.length - 1]!;
    expect(child.quote?.text).toBe("the TTL ran out");
    expect(sent[0]).toContain("This side conversation is about this passage the user selected in the earlier side conversation, from your 1st answer there");
    expect(heldPassage.value).toBeNull();
  });

  it("the pill's path: a draft branched from the aside asks with the parent's context; follow-ups keep carrying it", async () => {
    app.asides = [parentAside()];
    const parent = app.asides[0]!;
    const child = draftAside({ text: "TTL", role: "assistant", ordinal: 1, in: "aside" }, null, parent)!;
    expect(child.parent?.chain).toHaveLength(1);
    await askAside("explain", child.quote, child);
    expect(sent[0]).toContain("Because the TTL ran out.");
    expect(sent[0]).toContain('"""\nTTL\n"""');
    await followUpAside("more", child);
    expect(sent[1]).toContain("Because the TTL ran out.");
    expect(sent[1]).toContain("Earlier in this side conversation, the user asked:");
    // Any depth: a branch of the branch carries both, oldest first.
    const grand = asideParentOf(child);
    expect(grand.chain.map((c) => c.label)).toEqual(["why is the cache cold?", "explain"]);
    const text = asideBranch(grand.chain, null, [], "deeper");
    expect(text.indexOf("Because the TTL ran out.")).toBeLessThan(text.indexOf("child answer"));
    expect(text).toContain("a line of 2 earlier side conversations");
  });

  it("an aside of an aside survives a relaunch with what it branched from", () => {
    const child = { id: 7, uid: "uid-child-1220", quote: { text: "TTL", role: "assistant", ordinal: 1, in: "aside" }, draft: false, anchor: null, turns: [turn("explain", "ok")], parent: asideParentOf(parentAside()) } as never;
    const raw = serializeAsides(new Map([[CHAT, [child]]]));
    const back = loadAsides({ getItem: () => raw } as never).get(CHAT)![0]!;
    expect(back.parent?.chain[0]?.turns[0]?.answer).toBe("Because the TTL ran out.");
    expect(back.quote?.in).toBe("aside");
    expect(asideCarryText(back, [], "x")).toContain("Because the TTL ran out.");
    expect(cleanParent({ chain: [] })).toBeNull();
    expect(cleanParent({ chain: [{ label: 1 }] })).toBeNull();
  });

  it("a plain aside's framing is unchanged; an aside passage reads as the aside's", () => {
    expect(asideCarryText({ quote: null }, [{ question: "a", answer: "b" }], "c")).not.toContain("branches");
    expect(quoteLabel({ text: "t", role: "assistant", ordinal: 2, in: "aside" }, "card")).toBe("the aside's 2nd answer");
    expect(quoteLabel({ text: "t", role: "assistant", ordinal: 2 }, "card")).toBe("its 2nd reply");
  });

  it("the framing, word for word (the away server's `branch_text` pins the same literal)", () => {
    const want = "This is a side conversation beside the chat, not part of it.\nIt branches from an earlier side conversation the user held beside the chat; what was said there comes first.\n\nIn the earlier side conversation, the user asked:\n\n\"\"\"\nwhy?\n\"\"\"\n\nand you answered:\n\n\"\"\"\nTTL ran out.\n\"\"\"\n\nThis side conversation is about this passage the user selected in the earlier side conversation, from your 1st answer there, quoted exactly:\n\n\"\"\"\nTTL\n\"\"\"\n\nNow the user asks:\n\nwhat?";
    const chain = [{ label: "P", quote: null, turns: [{ question: "why?", answer: "TTL ran out." }] }];
    expect(asideBranch(chain, { text: "TTL", role: "assistant", ordinal: 1, in: "aside" }, [], "what?")).toBe(want);
  });

  it("focusIsAsideBox: only that aside's box", () => {
    document.body.innerHTML = '<div data-drop-box="aside" data-drop-for="aside:k1"><div class="ta-wrap"><textarea id="t"></textarea></div></div>';
    const ta = document.getElementById("t");
    expect(focusIsAsideBox(ta, "aside:k1")).toBe(true);
    expect(focusIsAsideBox(ta, "aside:k2")).toBe(false);
  });

  it("the two gaps are closed", () => {
    expect("askAsideInAside" in ASIDE_GAPS).toBe(false);
    expect("heldPassage" in ASIDE_GAPS).toBe(false);
    expect(ASIDE_BEHAVIOURS.heldPassage).toMatchObject({ tab: "same", card: "same" });
  });
});
