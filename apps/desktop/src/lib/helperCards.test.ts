import { describe, expect, it } from "vitest";
import { WITHDRAWN, withdrawnWords, withoutCard } from "./helperCards";

describe("a helper's withdrawn card (item 1216d)", () => {
  it("names a command or an edit, and says it did not run", () => {
    expect(withdrawnWords("Bash")).toBe("A helper stopped waiting for its command, so it did not run.");
    expect(withdrawnWords("Edit")).toBe("A helper stopped waiting for its edit, so it did not run.");
    expect(withdrawnWords("Write")).toContain("edit");
  });

  it("takes down only that card", () => {
    const cards = [{ id: "helper:r1:a" }, { id: "helper:r1:b" }, { id: "x" }];
    expect(withoutCard(cards, "helper:r1:a").map((c) => c.id)).toEqual(["helper:r1:b", "x"]);
    expect(withoutCard(cards, "none")).toHaveLength(3);
    expect(WITHDRAWN).toBe("withdrawn");
  });
});
