import { describe, expect, it } from "vitest";
import { renderMarkdown, renderReply } from "./markdown";
import { CONTINUE_LABEL } from "./continueTag";

/*
 * Nightshift item 1312 (from 1287, his words: "it's talking about me in the third person"): a reply's
 * `<continue-later>` line is drawn as a labelled note to the model's later run. 1287 drew it on the Mac
 * (`renderReply`), but every phone reply — the Mac's phone page and the Away server's — renders through
 * `renderMarkdown`'s phone instance, which still showed the bare words.
 */
const REPLY = 'Stopping here.\n\n<continue-later at="+80m">pick up the eval at run 4</continue-later>\n';

describe("1312: the phone draws <continue-later> as the Mac does", () => {
  it("the phone's replies show the labelled note, never the bare words alone", () => {
    const html = renderMarkdown(REPLY, { localImagesAsText: true });
    expect(html).toContain('class="continue-note"');
    expect(html).toContain(`${CONTINUE_LABEL} · in 80 min`);
    expect(html).toContain("pick up the eval at run 4");
  });

  it("the same as the Mac's reply", () => {
    const mac = renderReply(REPLY);
    expect(mac).toContain('class="continue-note"');
  });

  it("an example in a code block stays text", () => {
    const html = renderMarkdown("```\n<continue-later>x</continue-later>\n```", { localImagesAsText: true });
    expect(html).not.toContain('class="continue-note"');
  });

  it("the phone page carries the note's looks (it loads no app.css)", async () => {
    const main = (await import("../remote/main.ts?raw")).default as string;
    expect(main).toContain('import "./continueNote1312.css"');
  });
});
