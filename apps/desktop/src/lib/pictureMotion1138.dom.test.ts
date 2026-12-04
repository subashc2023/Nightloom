// @vitest-environment happy-dom
/*
 * Item 1138: the viewer opened through the shared opener (drawn SVG, web pictures, every `use:viewable` thumbnail)
 * plays its close, takes no clicks while it goes, and is gone after it — never left behind on <body>.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync } from "svelte";
import { closePicture, openPicture, pictureOpen } from "./pictureOpen";
import { PV_IN_MS, PV_OUT_MS } from "./pictureMotion";

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
// happy-dom's Web Animations reject with an unhandled AbortError when an intro is cut short (homeFull992 notes the
// same); WebKit does not. So each step here waits for the intro to end before the next.
afterEach(async () => {
  await wait(PV_IN_MS + 60);
  closePicture();
  await wait(PV_OUT_MS + 120);
});

describe("1138: the shared viewer closes with its motion, then goes", () => {
  it("opens from the clicked rectangle; on close it is inert, then removed", async () => {
    openPicture({ src: "data:image/png;base64,AAAA", label: "one", from: { left: 10, top: 20, width: 100, height: 60 } });
    flushSync();
    const layer = document.querySelector<HTMLElement>(".pv-over")!;
    expect(layer).toBeTruthy();
    expect(layer.hasAttribute("data-closing")).toBe(false);
    await wait(PV_IN_MS + 60);
    closePicture();
    flushSync();
    expect(pictureOpen()).toBe(false);
    // Still drawn while it closes, but out of the way.
    if (layer.isConnected) {
      expect(layer.hasAttribute("data-closing")).toBe(true);
      expect(layer.style.pointerEvents).toBe("none");
    }
    await wait(PV_OUT_MS + 120);
    flushSync();
    expect(document.querySelector(".pv-over")).toBeNull();
    expect(document.body.querySelectorAll("div[hidden]").length).toBe(0);
  });

  it("the open grows the stage out of the clicked spot and fades the layer in", async () => {
    const spy = vi.spyOn(Element.prototype, "animate");
    openPicture({ src: "data:image/png;base64,AAAA", from: { left: 10, top: 20, width: 100, height: 60 } });
    flushSync();
    await wait(30);
    const on = (cls: string) => spy.mock.calls.filter((_c, i) => (spy.mock.instances[i] as unknown as Element)?.classList?.contains(cls));
    const kf = (calls: unknown[][]) => JSON.stringify(calls.map((c) => c[0]));
    expect(on("pv-over").length).toBeGreaterThan(0);
    expect(kf(on("pv-over"))).toContain("opacity");
    expect(on("pv-stage").length).toBeGreaterThan(0);
    expect(kf(on("pv-stage"))).toContain("scale(0.88");
    spy.mockRestore();
  });

  it("a second picture while the first closes leaves exactly one open viewer", async () => {
    openPicture({ src: "data:image/png;base64,AAAA" });
    flushSync();
    await wait(PV_IN_MS + 60);
    openPicture({ src: "data:image/png;base64,BBBB" });
    flushSync();
    expect(document.querySelectorAll(".pv-over:not([data-closing])").length).toBe(1);
    await wait(PV_OUT_MS + 120);
    flushSync();
    expect(document.querySelectorAll(".pv-over").length).toBe(1);
  });
});
