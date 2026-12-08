// @vitest-environment happy-dom
/*
 * Item 1205 (his words: "Rewind doesn't remove an askuserquesiton that's happened since"; of a second rewind:
 * "i rewinded again and now ask user question is showing up twice"). His chat (2026-12-06, 2:38 PM): replies 53
 * and 55 asked the same Pensive question; he answered 55 ("Yes, open it now"), later rewound to his answer, and
 * the question came back as the live "Claude asks · needs you" card under "7 messages rewound" while 53's closed
 * copy still sat above. A rewind (or Remove) whose dropped turns follow a question no longer brings it back as the
 * live card nor counts it as waiting on him — main chat, asides, the phone; the reply's box keeps it, closed.
 */
import { afterEach, describe, expect, it, vi } from "vitest";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => {
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

const { pendingAsk, droppedSinceLastWord } = await import("./askTag");
const { askBoxState, askSettled, ASK_CLOSED_REWOUND, ASK_OPEN_NOTE } = await import("./askSettled");
const { renderReply } = await import("./markdown");
const { asidePendingAsk, asideAskRewound } = await import("./asideTranscript");
const { rewindAside, restoreAsideTurns } = await import("./state/asides.svelte");
const { serializeAsides, loadAsides } = await import("./asides");

const at = "2026-12-06T22:00:00Z";
const Q = "Should I open a separate browser window now so you can log into Pensive?";
const ASK = `All four answer keys are written.\n\n<ask>\n${Q}\n- Yes, open it now\n- Later, after the prereq check\n</ask>`;
const user = (text: string) => ({ event: "user_message", text, at });
const reply = (text: string) => ({ event: "assistant_message", blocks: [{ type: "text", text }], at });
const tool = () => ({ event: "assistant_message", blocks: [{ type: "tool_use", id: "t", name: "Bash", input: {} }], at });

describe("item 1205: the main chat's question after a rewind", () => {
  // 0 his ask, 1 the question, 2 his answer, 3 a later reply that asks again, 4 his next message
  const base = [user("make the keys"), reply(ASK), user("Yes, open it now"), reply(ASK.replace("All four", "The window is open. All four")), user("Wait did it work")];

  it("without a rewind his answer answered it, and the newest question waits", () => {
    expect(pendingAsk(base.slice(0, 2) as never)?.index).toBe(1);
    expect(pendingAsk(base.slice(0, 3) as never)).toBeNull();
    expect(pendingAsk(base.slice(0, 4) as never)?.index).toBe(3);
  });

  it("a rewind of his answer does not bring the question back as the live card", () => {
    // His answer (2) rewound: reply 1's question is not the live card again (before: it was, item 1154's rule).
    const ev = [...base, { event: "rewind", to: 2, at }, { event: "agent_session", agent: "claude-code", id: "x", at }];
    expect(pendingAsk(ev as never)).toBeNull();
    expect(droppedSinceLastWord(ev as never)).toBe(true);
    // His last message (4) rewound: reply 3's question is not the live card either.
    const ev2 = [...base, { event: "rewind", to: 4, at }];
    expect(pendingAsk(ev2 as never)).toBeNull();
    // Only the later question (3) rewound: his answer 2 is live and answers 1, as before.
    const ev3 = [...base.slice(0, 4), { event: "rewind", to: 3, at }];
    expect(pendingAsk(ev3 as never)).toBeNull();
  });

  it("his chat's shape: two rewinds, the same question asked twice — no live card", () => {
    const ev = [
      user("go"), reply(ASK.replace("All four", "HW8 is done.")), reply(ASK), user("Yes, open it now"), tool(), reply(`Open.\n\n<ask>\nLogged in?\n- Yes\n- No\n</ask>`),
      user("Wait did it work"), reply("Retrying."), { event: "rewind", to: 6, at }, { event: "rewind", to: 3, at },
    ];
    expect(pendingAsk(ev as never)).toBeNull();
  });

  it("a rewind that leaves nothing dropped after the question keeps it (Undo lifts the rewind)", () => {
    const ev = [...base.slice(0, 4), { event: "rewind", to: 3, at }, { event: "unrewind", of: 4, at }];
    expect(pendingAsk(ev as never)?.index).toBe(3);
    expect(droppedSinceLastWord(ev as never)).toBe(false);
  });

  it("a reply with a question that he removed is not the live card, nor the earlier one", () => {
    const ev = [...base.slice(0, 2), reply(ASK), { event: "elide", targets: [2], at }];
    expect(pendingAsk(ev as never)).toBeNull();
    const back = [...ev, { event: "unelide", targets: [2], at }];
    expect(pendingAsk(back as never)?.index).toBe(2);
  });

  it("a later message he sends answers it as before", () => {
    const ev = [...base.slice(0, 4), { event: "rewind", to: 3, at }, user("Actually, later")];
    expect(pendingAsk(ev as never)).toBeNull();
    const ev2 = [...ev, reply(ASK)];
    expect(pendingAsk(ev2 as never)?.index).toBe(6);
  });
});

describe("item 1205: the reply's box after a rewind is the closed card, saying so", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  it("askBoxState: rewound after → closed with the rewound note; otherwise open as before", () => {
    expect(askBoxState({ said: null, last: true, cardDrawn: false, laterWords: false, rewoundAfter: true })).toEqual({ state: "closed", note: ASK_CLOSED_REWOUND });
    expect(askBoxState({ said: null, last: true, cardDrawn: false, laterWords: false })).toEqual({ state: "open", note: ASK_OPEN_NOTE });
  });

  function draw(after: "rewound" | "none" | "aside") {
    const host = document.createElement("div");
    host.className = "transcript";
    if (after === "aside") host.dataset.askRewound = "";
    const md = document.createElement("div");
    md.className = "markdown";
    md.innerHTML = renderReply(ASK);
    host.appendChild(md);
    if (after === "rewound") {
      const line = document.createElement("div");
      line.className = "rewound";
      line.textContent = "7 messages rewound";
      host.appendChild(line);
    }
    document.body.appendChild(host);
    const act = askSettled(md);
    const box = md.querySelector<HTMLElement>(".nl-ask")!;
    return { box, act };
  }

  it("a '7 messages rewound' line after the box: closed, with the rewound note", () => {
    const { box, act } = draw("rewound");
    expect(box.dataset.state).toBe("closed");
    expect(box.dataset.note).toBe(ASK_CLOSED_REWOUND);
    act.destroy?.();
  });

  it("an aside's transcript marked rewound: the same closed card", () => {
    const { box, act } = draw("aside");
    expect(box.dataset.state).toBe("closed");
    expect(box.dataset.note).toBe(ASK_CLOSED_REWOUND);
    act.destroy?.();
  });

  it("no rewind: open, as before", () => {
    const { box, act } = draw("none");
    expect(box.dataset.state).toBe("open");
    act.destroy?.();
  });
});

describe("item 1205: an aside's question after a rewind (asides mirror the main chat)", () => {
  const turn = (seq: number, question: string, answer: string) => ({ seq, question, partial: answer, answer, error: null, cancelled: false, cacheRead: 0, startedAt: seq });
  const mk = () =>
    ({
      id: 1205,
      uid: "uid-1205",
      quote: null,
      draft: false,
      anchor: null,
      turns: [turn(1, "make the keys", ASK), turn(2, "Yes, open it now", "Opened.")],
    }) as never as import("./state/asides.svelte").Aside;

  it("rewinding his answer: no live card, nothing waiting; a new exchange or Undo lifts it", () => {
    const a = mk();
    expect(asidePendingAsk(a)).toBeNull();
    const gone = rewindAside(a, 1, false);
    expect(gone).toHaveLength(1);
    expect(asideAskRewound(a)).toBe(true);
    expect(asidePendingAsk(a)).toBeNull();
    // Undo puts the exchange back: answered, as before.
    expect(restoreAsideTurns(a, 1, gone)).toBe(true);
    expect(asideAskRewound(a)).toBe(false);
    // A new exchange that ends on a question: that one waits.
    a.turns.push(turn(3, "and?", ASK));
    expect(asidePendingAsk(a)?.ask.question).toBe(Q);
  });

  it("the settled state survives a relaunch (written with the thread)", () => {
    const a = mk();
    rewindAside(a, 1, false);
    const raw = serializeAsides(new Map([["chat-1205", [a]]]));
    const back = loadAsides({ getItem: () => raw }).get("chat-1205")![0]!;
    expect(back.rewoundAt).toBe(1);
    expect(asidePendingAsk(back)).toBeNull();
  });
});
