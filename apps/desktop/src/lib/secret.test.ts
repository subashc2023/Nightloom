import { describe, expect, it } from "vitest";
import { cardKind } from "../remote/client";
import {
  BW_ALWAYS_TIP,
  BW_NO_COMMAND_TIP,
  BW_ONCE_TIP,
  DECLINE_TIP,
  SECRET_TOOL,
  USE_TIP,
  bwNotReady,
  commandPrefix,
  defaultQuery,
  firstField,
  isSecretRequest,
  keepLine,
  secretCommand,
  secretView,
  wrapperRefusal,
} from "./secret";

describe("the secret-request card (item 766)", () => {
  it("is the card for request_secret and nothing else", () => {
    expect(isSecretRequest(SECRET_TOOL)).toBe(true);
    expect(isSecretRequest("mcp__nightloom__add_folder")).toBe(false);
    expect(cardKind({ id: "1", name: SECRET_TOOL, input: {}, effect: "mutating" as never })).toBe("secret");
  });

  it("reads the name raised and the reason, never anything else", () => {
    expect(secretView({ name: " github_token ", why: " to push " })).toEqual({ name: "GITHUB_TOKEN", why: "to push", keepAt: null });
    expect(secretView({})).toEqual({ name: "a secret", why: null, keepAt: null });
    expect(secretView(null)).toEqual({ name: "a secret", why: null, keepAt: null });
  });

  it("keeps its tips to two short lines", () => {
    for (const t of [USE_TIP, DECLINE_TIP]) {
      const lines = t.split("\n");
      expect(lines.length).toBeLessThanOrEqual(2);
      for (const l of lines) expect(l.length).toBeLessThanOrEqual(48);
    }
  });
});

describe("From Bitwarden on the secret card (item 766 part 2)", () => {
  it("reads the command the model named, and its prefix as the backend keeps it", () => {
    expect(secretCommand({ name: "X", command: " gh release create v1 " })).toBe("gh release create v1");
    expect(secretCommand({ name: "X" })).toBeNull();
    // The same cases as bitwarden::command_prefix's test.
    expect(commandPrefix("gh release create v1 --notes x")).toBe("gh release create");
    expect(commandPrefix('curl -H "Authorization: x" https://a')).toBe("curl");
    expect(commandPrefix("npm publish")).toBe("npm publish");
    expect(commandPrefix("./deploy.sh prod")).toBe("./deploy.sh prod");
    expect(commandPrefix("TOKEN=$(cat x) gh api")).toBeNull();
    expect(commandPrefix("$(cat x)")).toBeNull();
    expect(commandPrefix(null)).toBeNull();
  });

  it("says which of the three not-ready states it is, with what he does", () => {
    expect(bwNotReady("missing", "mac")).toContain("brew install bitwarden-cli");
    expect(bwNotReady("unauthenticated", "mac")).toContain("bw login");
    expect(bwNotReady("locked", "mac")).toContain("bw unlock --raw");
    expect(bwNotReady("locked", "phone")).toContain("Mac");
    expect(bwNotReady("unlocked", "mac")).toBeNull();
  });

  it("starts the search from the name and picks the password first", () => {
    expect(defaultQuery("GITHUB_TOKEN")).toBe("github");
    expect(defaultQuery("A_NPM_KEY")).toBe("npm");
    expect(firstField({ id: "1", name: "x", host: null, fields: ["username", "password"] })).toBe("password");
    expect(firstField({ id: "1", name: "x", host: null, fields: ["username", "field:token"] })).toBe("field:token");
    expect(firstField({ id: "1", name: "x", host: null, fields: [] })).toBeNull();
  });

  it("keeps its tips to two short lines", () => {
    for (const t of [BW_ONCE_TIP, BW_ALWAYS_TIP, BW_NO_COMMAND_TIP]) {
      const lines = t.split("\n");
      expect(lines.length).toBeLessThanOrEqual(2);
      for (const l of lines) expect(l.length).toBeLessThanOrEqual(48);
    }
  });

  it("never offers Always for a wrapper (item 825), as bitwarden::wrapper_refusal", () => {
    for (const cmd of [
      "bash -c 'gh release create v1'",
      "sh -c x",
      "env GH_TOKEN=x gh",
      "sudo gh release create",
      "xargs gh",
      "eval gh",
      "exec gh",
      "command gh",
      "nohup gh release",
      "time gh release",
      "/usr/bin/env gh",
      "python3 -c 'print(1)'",
      "python3.12 -c x",
      "node -e x",
      "perl -e x",
      "npx --yes x",
      "npm exec -c 'sh -c x'",
      "uv run -- sh -c x",
      "bundle exec -- x",
      "xcrun --run x",
      "sandbox-exec -p x sh",
      "uv tool run -- x",
    ]) {
      const why = wrapperRefusal(commandPrefix(cmd));
      expect(why, cmd).toMatch(/^Not for `/);
      expect(why!.length).toBeLessThan(70);
    }
    expect(wrapperRefusal("gh release create")).toBeNull();
    expect(wrapperRefusal("python3 deploy.py prod")).toBeNull();
    expect(wrapperRefusal("uv run deploy.py")).toBeNull();
    expect(wrapperRefusal("npm publish")).toBeNull();
    expect(wrapperRefusal("./deploy.sh prod")).toBeNull();
    expect(wrapperRefusal(null)).toBeNull();
  });
});

describe("a secret kept for good (item 1217)", () => {
  it("reads the file the model named, and says where the copy goes", () => {
    expect(secretView({ name: "openrouter_key", keep_at: " ~/.config/openrouter/key " })).toEqual({
      name: "OPENROUTER_KEY",
      why: null,
      keepAt: "~/.config/openrouter/key",
    });
    expect(secretView({ name: "K", keep_at: "  " }).keepAt).toBeNull();
    expect(keepLine("~/.config/openrouter/key")).toContain("~/.config/openrouter/key");
    expect(keepLine("~/.config/openrouter/key")).toContain("until you delete it");
  });
});

describe("an aside's secret card on the phone (item 1217)", () => {
  it("the Mac tells the phone the card, and the phone reads it as the aside's", async () => {
    const { phoneAsideAsk } = await import("./asideAsk.svelte");
    const { parseAsideAsk } = await import("../remote/client");
    const call = { id: "s1", name: SECRET_TOOL, input: { name: "OPENROUTER_KEY", keep_at: "~/.config/openrouter/key" } };
    const told = JSON.stringify(phoneAsideAsk({ seq: 7, call }));
    const got = parseAsideAsk(told)!;
    expect(got.seq).toBe(7);
    expect(got.card).toMatchObject({ id: "s1", name: SECRET_TOOL, aside: 7 });
    expect(cardKind(got.card!)).toBe("secret");
    expect(secretView(got.card!.input).keepAt).toBe("~/.config/openrouter/key");
    // Answered or gone: the card goes.
    expect(parseAsideAsk(JSON.stringify(phoneAsideAsk({ seq: 7, call: null })))).toEqual({ seq: 7, card: null });
    // Any other aside event is not a card.
    expect(parseAsideAsk(JSON.stringify({ kind: "delta", seq: 7, text: "hi" }))).toBeNull();
  });
});
