// @vitest-environment happy-dom
/*
 * Item 1327 (his note line, LaTeX typed with no `$`, bold heading glued to its end): the bare-LaTeX offer leaves the
 * glued `**Heading:**` out of the formula, wraps the line as a `$$` block with the heading on its own line, and the
 * NOTE editor offers it (it only ever offered in the composer). Prose and existing maths are never offered.
 */
import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";
import { applyTypedMath, findTypedMath } from "./typedMath";
import NoteEditor from "./NoteEditor.svelte";
import { typedMathPrefs } from "./typedMathPrefs.svelte";

const F = String.raw`U_{human}=w_1 (\text{Homeostatic rewards}) + w_2 (\text{Priors/Belief Alignment}) + w_3(\text{Social/Identity Signifiers})`;
const HIS = `${F}**Homeostatic Rewards:**`;
const bare = (t: string) => findTypedMath(t).filter((s) => s.bare);

describe("1327: the glued heading", () => {
  it("his line: the formula alone, a display run, split", () => {
    const [s] = bare(HIS);
    expect(s.src).toBe(F);
    expect(s.display).toBe(true);
    expect(s.split).toBe(true);
    expect(applyTypedMath(HIS, [s]).text).toBe(`$$${F}$$\n**Homeostatic Rewards:**`);
  });
  it("the formula whole on its line is a display run, not split", () => {
    const [s] = bare(F);
    expect(s.display).toBe(true);
    expect(s.split).toBeFalsy();
    expect(applyTypedMath(F, [s]).text).toBe(`$$${F}$$`);
  });
  it("an inline run with bold after it is wrapped inline, not split", () => {
    const t = String.raw`so \alpha_{1}**strong** holds`;
    const [s] = bare(t);
    expect(s.display).toBe(false);
    expect(applyTypedMath(t, [s]).text).toBe(String.raw`so $\alpha_{1}$**strong** holds`);
  });
  it("bold prose is not offered", () => {
    expect(bare("**Homeostatic Rewards:** and **more**")).toEqual([]);
  });
  it("code, existing maths, links and prose are never offered", () => {
    for (const t of [
      String.raw`\`U_{human}=\text{x}\``,
      "```\nx_{1}=\\alpha\n```",
      String.raw`$x_{1}=\alpha$`,
      "$$\nx_{1}=\\alpha\n$$",
      "see https://a.b/c_{d}",
      "plain prose with **bold** and snake_case_words",
    ])
      expect(bare(t)).toEqual([]);
  });
});

let mounted: Record<string, unknown>[] = [];
afterEach(() => {
  for (const m of mounted) void unmount(m);
  mounted = [];
  document.body.innerHTML = "";
});

function mountNote(initial: string, key: string): { get: () => string } {
  const host = document.createElement("div");
  document.body.appendChild(host);
  let value = initial;
  mounted.push(
    mount(NoteEditor, {
      target: host,
      props: {
        get value() {
          return value;
        },
        set value(v: string) {
          value = v;
        },
        historyKey: key,
      },
    }) as Record<string, unknown>,
  );
  return { get: () => value };
}

describe("1327: the note editor offers it", () => {
  it("shows the bar after the pause, and Wrap puts the heading on its own line", async () => {
    typedMathPrefs.on = true;
    const n = mountNote(HIS, "n1327");
    await tick();
    await new Promise((r) => setTimeout(r, 750));
    flushSync();
    const bar = document.querySelector(".tm-bar");
    expect(bar).not.toBeNull();
    expect(bar!.textContent).toContain("Wrap as maths");
    (document.querySelector(".tm-use") as HTMLButtonElement).click();
    await tick();
    expect(n.get()).toBe(`$$${F}$$\n**Homeostatic Rewards:**`);
    expect(document.querySelector(".tm-bar")).toBeNull();
  });
  it("offers nothing for prose or typed-words maths (a note is prose)", async () => {
    typedMathPrefs.on = true;
    mountNote("the variance is s squared and x^2 here, so a + b", "n1327b");
    await tick();
    await new Promise((r) => setTimeout(r, 750));
    flushSync();
    expect(document.querySelector(".tm-bar")).toBeNull();
  });
});
