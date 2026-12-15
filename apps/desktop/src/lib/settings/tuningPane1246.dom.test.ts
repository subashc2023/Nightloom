// @vitest-environment happy-dom
// Item 1246: the Tuning group in Settings, mounted (it replaces a test that read SettingsModal's source — item 980).
// Every field is drawn and bound: a change saves that field, its Reset puts the default back, a refusal shows in
// words under its row and saves nothing; "Fetch now" fetches the prices.
import { afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, tick, unmount } from "svelte";
import type { Tuning } from "../api";

const D: Tuning = { opus_floor: 150_000, fable_floor: 125_000, sonnet_never: true, openrouter_cap_usd: 2.5, openrouter_max_turns: 40, openrouter_model: "z-ai/glm-5.3", batch_cap_usd: 5 };
const calls: { cmd: string; args: unknown }[] = [];
let current: Tuning = { ...D };
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args?: { values?: Tuning }) => {
    calls.push({ cmd, args });
    const reply = () => ({ values: current, defaults: D, prices: { fetched_ms: null, rows: 0, error: null }, error: null });
    if (cmd === "tuning_get" || cmd === "tuning_refresh_prices") return reply();
    if (cmd === "tuning_set") {
      current = { ...args!.values! };
      return reply();
    }
    if (cmd === "search_backends" || cmd.startsWith("list_")) return [];
    return null;
  },
  transformCallback: () => 0,
  Channel: class {},
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

await import("../asides.svelte");
const { app } = await import("../state.svelte");
const SettingsModal = (await import("../SettingsModal.svelte")).default;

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
const FIELDS: [keyof Tuning, string, string][] = [
  ["opus_floor", "Auto-compact floor for Opus and unknown models, thousands of tokens", "200"],
  ["fable_floor", "Auto-compact floor for Fable, thousands of tokens", "150"],
  ["sonnet_never", "Never auto-compact Sonnet chats", "false"],
  ["openrouter_cap_usd", "OpenRouter helper cap, dollars of Claude Code's estimate", "3"],
  ["openrouter_max_turns", "OpenRouter helper turn limit", "50"],
  ["openrouter_model", "OpenRouter helper model id", "z-ai/glm-6"],
  ["batch_cap_usd", "Batch cap per output file, dollars", "10"],
];
const input = (label: string) => document.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!;
const resetFor = (f: string) => document.querySelector<HTMLButtonElement>(`button[aria-label="Reset ${f.replaceAll("_", " ")} to its default"]`)!;
const sets = () => calls.filter((c) => c.cmd === "tuning_set").map((c) => (c.args as { values: Tuning }).values);

async function open(): Promise<void> {
  current = { ...D };
  calls.length = 0;
  app.settingsOpenOn = "claude-code";
  const { setOpen } = await import("./paneState.svelte");
  setOpen("subscription/tuning", true);
  comp = mount(SettingsModal, { target: document.body });
  await settle();
}
function change(el: HTMLInputElement, raw: string): void {
  if (el.type === "checkbox") el.checked = raw === "true";
  else el.value = raw;
  el.dispatchEvent(new Event("change", { bubbles: true }));
}

describe("the Tuning group in Settings", () => {
  it("binds every field to a save and a Reset", async () => {
    await open();
    for (const [f, label, raw] of FIELDS) {
      const el = input(label);
      expect(el, f).not.toBeNull();
      expect(el.disabled, f).toBe(false);
      expect(resetFor(f).disabled, `${f} Reset before a change`).toBe(true);
      change(el, raw);
      await settle();
      const saved = sets().at(-1)!;
      expect(saved[f], f).not.toEqual(D[f]);
      expect({ ...saved, [f]: D[f] }, `${f}: only that field changes`).toEqual(D);
      expect(resetFor(f).disabled, `${f} Reset after a change`).toBe(false);
      resetFor(f).click();
      await settle();
      expect(sets().at(-1)![f], `${f} back to its default`).toEqual(D[f]);
    }
  });

  it("a refused value shows its words under the field and saves nothing", async () => {
    await open();
    change(input("OpenRouter helper cap, dollars of Claude Code's estimate"), "99");
    await settle();
    expect(sets()).toEqual([]);
    expect(document.querySelector(".tune-err")?.textContent?.trim()).not.toBe("");
  });

  it("Fetch now fetches the prices", async () => {
    await open();
    [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Fetch now")!.click();
    await settle();
    expect(calls.some((c) => c.cmd === "tuning_refresh_prices")).toBe(true);
  });
});
