/*
 * Item 1056 (his "this is maybe the thirtieth fucking time that I've asked you to match the functionality of asides
 * and main chats"): ASIDE_HIDDEN (asideControls.ts) is empty unless each key cites one of his ANSWERED blockers in
 * APPROVED_BY — agents may not add entries. ASIDE_PENDING lists what an aside draws but cannot run yet, each naming
 * the blocker that asks him. The composer-control parity itself is aside1056parity.dom.test.ts.
 */
import { describe, expect, it } from "vitest";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { ASIDE_HIDDEN, APPROVED_BY, ASIDE_PENDING } from "./asideControls";
import { APP_COMMANDS } from "./appCommands";

// From apps/desktop (vitest's root): nightshift-code's blockers, beside the worktrees on his Mac.
const cwd = (globalThis as unknown as { process: { cwd(): string } }).process.cwd();
const BLOCKERS = [`${cwd}/../../../nightshift-code/blockers/`, `${cwd}/../../../../nightshift-code/blockers/`];

describe("1056: nothing is hidden from asides without his answered blocker", () => {
  it("ASIDE_HIDDEN: every key cites an answered blocker in APPROVED_BY", () => {
    const dir = BLOCKERS.find((d) => existsSync(d)) ?? "";
    for (const key of Object.keys(ASIDE_HIDDEN)) {
      const id = APPROVED_BY[key];
      expect(id, `${key}: hidden from asides with no answered blocker of his — agents may not add entries`).toBeTypeOf("number");
      // Where the blockers are on disk (his Mac), the blocker must be answered.
      if (dir) {
        const f = readdirSync(dir).find((n) => n.startsWith(`${id}-`));
        expect(f, `${key}: blocker ${id} not found`).toBeTruthy();
        expect(readFileSync(dir + f, "utf8")).toMatch(/status:\s*answered/);
      }
    }
  });

  it("ASIDE_PENDING: each names a blocker, and the slash commands list them in an aside", () => {
    for (const [k, id] of Object.entries(ASIDE_PENDING)) expect(id, k).toBeGreaterThan(0);
    for (const name of ["handoff", "aside", "fork", "schedule", "council"]) {
      expect(APP_COMMANDS.find((c) => c.name === name)!.notInAside, name).toBeNull();
    }
  });
});

