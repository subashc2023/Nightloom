import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { canonOf, commitsMade, notRestorable, planParts, splitParts, tickedAtFirst, type Plan } from "./rewindRestore";
import type { SessionEvent } from "./types";

/*
 * Item 1087 (his words: "there should be some option to either rewind just that message, or the default
 * honestly should be to rewind the files as well"): a rewind whose turns changed files asks first — "Rewind
 * messages and files" (the default) or "Messages only" — and a file changed after the turn is never written
 * over unless he ticks it. The backend is mocked at `invoke`; `turn_snapshot.rs` and `set_aside.rs` test
 * the git side (a folder outside git, a nested repository, the copy kept before an overwrite).
 */

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
let plan: Plan;
let gate: Promise<void> | null = null;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    if (cmd === "rewind_files") {
      if (gate) await gate;
      return plan;
    }
    // Item 1102: /tmp is a symlink to /private/tmp, as his PersonalProjects folders are links.
    if (cmd === "canonical_paths") return (args.paths as string[]).map((p) => p.replace(/^\/tmp\//, "/private/tmp/"));
    if (cmd === "restore_rewound_files") {
      const paths = args.paths as string[];
      const added = args.added as string[];
      const root = args.root as string;
      return {
        restored: paths,
        aside: { folder: added.length ? "/cfg/rewound/x" : null, moved: added.map((p) => ({ from: `${root}/${p}`, to: `/cfg/rewound/x/${p}` })), skipped: [] },
        skipped: [],
        after: `AFTER:${root}`,
        before: `BEFORE:${root}`,
        kept: ((args.overwrite as string[] | undefined) ?? []).map((p) => ({ from: `${root}/${p}`, to: `/cfg/rewound/x/overwritten/${p}` })),
      };
    }
    return null;
  }),
}));

const AT = "2026-01-01T00:00:00Z";
const user = (text: string): SessionEvent => ({ event: "user_message", text, at: AT });
const created: SessionEvent = { event: "session_created", id: "chat-1", at: AT };
const ran = (name: string, input: Record<string, unknown>): SessionEvent =>
  ({ event: "assistant_message", model: "m", blocks: [{ type: "tool_use", id: `t-${name}`, name, input }], stop_reason: null, usage: { input_tokens: 0, output_tokens: 0 }, at: AT }) as SessionEvent;
/** The PoC 6 shape: a wrap-up turn whose shell command edited files no tool names. */
const base: SessionEvent[] = [created, user("one"), user("wrap up"), ran("Bash", { command: "python3 edit.py" })];
const rewindCall = vi.fn(async () => [...base, { event: "rewind", to: 2, at: AT }] as SessionEvent[]);
const unrewindCall = vi.fn(async () => base);
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  rewind: (...a: unknown[]) => rewindCall(...(a as [])),
  unrewind: (...a: unknown[]) => unrewindCall(...(a as [])),
  transcript: vi.fn(async () => base),
  setUndoMenu: vi.fn(async () => {}),
}));
const { app, rewindTo, rewindChoice, answerRewindConfirm, runToastAction, askBeforeRewindingFiles } = await import("./state.svelte");
// Item 1153: the confirm is off by default; these tests of it turn it on.
askBeforeRewindingFiles(true);

const full: Plan = {
  git: true,
  root: "/proj",
  start: "S",
  end: "E",
  now: "N",
  files: [
    { path: "notes.md", how: "modified", since: false },
    { path: "his.md", how: "modified", since: true },
  ],
  note: null,
  moved: null,
  nested: [
    {
      git: true,
      root: "/proj/.agents",
      start: "S2",
      end: "E2",
      now: "N2",
      files: [
        { path: "threads/poc/thread.md", how: "modified", since: false },
        { path: "log.md", how: "added", since: false },
      ],
      note: null,
      moved: { from: "aaaaaaa", to: "bbbbbbb", commits: 2 },
      nested: [],
    },
  ],
};

const settle = async () => {
  for (let i = 0; i < 20; i++) await Promise.resolve();
};
const restores = () => calls.filter((c) => c.cmd === "restore_rewound_files");

beforeEach(() => {
  calls.length = 0;
  rewindCall.mockClear();
  unrewindCall.mockClear();
  plan = structuredClone(full);
  app.events = [...base];
  app.activeSessionId = "chat-1";
  app.busy = false;
  app.connection = { workspace: "/proj" } as typeof app.connection;
  app.rewindRestore = null;
  app.rewoundWrites = null;
  app.rewindConfirm = null;
  app.toasts = [];
  gate = null;
});
afterEach(() => vi.useRealTimers());

describe("item 1087: the plan as the confirm shows it", () => {
  it("lists the folder's files and each nested repository's, under the folder's own paths", () => {
    const got = planParts(full, "/proj", [])!;
    expect(got.parts.map((p) => p.root)).toEqual(["/proj", "/proj/.agents"]);
    expect(got.files.map((f) => [f.show ?? f.path, f.part ?? 0, f.path])).toEqual([
      ["notes.md", 0, "notes.md"],
      ["his.md", 0, "his.md"],
      [".agents/threads/poc/thread.md", 1, "threads/poc/thread.md"],
      [".agents/log.md", 1, "log.md"],
    ]);
    // Ticked to start with: all but the one changed after the turn.
    expect(got.files.map(tickedAtFirst)).toEqual([true, false, true, true]);
  });
  it("one call per repository; a ticked changed-since file rides as an overwrite", () => {
    const { files } = planParts(full, "/proj", [])!;
    expect(splitParts(files, tickedAtFirst)).toEqual([
      { part: 0, paths: ["notes.md"], added: [], overwrite: [] },
      { part: 1, paths: ["threads/poc/thread.md"], added: ["log.md"], overwrite: [] },
    ]);
    expect(splitParts(files, () => true)[0]).toEqual({ part: 0, paths: ["notes.md", "his.md"], added: [], overwrite: ["his.md"] });
  });
  it("names what a restore cannot put back: commits, and files outside every snapshot", () => {
    expect(commitsMade(full)).toEqual(["2 commits in .agents (aaaaaaa → bbbbbbb)"]);
    const { parts, files } = planParts(full, "/proj", [])!;
    const written = [
      { path: "notes.md", how: "edited" as const, tool: "Edit" },
      { path: "/tmp/out.txt", how: "created" as const, tool: "Write" },
      { path: "/proj/.agents/log.md", how: "created" as const, tool: "Write" },
      { path: "guess.txt", how: "shell" as const, tool: "Bash" },
    ];
    expect(notRestorable(parts, files, "/proj", written)).toEqual(["/tmp/out.txt"]);
  });
  it("a folder with no snapshot of the turn has nothing to ask about", () => {
    expect(planParts({ ...full, start: null }, "/proj", [])).toBeNull();
  });
});

describe("item 1087: a rewind after file changes asks, and restores by default", () => {
  it("asks before anything is rewound; the default answer rewinds and restores every unchanged file", async () => {
    const going = rewindTo(2, true);
    await settle();
    expect(app.rewindConfirm).not.toBeNull();
    expect(rewindCall).not.toHaveBeenCalled();
    expect(app.rewindConfirm!.commits).toEqual(["2 commits in .agents (aaaaaaa → bbbbbbb)"]);
    answerRewindConfirm("files");
    await going;
    expect(app.rewindConfirm).toBeNull();
    expect(rewindCall).toHaveBeenCalledTimes(1);
    expect(restores().map((c) => c.args)).toEqual([
      { chat: "chat-1", root: "/proj", from: "S", guard: "E", paths: ["notes.md"], added: [] },
      { chat: "chat-1", root: "/proj/.agents", from: "S2", guard: "E2", paths: ["threads/poc/thread.md"], added: ["log.md"] },
    ]);
    // his.md changed after the turn: not sent, not overwritten.
    expect(JSON.stringify(restores())).not.toContain("his.md");
    // Item 1153: no card stays; the rewind's line says what happened.
    expect(app.rewindRestore).toBeNull();
    expect(app.toasts.some((t) => t.text.includes("2 files put back, 1 new file to the trash, 1 file you changed since left as it is"))).toBe(true);
    // The folder was read once: no second plan after the rewind.
    expect(calls.filter((c) => c.cmd === "rewind_files")).toHaveLength(1);
  });
  it("Undo of that rewind brings the messages back and the files with them", async () => {
    const going = rewindTo(2, true);
    await settle();
    answerRewindConfirm("files");
    await going;
    const undo = app.toasts.find((t) => t.action?.label === "Undo")!;
    runToastAction(undo.id);
    await settle();
    expect(unrewindCall).toHaveBeenCalledTimes(1);
    // Each repository written back from the folder as the restore found it.
    expect(restores().slice(2).map((c) => [c.args.root, c.args.from, c.args.guard, c.args.paths])).toEqual([
      ["/proj", "BEFORE:/proj", "AFTER:/proj", ["notes.md"]],
      ["/proj/.agents", "BEFORE:/proj/.agents", "AFTER:/proj/.agents", ["threads/poc/thread.md", "log.md"]],
    ]);
  });
  it("Messages only rewinds, touches no file, and no card asks again", async () => {
    const going = rewindTo(2, true);
    await settle();
    answerRewindConfirm("messages");
    await going;
    expect(rewindCall).toHaveBeenCalledTimes(1);
    expect(restores()).toHaveLength(0);
    expect(app.rewindRestore).toBeNull();
    expect(app.rewoundWrites).toBeNull();
  });
  it("Cancel rewinds nothing", async () => {
    const going = rewindTo(2, true);
    await settle();
    answerRewindConfirm(null);
    await going;
    expect(rewindCall).not.toHaveBeenCalled();
    expect(restores()).toHaveLength(0);
    expect(app.toasts).toHaveLength(0);
  });
  it("a file changed after the turn is overwritten only when he ticks it, and says a copy was kept", async () => {
    const going = rewindTo(2, true);
    await settle();
    answerRewindConfirm("files", { "his.md": true });
    await going;
    expect(restores()[0].args).toEqual({ chat: "chat-1", root: "/proj", from: "S", guard: "E", paths: ["notes.md", "his.md"], added: [], overwrite: ["his.md"] });
    expect(app.rewindRestore).toBeNull();
  });
  it("every file unticked is Messages only", async () => {
    const going = rewindTo(2, true);
    await settle();
    answerRewindConfirm("files", { "notes.md": false, ".agents/threads/poc/thread.md": false, ".agents/log.md": false });
    await going;
    expect(rewindCall).toHaveBeenCalledTimes(1);
    expect(restores()).toHaveLength(0);
  });
  it("turns that ran no tool rewind at once, as before", async () => {
    app.events = [created, user("one"), user("two")];
    await rewindTo(2, true);
    expect(app.rewindConfirm).toBeNull();
    expect(rewindCall).toHaveBeenCalledTimes(1);
    // The folder is read only after the rewind (the card's plan), never before.
    expect(calls[0]?.cmd).toBe("rewind_files");
  });
  it("turns that changed nothing rewind at once, and the folder is read once", async () => {
    plan = { ...full, files: [], nested: [], note: "The rewound turns changed no files." };
    await rewindTo(2, true);
    await settle();
    expect(app.rewindConfirm).toBeNull();
    expect(rewindCall).toHaveBeenCalledTimes(1);
    expect(calls.filter((c) => c.cmd === "rewind_files")).toHaveLength(1);
  });
  it("a rewind from the phone is not asked on the Mac, and its files go back with it (item 1153)", async () => {
    await rewindTo(2, AT);
    await settle();
    expect(app.rewindConfirm).toBeNull();
    expect(rewindCall).toHaveBeenCalledTimes(1);
    expect(restores()).toHaveLength(2);
    expect(app.rewindRestore).toBeNull();
  });
  it("a folder slow to read does not hold the rewind: messages go, the card offers the files after", async () => {
    vi.useFakeTimers();
    let open!: () => void;
    gate = new Promise<void>((r) => (open = r));
    const going = rewindTo(2, true);
    await vi.advanceTimersByTimeAsync(2600);
    await going;
    expect(app.rewindConfirm).toBeNull();
    expect(rewindCall).toHaveBeenCalledTimes(1);
    expect(restores()).toHaveLength(0);
    open();
    await vi.advanceTimersByTimeAsync(1);
    // Item 1153: when the folder answers, its files go back, with a line.
    expect(restores()).toHaveLength(2);
    expect(app.toasts.some((t) => t.text.startsWith("Rewound files: 2 files put back"))).toBe(true);
  });
  it("another chat opened while the confirm stood: nothing is rewound there", async () => {
    const choice = rewindChoice(2, true);
    await settle();
    app.activeSessionId = "chat-2";
    answerRewindConfirm("files");
    expect(await choice).toBeNull();
  });

  it("review: the rewind's Undo undoes its own restore, even after another card replaced it", async () => {
    const going = rewindTo(2, true);
    await settle();
    answerRewindConfirm("files");
    await going;
    const undo = app.toasts.find((t) => t.action?.label === "Undo")!;
    // A later rewind's card, with its own restore to undo.
    const other = { ...app.rewindRestore!, root: "/other", undo: { from: "OTHER", guard: "OG", paths: ["x.md"] }, undoMore: [] };
    app.rewindRestore = other;
    runToastAction(undo.id);
    await settle();
    const undone = restores().slice(2);
    expect(undone.map((c) => c.args.from)).toEqual(["BEFORE:/proj", "BEFORE:/proj/.agents"]);
    expect(JSON.stringify(undone)).not.toContain("OTHER");
    // The other card's undo is still there to offer.
    expect(app.rewindRestore!.undo?.from).toBe("OTHER");
  });
  it("review: the same Undo still undoes the files after a Messages-only rewind cleared the card", async () => {
    const going = rewindTo(2, true);
    await settle();
    answerRewindConfirm("files");
    await going;
    const undo = app.toasts.find((t) => t.action?.label === "Undo")!;
    app.rewindRestore = null;
    runToastAction(undo.id);
    await settle();
    expect(restores().slice(2).map((c) => c.args.from)).toEqual(["BEFORE:/proj", "BEFORE:/proj/.agents"]);
  });
  it("review: a second click while the folder is read opens no second confirm", async () => {
    let open!: () => void;
    gate = new Promise<void>((r) => (open = r));
    const first = rewindChoice(2, true);
    const second = rewindChoice(2, true);
    expect(await second).toBeNull();
    open();
    await settle();
    expect(app.rewindConfirm).not.toBeNull();
    expect(calls.filter((c) => c.cmd === "rewind_files")).toHaveLength(1);
    answerRewindConfirm(null);
    expect(await first).toBeNull();
  });
});

describe("item 1102: a folder reached through a symlink is the same folder", () => {
  const snap: Plan = { ...full, root: "/tmp/p", nested: [], files: [{ path: "a.txt", how: "modified", since: false }] };
  const wrote = [{ path: "/private/tmp/p/a.txt", how: "edited" as const, tool: "Edit" }];
  it("by path text alone the written file looks outside the snapshot (the bug)", () => {
    const { parts, files } = planParts(snap, "/tmp/p", wrote)!;
    expect(notRestorable(parts, files, "/tmp/p", wrote)).toEqual(["/private/tmp/p/a.txt"]);
  });
  it("with symlinks resolved it is not listed, and the file is marked as named by the tool", async () => {
    const canon = await canonOf(["/tmp/p", "/private/tmp/p/a.txt"]);
    const { parts, files } = planParts(snap, "/tmp/p", wrote, canon)!;
    expect(notRestorable(parts, files, "/tmp/p", wrote, canon)).toEqual([]);
    expect(files[0].named).toBe(true);
  });
  it("a file really outside the folder is still listed, through the same links", async () => {
    const out = [...wrote, { path: "/private/tmp/other/b.txt", how: "created" as const, tool: "Write" }];
    const canon = await canonOf(["/tmp/p", "/private/tmp/p/a.txt", "/private/tmp/other/b.txt"]);
    const { parts, files } = planParts(snap, "/tmp/p", out, canon)!;
    expect(notRestorable(parts, files, "/tmp/p", out, canon)).toEqual(["/private/tmp/other/b.txt"]);
  });
  it("the confirm for a symlinked folder carries no NOT RESTORABLE line for the file it restores", async () => {
    plan = { ...structuredClone(snap) };
    app.connection = { workspace: "/tmp/p" } as typeof app.connection;
    app.events = [created, user("one"), user("wrap up"), ran("Edit", { file_path: "/private/tmp/p/a.txt" })];
    const going = rewindChoice(2, true);
    await settle();
    expect(app.rewindConfirm?.restore.files.map((f) => f.path)).toEqual(["a.txt"]);
    expect(app.rewindConfirm?.unrestorable).toEqual([]);
    answerRewindConfirm(null);
    await going;
  });
});

describe("item 1103: no snapshot holds a written file", () => {
  const ignored: Plan = { git: true, root: "/proj", start: null, end: null, now: null, files: [], note: "The rewound turns changed no files.", moved: null, nested: [] };
  it("the confirm still stands, naming the file, with Messages only as its answer; the set-aside card after it does not contradict itself", async () => {
    plan = ignored;
    app.events = [created, user("one"), user("wrap up"), ran("Write", { file_path: "/proj/.vws/notes.txt" })];
    const going = rewindTo(2, true);
    await settle();
    expect(app.rewindConfirm).not.toBeNull();
    expect(app.rewindConfirm!.restore.files).toEqual([]);
    expect(app.rewindConfirm!.unrestorable).toEqual(["/proj/.vws/notes.txt"]);
    expect(rewindCall).not.toHaveBeenCalled();
    answerRewindConfirm("files");
    await going;
    expect(rewindCall).toHaveBeenCalledTimes(1);
    expect(restores()).toHaveLength(0);
    await settle();
    // Item 259's set-aside card still follows, and its note is not "changed no files".
    expect(app.rewoundWrites?.files).toHaveLength(1);
    expect(app.rewoundWrites?.note ?? "").not.toMatch(/changed no files/);
    expect(app.rewindRestore).toBeNull();
    expect(calls.filter((c) => c.cmd === "rewind_files")).toHaveLength(1);
  });
  it("Cancel on that confirm rewinds nothing", async () => {
    plan = ignored;
    app.events = [created, user("one"), user("wrap up"), ran("Write", { file_path: "/proj/.vws/notes.txt" })];
    const going = rewindTo(2, true);
    await settle();
    answerRewindConfirm(null);
    await going;
    expect(rewindCall).not.toHaveBeenCalled();
  });
  it("from the phone (no confirm on the Mac) the written-files card never says the turn changed no files", async () => {
    plan = ignored;
    app.events = [created, user("one"), user("wrap up"), ran("Write", { file_path: "/proj/.vws/notes.txt" })];
    rewindCall.mockImplementationOnce(async () => [...app.events, { event: "rewind", to: 2, at: AT }] as SessionEvent[]);
    await rewindTo(2, AT);
    await settle();
    // Item 1153: the card names the file in plain words, no note.
    const note = app.rewoundWrites?.note ?? "";
    expect(app.rewoundWrites?.files).toHaveLength(1);
    expect(note).not.toMatch(/changed no files/);
  });
});
