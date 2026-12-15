// @vitest-environment happy-dom
/*
 * Item 1259: the email draft card (G3 "Bus terminal") — his words are kept through leaving and a reload, Send cannot
 * reach the connector without his confirm click, Undo in the hold sends nothing, a "may have gone" end holds Send
 * until he checked, and the phone draws the same card with Save and Send run on the Mac by his signed tap. Every
 * connector is a stub that records calls; nothing here reaches an account.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";
import DraftEmailCard from "./DraftEmailCard.svelte";
import { renderMarkdown, renderReply } from "./markdown";
import { draftFromEl, draftKey, type DraftEmail } from "./draftEmail";
import { clearDraftEdits, type DraftAccount, type DraftDeps, type OutMail } from "./draftEmailState.svelte";
import { installDraftEmails, sweepDraftEmails } from "./draftEmails.svelte";
import { MaybeSent } from "./mailHold";
import { phoneDraftDeps } from "../remote/phoneDraftEmails";
import type { Client } from "../remote/client";
import type { HomeReach } from "./home";
import type { RefActItem } from "./api";

// happy-dom rejects a transition's `finished` when the card unmounts mid-motion; that is not this test's business.
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

const GMAIL = "claude.ai Gmail 2117773e";
const ACCOUNT: DraftAccount = { connector: GMAIL, address: "me@uci.edu", label: "me@uci.edu" };
const HOLD = 120;
const REPLY = `Here it is.

<draft-email to="stuart.r@uw.edu" cc="priya.s@uw.edu" subject="Harness results for Thursday">
<version label="Direct">
Hi Stuart, numbers below.
</version>
<version label="Warmer">
Hi Stuart — thanks again!
</version>
</draft-email>`;

function draftOf(md: string, phone = false): DraftEmail {
  const box = document.createElement("div");
  box.innerHTML = phone ? renderMarkdown(md, { breaks: true, localImagesAsText: true }) : renderReply(md);
  return draftFromEl(box.querySelector(".md-draft-email")!)!;
}

type Call = [string, ...unknown[]];
function stubDeps(o: { send?: () => Promise<string>; accounts?: DraftAccount[] } = {}) {
  const calls: Call[] = [];
  const deps: DraftDeps = {
    openUrl: async (url) => void calls.push(["open", url]),
    copy: async (t) => void calls.push(["copy", t]),
    accounts: async () => (calls.push(["accounts"]), o.accounts ?? [ACCOUNT]),
    saveDraft: async (m, via) => (calls.push(["save", m, via]), "Draft saved in Gmail"),
    send: async (m: OutMail, via) => (calls.push(["send", m, via]), o.send ? o.send() : "Sent to stuart.r@uw.edu, priya.s@uw.edu"),
    lockOf: async () => null,
    checked: (via) => void calls.push(["checked", via]),
  };
  return { deps, calls, of: (k: string) => calls.filter((c) => c[0] === k) };
}

let app: ReturnType<typeof mount> | null = null;
let page: HTMLElement;
async function settle(ms = 0) {
  await tick();
  flushSync();
  await new Promise((r) => setTimeout(r, ms));
  flushSync();
}
async function draw(deps: DraftDeps, d: DraftEmail = draftOf(REPLY)) {
  page = document.createElement("div");
  document.body.appendChild(page);
  app = mount(DraftEmailCard, { target: page, props: { draft: d, key: draftKey(d), deps, holdMs: HOLD } });
  await settle(5);
}
function leave() {
  if (app) void unmount(app);
  app = null;
  page?.remove();
}
const btn = (label: string) => [...page.querySelectorAll<HTMLButtonElement>("button")].find((b) => (b.textContent ?? "").replace(/\s+/g, " ").trim().startsWith(label));
const click = async (el: Element | undefined | null) => {
  expect(el, "the thing to click exists").toBeTruthy();
  (el as HTMLElement).click();
  await settle();
};
const type = async (el: HTMLInputElement | HTMLTextAreaElement, text: string) => {
  el.value = text;
  el.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
};
const body = () => page.querySelector<HTMLTextAreaElement>(".dcr-body")!;

beforeEach(() => {
  localStorage.clear();
  clearDraftEdits();
  document.documentElement.dataset.layout = "classic";
});
afterEach(() => {
  leave();
  document.body.innerHTML = "";
});

describe("the email draft card (1259)", () => {
  it("draws G3: the bus stations, the fields, From, and Send at the end of the data line", async () => {
    const { deps } = stubDeps();
    await draw(deps);
    expect(page.querySelectorAll(".pk-stn").length).toBe(2);
    expect(page.querySelector(".pk-stn.on")?.textContent).toContain("Direct");
    expect(page.querySelector(".dcr-fromone")?.textContent).toBe("me@uci.edu");
    const row = page.querySelector(".de-row")!;
    expect(row.querySelector(".de-sp")).toBeTruthy();
    expect(row.lastElementChild?.classList.contains("de-send")).toBe(true);
  });

  it("keeps his words, his version and his field edits through leaving the chat and a reload", async () => {
    const { deps } = stubDeps();
    await draw(deps);
    await click(page.querySelectorAll<HTMLButtonElement>(".pk-stn")[1]);
    await type(body(), "My own words.");
    await type(page.querySelector<HTMLInputElement>(".dcr-subj")!, "Results, Thursday");
    expect(page.querySelector(".dcr-pill")?.textContent).toBe("edited");
    leave();
    // Back to the chat: a new card for the same draft.
    await draw(deps);
    expect(page.querySelector(".pk-stn.on")?.textContent).toContain("Warmer");
    expect(body().value).toBe("My own words.");
    expect(page.querySelector<HTMLInputElement>(".dcr-subj")!.value).toBe("Results, Thursday");
    // A reload reads the same store.
    const stored = JSON.parse(localStorage.getItem("nightloom.draftEmails") ?? "{}");
    const k = draftKey(draftOf(REPLY));
    expect(stored[k].bodies["1"]).toBe("My own words.");
    expect(stored[k].v).toBe(1);
    // The other version kept Claude's words; "Claude's text" puts this one back, on his click only.
    await click(btn("Claude's text"));
    expect(body().value).toBe("Hi Stuart — thanks again!");
  });

  it("never sends without the confirm click: Send… only asks; Return in another box does nothing", async () => {
    const s = stubDeps();
    await draw(s.deps);
    await click(btn("Send…"));
    expect(page.querySelector(".de-q")?.textContent).toContain("nothing sent yet");
    expect(page.querySelector(".de-qt")?.textContent).toContain("stuart.r@uw.edu");
    expect(page.querySelector(".de-qt")?.textContent).toContain("from me@uci.edu");
    // A Return outside the card (the message box) is not his confirm.
    const outside = document.createElement("textarea");
    document.body.appendChild(outside);
    outside.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await settle(HOLD * 2);
    expect(s.of("send")).toEqual([]);
    expect(page.querySelector(".de-bar")).toBeNull();
    // Back: still nothing.
    await click(btn("Back"));
    await settle(HOLD * 2);
    expect(s.of("send")).toEqual([]);
  });

  it("sends once, after the hold, to exactly the words on screen", async () => {
    const s = stubDeps();
    await draw(s.deps);
    await click(btn("Send…"));
    await click(btn("Send to"));
    expect(page.querySelector(".de-bar")).toBeTruthy();
    expect(s.of("send")).toEqual([]);
    expect(body().disabled).toBe(true);
    await settle(HOLD + 60);
    expect(s.of("send").length).toBe(1);
    const [, mail, via] = s.of("send")[0] as [string, OutMail, { key: string; connector: string }];
    expect(mail).toEqual({ to: "stuart.r@uw.edu", cc: "priya.s@uw.edu", subject: "Harness results for Thursday", body: "Hi Stuart, numbers below." });
    expect(via.connector).toBe(GMAIL);
    expect(page.querySelector(".dcr-pill.done")?.textContent).toBe("sent");
    expect(btn("Sent")?.disabled).toBe(true);
  });

  it("Undo in the hold cancels: nothing is called, his words are kept", async () => {
    const s = stubDeps();
    await draw(s.deps);
    await type(body(), "Edited before sending.");
    await click(btn("Send…"));
    await click(btn("Send to"));
    await click(btn("Undo"));
    await settle(HOLD * 2);
    expect(s.of("send")).toEqual([]);
    expect(page.querySelector(".de-rc")?.textContent).toContain("nothing was sent");
    await click(btn("Back"));
    expect(body().value).toBe("Edited before sending.");
  });

  it("a send whose end is unknown holds Send until he checked Sent", async () => {
    const s = stubDeps({ send: () => Promise.reject(new MaybeSent("It may have gone. Check Sent in Gmail before sending again.")) });
    await draw(s.deps);
    await click(btn("Send…"));
    await click(btn("Send to"));
    await settle(HOLD + 60);
    expect(btn("Send…")?.disabled).toBe(true);
    expect(page.querySelector(".de-maybe")?.textContent).toContain("It may have gone");
    await click(btn("I checked Sent"));
    expect(s.of("checked").length).toBe(1);
    expect(btn("Send…")?.disabled).toBe(false);
  });

  it("without a Gmail account Save and Send are off with the reason; Copy and Open in Gmail still work", async () => {
    const s = stubDeps({ accounts: [] });
    await draw(s.deps);
    expect(btn("Save as draft")?.disabled).toBe(true);
    expect(btn("Send…")?.disabled).toBe(true);
    await click(btn("Copy"));
    await click(btn("Open in Gmail"));
    expect(s.of("copy")[0][1]).toBe("Hi Stuart, numbers below.");
    expect(String(s.of("open")[0][1])).toContain("https://mail.google.com/mail/?view=cm");
  });

  it("a draft still streaming is the writing card: read-only, no actions", async () => {
    const s = stubDeps();
    await draw(s.deps, draftOf(`Here:\n\n<draft-email to="a@b.co" subject="S">\n<version label="Direct">\nHi the`));
    expect(page.querySelector(".dcr-st.live")?.textContent).toBe("writing…");
    expect(body().disabled).toBe(true);
    expect(page.querySelector<HTMLInputElement>(".dcr-f input")!.disabled).toBe(true);
    expect(btn("Send…")?.disabled).toBe(true);
    expect(s.of("accounts")).toEqual([]);
  });
});

describe("the phone (1259)", () => {
  function fakeMac() {
    const calls: Call[] = [];
    let taps = 0;
    const reach: HomeReach = {
      checked_at: null,
      error: null,
      accounts: [{ connector: GMAIL, service: "Gmail", kind: "mail", address: "me@uci.edu", nth: null, status: "connected", on: true, claude_ai: true, in_scan: true }],
      locals: [],
    };
    const c = {
      refKey: async () => ({ state: "allowed", id: "key-1" }),
      refReach: async () => reach,
      refTap: async (item: RefActItem, act: unknown) => (calls.push(["tap", item, act]), { tap: `tap-${++taps}`, challenge: `ch-${taps}`, hold_ms: 5000 }),
      refAct: async (tap: string, item: RefActItem, act: unknown, sig: string) => (calls.push(["act", tap, act, sig]), { outcome: "done", text: "Sent to stuart.r@uw.edu" }),
      refUndo: async (tap: string) => void calls.push(["undo", tap]),
      refLock: async () => ({ maybe: null, going: false, held: false }),
    };
    return { c: c as unknown as Client, calls, of: (k: string) => calls.filter((x) => x[0] === k) };
  }
  const signer = { cannot: () => null, have: async () => "PUBLIC", make: async () => "PUBLIC", sign: async (m: string) => `signed(${m})` };

  it("draws the card in a phone reply through the same installer", async () => {
    const mac = fakeMac();
    page = document.createElement("div");
    page.innerHTML = `<div class="md">${renderMarkdown(REPLY, { breaks: true, localImagesAsText: true })}</div>`;
    document.body.appendChild(page);
    installDraftEmails(phoneDraftDeps(() => mac.c, signer));
    sweepDraftEmails();
    await settle(5);
    expect(page.querySelector(".md-draft-email.md-draft-drawn .dcr")).toBeTruthy();
    expect(page.querySelectorAll(".pk-stn").length).toBe(2);
  });

  it("Send mints his tap as the hold starts and lets it go, signed, only after it; Undo drops the tap", async () => {
    const mac = fakeMac();
    await draw(phoneDraftDeps(() => mac.c, signer));
    await click(btn("Send…"));
    await click(btn("Send to"));
    await settle(5);
    expect(mac.of("tap").length).toBe(1);
    const [, item, act] = mac.of("tap")[0] as [string, RefActItem, Record<string, unknown>];
    expect(item.kind).toBe("compose");
    expect(act).toEqual({ type: "newSend", to: ["stuart.r@uw.edu"], cc: ["priya.s@uw.edu"], subject: "Harness results for Thursday", body: "Hi Stuart, numbers below." });
    expect(mac.of("act")).toEqual([]);
    await click(btn("Undo"));
    await settle(HOLD * 2);
    expect(mac.of("act")).toEqual([]);
    expect(mac.of("undo")).toEqual([["undo", "tap-1"]]);
    await click(btn("Back"));
    await click(btn("Send…"));
    await click(btn("Send to"));
    await settle(HOLD + 80);
    expect(mac.of("act").length).toBe(1);
    expect(mac.of("act")[0][3]).toBe("signed(nightloom-tap-v1\ntap-2\nch-2)");
  });
});
