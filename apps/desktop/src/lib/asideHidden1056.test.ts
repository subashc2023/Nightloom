/*
 * Item 1056 (his "this is maybe the thirtieth fucking time that I've asked you to match the functionality of asides
 * and main chats"): ASIDE_HIDDEN (asideControls.ts) is empty unless each key cites one of his ANSWERED blockers in
 * APPROVED_BY — agents may not add entries. ASIDE_PENDING lists what an aside draws but cannot run yet, each naming
 * the blocker that asks him. The composer-control parity itself is aside1056parity.dom.test.ts.
 */
import { describe, expect, it } from "vitest";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { ASIDE_HIDDEN, APPROVED_BY, ASIDE_PENDING, ASIDE_GAPS, ASIDE_BEHAVIOURS, ASIDE_CONTROL_GAPS } from "./asideControls";
import { TRANSCRIPT_FEATURES } from "./transcriptFeatures";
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

  // Item 1192: the open differences may only shrink. Lower this number when you close one; never raise it — a new
  // chat-only feature gets an aside path, or his answered blocker (`his: <id>` / `blocker`).
  // 19 since item 1192b (2026-12-05): checkpoint, liveModel, keepWarmNotice, budgetStop closed.
  // 18 since item 1192c (2026-12-05): composerChips closed.
  // 17 since item 1192c: prewarm closed.
  // 16 since item 1192c: versions closed.
  // 14 since item 1192c: logLines and nextChat approved (his blocker 2499); chatgptOnly built, narrowed to chatgptMidTurn.
  // 12 since item 1220 (2026-12-06): askAsideInAside and heldPassage closed. 9 since item 1192d (merge 2026-12-07):
  // chatgptMidTurn approved (his blocker 2502); toolImages and rewoundWrites closed. 7 since item 1201 (merge
  // 2026-12-07): phoneTrace and phoneRun closed (phoneMessageTools narrowed).
  // 6 since item 1297a (2026-12-15): comments closed (item 1191 had landed; the table still listed it).
  const ASIDE_GAPS_MAX = 6;
  it("1192: ASIDE_GAPS may only shrink, and every gap is still used by a parity row", () => {
    expect(Object.keys(ASIDE_GAPS).length, "ASIDE_GAPS grew — give the aside the feature, or ask him (a blocker)").toBeLessThanOrEqual(ASIDE_GAPS_MAX);
    for (const [k, words] of Object.entries(ASIDE_GAPS)) expect(words.length, k).toBeGreaterThan(20);
    // The mounted check's controls drawn in the chat only: 2 on 2026-12-05 (Edit / Remove this reply). Only shrinks.
    expect(Object.keys(ASIDE_CONTROL_GAPS).length).toBeLessThanOrEqual(2);
    for (const [sig, key] of Object.entries(ASIDE_CONTROL_GAPS)) expect(key in ASIDE_GAPS, sig).toBe(true);
  });

  it("1192: every `his: <id>` and `blocker` in the parity tables is one of his answered blockers", () => {
    const ids: number[] = [];
    for (const w of Object.values(TRANSCRIPT_FEATURES)) if (w.in === "mainOnly" && w.blocker !== undefined) ids.push(w.blocker);
    for (const row of Object.values(ASIDE_BEHAVIOURS))
      for (const p of [row.tab, row.card]) {
        const m = /^his: (\d+)$/.exec(p);
        if (m) ids.push(Number(m[1]));
      }
    const dir = BLOCKERS.find((d) => existsSync(d)) ?? "";
    if (!dir) return;
    for (const id of ids) {
      const f = readdirSync(dir).find((n) => n.startsWith(`${id}-`));
      expect(f, `blocker ${id} not found`).toBeTruthy();
      expect(readFileSync(dir + f, "utf8"), `blocker ${id}`).toMatch(/status:\s*answered/);
    }
  });
});
