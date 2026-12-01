import { describe, expect, it } from "vitest";
import { addPhoneLine, awayPathLine, awayPathOk, macPathLine, macPathOk, maskedLink, phoneLine, phoneWanted, remoteNavLine } from "./phoneSettings";
import type { RemoteStatus } from "./types";

const base: RemoteStatus = { on: true, address: "100.1.2.3", port: 8642, keep_awake: false, has_token: true, token: null, setup_url: null, qr_svg: null };

describe("item 588: Settings → Phone says what the switch does", () => {
  it("off says the phone cannot reach it", () => {
    expect(phoneLine({ ...base, on: false, wanted: false })).toMatch(/^Off/);
    expect(phoneWanted({ ...base, on: false, wanted: false })).toBe(false);
  });
  it("on and waiting for Tailscale is still on", () => {
    const st = { ...base, on: false, wanted: true, phone_kind: "both" as const };
    expect(phoneWanted(st)).toBe(true);
    expect(phoneLine(st)).toMatch(/^On, waiting for Tailscale/);
  });
  it("both hosts names the lid closed", () => {
    expect(phoneLine({ ...base, wanted: true, phone_kind: "both" })).toMatch(/away server when the lid is closed/);
  });
  it("an older backend without wanted reads the listener", () => {
    expect(phoneWanted(base)).toBe(true);
  });
  it("the printed link never carries a token", () => {
    expect(maskedLink("https://a.fly.dev/#token=abc&mac=x&mt=def")).toBe("https://a.fly.dev/#…");
  });
});

describe("item 1060: one sentence per path", () => {
  const away = {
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
      { id: "a", name: "A", available: true },
      { id: "b", name: "B", available: true },
      { id: "c", name: "C", available: false },
    ],
  };
  it("the Mac path: on while awake, waiting, off", () => {
    expect(macPathLine({ ...base, wanted: true })).toBe("Phone → this Mac: on, works while the Mac is awake.");
    expect(macPathLine({ ...base, on: false, wanted: true })).toMatch(/waiting for Tailscale/);
    expect(macPathLine({ ...base, on: false, wanted: false })).toMatch(/: off\./);
    expect(macPathOk({ ...base, on: false, wanted: true })).toBe(false);
  });
  it("the away path: glossed, Fly named, projects counted", () => {
    expect(awayPathLine(away)).toBe(
      "Phone → Away server (Nightloom on a rented always-on computer, Fly): on, works when the Mac sleeps; 2 projects go along.",
    );
    expect(awayPathOk(away)).toBe(true);
    expect(awayPathLine({ ...away, url: "" })).toMatch(/off — add its address under Advanced/);
    expect(awayPathLine({ ...away, url: "https://x.example.com" })).not.toMatch(/Fly/);
    expect(awayPathLine({ ...away, last_error: "502" })).toMatch(/last sync failed/);
    expect(awayPathOk({ ...away, last_error: "502" })).toBe(false);
    expect(awayPathLine({ ...away, token_found: false })).toMatch(/no token yet/);
  });
  it("the nav row says which paths are on, never off while one is", () => {
    expect(remoteNavLine({ ...base, wanted: true }, away)).toBe("Mac + away");
    expect(remoteNavLine({ ...base, on: false, wanted: false }, away)).toBe("away");
    expect(remoteNavLine({ ...base, wanted: true }, { ...away, url: "" })).toBe("Mac");
    expect(remoteNavLine(null, null)).toBe("off");
  });
  it("the one code says what it pairs", () => {
    const on = { ...base, wanted: true, phone_qr_svg: "<svg/>" };
    expect(addPhoneLine({ ...on, phone_kind: "both" })).toMatch(/pairs both/);
    expect(addPhoneLine({ ...on, phone_kind: "mac" })).toMatch(/pairs this Mac only/);
    expect(addPhoneLine({ ...base, wanted: false, on: false })).toMatch(/Turn the switch/);
  });
});
