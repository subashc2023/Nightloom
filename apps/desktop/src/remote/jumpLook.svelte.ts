/**
 * Item 1239b (blocker 2613): which jump-to-latest button the phone draws — a
 * design round's switch, set by the harness's tabs. "none" is today (no
 * button). He picked A on 2026-12-10 (blocker 2613): the Mac's centred ⌄.
 */
export type JumpLook = "none" | "A" | "B" | "C";
export const jumpLook = $state<{ at: JumpLook }>({ at: "A" });
