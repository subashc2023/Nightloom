import { describe, expect, it } from "vitest";
import { inPlaceVersions, replacesInPlace, versionAttachments, versionText } from "./inPlaceEdit";
import type { SessionEvent } from "./types";

// Item 1117 (his report 2026-12-03): Stop before any output, edit, send —
// no fork and no "Make main"; the message is replaced in place with ‹ n/N ›.
// His answer on blocker 2446: only reply text counts as output — thinking,
// tool calls and file edits do not; once reply text streams, it forks.

const at = (m: number) => `2026-12-03T10:${String(m).padStart(2, "0")}:00Z`;
const user = (text: string, m: number): SessionEvent => ({ event: "user_message", text, at: at(m) }) as SessionEvent;
const reply = (blocks: unknown[]): SessionEvent =>
  ({ event: "assistant_message", model: "m", blocks, stop_reason: null, usage: { input_tokens: 0, output_tokens: 0 }, at: at(59) }) as SessionEvent;
const created: SessionEvent = { event: "session_created", id: "c", at: at(0) } as SessionEvent;
const answered = [created, user("q", 1), reply([{ type: "text", text: "answer" }])];

describe("1117 — which edits replace in place", () => {
  it("Stop before the first token: nothing after the message at all", () => {
    expect(replacesInPlace([...answered, user("p", 2)], 3)).toBe(true);
  });
  it("Stop with an empty reply logged", () => {
    expect(replacesInPlace([...answered, user("p", 2), reply([])], 3)).toBe(true);
  });
  it("Stop during thinking only: thinking is no output", () => {
    const ev = [...answered, user("p", 2), reply([{ type: "thinking", text: "hmm" }, { type: "text", text: "  \n" }])];
    expect(replacesInPlace(ev, 3)).toBe(true);
  });
  it("an error before output (a reply with no blocks, or only metadata lines)", () => {
    const ev = [...answered, user("p", 2), { event: "agent_session", agent: "claude-code", id: "x", at: at(3) } as SessionEvent, reply([])];
    expect(replacesInPlace(ev, 3)).toBe(true);
  });
  it("Stop at a tool's approval card: the call never ran (error result or none)", () => {
    const use = { type: "tool_use", id: "t1", name: "Bash", input: {} };
    expect(replacesInPlace([...answered, user("p", 2), reply([use])], 3)).toBe(true);
    const refused = { event: "tool_result", tool_use_id: "t1", name: "Bash", content: "stopped", is_error: true, at: at(3) } as SessionEvent;
    expect(replacesInPlace([...answered, user("p", 2), reply([use]), refused], 3)).toBe(true);
  });
  it("tool calls and file edits that ran are not reply text: still in place (his answer on blocker 2446)", () => {
    const use = { type: "tool_use", id: "t1", name: "Edit", input: {} };
    const ran = { event: "tool_result", tool_use_id: "t1", name: "Edit", content: "edited", at: at(3) } as SessionEvent;
    expect(replacesInPlace([...answered, user("p", 2), reply([{ type: "thinking", text: "…" }, use]), ran, reply([{ type: "thinking", text: "next" }])], 3)).toBe(true);
    const inBlock = reply([use, { type: "tool_result", tool_use_id: "t1", name: "Edit", content: "edited" }]);
    expect(replacesInPlace([...answered, user("p", 2), inBlock], 3)).toBe(true);
  });
  it("reply text after tool calls is output: the fork stays", () => {
    const use = { type: "tool_use", id: "t1", name: "Read", input: {} };
    const ran = { event: "tool_result", tool_use_id: "t1", name: "Read", content: "file", at: at(3) } as SessionEvent;
    expect(replacesInPlace([...answered, user("p", 2), reply([use]), ran, reply([{ type: "text", text: "So the" }])], 3)).toBe(false);
  });
  it("partial reply text is output: the fork stays (blocker 2446)", () => {
    expect(replacesInPlace([...answered, user("p", 2), reply([{ type: "text", text: "The mid" }])], 3)).toBe(false);
  });
  it("an earlier message (a later one of his follows) always forks", () => {
    expect(replacesInPlace([...answered, user("p", 2), user("more", 3)], 3)).toBe(false);
    expect(replacesInPlace(answered, 1)).toBe(false);
  });
  it("a compaction or hand-off after it is output", () => {
    const ev = [...answered, user("p", 2), { event: "compaction", at: at(4) } as unknown as SessionEvent];
    expect(replacesInPlace(ev, 3)).toBe(false);
  });
  it("only a live user message qualifies", () => {
    expect(replacesInPlace(answered, 2)).toBe(false);
    const rewound = [...answered, user("p", 2), { event: "rewind", to: 3, at: at(5) } as SessionEvent];
    expect(replacesInPlace(rewound, 3)).toBe(false);
  });
});

describe("1117 — the versions of a message replaced in place", () => {
  // p (stopped) → rewind to 3 → p2 (stopped) → rewind to 6 → p3 (answered)
  const chain: SessionEvent[] = [
    ...answered,
    { ...user("p", 2), images: [{ media_type: "image/png", data: "AA" }] } as SessionEvent,
    reply([{ type: "thinking", text: "…" }]),
    { event: "rewind", to: 3, at: at(5) } as SessionEvent,
    user("p2", 6),
    { event: "rewind", to: 6, at: at(7) } as SessionEvent,
    user("p3", 8),
    reply([{ type: "text", text: "done" }]),
  ];
  it("oldest first, ending with the live one", () => {
    expect(inPlaceVersions(chain, 8)).toEqual([3, 6, 8]);
    expect(inPlaceVersions(chain, 3)).toBeNull();
    expect(versionText(chain, 3)).toBe("p");
    expect(versionAttachments(chain, 3).images).toHaveLength(1);
    expect(versionAttachments(chain, 8)).toEqual({ images: [], documents: [] });
  });
  it("a message that replaced nothing has none", () => {
    expect(inPlaceVersions(answered, 1)).toBeNull();
  });
  it("a rewind over output is not a version (Rewind after an answer)", () => {
    const ev = [...answered, user("p", 2), reply([{ type: "text", text: "half" }]), { event: "rewind", to: 3, at: at(5) } as SessionEvent, user("p2", 6)];
    expect(inPlaceVersions(ev, 6)).toBeNull();
  });
  it("a lifted rewind (Undo) is not a version", () => {
    const ev = [...answered, user("p", 2), { event: "rewind", to: 3, at: at(5) } as SessionEvent, { event: "unrewind", of: 4, at: at(6) } as SessionEvent, user("p2", 7)];
    expect(inPlaceVersions(ev, 7)).toBeNull();
  });
  it("a rewind further back than one message is not a version", () => {
    const ev = [...answered, user("p", 2), { event: "rewind", to: 1, at: at(5) } as SessionEvent, user("p2", 6)];
    expect(inPlaceVersions(ev, 6)).toBeNull();
  });
});
