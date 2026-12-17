// @vitest-environment happy-dom
// Item 1060 (his words, 2026-11-30: "the entire remote section of the settings
// … is kind of confusing"): Settings → Phone is one page — a sentence per path,
// one code, the phones (item 1351: every project goes along, no card), and the rest folded under
// Advanced. Mounted on a stubbed Mac with both paths on.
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

describe("one Phone page (item 1060)", () => {
  const text = (el: Element | null | undefined) => (el?.textContent ?? "").replace(/\s+/g, " ").trim();
  const titles = () => [...document.querySelectorAll(".pane .card .ch .t")].map((t) => text(t));

  it("says each path in a sentence, shows one code, and folds the rest under Advanced", async () => {
    app.settingsOpenOn = "remote" as never;
    comp = mount(SettingsModal, { target: document.body });
    await settle();
    // No separate Away server page any more.
    expect([...document.querySelectorAll(".nav-label")].map((l) => text(l))).not.toContain("Away server");
    const lines = [...document.querySelectorAll(".path-line")].map((l) => text(l));
    expect(lines).toEqual([
      "Phone → this Mac: on, works while the Mac is awake.",
      "Phone → Away server (Nightloom on a rented always-on computer, Fly): on, works when the Mac sleeps; every project goes along.",
    ]);
    expect(titles()).toEqual(["How your phone reaches Nightloom", "Add a phone", "Phones allowed to send"]);
    expect([...document.querySelectorAll(".remote-qr svg")].map((q) => q.getAttribute("data-qr"))).toEqual(["phone"]);
    expect(text(document.querySelector(".pane"))).toContain("It pairs both");
    // Tokens, addresses, the self-test and the port wait under Advanced, folded.
    const adv = document.querySelector<HTMLElement>('.grp[data-fold="remote/advanced"]');
    expect(adv).toBeTruthy();
    expect(document.querySelector('[aria-label="The listener\'s port"]')).toBeNull();
    adv!.querySelector<HTMLButtonElement>(".gh")!.click();
    await settle();
    expect(titles()).toEqual([
      "How your phone reaches Nightloom",
      "Add a phone",
      "Phones allowed to send",
      "The phone's link",
      "Away server",
      "This Mac's listener",
      "This Mac's own code",
    ]);
    for (const label of ["The listener's port", "The away server's address"])
      expect(document.querySelector(`[aria-label="${label}"]`), label).toBeTruthy();
    // Item 1351: the per-project "available away" switches and Mark all are gone.
    expect(document.querySelector('[aria-label="Mark all projects available away"]')).toBeNull();
    expect(document.querySelector(".away-projects")).toBeNull();
    expect(text(document.querySelector(".pane"))).not.toMatch(/available away|Mark all|Unmark all/);
    const buttons = [...document.querySelectorAll(".pane button")].map((b) => text(b));
    for (const b of ["Sync now", "Test from this Mac", "Regenerate", "Show the token"]) expect(buttons, b).toContain(b);
    expect([...document.querySelectorAll(".remote-qr svg")].map((q) => q.getAttribute("data-qr"))).toEqual(["phone", "mac"]);
    // The fold is his: remembered across a reopen and a relaunch.
    expect(JSON.parse(localStorage.getItem("nightloom.settings.folds") ?? "{}")["remote/advanced"]).toBe(true);
  }, 30_000);

  it("lands a remembered Away server pane on the Phone page", async () => {
    app.settingsOpenOn = "away" as never;
    comp = mount(SettingsModal, { target: document.body });
    await settle();
    expect(text(document.querySelector(".pane .pane-title"))).toBe("Phone");
  }, 30_000);
});
