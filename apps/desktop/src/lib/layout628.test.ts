import { describe, expect, it } from "vitest";
import rail from "../remote/RailSheet.svelte?raw";
import { LAYOUTS } from "./layout.svelte";

// Item 628 (his ask): the new look is called Jarvis everywhere he can see it — Settings' Layout buttons and the phone's.
describe("item 628: the layout is named Jarvis", () => {
  it("Settings → Layout lists Jarvis and Classic", () => {
    expect(LAYOUTS.map((l) => l.name)).toEqual(["Jarvis", "Classic"]);
    expect(LAYOUTS.map((l) => l.note).join(" ")).not.toContain("Filament IV");
  });
  // ~~the phone's layout switch says Jarvis~~ (struck 2026-12-01, item 1066): the phone has no switch now — its look
  // follows the Mac's Settings → Layout (`/api/state.look`), so no Filament IV or Classic button is drawn there.
  it("the phone draws no layout switch of its own (item 1066)", () => {
    expect(rail).not.toContain(">Filament IV</button>");
    expect(rail).not.toContain(">Classic</button>");
    expect(rail).not.toContain("Look on this phone");
  });
});
