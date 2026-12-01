// Item 1044, phase 2 review (2026-12-01): a fold of the away server's asides
// into a chat this window holds no threads for reads the chat's threads from
// disk first, so the doc written after it keeps them. No .svelte source read.
import { beforeEach, describe, expect, it, vi } from "vitest";

const disk = new Map<string, unknown>();
const away = new Map<string, unknown>();
const saved: { chat: string; doc: unknown }[] = [];

vi.mock("./api", () => ({
  loadChatAsides: vi.fn(async (chat: string) => disk.get(chat) ?? null),
  saveChatAsides: vi.fn(async (chat: string, doc: unknown) => {
    saved.push({ chat, doc });
    disk.set(chat, JSON.parse(JSON.stringify(doc)));
  }),
  loadAwayAsides: vi.fn(async (chat: string) => away.get(chat) ?? null),
}));

vi.mock("./state.svelte", () => ({
  app: { activeSessionId: null as string | null, asides: [] as unknown[], aside: null, sessions: [] as unknown[] },
  asideStash: new Map<string, unknown[]>(),
  addToast: vi.fn(),
}));

const server = await import("./asideServer.svelte");
const state = (await import("./state.svelte")) as unknown as {
  app: { activeSessionId: string | null; asides: { turns: { question: string }[] }[] };
  asideStash: Map<string, { turns: { question: string }[] }[]>;
};

const CHAT = "chat-1044b";

const awayTurn = (id: string, q: string) => ({ id, question: q, answer: `answer to ${q}`, error: null, cancelled: false, at: "2026-12-01T12:00:00.000Z" });

beforeEach(() => {
  disk.clear();
  away.clear();
  saved.length = 0;
  state.asideStash.clear();
  state.app.activeSessionId = "another-chat";
  state.app.asides = [];
});

describe("a fold into a chat this window holds no threads for", () => {
  it("keeps the threads on disk beside the folded one", async () => {
    disk.set(CHAT, { v: 1, open: [{ quote: null, uid: "macthread0001", turns: [{ question: "mine", answer: "kept", error: null, cancelled: false }] }], past: [] });
    away.set(CHAT, { chat: CHAT, threads: [{ key: "awaykey00000001", turns: [awayTurn("awayturn0000000000000001", "from the phone")] }] });

    const added = await server.foldAwayAsides([CHAT], false);
    expect(added).toBe(1);
    const list = state.asideStash.get(CHAT) ?? [];
    expect(list.map((a) => a.turns.map((t) => t.question))).toEqual([["mine"], ["from the phone"]]);

    // A second fold adds nothing.
    expect(await server.foldAwayAsides([CHAT], false)).toBe(0);
    expect(state.asideStash.get(CHAT)?.length).toBe(2);
  });
});
