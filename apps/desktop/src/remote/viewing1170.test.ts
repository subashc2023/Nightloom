// Item 1170: no push for the chat he is looking at — the page's half.
import { describe, expect, it } from "vitest";
import { ViewingTracker, viewedChat } from "./viewing";

describe("which chat he is looking at (1170)", () => {
  it("is the chat on screen only while the page is visible and focused, never Home", () => {
    const on = { chat: "c1", home: false, visible: true, focused: true };
    expect(viewedChat(on)).toBe("c1");
    expect(viewedChat({ ...on, visible: false })).toBeNull();
    expect(viewedChat({ ...on, focused: false })).toBeNull();
    expect(viewedChat({ ...on, home: true })).toBeNull();
    expect(viewedChat({ ...on, chat: null })).toBeNull();
  });
});

describe("the hosts are told (1170)", () => {
  it("on, off when it changes, again on the beat, every host", () => {
    const said: string[] = [];
    const host = (n: string) => (chat: string, on: boolean) => said.push(`${n}:${chat}:${on ? "on" : "off"}`);
    const t = new ViewingTracker(() => [host("mac"), host("away")]);
    t.set("c1");
    expect(said).toEqual(["mac:c1:on", "away:c1:on"]);
    said.length = 0;
    t.set("c1");
    expect(said).toEqual([]);
    t.beat();
    expect(said).toEqual(["mac:c1:on", "away:c1:on"]);
    said.length = 0;
    t.set("c2");
    expect(said).toEqual(["mac:c1:off", "mac:c2:on", "away:c1:off", "away:c2:on"]);
    said.length = 0;
    t.set(null); // hidden, blurred, Home
    expect(said).toEqual(["mac:c2:off", "away:c2:off"]);
    said.length = 0;
    t.beat();
    expect(said).toEqual([]);
  });
});
