import { describe, expect, it } from "vitest";
import { asOneFile } from "../test/oneFile";
import topBarLogicRaw from "./topBar/logic.svelte.ts?raw";
import topBarRaw from "./TopBar.svelte?raw";
const topBar = asOneFile(topBarRaw, topBarLogicRaw);
import rightRailLogicRaw from "./rightRail/logic.svelte.ts?raw";
import rightRailRaw from "./RightRail.svelte?raw";
const rightRail = asOneFile(rightRailRaw, rightRailLogicRaw);
import providerRail from "./ProviderRail.svelte?raw";
import composer from "./Composer.svelte?raw";
import { displayName } from "./modelSeen";

/**
 * Item 657 (his "the aside * subscription button doesn't do anything in the
 * aside page", then "which on the normal chat is like the list of
 * settings"): the aside tab's chip opens the chat's settings card — the
 * same component in the same place — scoped to the aside.
 */
const chip = (() => {
  const a = topBar.indexOf('class="ns-chip model aside-kind"');
  return topBar.slice(topBar.lastIndexOf("<", a), topBar.indexOf("</button>", a));
})();

describe("657: the aside chip opens the settings card", () => {
  it("is a button that toggles the card, anchored as the chat's chip", () => {
    expect(chip.startsWith("<button")).toBe(true);
    expect(chip).toMatch(/onclick=\{toggleAsideCard\}/);
    expect(chip).toMatch(/aria-expanded=\{showAsideCard\}/);
    expect(chip).toMatch(/bind:this=\{chipEl\}/);
  });

  it("opens the same popover with the same RightRail, given the aside", () => {
    expect(topBar).toMatch(/\{#if aside \? showAsideCard : app\.showRail\}\s*<!--[\s\S]*?-->\s*<div\s+class="popover hud-m"/);
    // test-change: item 856 — the logic's members are written out (`aside={T.aside}`), so no shorthand.
    expect(topBar).toMatch(/<RightRail aside=\{aside\} asideChat=\{asideChat\} \/>/);
    // Its own flag: the chat bar's card does not open with it.
    expect(topBar).toMatch(/if \(aside \? !showAsideCard : !app\.showRail\) return;\n\s+placePop\(\);/);
  });

  it("the card's ProviderRail is the aside's; ~~no Tasks tab for an aside~~ its Tasks tab is the aside's own (1297 #12)", () => {
    // test-change: item 856 — the logic's members are written out, so no shorthand.
    expect(rightRail).toMatch(/<ProviderRail aside=\{aside\} asideChat=\{asideChat\} \/>/);
    // test-change: item 1297 (#12, his rule "every main-chat surface exists in asides too") — the Tasks tab is shown
    // beside an aside and draws the aside's own list.
    expect(rightRail).not.toMatch(/TABS\.filter\(\(t\) => t\.id !== "tasks"\)/);
    expect(rightRail).toMatch(/<TaskPanel aside=\{aside\} \/>/);
  });

  it("model and effort are the aside's own; every other row is the chat's, disabled", () => {
    expect(providerRail).toMatch(/aria-label="This aside's model"/);
    expect(providerRail).toMatch(/aria-label="This aside's effort"/);
    expect(providerRail).toMatch(/onclick=\{\(\) => pickAside\("model", r\.pick\)\}/);
    expect(providerRail).toMatch(/onclick=\{\(\) => pickAside\("effort", e\)\}/);
    const opens = providerRail.match(/<fieldset class="chat-own" disabled=\{!!aside\}>/g) ?? [];
    const closes = providerRail.match(/<\/fieldset>/g) ?? [];
    expect(opens.length).toBe(2);
    expect(closes.length).toBe(2);
    // The chat's own model pills and its effort segment are inside the
    // chat-owned part or replaced: the aside branch comes first.
    expect(providerRail).toMatch(/\{#if aside\}\s*<!-- Item 657: the aside's own model/);
    expect(providerRail).toMatch(/\.chat-own \{\s*display: contents;/);
  });

  it("the aside composer's model button names the model, not its id", () => {
    // Item 1121: through `asideName`, which is `displayName` on a Claude chat and the ChatGPT display name on a ChatGPT chat.
    expect(composer).toMatch(/const asideModelLabel = \$derived\(aside\?\.model \? asideName\(aside\.model\)/);
    // Item 1125: a Gemini chat's aside names its Gemini model too.
    expect(composer).toMatch(/const asideName = \(id: string\): string => \(isCodex\(app\.connection\?\.engine\) \? codexModelLabel\(codex\.models, id\) : isGemini\(app\.connection\?\.engine\) \? geminiModelLabel\(gemini\.models, id\) : displayName\(id\)\)/);
    expect(composer).toMatch(/const chatModelName = \$derived\(app\.draft\.agentModel\.trim\(\) \? displayName\(app\.draft\.agentModel\) : "default"\)/);
    expect(displayName("claude-opus-5-5")).toBe("Opus 5.5");
    expect(displayName("opus")).toBe("opus");
  });

  it("the chip's tip names the model, not its id", () => {
    expect(chip).toMatch(/af\?\.model \? displayName\(af\.model\)/);
  });
});
