// @vitest-environment happy-dom
/* Item 1155: on the phone a tap on a local-file link toasts and never navigates; a web link is left alone. */
import { describe, expect, it } from "vitest";
import { renderMarkdown } from "../lib/markdown";
import { ON_YOUR_MAC, phoneLocalLinkTap } from "./phoneLocalLinks";

describe("item 1155: phone tap on a local-file link", () => {
  it("stays on the page and says the file is on the Mac", () => {
    const box = document.createElement("div");
    box.innerHTML = renderMarkdown("Open [the exam](/Users/demo/exam4/Exam 4-example.pdf), [notes](notes/a.md) or [web](https://example.com).", {
      breaks: true,
      localImagesAsText: true,
    });
    document.body.appendChild(box);
    const said: string[] = [];
    const tap = phoneLocalLinkTap((t) => said.push(t));
    document.addEventListener("click", tap, true);
    const prevented = [...box.querySelectorAll("a")].map((a) => {
      const ev = new MouseEvent("click", { bubbles: true, cancelable: true });
      a.dispatchEvent(ev);
      return ev.defaultPrevented;
    });
    document.removeEventListener("click", tap, true);
    box.remove();
    expect(prevented).toEqual([true, true, false]);
    expect(said).toEqual([`${ON_YOUR_MAC}: Exam 4-example.pdf`, `${ON_YOUR_MAC}: a.md`]);
  });
});
