/*
 * Item 1138: the picture viewer opens and closes with a short motion out of (and back into) the clicked picture.
 * The frames are pure; every opener hands the viewer the clicked picture's rectangle.
 */
import { describe, expect, it } from "vitest";
import { layerFrame, stageFrame, PV_FROM_SCALE, PV_IN_MS, PV_OUT_MS } from "./pictureMotion";
import opener from "./pictureOpen.ts?raw";
import diagrams from "./diagrams.ts?raw";
import inline from "./replyMediaInline.ts?raw";

describe("1138: the viewer's frames", () => {
  it("is short: open within 200 ms, close quicker", () => {
    expect(PV_IN_MS).toBeLessThanOrEqual(200);
    expect(PV_OUT_MS).toBeLessThan(PV_IN_MS);
  });
  it("the layer fades; at rest it is left to its own rules", () => {
    expect(layerFrame(0)).toBe("opacity:0.000;");
    expect(layerFrame(0.5)).toBe("opacity:0.500;");
    expect(layerFrame(1)).toBe("");
  });
  it("Jarvis grows the picture out of the clicked spot", () => {
    const f = stageFrame(0, "jarvis", { x: 120, y: 80 });
    expect(f).toContain(`transform:scale(${PV_FROM_SCALE.toFixed(4)})`);
    expect(f).toContain("transform-origin:120.0px 80.0px");
    expect(f).toContain("opacity:0.000");
    expect(stageFrame(1, "jarvis", { x: 1, y: 1 })).toBe("");
  });
  it("without a known spot it grows from its centre", () => {
    expect(stageFrame(0.5, "jarvis", null)).not.toContain("transform-origin");
  });
  it("Classic fades without growth", () => {
    expect(stageFrame(0.4, "classic", { x: 1, y: 1 })).toBe("opacity:0.500;");
  });
});

describe("1138: every way in gets the motion", () => {
  it("the shared opener plays the intro and waits for the outro before removing its holder", () => {
    expect(opener).toMatch(/intro: true/);
    expect(opener).toMatch(/unmount\(s\.app, \{ outro: true \}\)/);
  });
  it("each opener passes the clicked picture's rectangle", () => {
    expect(opener).toMatch(/from: fromOf\(img\)/); // use:viewable — queued/edit thumbnails, feedback shots, phone photos
    expect(diagrams).toMatch(/from: fromOf\(img\)/); // drawn SVG / Mermaid
    expect(inline).toMatch(/from: fromOf\(img\)/); // a web picture in a reply
  });
});
