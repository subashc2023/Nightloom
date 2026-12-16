// @vitest-environment happy-dom
// The full review of 2026-12-16, should-fix 4: back from an earlier aside's Changes, the aside sheet is as he left it.
// The sheet is drawn afresh on return (the Changes sheet replaced it), so the earlier aside he opened must stay open —
// its fold is kept, not the component's own. (The scroll itself is measured in WebKit: fr-phone-harness, the report.)
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import AsideSheet from "./AsideSheet.svelte";

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const past = Array.from({ length: 4 }, (_, i) => ({ seq: null, question: `fix lab ${i}`, answer: `done ${i}`, thread: "Closed thread" }));
function sheet() {
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(AsideSheet, { target, props: { chat: "c-back", title: "T", available: true, aside: null, past, problem: null, onask: vi.fn(async () => true), onstop: () => {}, oncopy: () => {} } });
  flushSync();
  return target;
}
const folds = (t: HTMLElement) => [...t.querySelectorAll<HTMLDetailsElement>(".as-past > details")];

describe("full review should-fix 4: the aside sheet keeps its place across an aside's Changes", () => {
  it("an earlier aside he opened is still open when the sheet is drawn again", () => {
    let t = sheet();
    const d = folds(t)[2]!;
    d.open = true;
    d.dispatchEvent(new Event("toggle"));
    unmount(app!);
    app = null;
    t = sheet();
    expect(folds(t).map((x) => x.open)).toEqual([false, false, true, false]);
  });
});
