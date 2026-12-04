// @vitest-environment happy-dom
/*
 * Item 1139 (his bug, readability): an aside's tab spent its width on the words "Aside · ". The REAL Jarvis
 * TabStrip, mounted: an aside's tab shows only its name with the asides spark (accent) before it; a subagent's
 * tab its name with the agent glyph (the same class: "Agent · "); a chat's tab has no kind mark (1136). The
 * hover still says the kind. Classic draws every tab's kind glyph, and a subagent's is now its own.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";

vi.hoisted(() => {
  (globalThis as { __NIGHTLOOM_PLATFORM__?: string }).__NIGHTLOOM_PLATFORM__ = "macos";
  Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async () => {
    throw new Error("no backend");
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("./asides.svelte"); // as aside1008: the asides module first (its effect reads app)
const { app } = await import("./state.svelte");
const tabs = await import("./tabs");
const TabStrip = (await import("./TabStrip.svelte")).default;

let m: Record<string, unknown> | null = null;
afterEach(() => {
  if (m) unmount(m);
  m = null;
  document.body.innerHTML = "";
});

describe("1139: an aside's kind is a glyph, not words", () => {
  it("drops 'Aside · ' and 'Agent · ' and marks those tabs with a glyph", () => {
    app.sessions = [{ id: "chat-A-123", title: "Cache misses on asides", first_user: "x", last_reply: null }] as never;
    app.project = null;
    app.tabs = tabs.emptyWorkspace();
    const pane = tabs.focusedPane(app.tabs);
    tabs.land(app.tabs, pane, { kind: "chat", session: "chat-A-123" }, "new");
    tabs.land(app.tabs, pane, { kind: "aside", session: "chat-A-123" }, "new");
    tabs.land(app.tabs, pane, { kind: "subagent", session: "chat-A-123", toolUseId: "t1", name: "Explore" }, "new");
    pane.tabs.shift();
    const target = document.createElement("div");
    document.body.appendChild(target);
    m = mount(TabStrip, { target, props: { pane } as never });
    flushSync();
    const rows = [...target.querySelectorAll(".tab")];
    expect(rows.map((r) => r.querySelector(".name")?.textContent)).toEqual([
      "Cache misses on asides",
      "Cache misses on asides",
      "Explore",
    ]);
    expect(target.textContent).not.toContain("Aside ·");
    expect(target.textContent).not.toContain("Agent ·");
    expect(rows[0].querySelector(".kind")).toBeNull();
    const aside = rows[1].querySelector(".kind");
    expect(aside?.getAttribute("aria-label")).toBe("Aside");
    expect(aside?.classList.contains("aside")).toBe(true);
    expect(aside?.querySelector("svg")).not.toBeNull();
    // The mark comes before the name, so the name keeps the rest of the width.
    expect(rows[1].querySelector(".kind + .name")).not.toBeNull();
    const agent = rows[2].querySelector(".kind");
    expect(agent?.getAttribute("aria-label")).toBe("Subagent");
    expect(agent?.classList.contains("aside")).toBe(false);
  });

  it("Classic's glyphs tell an aside from a subagent", () => {
    expect(tabs.tabGlyph({ kind: "aside", session: "s" })).toBe("think");
    expect(tabs.tabGlyph({ kind: "subagent", session: "s", toolUseId: "t", name: "n" } as never)).toBe("agent");
  });
});
