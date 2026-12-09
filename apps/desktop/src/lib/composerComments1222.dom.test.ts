// @vitest-environment happy-dom
/*
 * Item 1222 (his words: "in each row u could fit in 2 comments … the cache cold line thing should be like belwo the
 * comments but above the textbox"). The REAL Composer on a cold 213k Claude Code chat holding three passage comments:
 * the cold bar comes after the comment chips, right before the resize grip and the box; the label is the count over
 * a small word. (Two chips to a row is CSS, which happy-dom does not apply: measured in the harness stills instead,
 * notes/runner-design/1222-shots in nightshift-code.) The same Composer is the aside tab's and the aside card's box.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
const calls = vi.hoisted(() => [] as { cmd: string; args: unknown }[]);
// Item 1236: a test may answer a command (the compaction price, the cache rates); the rest reject.
const answers = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    if (cmd in answers) return answers[cmd];
    return Promise.reject(new Error("no backend"));
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte");
const { app } = await import("./state.svelte");
const { drafts, addComment } = await import("./drafts.svelte");
const Composer = (await import("./Composer.svelte")).default;

const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const CHAT = "chat-1222";
const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString();
let mounted: Record<string, unknown>[] = [];

beforeEach(() => {
  for (const k of Object.keys(drafts)) delete drafts[k];
  app.activeSessionId = CHAT;
  app.connection = { engine: "claude-code", contextLimit: 1_000_000 } as never;
  // His still: a 213k chat whose 1-hour cache lapsed (the reply went 2 h ago).
  calls.length = 0;
  for (const k of Object.keys(answers)) delete answers[k];
  // The rates are read once per model per file (`cacheRates.svelte.ts`), so every test answers them.
  answers.cache_rates = { model: "claude-opus-5-5", read: 0.5, write_1h: 10, write_5m: 6.25, source: "rates", pings: 0 };
  app.events = [
    // A Claude Code session has run, so the chat can compact (compactBlock's "nothing to compact yet" is off).
    { event: "agent_session", id: "sess-1222", at: ago(122) },
    { event: "user_message", text: "what is a 2-3 tree", at: ago(121) },
    {
      event: "assistant_message",
      model: "claude-opus-5-5",
      blocks: [{ type: "text", text: "A 2-3 tree keeps every leaf at one depth." }],
      usage: { input_tokens: 213_000, output_tokens: 4000, cache_read_tokens: 207_000, cache_write_tokens: 6000 },
      sent_at: ago(120),
      cache_ttl: "1h",
      at: ago(119),
    },
  ] as never;
  addComment(CHAT, "tuffing 5 into [3 4] gives [3 4 5]", "reply", 1, "is a sorting algo used?");
  addComment(CHAT, "Table · 2-3 tree step, LLRB move · 4 rows", "reply", 1, "feel like I need a visual");
  addComment(CHAT, "Insert 3. 2-3: [1 2 3], then split", "reply", 1, "wait i dont get flip colors");
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const c of mounted) unmount(c);
  mounted = [];
  app.connection = null;
});

async function box(): Promise<HTMLElement> {
  const host = document.createElement("div");
  document.body.append(host);
  mounted.push(mount(Composer, { target: host, props: {} }));
  for (let i = 0; i < 3; i++) {
    flushSync();
    await tick();
  }
  return host;
}
const after = (a: Element, b: Element) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;

describe("1222: comment chips and the cold bar", () => {
  it("draws the cold bar under the comment chips, directly over the grip and the box", async () => {
    const host = await box();
    const comments = host.querySelector(".comments-wrap");
    const cold = host.querySelector(".cold-return");
    const grip = host.querySelector(".grip-lane");
    const card = host.querySelector(".card");
    expect(comments, "the comment chips").toBeTruthy();
    expect(cold, "the cache-cold bar").toBeTruthy();
    expect(grip && card).toBeTruthy();
    expect(after(comments!, cold!), "cold bar after the chips").toBe(true);
    expect(after(cold!, grip!), "grip after the cold bar").toBe(true);
    expect(cold!.nextElementSibling, "nothing between the cold bar and the grip").toBe(grip);
  });

  it("labels the chips with the count over a small word", async () => {
    const host = await box();
    const k = host.querySelector(".comment-k")!;
    expect(k.querySelector(".comment-k-n")?.textContent).toBe("3");
    expect(k.textContent?.replace(/\s+/g, " ").trim()).toBe("3 comments");
    expect(host.querySelectorAll(".comment-list > .comment-chip").length).toBe(3);
  });

});

/*
 * Item 1227: compaction is the default (blocker 2417; item 1224 removed the auto hand-off), so the cold bar's main
 * button is Compact (the context panel's Compact call, `compact_claude` on his click); Hand off and Keep stay.
 */
describe("1227: the cold bar leads with Compact", () => {
  it("draws Compact first and accented, then Hand off and Keep", async () => {
    const host = await box();
    const btns = [...host.querySelectorAll<HTMLButtonElement>(".cold-return button")];
    expect(btns.map((b) => b.textContent?.trim().replace(/\s+/g, " ").split(" (")[0])).toEqual(["Compact", "Hand off", "Keep"]);
    expect(btns[0].hasAttribute("data-cold-compact")).toBe(true);
    expect(btns[0].classList.contains("accent")).toBe(true);
    expect(btns[1].classList.contains("accent")).toBe(false);
  });

  it("Compact runs the panel's compaction for this chat, from the Mac, on a click", async () => {
    const host = await box();
    host.querySelector<HTMLButtonElement>("[data-cold-compact]")!.click();
    await tick();
    const call = calls.find((c) => c.cmd === "compact_claude");
    expect(call, "compact_claude invoked").toBeTruthy();
    expect(call!.args).toMatchObject({ chat: CHAT, trigger: "click", surface: "mac" });
  });
});

/*
 * Item 1236 (blocker 2596, his "as long as it's been measured so that that changes over time"): Compact carries the
 * measured price — the median ledger cost logged here plus the next send's write of the smaller cache, at the rates
 * the bar's neighbours use — and a plain "Compact" under three logged compactions.
 */
describe("1236: Compact shows a measured price", () => {
  async function settled(): Promise<HTMLElement> {
    const host = await box();
    for (let i = 0; i < 4; i++) {
      await new Promise((r) => setTimeout(r, 0));
      flushSync();
    }
    return host;
  }
  it("reads Compact (≈ $X) from three or more compactions, and says what it is made of", async () => {
    answers.compact_price = { compactions: 4, ledger_usd: 0.4, next_tokens: 12_000, measured_turns: 1 };
    const host = await settled();
    const btn = host.querySelector<HTMLButtonElement>("[data-cold-compact]")!;
    expect(calls.some((c) => c.cmd === "compact_price")).toBe(true);
    expect(btn.textContent?.trim()).toBe("Compact (≈ $0.52)");
  });
  it("stays a plain Compact under three compactions", async () => {
    answers.compact_price = { compactions: 2, ledger_usd: null, next_tokens: null, measured_turns: 0 };
    const host = await settled();
    expect(host.querySelector("[data-cold-compact]")!.textContent?.trim()).toBe("Compact");
  });
});
