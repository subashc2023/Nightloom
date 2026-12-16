/**
 * Item 1285 on the phone: what a live reply (the chat's, or an aside's answer) waits on when that is a background
 * command — the Mac's `commandWait` over the phone's own call rows (`ToolRow.waitIn` / `waitOut`, kept by
 * `foldTurnEvent`). Only a background step: a call still running shows as its running row already.
 */
import { commandWait, seenAt, type CommandWait, type WaitSeg } from "../lib/commandWait";
import type { ToolRow } from "./client";

export function phoneBgWait(tools: readonly ToolRow[], now: number, seen: (id: string, now: number) => number = seenAt): CommandWait | null {
  const segs: WaitSeg[] = tools.map((t) => ({
    kind: "tool",
    call: {
      id: t.id,
      name: t.name,
      input: t.waitIn ?? t.input ?? {},
      result: t.ok === null ? null : { content: t.waitOut ?? "", is_error: !t.ok },
    },
  }));
  const w = commandWait(segs, now, seen);
  return w?.background ? w : null;
}

/** A signature that moves whenever the reply grows (words, a call, a result): the 3 s quiet rule's clock. */
export function liveGrowth(text: string, tools: readonly ToolRow[] | undefined): string {
  const t = tools ?? [];
  return `${text.length}:${t.length}:${t.filter((x) => x.ok !== null).length}`;
}
