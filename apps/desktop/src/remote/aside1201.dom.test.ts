// @vitest-environment happy-dom
// Item 1201: the phone's Ask aside sheet draws an aside's calls as the phone's main chat draws a reply's (the chat's
// own fold and tool box, in the order they happened), code blocks dressed as the chat's, and the chat's Copy + More
// row under the answer — More: copy his question, put it back in the box, ask it again.
import { afterEach, describe, expect, it, vi } from "vitest";
import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import AsideSheet from "./AsideSheet.svelte";
import { foldAside, parseAsideEvent, pastAsides, segsTools, type Aside, type ToolRow } from "./client";

const ev = (v: unknown) => parseAsideEvent(JSON.stringify(v))!;

describe("1201: an aside's calls reach the phone", () => {
  it("folds Away's turn events as the chat's, each call where it came in the words", () => {
    let a: Aside = { chat: "c", seq: 7, thread: 1, question: "q", answer: "", state: "asking" };
    a = foldAside(a, ev({ kind: "delta", seq: 7, text: "Looking. " }));
    a = foldAside(a, ev({ kind: "turn", seq: 7, event: { type: "tool_call", id: "t1", name: "Bash", input: { command: "ls -la" } } }));
    a = foldAside(a, ev({ kind: "turn", seq: 7, event: { type: "subagent", parent_tool_use_id: "t1", event: { type: "tool_call", id: "c1", name: "Read", input: { file_path: "/a" } } } }));
    a = foldAside(a, ev({ kind: "turn", seq: 8, event: { type: "tool_call", id: "x", name: "Bash", input: {} } }));
    a = foldAside(a, ev({ kind: "turn", seq: 7, event: { type: "tool_result", tool_use_id: "t1", name: "Bash", content: "ok", is_error: false } }));
    a = foldAside(a, ev({ kind: "delta", seq: 7, text: "Done." }));
    expect(a.tools!.map((t) => [t.name, t.summary, t.ok, t.textAt, t.children.length])).toEqual([["Bash", "ls -la", true, 9, 1]]);
    // The end keeps the live rows (their subagent children) when its text is the same.
    const end = foldAside(a, ev({ kind: "done", seq: 7, answer: "Looking. Done.", segs: [{ k: "tl", id: "t1", name: "Bash", input: {} }] }));
    expect(end.state).toBe("done");
    expect(end.tools![0].children).toHaveLength(1);
  });

  it("a host that sends only the end (the Mac) still gets the rows, from its kept segments", () => {
    const a: Aside = { chat: "c", seq: 3, thread: 1, question: "q", answer: "ab", state: "asking" };
    const segs = [{ k: "th", text: "hm" }, { k: "tx", n: 1 }, { k: "tl", id: "t", name: "Grep", input: { pattern: "x" }, result: { content: "no", is_error: true } }, { k: "tx", n: 1 }];
    const b = foldAside(a, ev({ kind: "done", seq: 3, answer: "ab", segs }));
    expect(b.tools!.map((t) => [t.name, t.ok, t.textAt])).toEqual([["Grep", false, 1]]);
    // Runs that do not add up to the answer: the calls go before the words (the window's own reading).
    expect(segsTools(segs, "abc").map((t) => t.textAt)).toEqual([0]);
    expect(segsTools("nope", "x")).toEqual([]);
  });

  it("the list's rows carry their calls into Earlier asides", () => {
    const past = pastAsides([{ question: "q", answer: "hi", thread: null, segs: [{ k: "tl", id: "t", name: "Read", input: { file_path: "/f" } }, { k: "tx", n: 2 }] }]);
    expect(past[0].tools!.map((t) => [t.name, t.summary, t.ok])).toEqual([["Read", "/f", null]]);
  });
});

describe("1201: the sheet draws them with the chat's tool box, and the chat's row under the answer", () => {
  let app: ReturnType<typeof mount> | null = null;
  afterEach(() => {
    if (app) unmount(app);
    app = null;
    document.body.innerHTML = "";
    localStorage.clear();
  });

  const toolBox = createRawSnippet((tools: () => ToolRow[], key: () => string, running: () => boolean) => ({
    render: () => `<div class="tb" data-key="${key()}" data-running="${running()}">${tools().map((t) => t.name).join(",")}</div>`,
  }));

  function sheet(aside: Aside, onask = vi.fn(async () => true), oncopy = vi.fn()) {
    const target = document.createElement("div");
    document.body.append(target);
    app = mount(AsideSheet, {
      target,
      props: { chat: "c1", title: "T", available: true, aside, past: [{ seq: 1, question: "old q", answer: "old a", thread: "Open card", tools: [{ id: "p", name: "Glob", summary: "*.ts", ok: true, children: [], textAt: 0 }] }], problem: null, onask, onstop: () => {}, oncopy, toolBox },
    });
    flushSync();
    return { target, onask, oncopy };
  }

  it("words, calls, words in order; a code block gets the chat's header and Copy", () => {
    const tools: ToolRow[] = [{ id: "t1", name: "Bash", summary: "ls", ok: true, children: [], textAt: 6 }];
    const { target } = sheet({ chat: "c1", seq: 4, thread: 1, question: "what?", answer: "First.\n\nRun:\n\n```sh\necho hi\n```", state: "done", tools });
    const card = target.querySelector(".as-card")!;
    const order = Array.from(card.querySelectorAll(".as-md, .tb")).map((n) => (n.classList.contains("tb") ? `tools:${n.textContent}` : "text"));
    expect(order).toEqual(["text", "tools:Bash", "text"]);
    expect(card.querySelector(".tb")!.getAttribute("data-running")).toBe("false");
    expect(card.querySelector(".code-box .code-head .code-copy")).not.toBeNull();
    // Earlier asides draw theirs too.
    expect(target.querySelector(".as-past .tb")!.textContent).toBe("Glob");
  });

  it("while it answers: calls show (running) and no dots once one has come", () => {
    const tools: ToolRow[] = [{ id: "t1", name: "Read", summary: "/a", ok: null, children: [], textAt: 0 }];
    const { target } = sheet({ chat: "c1", seq: 4, thread: 1, question: "q", answer: "", state: "asking", tools });
    expect(target.querySelector(".as-card .tb")!.getAttribute("data-running")).toBe("true");
    expect(target.querySelector(".as-thinking")).toBeNull();
    expect(target.querySelector(".as-card [aria-label^='More']")).toBeNull();
  });

  it("More: copy his question, edit it in the box, ask it again", async () => {
    const { target, onask, oncopy } = sheet({ chat: "c1", seq: 4, thread: 1, question: "why is the sky blue?", answer: "Rayleigh.", state: "done" });
    const more = () => target.querySelector<HTMLButtonElement>(".as-card [aria-label^='More']")!;
    const item = (w: string) => Array.from(target.querySelectorAll<HTMLButtonElement>(".as-card .as-mi")).find((b) => b.textContent!.includes(w))!;
    more().click();
    flushSync();
    expect(Array.from(target.querySelectorAll(".as-card .as-mi")).map((b) => b.textContent)).toEqual(["Copy your question", "Edit your question", "Ask again"]);
    item("Copy").click();
    expect(oncopy).toHaveBeenCalledWith("why is the sky blue?");
    item("Edit").click();
    flushSync();
    expect(target.querySelector<HTMLTextAreaElement>(".as-box")!.value).toBe("why is the sky blue?");
    expect(target.querySelector(".as-card .as-menu")).toBeNull();
    // Ask again keeps what he had typed in the box.
    const box = target.querySelector<HTMLTextAreaElement>(".as-box")!;
    box.value = "my draft";
    box.dispatchEvent(new Event("input"));
    flushSync();
    more().click();
    flushSync();
    item("Ask again").click();
    await vi.waitFor(() => expect(onask).toHaveBeenCalledWith("why is the sky blue?", false));
    await vi.waitFor(() => expect(box.value).toBe("my draft"));
  });
});
