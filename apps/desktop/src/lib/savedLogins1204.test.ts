import { describe, expect, it, vi } from "vitest";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
import { filledWords, isLoginRequest, loginHost, loginLine, loginUsername, outcomeWords, pickInput, vaultWords, whenWords } from "./savedLogins";

describe("item 1204 saved logins", () => {
  it("knows its tool and reads the model's host and account", () => {
    expect(isLoginRequest("mcp__nightloom__use_saved_login")).toBe(true);
    expect(isLoginRequest("mcp__nightloom__use_saved_login_x")).toBe(false);
    expect(loginHost({ host: " github.com " })).toBe("github.com");
    expect(loginUsername({ host: "a", username: "" })).toBeNull();
    expect(loginLine("uci.edu")).toBe("The agent wants to sign in to uci.edu using your saved login details.");
  });
  it("puts his account pick into the allow, never anything else", () => {
    expect(pickInput({ host: "github.com" }, "octo")).toEqual({ host: "github.com", username: "octo" });
    expect(pickInput({ host: "github.com" }, null)).toEqual({ host: "github.com" });
  });
  it("words the vault, the fill and the history", () => {
    expect(vaultWords("unlocked")).toBeNull();
    expect(vaultWords("locked")).toMatch(/locked/);
    expect(filledWords({ user: true, pass: false })).toMatch(/Next/);
    expect(outcomeWords("timed_out")).toBe("Timed out");
    const now = new Date("2026-12-06T12:00:00Z");
    expect(whenWords("2026-12-02T12:00:00Z", now)).toBe("4d ago");
    expect(whenWords("2026-11-27T12:00:00Z", now)).toBe("Nov 27");
  });
});
