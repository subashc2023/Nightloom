import { describe, expect, it } from "vitest";
import { isIncognitoRead } from "./incognitoRead";

describe("incognito reads (item 1059)", () => {
  it("are the three readers and nothing else", () => {
    for (const n of ["Read", "Glob", "Grep"]) expect(isIncognitoRead(n)).toBe(true);
    for (const n of ["Bash", "WebFetch", "mcp__nightloom__read_chat", "read"]) expect(isIncognitoRead(n)).toBe(false);
  });
});
