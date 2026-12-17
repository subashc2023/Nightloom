import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { replyStop, transcriptRows } from "./client";
import { REFUSED_LINE, STOPPED_BEFORE_REPLY } from "../lib/replyFooter";
import type { SessionEvent } from "../lib/types";

// Item 1331: the phone's main chat says how a reply ended — the Mac footer's words, the aside sheet's look.
const at = "2026-12-17T08:00:00Z";
const reply = (text: string, stop: string | null): SessionEvent =>
  ({
    event: "assistant_message",
    model: "claude-opus-5-5",
    blocks: [{ type: "text", text }],
    stop_reason: stop,
    usage: { input_tokens: 10, output_tokens: 5 },
    at,
  }) as SessionEvent;
const noteOf = (stop: string | null, text = "Half a repl") => {
  const events: SessionEvent[] = [{ event: "session_created", id: "c", at } as SessionEvent, { event: "user_message", text: "hi", at } as SessionEvent, reply(text, stop)];
  const row = transcriptRows(events).find((r) => r.kind === "assistant")!;
  return replyStop(events, row);
};

describe("replyStop (item 1331)", () => {
  it("says a token-capped reply was cut off, in the aside's words", () => {
    expect(noteOf("cut off: max_output_tokens")).toBe("cut off · max_output_tokens");
  });
  it("says a reply the classifier stopped was refused", () => {
    expect(noteOf(`error: ${REFUSED_LINE}`)).toBe(REFUSED_LINE);
  });
  it("says a reply he stopped was stopped", () => {
    expect(noteOf("stopped")).toBe("stopped before a reply");
  });
  it("says nothing for a normal end", () => {
    expect(noteOf("end_turn")).toBeNull();
    expect(noteOf(null)).toBeNull();
  });
  it("says nothing under Nightloom's stand-in, whose text already says why (as on the Mac)", () => {
    expect(noteOf("stopped", STOPPED_BEFORE_REPLY)).toBeNull();
  });
  it("reads the reply's last stop reason, not an earlier step's", () => {
    const events: SessionEvent[] = [
      { event: "session_created", id: "c", at } as SessionEvent,
      { event: "user_message", text: "hi", at } as SessionEvent,
      reply("step one", "tool_use"),
      reply("then cut", "cut off: the connection dropped"),
    ];
    const rows = transcriptRows(events).filter((r) => r.kind === "assistant");
    expect(rows.map((r) => replyStop(events, r)).filter(Boolean)).toEqual(["cut off · the connection dropped"]);
  });
  it("is drawn under both kinds of phone reply", () => {
    const src = readFileSync(new URL("./Remote.svelte", import.meta.url), "utf8");
    expect(src.match(/replyStop\(events, r\)/g)?.length).toBe(2);
    expect(src).toContain('class="reply-cut" data-reply-cut');
  });
});
