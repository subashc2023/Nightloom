import { describe, expect, it } from "vitest";
import { clockWords, toastRows, whereWords } from "./toastHistory";
import type { ToastLogEntry } from "./api";

const log = (text: string, at_ms: number, kind: "error" | "info" = "info", source = "window"): ToastLogEntry => ({
  time: "",
  at_ms,
  text,
  kind,
  source,
});

describe("item 1075: the bell's Toasts tab", () => {
  it("puts this window's toasts since the read over the log's, never one twice", () => {
    const past = [log("Cache ping failed", 200, "error"), log("Copied", 100)];
    const mine = [
      { text: "New one", kind: "info" as const, at: 300 },
      { text: "Cache ping failed", kind: "error" as const, at: 200 },
    ];
    expect(toastRows(past, 250, mine, "all").map((r) => r.text)).toEqual(["New one", "Cache ping failed", "Copied"]);
  });

  it("shows this window's alone when the log cannot be read", () => {
    const mine = [{ text: "Saved", kind: "info" as const, at: 5, action: "Undo" }];
    const rows = toastRows(null, 0, mine, "all");
    expect(rows).toHaveLength(1);
    expect(rows[0].title).toBe("Undo");
  });

  it("filters to the errors", () => {
    const past = [log("Not sent: offline", 2, "error", "phone"), log("Done", 1)];
    const rows = toastRows(past, 10, [], "errors");
    expect(rows.map((r) => r.text)).toEqual(["Not sent: offline"]);
    expect(rows[0].where).toBe("phone");
  });

  it("names each source, and nothing for the Mac's window", () => {
    expect(whereWords("window")).toBe("");
    expect(whereWords("banner")).toBe("macOS banner");
    expect(whereWords("push")).toBe("push to phone");
    expect(whereWords("aside-3")).toBe("aside-3");
  });

  it("says a clock, with the day when it is not today", () => {
    const now = new Date(2026, 11, 2, 9, 0).getTime();
    expect(clockWords(new Date(2026, 11, 2, 16, 8).getTime(), now)).toMatch(/4:08\sPM/);
    expect(clockWords(new Date(2026, 11, 1, 16, 8).getTime(), now)).toMatch(/^Dec 1, 4:08\sPM$/);
  });
});
