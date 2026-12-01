import { describe, expect, it } from "vitest";
import { isIncognitoRead } from "./incognitoRead";

describe("incognito reads (item 1059)", () => {
  it("are the readers of both engines and nothing else", () => {
    for (const n of ["Read", "Glob", "Grep"]) expect(isIncognitoRead(n)).toBe(true);
    for (const n of ["read_file", "list_dir", "glob", "grep", "search_chats", "read_chat"])
      expect(isIncognitoRead(n)).toBe(true);
    for (const n of ["Bash", "WebFetch", "mcp__nightloom__read_chat", "read", "write_file", "web_fetch"])
      expect(isIncognitoRead(n)).toBe(false);
  });
  it("a Claude Code past-chat read is one by the card's flag", () => {
    expect(isIncognitoRead("mcp__nightloom__read_chat", true)).toBe(true);
    expect(isIncognitoRead("mcp__nightloom__read_chat", false)).toBe(false);
  });
});
