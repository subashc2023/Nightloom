// @vitest-environment happy-dom
/*
 * Item 1342 (his "needs a custom drop down", the email card's From picker opening the macOS menu): the app's own
 * dropdown. Mounted for real: the button opens its list on `body` (never clipped), the keyboard works as a native
 * select's, a press outside closes it, a pick calls `onchange` with the option's value (only when it changes),
 * disabled rows and a disabled button are skipped.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount, tick } from "svelte";
import Dropdown from "./Dropdown.svelte";
import DropdownHost1342 from "../test/DropdownHost1342.svelte";

// happy-dom rejects a cancelled animation's `finished` (the list's hudIn, cut short by unmount); nobody reads it (as aside1055rows).
const animate = Element.prototype.animate;
Element.prototype.animate = function (this: Element, ...a: Parameters<Element["animate"]>) {
  const an = animate.apply(this, a);
  an.finished?.catch(() => {});
  return an;
};

let roots: ReturnType<typeof mount>[] = [];
afterEach(() => {
  for (const r of roots) unmount(r);
  roots = [];
  document.body.innerHTML = "";
});

const OPTS = [
  { value: "a@x.com", label: "Alpha" },
  { value: "b@x.com", label: "Bravo" },
  { value: "c@x.com", label: "Charlie", disabled: true },
  { value: "d@x.com", label: "Delta" },
];

function put(props: Record<string, unknown>) {
  const el = document.createElement("div");
  document.body.appendChild(el);
  const onchange = vi.fn();
  roots.push(mount(Dropdown as never, { target: el, props: { options: OPTS, label: "From", onchange, ...props } } as never));
  flushSync();
  const btn = el.querySelector<HTMLButtonElement>("button.dd")!;
  return { el, btn, onchange };
}

const list = () => document.querySelector<HTMLElement>('[role="listbox"]');
const isOpen = (btn: HTMLButtonElement) => btn.getAttribute("aria-expanded") === "true";
const key = (t: EventTarget, k: string) => {
  t.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
  flushSync();
};
const lit = () => document.querySelector<HTMLElement>('[role="option"][aria-selected="true"]')?.textContent?.trim();

async function settle() {
  await tick();
  await Promise.resolve();
  flushSync();
}

describe("1342: the app's own dropdown", () => {
  it("shows the chosen label, opens on click into a list on body, the chosen row checked", async () => {
    const { el, btn } = put({ value: "b@x.com" });
    expect(btn.textContent).toContain("Bravo");
    expect(el.querySelector("select")).toBeNull();
    btn.click();
    await settle();
    expect(isOpen(btn)).toBe(true);
    const l = list()!;
    expect(l).not.toBeNull();
    expect(el.contains(l)).toBe(false); // portalled: no scrolling column clips it
    expect(l.classList.contains("hud-m")).toBe(true); // the app's shared menu look and motion
    const checked = l.querySelector('[role="option"][aria-checked="true"]')!;
    expect(checked.textContent).toContain("Bravo");
    expect(checked.textContent).toContain("✓");
    expect(lit()).toContain("Bravo");
  });

  it("a click on a row picks it: onchange gets the value, the list closes", async () => {
    const { btn, onchange } = put({ value: "a@x.com" });
    btn.click();
    await settle();
    const rows = list()!.querySelectorAll<HTMLElement>('[role="option"]');
    rows[3]!.click();
    flushSync();
    expect(onchange).toHaveBeenCalledWith("d@x.com");
    expect(isOpen(btn)).toBe(false);
    expect(btn.textContent).toContain("Delta");
  });

  it("picking the current value again changes nothing", async () => {
    const { btn, onchange } = put({ value: "a@x.com" });
    btn.click();
    await settle();
    list()!.querySelectorAll<HTMLElement>('[role="option"]')[0]!.click();
    flushSync();
    expect(onchange).not.toHaveBeenCalled();
  });

  it("a disabled row cannot be picked by click and the arrows skip it", async () => {
    const { btn, onchange } = put({ value: "b@x.com" });
    btn.click();
    await settle();
    const l = list()!;
    l.querySelectorAll<HTMLElement>('[role="option"]')[2]!.click();
    flushSync();
    expect(onchange).not.toHaveBeenCalled();
    key(l, "ArrowDown");
    expect(lit()).toContain("Delta");
    key(l, "ArrowUp");
    expect(lit()).toContain("Bravo");
  });

  it("keyboard: ↓ opens, arrows wrap, Home/End, Enter picks", async () => {
    const { btn, onchange } = put({ value: "a@x.com" });
    key(btn, "ArrowDown");
    await settle();
    expect(isOpen(btn)).toBe(true);
    const l = list()!;
    key(l, "ArrowUp"); // wraps from Alpha to Delta
    expect(lit()).toContain("Delta");
    key(l, "Home");
    expect(lit()).toContain("Alpha");
    key(l, "End");
    expect(lit()).toContain("Delta");
    key(l, "ArrowUp");
    expect(lit()).toContain("Bravo"); // Charlie is disabled
    key(l, "Enter");
    expect(onchange).toHaveBeenCalledWith("b@x.com");
    expect(isOpen(btn)).toBe(false);
  });

  it("Escape closes without a change and gives the focus back to the button", async () => {
    const { btn, onchange } = put({ value: "a@x.com" });
    btn.focus();
    key(btn, "Enter");
    await settle();
    const l = list()!;
    key(l, "ArrowDown");
    const esc = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
    const seen = vi.fn();
    window.addEventListener("keydown", seen);
    l.dispatchEvent(esc);
    flushSync();
    window.removeEventListener("keydown", seen);
    expect(isOpen(btn)).toBe(false);
    expect(onchange).not.toHaveBeenCalled();
    expect(seen).not.toHaveBeenCalled(); // a modal's own Escape (Settings) does not also close
    expect(document.activeElement).toBe(btn);
  });

  it("type-ahead: letters light the matching row, open or closed", async () => {
    const { btn, onchange } = put({ value: "a@x.com" });
    key(btn, "d");
    await settle();
    expect(isOpen(btn)).toBe(true);
    expect(lit()).toContain("Delta");
    const l = list()!;
    await new Promise((r) => setTimeout(r, 650)); // a pause starts a new word
    key(l, "b");
    expect(lit()).toContain("Bravo");
    key(l, "Enter");
    expect(onchange).toHaveBeenCalledWith("b@x.com");
  });

  it("a press outside closes it, a press inside does not", async () => {
    const { btn, onchange } = put({ value: "a@x.com" });
    btn.click();
    await settle();
    list()!.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    flushSync();
    expect(isOpen(btn)).toBe(true);
    document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    flushSync();
    expect(isOpen(btn)).toBe(false);
    expect(onchange).not.toHaveBeenCalled();
  });

  it("disabled: the button never opens", async () => {
    const { btn } = put({ value: "a@x.com", disabled: true });
    expect(btn.disabled).toBe(true);
    btn.click();
    key(btn, "ArrowDown");
    await settle();
    expect(isOpen(btn)).toBe(false);
    expect(list()).toBeNull();
  });

  it("typed values pass through (a number stays a number); no match shows the placeholder", async () => {
    const onchange = vi.fn();
    const el = document.createElement("div");
    document.body.appendChild(el);
    roots.push(
      mount(Dropdown as never, {
        target: el,
        props: { options: [0, 1, 2].map((h) => ({ value: h, label: `${h} AM` })), value: 7, placeholder: "pick an hour", onchange },
      } as never),
    );
    flushSync();
    const btn = el.querySelector<HTMLButtonElement>("button.dd")!;
    expect(btn.textContent).toContain("pick an hour");
    btn.click();
    await settle();
    list()!.querySelectorAll<HTMLElement>('[role="option"]')[2]!.click();
    flushSync();
    expect(onchange).toHaveBeenCalledWith(2);
  });
});

describe("1342 review: the gestures round the list", () => {
  function host() {
    const el = document.createElement("div");
    document.body.appendChild(el);
    const onchange = vi.fn();
    roots.push(mount(DropdownHost1342 as never, { target: el, props: { onchange } } as never));
    flushSync();
    return { el, btn: el.querySelector<HTMLButtonElement>("button.dd")!, text: el.querySelector<HTMLElement>(".lab-text")!, onchange };
  }
  const press = (t: HTMLElement) => {
    t.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    flushSync();
    t.click(); // a click on the label's text: the label forwards it to the button
    flushSync();
  };

  it("a press on the enclosing label's text opens it when closed, and closes it (not close-then-reopen) when open", async () => {
    const { btn, text } = host();
    press(text);
    await settle();
    expect(isOpen(btn)).toBe(true);
    press(text);
    await settle();
    expect(isOpen(btn)).toBe(false);
  });

  it("Escape on an open list closes only the list, not the Settings-like modal round it", async () => {
    const { el, btn } = host();
    btn.click();
    await settle();
    key(list()!, "Escape");
    expect(isOpen(btn)).toBe(false);
    expect(el.querySelector(".host")!.getAttribute("data-modal")).toBe("open");
    // A second Escape, with the list closed, is the modal's.
    key(btn, "Escape");
    expect(el.querySelector(".host")!.getAttribute("data-modal")).toBe("closed");
  });

  it("a Space pick is not undone by the click its keyup raises on the button", async () => {
    const { btn, onchange } = host();
    btn.click();
    await settle();
    const l = list()!;
    key(l, "ArrowDown");
    key(l, " ");
    expect(onchange).toHaveBeenCalledWith("b");
    expect(isOpen(btn)).toBe(false);
    expect(document.activeElement).toBe(btn);
    btn.dispatchEvent(new KeyboardEvent("keyup", { key: " ", bubbles: true }));
    btn.click(); // what a browser's Space activation sends to the focused button
    await settle();
    expect(isOpen(btn)).toBe(false);
    await new Promise((r) => setTimeout(r, 450));
    btn.click(); // a real click later still opens it
    await settle();
    expect(isOpen(btn)).toBe(true);
  });
});
