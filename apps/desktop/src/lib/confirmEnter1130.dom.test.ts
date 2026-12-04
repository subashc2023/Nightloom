// @vitest-environment happy-dom
/*
 * Item 1130 (his words: "in this screen and other confirmation cards pressing enter should jus click
 * discard"): Enter presses the confirm button on every confirmation card — ConfirmDialog (Discard the
 * unsent aside text, and its 26 other call sites), DisableDialog, RevertDialog. Escape still cancels.
 * Not on Enter during an IME composition, with a modifier, on a text field inside the card, on another
 * button inside the card, or while the confirm button is disabled. A message box focused behind the card
 * never also gets the Enter.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => {
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

const ConfirmDialog = (await import("./ConfirmDialog.svelte")).default;
const DisableDialog = (await import("./DisableDialog.svelte")).default;
const { confirmOnEnter, isTextField } = await import("./confirmEnter");

let mounted: Record<string, unknown>[] = [];
beforeEach(() => {
  document.body.innerHTML = "";
});
afterEach(() => {
  for (const m of mounted) unmount(m);
  mounted = [];
});

function press(key: string, init: KeyboardEventInit = {}, target: EventTarget = document.activeElement ?? document.body) {
  const e = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(e);
  flushSync();
  return e;
}

function confirmCard(props: Record<string, unknown> = {}) {
  const onconfirm = vi.fn();
  const onclose = vi.fn();
  const m = mount(ConfirmDialog, {
    target: document.body,
    props: { title: "Discard the unsent aside text?", confirmLabel: "Discard", onconfirm, onclose, ...props },
  });
  mounted.push(m);
  flushSync();
  return { onconfirm, onclose };
}

describe("ConfirmDialog (Discard aside text and every other ConfirmDialog)", () => {
  it("Enter presses Discard", () => {
    const { onconfirm, onclose } = confirmCard();
    press("Enter");
    expect(onconfirm).toHaveBeenCalledTimes(1);
    expect(onclose).not.toHaveBeenCalled();
  });

  it("Escape still cancels", () => {
    const { onconfirm, onclose } = confirmCard();
    press("Escape");
    expect(onclose).toHaveBeenCalledTimes(1);
    expect(onconfirm).not.toHaveBeenCalled();
  });

  it("a message box focused behind the card does not also take the Enter", () => {
    const box = document.createElement("textarea");
    document.body.prepend(box);
    const boxKeys = vi.fn();
    box.addEventListener("keydown", boxKeys);
    box.focus();
    const { onconfirm } = confirmCard();
    const e = press("Enter", {}, box);
    expect(onconfirm).toHaveBeenCalledTimes(1);
    expect(boxKeys).not.toHaveBeenCalled();
    expect(e.defaultPrevented).toBe(true);
  });

  it("IME composition, modifiers and auto-repeat do not confirm", () => {
    const { onconfirm } = confirmCard();
    press("Enter", { isComposing: true });
    press("Enter", { keyCode: 229 });
    press("Enter", { shiftKey: true });
    press("Enter", { metaKey: true });
    press("Enter", { repeat: true });
    expect(onconfirm).not.toHaveBeenCalled();
  });

  it("Enter on Cancel (tabbed to) is Cancel's own, not a confirm", () => {
    const { onconfirm } = confirmCard();
    const cancel = [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Cancel")!;
    cancel.focus();
    press("Enter", {}, cancel);
    expect(onconfirm).not.toHaveBeenCalled();
  });

  it("a busy card (button disabled) does not confirm twice", () => {
    const { onconfirm } = confirmCard({ busy: true, busyLabel: "Deleting…" });
    press("Enter");
    expect(onconfirm).not.toHaveBeenCalled();
  });
});

describe("DisableDialog (tick box gate)", () => {
  function disableCard() {
    const onconfirm = vi.fn();
    const onclose = vi.fn();
    const row = { id: "p", name: "Proj", workspace: "/w", nightshift: { contract_root: "/w", live: false } };
    const m = mount(DisableDialog, { target: document.body, props: { row: row as never, busy: false, onconfirm, onclose } });
    mounted.push(m);
    flushSync();
    return { onconfirm, onclose };
  }

  it("Enter does nothing until the box is ticked, then presses Disable; Escape cancels", () => {
    const { onconfirm, onclose } = disableCard();
    press("Enter");
    expect(onconfirm).not.toHaveBeenCalled();
    const tickBox = document.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    tickBox.click();
    flushSync();
    tickBox.focus();
    press("Enter", {}, tickBox);
    expect(onconfirm).toHaveBeenCalledTimes(1);
    press("Escape");
    expect(onclose).toHaveBeenCalledTimes(1);
  });
});

describe("confirmOnEnter rule (RevertDialog shares it; its card needs a backend preview to mount)", () => {
  function card(withField: boolean) {
    const c = document.createElement("div");
    const f = document.createElement("input");
    const go = document.createElement("button");
    if (withField) c.append(f);
    c.append(go);
    document.body.append(c);
    return { c, f, go };
  }
  const enter = (init: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { key: "Enter", ...init });

  it("a text field inside the card keeps its Enter", () => {
    const { c, f, go } = card(true);
    f.focus();
    expect(confirmOnEnter(enter(), c, go)).toBe(false);
  });
  it("focus on the confirm button itself, or outside the card, confirms", () => {
    const { c, go } = card(false);
    go.focus();
    expect(confirmOnEnter(enter(), c, go)).toBe(true);
    go.blur();
    expect(confirmOnEnter(enter(), c, go)).toBe(true);
  });
  it("a disabled confirm button does not", () => {
    const { c, go } = card(false);
    go.disabled = true;
    expect(confirmOnEnter(enter(), c, go)).toBe(false);
  });
  it("text fields: text-like inputs, textarea, contenteditable; not checkboxes or buttons", () => {
    const mk = (t: string) => Object.assign(document.createElement("input"), { type: t });
    expect(isTextField(mk("text"))).toBe(true);
    expect(isTextField(mk("search"))).toBe(true);
    expect(isTextField(document.createElement("textarea"))).toBe(true);
    expect(isTextField(mk("checkbox"))).toBe(false);
    expect(isTextField(document.createElement("button"))).toBe(false);
  });
});

describe("review of 1130: hidden cards and stacked cards", () => {
  function mountIn(target: HTMLElement, title: string, confirmLabel: string) {
    const onconfirm = vi.fn();
    const onclose = vi.fn();
    const m = mount(ConfirmDialog, { target, props: { title, confirmLabel, onconfirm, onclose } });
    mounted.push(m);
    flushSync();
    return { m, onconfirm, onclose };
  }

  it("a card in a kept tab behind another (inert) does not take Enter typed in the front tab", () => {
    const away = document.createElement("div");
    away.setAttribute("inert", "");
    document.body.append(away);
    const { onconfirm } = mountIn(away, "Take the outside version?", "Take theirs");
    const box = document.createElement("textarea");
    document.body.append(box);
    box.focus();
    const e = press("Enter", {}, box);
    expect(onconfirm).not.toHaveBeenCalled();
    expect(e.defaultPrevented).toBe(false);
  });

  it("a card hidden by visibility: hidden does not take Enter", () => {
    const away = document.createElement("div");
    away.style.visibility = "hidden";
    document.body.append(away);
    const { onconfirm } = mountIn(away, "Dismiss this proposal?", "Dismiss");
    press("Enter");
    expect(onconfirm).not.toHaveBeenCalled();
  });

  it("aside-discard card then the quit card over it: one Enter presses only Quit anyway", () => {
    const discard = mountIn(document.body, "Discard the unsent aside text?", "Discard");
    const quit = mountIn(document.body, "Quit while a reply is running?", "Quit anyway");
    press("Enter");
    expect(quit.onconfirm).toHaveBeenCalledTimes(1);
    expect(discard.onconfirm).not.toHaveBeenCalled();
  });

  it("once the top card closes, Enter goes to the one beneath", () => {
    const discard = mountIn(document.body, "Discard the unsent aside text?", "Discard");
    const quit = mountIn(document.body, "Quit while a reply is running?", "Quit anyway");
    unmount(quit.m);
    mounted = mounted.filter((x) => x !== quit.m);
    flushSync();
    press("Enter");
    expect(discard.onconfirm).toHaveBeenCalledTimes(1);
    expect(quit.onconfirm).not.toHaveBeenCalled();
  });

  it("a hidden card on top does not block the visible one beneath", () => {
    const front = mountIn(document.body, "Discard the unsent aside text?", "Discard");
    const away = document.createElement("div");
    away.setAttribute("inert", "");
    document.body.append(away);
    const hidden = mountIn(away, "Take the outside version?", "Take theirs");
    press("Enter");
    expect(front.onconfirm).toHaveBeenCalledTimes(1);
    expect(hidden.onconfirm).not.toHaveBeenCalled();
  });

  it("an Enter already taken (defaultPrevented) does not confirm", () => {
    const c = document.createElement("div");
    const go = document.createElement("button");
    c.append(go);
    document.body.append(c);
    const e = new KeyboardEvent("keydown", { key: "Enter", cancelable: true });
    e.preventDefault();
    expect(confirmOnEnter(e, c, go)).toBe(false);
  });
});
