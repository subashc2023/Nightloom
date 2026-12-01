// @vitest-environment happy-dom
// Item 1060 (his words, 2026-11-30: "every single time I open settings, it
// visually says the phone in a way server are turned as off, and then only
// when I click into the phone page it goes to on"). The nav's Phone row read
// state that only its own pane loaded. Settings is mounted here on another
// pane, with a Mac whose phone switch and away server are both on: the row
// must say so without the Phone page being opened.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";

const calls: string[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string) => {
    calls.push(cmd);
    if (cmd === "remote_status")
      return {
        on: true,
        wanted: true,
        address: "100.1.2.3",
        port: 8642,
        keep_awake: false,
        has_token: true,
        token: "t0k",
        setup_url: "http://100.1.2.3:8642/#token=t0k",
        qr_svg: "<svg data-qr='mac'></svg>",
        phone_url: "https://nl.fly.dev/#token=aa&mac=x&mt=bb",
        phone_qr_svg: "<svg data-qr='phone'></svg>",
        phone_kind: "both",
      };
    if (cmd === "away_status")
      return {
        url: "https://nl.fly.dev",
        token_found: true,
        token_path: "~/.nightloom/remote/away-token",
        running: false,
        last_push: "2026-11-30T22:00:00Z",
        last_pull: null,
        last_error: null,
        last_summary: null,
        interval_minutes: 15,
        projects: [
          { id: "a", name: "Nightloom", available: true },
          { id: "b", name: "Lease", available: false },
        ],
      };
    // Lists read as empty; anything else the modal reads on open has no answer.
    if (cmd === "phone_keys_list") return { asked: [], allowed: [], error: null };
    if (cmd === "search_backends" || cmd.startsWith("list_")) return [];
    return null;
  },
  transformCallback: () => 0,
  Channel: class {},
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

// The order other DOM tests use (asides, then state), so the modules' effects find `app`.
await import("./asides.svelte");
const { app } = await import("./state.svelte");
const SettingsModal = (await import("./SettingsModal.svelte")).default;

let comp: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (comp) unmount(comp);
  comp = null;
  document.body.innerHTML = "";
  localStorage.clear();
});

async function settle() {
  for (let i = 0; i < 10; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}

describe("the Phone row is right the moment Settings opens (item 1060)", () => {
  it("reads both paths on open, on another pane, and says they are on", async () => {
    app.providers = [] as never;
    app.searchBackends = [] as never;
    app.settingsOpenOn = "appearance" as never;
    comp = mount(SettingsModal, { target: document.body });
    await settle();
    expect(calls).toContain("remote_status");
    expect(calls).toContain("away_status");
    // The Phone row (and, before the page was merged, the Away server row): on, with a lit dot.
    const rows = [...document.querySelectorAll<HTMLElement>(".nav-item")].filter((b) =>
      ["Phone", "Away server"].includes(b.querySelector(".nav-label")?.textContent?.trim() ?? ""),
    );
    expect(rows.length, "the nav's Phone row").toBeGreaterThan(0);
    for (const row of rows) {
      expect(row.querySelector(".st")?.textContent?.trim()).not.toBe("off");
      expect(row.querySelector(".st .dot")?.classList.contains("ok")).toBe(true);
    }
    // Item 1060's one row names both paths.
    if (rows.length === 1) expect(rows[0].querySelector(".st")?.textContent?.trim()).toBe("Mac + away");
  }, 30_000);
});
