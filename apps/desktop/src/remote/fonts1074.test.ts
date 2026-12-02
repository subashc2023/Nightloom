import { describe, expect, it } from "vitest";
import fontsSrc from "./fonts.ts?raw";
import mainSrc from "./main.ts?raw";
import r2Css from "./phoneR2.css?raw";
import screensCss from "./screens1065.css?raw";
import stageCss from "./homeStage.css?raw";

// Item 1074: the built phone's type matches the mock — every weight the CSS asks for is bundled.
describe("1074: the phone's fonts", () => {
  it("bundles every Plex weight the phone's CSS uses", () => {
    expect(mainSrc).toContain('import "./fonts"');
    const css = [r2Css, screensCss, stageCss].join("\n");
    const monoWeights = new Set([...css.matchAll(/font:\s*(\d{3})\s[^;]*var\(--mono\)/g)].map((m) => m[1]));
    for (const w of monoWeights) expect(fontsSrc, `Mono ${w}`).toContain(`ibm-plex-mono/latin-${w}.css`);
    for (const w of ["400", "500", "600"]) expect(fontsSrc).toContain(`ibm-plex-sans/latin-${w}.css`);
    expect(fontsSrc).toContain("ibm-plex-mono/latin-400.css");
  });
  // The weightless button reset in Remote.svelte is checked by the harness audit (1074-harness entry.ts `audit=1`),
  // not here: item 980 bars new tests that read .svelte source.
});
