// @vitest-environment happy-dom
/*
 * Item 1259: the `<draft-email>` tag — whole, in versions, as text in a code fence, and while it streams in (a
 * half-written tag is a "writing" card, never raw markup or a stray attribute in the body). Mac and phone renderers.
 */
import { describe, expect, it } from "vitest";
import { draftFromEl, draftKey, parseDraft, partialDraft, type DraftEmail } from "./draftEmail";
import { renderMarkdown, renderReply } from "./markdown";
import { addressList, composeItem, gmailComposeUrl, newMailAct, pruneKept, KEEP_MS } from "./draftEmailState.svelte";

const WHOLE = `Here it is.

<draft-email to="stuart.r@uw.edu" cc="priya.s@uw.edu" subject="Harness results for Thursday">
<version label="Direct">
Hi Stuart,

Numbers below.
</version>
<version label="Warmer">
Hi Stuart — thanks again!
</version>
</draft-email>

Nothing goes until you press Send.`;

function placeholder(html: string): DraftEmail | null {
  const box = document.createElement("div");
  box.innerHTML = html;
  const el = box.querySelector(".md-draft-email");
  return el ? draftFromEl(el) : null;
}

describe("the draft-email tag (1259)", () => {
  it("is one placeholder holding the draft, never raw tags, in the Mac's reply and the phone's", () => {
    for (const html of [renderReply(WHOLE), renderMarkdown(WHOLE, { breaks: true, localImagesAsText: true })]) {
      expect(html).not.toContain("&lt;draft-email");
      expect(html).not.toContain("<version");
      const d = placeholder(html)!;
      expect(d.to).toBe("stuart.r@uw.edu");
      expect(d.cc).toBe("priya.s@uw.edu");
      expect(d.subject).toBe("Harness results for Thursday");
      expect(d.versions.map((v) => v.label)).toEqual(["Direct", "Warmer"]);
      expect(d.versions[0].body).toBe("Hi Stuart,\n\nNumbers below.");
      expect(d.partial).toBeUndefined();
      // The plain words stay inside for a surface that mounts no card.
      expect(html).toContain("Subject: Harness results for Thursday");
      expect(html).toContain("Nothing goes until you press Send.");
    }
  });

  it("with no version is one Draft; a from address is kept", () => {
    // (Words first: happy-dom's DOMPurify drops a document's first element; WebKit does not.)
    const d = placeholder(renderReply(`Here:\n\n<draft-email to="a@b.co" from="me@uci.edu">\nHello\n</draft-email>`))!;
    expect(d.versions).toEqual([{ label: "Draft", body: "Hello" }]);
    expect(d.from).toBe("me@uci.edu");
  });

  it("in a code fence is text", () => {
    const html = renderReply("```\n<draft-email to=\"a@b.co\">\nHello\n</draft-email>\n```");
    expect(html).not.toContain("md-draft-email");
    expect(html).toContain("&lt;draft-email");
  });

  it("while streaming: a half-written opening line shows only the attributes already closed, and no body", () => {
    const d = partialDraft(`<draft-email to="stuart.r@uw.edu" subject="Harn`)!;
    expect(d.partial).toBe(true);
    expect(d.to).toBe("stuart.r@uw.edu");
    expect(d.subject).toBe("");
    expect(d.versions).toEqual([{ label: "Draft", body: "" }]);
  });

  it("while streaming: the version being written shows as far as it came, a half closing tag dropped", () => {
    const d = partialDraft(`<draft-email to="a@b.co" subject="S">\n<version label="Direct">\nHi,\nall done\n</version>\n<version label="Warmer">\nHello there\n</vers`)!;
    expect(d.partial).toBe(true);
    expect(d.versions).toEqual([
      { label: "Direct", body: "Hi,\nall done" },
      { label: "Warmer", body: "Hello there" },
    ]);
    // Rendered: a "writing" placeholder, never the tag's text.
    const html = renderReply(`Here:\n\n<draft-email to="a@b.co" subject="S">\n<version label="Direct">\nHi`);
    expect(html).toContain("data-draft-partial");
    expect(html).not.toContain("&lt;draft-email");
    expect(html).not.toContain("&lt;version");
    expect(placeholder(html)!.versions[0].body).toBe("Hi");
  });

  it("keeps its key across the stream's end (his edits are by the whole draft's words)", () => {
    const whole = parseDraft(` to="a@b.co"`, `<version label="A">\nHi\n</version>`);
    const again = parseDraft(` to="a@b.co"`, `<version label="A">\nHi\n</version>`);
    expect(draftKey(whole)).toBe(draftKey(again));
    expect(draftKey(whole)).not.toBe(draftKey(parseDraft(` to="a@b.co"`, `<version label="A">\nHi!\n</version>`)));
  });
});

describe("the card's plumbing (1259)", () => {
  it("builds the service's new-mail action and item, addresses split on commas and semicolons", () => {
    const m = { to: "a@b.co; c@d.co", cc: " e@f.co ,", subject: "S", body: "B" };
    expect(addressList(m.to)).toEqual(["a@b.co", "c@d.co"]);
    expect(newMailAct(m, true)).toEqual({ type: "newSend", to: ["a@b.co", "c@d.co"], cc: ["e@f.co"], subject: "S", body: "B" });
    expect(newMailAct(m, false).type).toBe("newDraft");
    expect(composeItem({ key: "de-1", connector: "claude.ai Gmail 2117773e" }, "S")).toEqual({ kind: "compose", id: "de-1", src: "claude.ai Gmail 2117773e", name: "S" });
  });

  it("opens Gmail in the picked account, and is off past the link limit", () => {
    const url = gmailComposeUrl({ to: "a@b.co", cc: "", subject: "Hi there", body: "x" }, "me@uci.edu")!;
    expect(url.startsWith("https://mail.google.com/mail/?view=cm&fs=1")).toBe(true);
    expect(url).toContain("authuser=me%40uci.edu");
    expect(gmailComposeUrl({ to: "a@b.co", cc: "", subject: "S", body: "x".repeat(9000) })).toBeNull();
  });

  it("lets a kept draft go only after 60 untouched days", () => {
    const now = 100 * KEEP_MS;
    const kept = pruneKept({ fresh: { v: 0, bodies: {}, at: now - 1000 }, old: { v: 0, bodies: {}, at: now - KEEP_MS - 1 }, undated: { v: 0, bodies: {} } }, now);
    expect(Object.keys(kept).sort()).toEqual(["fresh", "undated"]);
  });
});
