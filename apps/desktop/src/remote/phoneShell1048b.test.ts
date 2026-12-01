import { describe, expect, it } from "vitest";
import { dockBadges, flyPlan, loadDetailRef, parseDetailRef, saveDetailRef, standingAllow } from "./phoneShell";

describe("1048 finish: phone shell helpers", () => {
  it("keeps a detail view's kind and key across a reload; junk reads as none", () => {
    expect(parseDetailRef(JSON.stringify({ kind: "run", key: "c9" }))).toEqual({ kind: "run", key: "c9" });
    expect(parseDetailRef(JSON.stringify({ kind: "nope", key: "c9" }))).toBeNull();
    expect(parseDetailRef(JSON.stringify({ kind: "need", key: "" }))).toBeNull();
    expect(parseDetailRef("{broken")).toBeNull();
    expect(parseDetailRef(null)).toBeNull();
    const m = new Map<string, string>();
    const store = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) };
    saveDetailRef({ kind: "done", key: "news:1" }, store);
    expect(loadDetailRef(store)).toEqual({ kind: "done", key: "news:1" });
    saveDetailRef(null, store);
    expect(loadDetailRef(store)).toBeNull();
  });

  it("offers the chat card's standing allow: none for remember, Home writes, sends and incognito reads", () => {
    expect(standingAllow({}, false, false)).toBe("chat");
    expect(standingAllow({ kind: "connector" }, false, false)).toBe("connector");
    expect(standingAllow({ kind: "remember" }, false, false)).toBeNull();
    expect(standingAllow({ kind: "home_write" }, false, false)).toBeNull();
    expect(standingAllow({}, true, false)).toBeNull();
    expect(standingAllow({ kind: "connector" }, false, true)).toBeNull();
  });

  it("badges Home with the needs count and Chats with the running count; zero draws none", () => {
    expect(dockBadges(2, 3)).toEqual({ home: 2, chats: 3 });
    expect(dockBadges(0, 0)).toEqual({});
    expect(dockBadges(0, 1)).toEqual({ chats: 1 });
  });

  it("flies at most three rows, Home's order first, only with both ends on screen", () => {
    const h = (id: string, top: number) => ({ id, text: id, tone: "rec" as const, at: { left: 30, top } });
    const t = (id: string, top: number) => ({ id, at: { left: 40, top } });
    const plan = flyPlan([h("a", 100), h("b", 200), h("c", 900), h("d", 300), h("e", 400), h("a", 500)], [t("b", 50), t("a", 60), t("d", 2000), t("e", 70), t("c", 80)], 844);
    expect(plan.map((f) => f.id)).toEqual(["a", "b", "e"]);
    expect(plan[0]).toEqual({ id: "a", text: "a", tone: "rec", from: { left: 30, top: 100 }, to: { left: 40, top: 60 } });
    expect(flyPlan([h("a", 100)], [], 844)).toEqual([]);
  });
});
