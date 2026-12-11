/**
 * Item 1239b (blocker 2613): which jump-to-latest button the phone draws — a
 * design round's switch, set by the harness's tabs. "none" is today (no
 * button). Once he picks one, it is hardcoded and this switch goes.
 */
export type JumpLook = "none" | "A" | "B" | "C";
export const jumpLook = $state<{ at: JumpLook }>({ at: "none" });
