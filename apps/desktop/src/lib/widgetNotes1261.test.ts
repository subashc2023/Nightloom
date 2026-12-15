/*
 * Item 1261: the engine note's email sentence (DRAFT_EMAIL_NOTE) teaches the shape `draftEmail.ts` reads — a block
 * written the way the note says is read whole as the 1259 card's draft (the Mac's and the phone's renderers both use `draftEmailTag`).
 */
import { describe, expect, it } from "vitest";
import promptSrc from "../../../../crates/nightloom-service/src/prompt.rs?raw";
import { Marked } from "marked";
import { draftEmailTag, type DraftEmail } from "./draftEmail";

const note = /pub const DRAFT_EMAIL_NOTE: &str = "([^\n]*)";/.exec(promptSrc)![1].replace(/\\"/g, '"');

describe("the email note (1261)", () => {
  it("names the tag, its fields and the version lines the parser reads", () => {
    expect(note).toContain('<draft-email to="…" cc="…" subject="…">');
    expect(note).toContain('<version label="…">');
    expect(note).toContain("</version>");
    expect(note).toContain("</draft-email>");
  });
  it("a block written as the note says is read whole as the card's draft", () => {
    const open = /<draft-email [^>]*>/
      .exec(note)![0]
      .replace('to="…"', 'to="a@b.org"')
      .replace('cc="…"', 'cc=""')
      .replace('subject="…"', 'subject="Hi"');
    const reply = `Here it is.\n\n${open}\n<version label="Short">\nHi,\n\nSee you then.\n</version>\n</draft-email>\n`;
    const tokens = new Marked().use(draftEmailTag).lexer(reply);
    const card = tokens.find((t) => t.type === "draftEmail") as unknown as { draft: DraftEmail } | undefined;
    expect(card).toBeDefined();
    expect(card!.draft.partial).toBeFalsy();
    expect(card!.draft.to).toBe("a@b.org");
    expect(card!.draft.subject).toBe("Hi");
    expect(card!.draft.versions.map((v) => v.label)).toEqual(["Short"]);
    expect(card!.draft.versions[0].body).toContain("See you then.");
  });
});
