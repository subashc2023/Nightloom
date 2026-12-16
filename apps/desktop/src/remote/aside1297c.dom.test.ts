// @vitest-environment happy-dom
// Item 1297c (his rule: every main-chat surface exists in asides too, phone included; audit rows 15-21): the phone
// aside draws the main chat's pieces around a reply — the line under it (model · tokens · $ · helpers), its sent-file
// chips, its Changes row, the live head with the model, the thread's context dial, the 85% stop card, and the usage
// limit card with Continue — from what the host tells of the answer at its end.
import { afterEach, describe, expect, it, vi } from "vitest";
import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import AsideSheet from "./AsideSheet.svelte";
import { foldAside, parseAsideEvent, pastAsides, type Aside, type ToolRow } from "./client";
import { asideContext, asideReplyLine } from "./asideReply";
import { phoneAsideEnd } from "../lib/asidePhone";
import type { SentFile } from "../lib/sentFiles";
import type { FileChange } from "./turnChanges";

const asking: Aside = { chat: "c1", seq: 7, thread: 3, question: "why?", answer: "", state: "asking" };

describe("1297c: the answer's figures ride its end", () => {
  it("the Mac tells the phone the answer's model, tokens, own cost, context and helpers", () => {
    const end = phoneAsideEnd("c1", 3, 7, {
      seq: 7,
      question: "why?",
      partial: "because",
      answer: "because",
      error: null,
      cancelled: false,
      model: "claude-opus-5-5",
      usage: { input_tokens: 10, output_tokens: 1240, cache_read_tokens: 90_000 },
      added: 0.04,
      context: 42_000,
      helpers: [{ engine: "openrouter", usd: 0.01, input: 5, cached: 0, output: 5 }],
    });
    expect(end).toMatchObject({ kind: "done", model: "claude-opus-5-5", usage: { output_tokens: 1240 }, added: 0.04, context: 42_000 });
    expect((end as { helpers?: unknown[] }).helpers).toHaveLength(1);
    expect("limit" in end).toBe(false);
  });

  it("a limit-stopped answer carries its pause, in Unix seconds, with when the Mac continues it", () => {
    const end = phoneAsideEnd(
      "c1",
      3,
      7,
      {
        seq: 7,
        question: "why?",
        partial: "",
        answer: "You've hit your session limit",
        error: "You've hit your session limit",
        cancelled: false,
        limit: { session: "c1", resetsAtMs: 1_800_000_000_000, window: "five_hour", text: "limit", subagents: [], agents: [], hitAtMs: 1 },
      },
      1_800_000_030_000,
    );
    expect(end).toMatchObject({ kind: "error", limit: { resets_at: 1_800_000_000, window: "five_hour", resume_at: 1_800_000_030 } });
    // A stop by his hand is no limit card.
    const stopped = phoneAsideEnd("c1", 3, 7, { seq: 7, question: "q", partial: "", answer: null, error: null, cancelled: true, limit: { session: "c1", resetsAtMs: 1, window: null, text: "", subagents: [], agents: [], hitAtMs: 1 } });
    expect("limit" in stopped).toBe(false);
  });

  it("the phone folds them into the exchange; a second end without them keeps them", () => {
    const ev = parseAsideEvent(JSON.stringify({ kind: "done", seq: 7, answer: "because", model: "claude-opus-5-5", usage: { input_tokens: 10, output_tokens: 1240 }, added: 0.04, context: 42_000 }))!;
    const a = foldAside(asking, ev);
    expect(a.figures).toEqual({ model: "claude-opus-5-5", usage: { input_tokens: 10, output_tokens: 1240 }, added: 0.04, context: 42_000 });
    const again = foldAside(a, parseAsideEvent(JSON.stringify({ kind: "done", seq: 7, answer: "because" }))!);
    expect(again.figures?.model).toBe("claude-opus-5-5");
    const lim = foldAside(asking, parseAsideEvent(JSON.stringify({ kind: "error", seq: 7, error: "limit", answer: "", cancelled: false, limit: { chat: "c1", resets_at: 1_800_000_000, window: "five_hour", text: "x" } }))!);
    expect(lim.limit).toMatchObject({ resets_at: 1_800_000_000, window: "five_hour" });
  });

  it("earlier asides read the figures from their rows", () => {
    const past = pastAsides([{ question: "q", answer: "a", thread: 1, open: true, seq: 1, model: "claude-haiku-5-5", usage: { input_tokens: 1, output_tokens: 30 }, added: 0.002 }]);
    expect(past[0].figures).toEqual({ model: "claude-haiku-5-5", usage: { input_tokens: 1, output_tokens: 30 }, added: 0.002 });
  });

  it("says the line as a chat reply's", () => {
    expect(asideReplyLine({ model: "claude-opus-5-5", usage: { input_tokens: 10, output_tokens: 1240 }, added: 0.04 })).toBe("opus 5.5 · 1,240 out · $0.04");
    expect(asideReplyLine({ model: "claude-opus-5-5", added: 0.004, helpers: [{ engine: "x", usd: 0.001, input: 1, cached: 0, output: 1 }] })).toBe("opus 5.5 · $0.0050 · 1 helper");
    expect(asideReplyLine(undefined)).toBe("");
    expect(asideContext({ context: 50_000 }, 200_000)).toMatchObject({ share: 0.25, value: "25" });
    expect(asideContext({ context: 50_000 }, null)).toBeNull();
  });
});

describe("1297c: the sheet draws the chat's pieces", () => {
  let app: ReturnType<typeof mount> | null = null;
  afterEach(() => {
    if (app) unmount(app);
    app = null;
    document.body.innerHTML = "";
    localStorage.clear();
  });

  const sent: SentFile = { id: "f1", name: "plot.png", size: 2048 } as SentFile;
  const tools: ToolRow[] = [
    { id: "t1", name: "Edit", summary: "a.ts", ok: true, input: { file_path: "/x/a.ts", old_string: "a", new_string: "b" }, children: [], textAt: 0 },
    { id: "t2", name: "mcp__nightloom__send_file", summary: "plot.png", ok: true, children: [], textAt: 0, sent },
  ];

  function sheet(aside: Aside | null, extra: Record<string, unknown> = {}) {
    const target = document.createElement("div");
    document.body.append(target);
    const seen = { sent: [] as SentFile[][], changes: [] as [FileChange[], string][], head: [] as (string | null)[] };
    const sentChips = createRawSnippet((files: () => SentFile[]) => {
      seen.sent.push(files());
      return { render: () => `<div data-test-sent>${files().length}</div>` };
    });
    const changes = createRawSnippet((c: () => FileChange[], key: () => string) => {
      seen.changes.push([c(), key()]);
      return { render: () => `<div data-test-changes>${key()}</div>` };
    });
    const replyHead = createRawSnippet((m: () => string | null) => {
      seen.head.push(m());
      return { render: () => `<div data-test-head>${m() ?? ""}</div>` };
    });
    const limitCard = createRawSnippet(() => ({ render: () => `<section data-test-limit>limit</section>` }));
    const budget = createRawSnippet(() => ({ render: () => `<section data-test-budget>budget</section>` }));
    app = mount(AsideSheet, {
      target,
      props: { chat: "c1", title: "T", available: true, aside, past: null, problem: null, onask: vi.fn(async () => true), onstop: () => {}, oncopy: () => {}, sentChips, changes, replyHead, limitCard, budget, model: "opus 5.5", ctxLimit: 200_000, ...extra },
    });
    flushSync();
    return { target, seen };
  }

  it("a finished answer: its line, its sent files, its Changes row (keyed to the exchange), the context dial", () => {
    const a: Aside = { ...asking, state: "done", answer: "done it", tools, figures: { model: "claude-opus-5-5", usage: { input_tokens: 1, output_tokens: 1240 }, added: 0.04, context: 50_000 } };
    const { target, seen } = sheet(a);
    expect(target.querySelector("[data-aside-line]")?.textContent).toBe("opus 5.5 · 1,240 out · $0.04");
    expect(seen.sent.at(-1)?.map((f) => f.id)).toEqual(["f1"]);
    expect(seen.changes.at(-1)?.[1]).toBe("aside:c1:7");
    expect(seen.changes.at(-1)?.[0].map((c) => c.path)).toEqual(["/x/a.ts"]);
    expect(target.querySelector(".as-dial")?.getAttribute("aria-label")).toBe("Aside context: 50k of 200k");
    // No head once it answered; no limit card without a limit; the budget card when passed (a call is held).
    expect(target.querySelector("[data-test-head]")).toBeNull();
    expect(target.querySelector("[data-test-limit]")).toBeNull();
    expect(target.querySelector("[data-test-budget]")).not.toBeNull();
  });

  it("while it answers: the live head with the model, no Changes yet", () => {
    const { target, seen } = sheet({ ...asking, answer: "so far" });
    expect(target.querySelector("[data-test-head]")?.textContent).toBe("opus 5.5");
    expect(seen.head.at(-1)).toBe("opus 5.5");
    expect(target.querySelector("[data-test-changes]")).toBeNull();
  });

  it("an answer the usage limit stopped: the limit card, not the raw sentence", () => {
    const a: Aside = { ...asking, state: "failed", error: "You've hit your session limit", limit: { chat: "c1", resets_at: 1_800_000_000, window: "five_hour" } };
    const { target } = sheet(a);
    expect(target.querySelector("[data-test-limit]")).not.toBeNull();
    expect(target.querySelector(".as-problem")).toBeNull();
  });

  it("one Stop while it answers: the sheet's, or the wait card's when that card is up (1285's two Stops)", () => {
    const { target } = sheet({ ...asking, answer: "so far" });
    expect(target.querySelectorAll("[data-aside-stop]")).toHaveLength(1);
    unmount(app!);
    app = null;
    document.body.innerHTML = "";
    const card = sheet({ ...asking, answer: "so far" }, { stopOnCard: true });
    expect(card.target.querySelectorAll("[data-aside-stop]")).toHaveLength(0);
    expect(card.target.querySelector(".as-live")).not.toBeNull();
  });

  it("earlier asides get the line, sent files and Changes too", () => {
    const past = [{ seq: 1, question: "q", answer: "a", thread: "Open card", tools, figures: { model: "claude-haiku-5-5", usage: { input_tokens: 1, output_tokens: 30 } } }];
    const { target, seen } = sheet(null, { past });
    expect(target.querySelector(".as-past [data-aside-line]")?.textContent).toBe("haiku 5.5 · 30 out");
    expect(seen.changes.some(([, k]) => k === "aside-past:c1:0")).toBe(true);
    expect(seen.sent.length).toBeGreaterThan(0);
  });
});
