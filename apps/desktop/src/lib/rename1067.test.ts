import { describe, expect, it } from "vitest";
import { dropRename, heldRename, holdRename, withRenames } from "./pendingRename";

// Item 1067: a rename shows at once.

describe("a held name (1067)", () => {
  it("is laid over the rows until a listing carries it, then let go", () => {
    holdRename("a", "  New name ");
    const rows = [
      { id: "a", title: "Old name" },
      { id: "b", title: "Other" },
    ];
    const shown = withRenames(rows);
    expect(shown.map((r) => r.title)).toEqual(["New name", "Other"]);
    expect(shown[1]).toBe(rows[1]);
    expect(heldRename("a")).toBe("New name");
    // The write reached the listing: the name is no longer held.
    withRenames([{ id: "a", title: "New name" }]);
    expect(heldRename("a")).toBeUndefined();
    // Nothing held: the same array back.
    expect(withRenames(rows)).toBe(rows);
  });

  it("is dropped when its write fails", () => {
    holdRename("c", "Refused");
    dropRename("c");
    expect(withRenames([{ id: "c", title: "Old" }])[0].title).toBe("Old");
  });
});
