// @vitest-environment happy-dom
/*
 * Item 1154 (his words: "why does the question keep reverting to the odl version"). Two halves:
 *   1. the cause in his chat (log 85808240…, 2026-12-04 12:00 AM): he rewound his answer to edit it — the log's
 *      last reply was the rewound one (a tool call), so `pendingAsk` found no question, the card was not drawn,
 *      and the reply's own box drew its open state. `pendingAsk` now reads the live log.
 *   2. every path that drew the old box (open: no card drawn — a chat finishing its turn, another pane, Home's
 *      strip; closed: a question passed by) now holds the one question card; the old box's parts are hidden
 *      and its old line ("Pick an answer, then Send ↵ …") is gone from the source.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync } from "svelte";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { pendingAsk } from "./askTag";
import { askInStrip, askSettled, ASK_ANSWER_EVENT, ASK_DISMISS_EVENT, type AskAnswerDetail } from "./askSettled";
import { renderReply } from "./markdown";

const Q = "What time tomorrow do you want to start the mixed review?";
const REPLY = `Good chunk tonight.\n\n<ask>\n${Q}\n- Around 9 AM\n- Earlier, around 8 AM\n</ask>`;

describe("item 1154: pendingAsk reads the live log", () => {
  const at = "2026-12-04T08:00:00Z";
  const ev = [
    { event: "user_message", text: "diagnostic answers", at },
    { event: "assistant_message", blocks: [{ type: "text", text: REPLY }], at },
    { event: "user_message", text: "And Ill take the test thing in the morning", at },
    { event: "assistant_message", blocks: [{ type: "tool_use", id: "t1", name: "Bash", input: {} }], at },
    { event: "tool_result", tool_use_id: "t1", name: "Bash", content: "1", is_error: false, at },
    { event: "rewind", to: 2, at },
    { event: "agent_session", agent: "claude-code", id: "x", at },
  ];
  // ~~"a rewind back to the question: the question is pending (the card is drawn)"~~ — reversed 2026-12-07 by item
  // 1205 (his words: "Rewind doesn't remove an askuserquesiton that's happened since"): his rewound answer is back
  // in his box, so the question is not the live card again; the reply's box holds the same Jarvis card, closed
  // (rewindAsk1205.dom.test.ts). 1154's point — never the old-looking box — stands (the tests below).
  it("a rewind back to the question: not pending (item 1205) — the reply's box keeps it as the card, closed", () => {
    expect(pendingAsk(ev as never)).toBeNull();
  });
  it("without the rewind his message answered it", () => {
    expect(pendingAsk(ev.slice(0, 5) as never)).toBeNull();
  });
  it("a reply with no words after the question (a tool call alone) does not hide it", () => {
    const tail = [ev[0], ev[1], ev[3]];
    expect(pendingAsk(tail as never)?.index).toBe(1);
  });
});

function draw(kind: "transcript" | "strip") {
  const host = document.createElement("div");
  if (kind === "transcript") host.className = "transcript";
  const md = document.createElement("div");
  md.className = "markdown";
  md.innerHTML = renderReply(REPLY);
  host.appendChild(md);
  document.body.appendChild(host);
  const sent: AskAnswerDetail[] = [];
  let dismissed = 0;
  host.addEventListener(ASK_ANSWER_EVENT, (e) => {
    e.preventDefault();
    sent.push((e as CustomEvent<AskAnswerDetail>).detail);
  });
  host.addEventListener(ASK_DISMISS_EVENT, (e) => {
    e.preventDefault();
    dismissed++;
  });
  const action = kind === "transcript" ? askSettled(md) : askInStrip(md, false);
  flushSync();
  const b = md.querySelector<HTMLElement>(".nl-ask")!;
  return { b, sent, dismissed: () => dismissed, action };
}

afterEach(() => {
  document.body.innerHTML = "";
});

for (const kind of ["transcript", "strip"] as const) {
  describe(`item 1154: an open box holds the one question card (${kind})`, () => {
    it("the card is mounted in it; the box is marked so its old parts are not drawn", () => {
      const { b, action } = draw(kind);
      expect(b.dataset.state).toBe("open");
      expect(b.dataset.card).toBe("1");
      const card = b.querySelector(".nl-ask-card .turn-ask");
      expect(card).not.toBeNull();
      // The Jarvis card's parts: its header, radio rows, inline Other, amber Send.
      expect(card!.textContent?.toLowerCase()).toContain("needs you");
      expect(card!.querySelectorAll(".aq-opt").length).toBeGreaterThanOrEqual(2);
      expect(card!.querySelector("textarea.aq-otherin")).not.toBeNull();
      expect(card!.querySelector(".ta-send")).not.toBeNull();
      // The old line is nowhere in the card or its note.
      expect(b.textContent).not.toContain("Pick an answer, then Send");
      action.destroy();
    });

    it("the card's Send answers through the box's event (the host sends his next message)", () => {
      const { b, sent, action } = draw(kind);
      b.querySelectorAll<HTMLElement>(".nl-ask-card .aq-opt:not(.aq-other)")[1]!.click();
      flushSync();
      b.querySelector<HTMLButtonElement>(".nl-ask-card .ta-send")!.click();
      expect(sent.map((s) => s.answer)).toEqual(["Earlier, around 8 AM"]);
      expect(sent[0].ask.question).toBe(Q);
      action.destroy();
    });

    it("the card's X dismisses through the box's event", () => {
      const { b, dismissed, action } = draw(kind);
      b.querySelector<HTMLButtonElement>(".nl-ask-card .ta-x")!.click();
      expect(dismissed()).toBe(1);
      expect(b.dataset.dismissed).toBe("1");
      action.destroy();
    });

    it("the action ending takes the card away", () => {
      const { b, action } = draw(kind);
      action.destroy();
      expect(b.querySelector(".nl-ask-card")).toBeNull();
    });
  });
}

describe("item 1154: the old box's words are gone from every renderer", () => {
  function files(dir: string): string[] {
    const out: string[] = [];
    for (const n of readdirSync(dir)) {
      const p = join(dir, n);
      if (statSync(p).isDirectory()) out.push(...files(p));
      else if (/\.(ts|svelte|css|html|js)$/.test(n) && !/\.test\./.test(n)) out.push(p);
    }
    return out;
  }
  it("no source draws 'Pick an answer, then Send ↵ (or Enter)'", () => {
    const root = join(__dirname, "..");
    const hits = files(root).filter((f) => readFileSync(f, "utf8").includes("Pick an answer, then Send ↵ (or Enter)") && !/askSettled\.ts$/.test(f));
    expect(hits).toEqual([]);
    // askSettled keeps it only struck through in a comment.
    const src = readFileSync(join(root, "lib", "askSettled.ts"), "utf8");
    expect(src).not.toMatch(/=\s*"Pick an answer, then Send/);
  });
  it("an open box's head ('Question for you' / 'Waiting on you') is never drawn beside the card", () => {
    const css = readFileSync(join(__dirname, "..", "app.css"), "utf8");
    expect(css).toMatch(/\.nl-ask\[data-card\]:not\(\[data-dismissed\]\) > :not\(\.nl-ask-card\)/);
    expect(css).toMatch(/\.nl-ask\[data-card\]::after/);
  });
});
