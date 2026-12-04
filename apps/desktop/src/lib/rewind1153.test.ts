import { beforeEach, describe, expect, it, vi } from "vitest";
import { fallbackPlan, filesLine, isBookkeeping, leftSentence, rewoundEdits, rewoundWrites, shortName } from "./rewoundFiles";
import type { Plan } from "./rewindRestore";
import type { SessionEvent } from "./types";

/*
 * Item 1153 (his words: "and why cant i jus fucking delete them bro i wanted to rewind so why cant ifucking
 * rewind"): a rewind rewinds the files too, with no question. With a snapshot every file not changed since
 * goes back; with none, files the turn made go to the trash (emptied after 30 days) and its Edit calls are
 * undone; only his files nothing can put back reach a card — never Nightloom's own thread notes.
 */

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
let plan: Plan;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: Record<string, unknown>) => {
    if (cmd !== "toast_log") calls.push({ cmd, args });
    if (cmd === "rewind_files") return plan;
    if (cmd === "canonical_paths") return args.paths;
    if (cmd === "restore_rewound_files") {
      const paths = args.paths as string[];
      const added = args.added as string[];
      const root = args.root as string;
      return {
        restored: paths,
        aside: { folder: added.length ? "/cfg/rewound/x" : null, moved: added.map((p) => ({ from: `${root}/${p}`, to: `/cfg/rewound/x/${p}` })), skipped: [] },
        skipped: [],
        after: "AFTER",
        before: "BEFORE",
        kept: [],
      };
    }
    if (cmd === "set_aside_files") {
      const paths = args.paths as string[];
      return { folder: "/cfg/rewound/y", moved: paths.map((p) => ({ from: p, to: `/cfg/rewound/y${p}` })), skipped: [] };
    }
    if (cmd === "undo_tool_edits") {
      const edits = args.edits as { path: string }[];
      const paths = [...new Set(edits.map((e) => e.path))];
      return { restored: paths, skipped: [], kept: paths.map((p) => ({ from: p, to: `/cfg/rewound/z/overwritten${p}` })) };
    }
    if (cmd === "put_back_files") return { restored: (args.items as { to: string }[]).map((i) => i.to), skipped: [], kept: [] };
    return null;
  }),
}));

const AT = "2026-01-01T00:00:00Z";
const user = (text: string): SessionEvent => ({ event: "user_message", text, at: AT });
const created: SessionEvent = { event: "session_created", id: "chat-1", at: AT };
let n = 0;
const ran = (name: string, input: Record<string, unknown>): SessionEvent =>
  ({ event: "assistant_message", model: "m", blocks: [{ type: "tool_use", id: `t-${++n}`, name, input }], stop_reason: null, usage: { input_tokens: 0, output_tokens: 0 }, at: AT }) as SessionEvent;
const result = (id: string, content: string, error = false): SessionEvent => ({ event: "tool_result", tool_use_id: id, name: "x", content, is_error: error, at: AT }) as SessionEvent;

const rewindCall = vi.fn(async () => [...app.events, { event: "rewind", to: 2, at: AT }] as SessionEvent[]);
const unrewindCall = vi.fn(async () => app.events);
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  rewind: (...a: unknown[]) => rewindCall(...(a as [])),
  unrewind: (...a: unknown[]) => unrewindCall(...(a as [])),
  setUndoMenu: vi.fn(async () => {}),
}));
const { app, rewindTo, runToastAction } = await import("./state.svelte");

const settle = async () => {
  for (let i = 0; i < 30; i++) await Promise.resolve();
};
const live = (ev: SessionEvent[]) => ev.map(() => true);

/** His 2026-12-04 rewind: a mid-turn message whose turn's shell command wrote the thread notes. */
const THREAD = "/u/Nightloom/projects/ICS-51/.agents/threads/midterm-studying/thread.md";
const LOG = "/u/Nightloom/projects/ICS-51/.agents/threads/midterm-studying/log.md";
const NOSNAP: Plan = { git: true, root: "/proj", start: null, end: null, now: null, files: [], note: "No file snapshot for this turn (it ran before snapshots, or its snapshot was skipped), so its files cannot be restored." };

beforeEach(() => {
  calls.length = 0;
  rewindCall.mockClear();
  unrewindCall.mockClear();
  app.activeSessionId = "chat-1";
  app.busy = false;
  app.connection = { workspace: "/proj" } as typeof app.connection;
  app.rewindRestore = null;
  app.rewoundWrites = null;
  app.rewindConfirm = null;
  app.toasts = [];
});

describe("item 1153: what is Nightloom's own", () => {
  it("thread notes and logs are bookkeeping; his files, memory and homework are not", () => {
    expect(isBookkeeping(THREAD)).toBe(true);
    expect(isBookkeeping(LOG)).toBe(true);
    expect(isBookkeeping(".agents/threads/x/log.md")).toBe(true);
    expect(isBookkeeping("/Users/s/.nightloom/home/notes.md")).toBe(true);
    expect(isBookkeeping("/u/projects/ICS-51/.agents/memory/course-progress.md")).toBe(false);
    expect(isBookkeeping("/u/projects/ICS-51/.agents/files/homework/homework8.md")).toBe(false);
    expect(isBookkeeping("/proj/src/threads/a.ts")).toBe(false);
  });
});

describe("item 1153: the transcript's own calls when no snapshot holds the files", () => {
  const events: SessionEvent[] = [
    created,
    user("go"),
    ran("Write", { file_path: "/proj/new.md", content: "x" }),
    result("t-1", "File created successfully at: /proj/new.md"),
    ran("Edit", { file_path: "/proj/a.md", old_string: "one", new_string: "ONE" }),
    result("t-2", "ok"),
    ran("MultiEdit", { file_path: "/proj/a.md", edits: [{ old_string: "two", new_string: "TWO", replace_all: true }] }),
    result("t-3", "ok"),
    ran("Edit", { file_path: "/proj/failed.md", old_string: "a", new_string: "b" }),
    result("t-4", "no match", true),
    ran("Write", { file_path: "/proj/replaced.md", content: "y" }),
    result("t-5", "The file /proj/replaced.md has been updated"),
    ran("Bash", { command: `cat >> ${THREAD} <<'EOF'\nnote\nEOF` }),
    ran("Bash", { command: "echo hi > /proj/out.txt && echo x > /tmp/elsewhere.txt" }),
  ];
  beforeEach(() => {
    n = 0;
  });
  it("reads the Edit calls in order, without failed ones, and names files a Write replaced", () => {
    n = 0;
    const got = rewoundEdits(events, live(events), 1);
    expect(got.edits).toEqual([
      { path: "/proj/a.md", old: "one", new: "ONE", all: false },
      { path: "/proj/a.md", old: "two", new: "TWO", all: true },
    ]);
    expect(got.whole).toEqual(["/proj/new.md", "/proj/replaced.md"]);
  });
  it("trashes what the turn made, undoes its edits, and asks only about his files nothing can put back", () => {
    const written = rewoundWrites(events, live(events), 1);
    const p = fallbackPlan(written, rewoundEdits(events, live(events), 1), "/proj");
    expect(p.trash).toEqual(["/proj/new.md"]);
    expect(p.undo.map((e) => e.path)).toEqual(["/proj/a.md", "/proj/a.md"]);
    // The thread note (bookkeeping) and the shell guess outside the folder are never asked about.
    expect(p.left.map((w) => w.path)).toEqual(["/proj/replaced.md", "/proj/out.txt"]);
  });
  it("his 2026-12-04 case: the turn only wrote its own thread notes — no card at all", () => {
    const ev: SessionEvent[] = [created, user("go"), ran("Bash", { command: `cd /u/Nightloom/projects/ICS-51 && printf x >> ${THREAD} && printf y >> ${LOG}` })];
    const written = rewoundWrites(ev, live(ev), 1);
    expect(written.map((w) => w.path)).toEqual([THREAD, LOG]);
    expect(fallbackPlan(written, rewoundEdits(ev, live(ev), 1), "/u/Nightloom/projects/ICS-51").left).toEqual([]);
  });
});

describe("item 1153: the words", () => {
  it("one plain sentence, no jargon", () => {
    for (const k of [1, 2, 5]) {
      const s = leftSentence(k);
      expect(s).not.toMatch(/snapshot|a guess|shell|reads them as real/i);
      expect(s).toMatch(/Keep .* or move .* to the trash \(kept 30 days\)\?$/);
    }
    expect(leftSentence(1)).toBe("The undone turn changed 1 file Nightloom can't put back. Keep it as it is, or move it to the trash (kept 30 days)?");
    expect(leftSentence(2)).toContain("2 files");
  });
  it("short names: the file and its folder", () => {
    expect(shortName(THREAD)).toEqual({ name: "thread.md", folder: "midterm-studying" });
    expect(shortName("notes.md")).toEqual({ name: "notes.md", folder: "" });
  });
  it("the rewind's line", () => {
    expect(filesLine(2, 1)).toBe("2 files put back, 1 new file to the trash");
    expect(filesLine(1, 0)).toBe("1 file put back");
    expect(filesLine(0, 0)).toBe("");
  });
});

describe("item 1153: a rewind rewinds the files, with no question", () => {
  it("with snapshots: no confirm, every unchanged file goes back, no card, one line with Undo", async () => {
    plan = {
      git: true,
      root: "/proj",
      start: "S",
      end: "E",
      now: "N",
      files: [
        { path: "notes.md", how: "modified", since: false },
        { path: ".agents/threads/t/thread.md", how: "modified", since: false },
        { path: "made.md", how: "added", since: false },
      ],
      note: null,
    };
    app.events = [created, user("one"), user("two"), ran("Bash", { command: "python3 x.py" })];
    await rewindTo(2, true);
    await settle();
    expect(app.rewindConfirm).toBeNull();
    const r = calls.filter((c) => c.cmd === "restore_rewound_files");
    expect(r.map((c) => [c.args.paths, c.args.added])).toEqual([[["notes.md", ".agents/threads/t/thread.md"], ["made.md"]]]);
    expect(app.rewindRestore).toBeNull();
    expect(app.rewoundWrites).toBeNull();
    const toast = app.toasts.find((t) => t.action?.label === "Undo")!;
    expect(toast.text).toContain("2 files put back, 1 new file to the trash");
    // Undo brings the messages and the files back.
    runToastAction(toast.id);
    await settle();
    expect(unrewindCall).toHaveBeenCalledTimes(1);
    expect(calls.filter((c) => c.cmd === "restore_rewound_files").at(-1)!.args).toMatchObject({ from: "BEFORE", guard: "AFTER" });
  });
  it("his case: no snapshot, the turn wrote only its thread notes by shell — no card, nothing moved", async () => {
    plan = NOSNAP;
    app.events = [created, user("one"), user("two"), ran("Bash", { command: `printf x >> ${THREAD}` })];
    await rewindTo(2, true);
    await settle();
    expect(app.rewoundWrites).toBeNull();
    expect(calls.map((c) => c.cmd)).not.toContain("set_aside_files");
  });
  it("no snapshot: made files go to the trash, edits are undone, and Undo puts both back", async () => {
    plan = NOSNAP;
    n = 0;
    app.events = [
      created,
      user("one"),
      user("two"),
      ran("Write", { file_path: "/proj/new.md", content: "x" }),
      result("t-1", "File created successfully at: /proj/new.md"),
      ran("Edit", { file_path: "/proj/a.md", old_string: "one", new_string: "ONE" }),
      result("t-2", "ok"),
    ];
    await rewindTo(2, true);
    await settle();
    expect(calls.find((c) => c.cmd === "set_aside_files")!.args.paths).toEqual(["/proj/new.md"]);
    expect(calls.find((c) => c.cmd === "undo_tool_edits")!.args.edits).toEqual([{ path: "/proj/a.md", old: "one", new: "ONE", all: false }]);
    expect(app.rewoundWrites).toBeNull();
    const toast = app.toasts.find((t) => t.action?.label === "Undo")!;
    expect(toast.text).toContain("1 file put back, 1 new file to the trash");
    runToastAction(toast.id);
    await settle();
    expect(calls.find((c) => c.cmd === "put_back_files")!.args.items).toEqual([
      { to: "/proj/new.md", copy: "/cfg/rewound/y/proj/new.md", over: false },
      { to: "/proj/a.md", copy: "/cfg/rewound/z/overwritten/proj/a.md", over: true },
    ]);
  });
  it("no snapshot and a Write replaced his file: the card asks about that file only", async () => {
    plan = NOSNAP;
    n = 0;
    app.events = [created, user("one"), user("two"), ran("Write", { file_path: "/proj/his.md", content: "x" }), result("t-1", "The file /proj/his.md has been updated")];
    await rewindTo(2, true);
    await settle();
    expect(app.rewoundWrites?.files.map((f) => f.path)).toEqual(["/proj/his.md"]);
    expect(calls.map((c) => c.cmd)).not.toContain("set_aside_files");
  });
});
