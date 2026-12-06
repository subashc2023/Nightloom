import { describe, expect, it, vi } from "vitest";

const invoked: Array<{ cmd: string; args: unknown }> = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: unknown) => {
    invoked.push({ cmd, args });
    return null;
  }),
}));
const { tabClick, tabMark, tabMounted, tabLine } = await import("./tabTiming");

describe("1186: the tab-switch timing line", () => {
  it("reads as the steps from the click, in order", () => {
    expect(
      tabLine({ kind: "chat", id: "40e46050", marks: [["read", 41.2], ["switched", 55.9], ["mounted", 80], ["painted", 97.4]], detail: ["300 entries"] }),
    ).toBe("tab chat 40e46050: read +41, switched +56, mounted +80, painted +97 ms (300 entries)");
  });

  it("one line per switch, written after the frame; a newer click owns the log", async () => {
    invoked.length = 0;
    const a = tabClick("chat", "aaaaaaaa-1");
    tabMark("switched");
    const b = tabClick("note", null);
    tabMounted(a); // superseded: nothing
    tabMark("switched");
    tabMounted(b);
    await new Promise((r) => setTimeout(r, 50));
    expect(invoked).toHaveLength(1);
    expect(invoked[0]!.cmd).toBe("tab_timing");
    expect(String((invoked[0]!.args as { text: string }).text)).toMatch(/^tab note -: switched \+\d+, mounted \+\d+, painted \+\d+ ms$/);
  });
});
