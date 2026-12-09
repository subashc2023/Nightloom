import { describe, expect, it } from "vitest";
import { CHAT_PLACES_CAP, chatPlaceOf, readChatPlaces, withChatPlace } from "./chatPlaces";

describe("1239: each chat's reading place on the phone", () => {
  it("keeps the newest first and finds a chat's place", () => {
    let l = withChatPlace([], "a", { atEnd: true });
    l = withChatPlace(l, "b", { atEnd: false, row: 3, offset: -40 });
    l = withChatPlace(l, "a", { atEnd: false, row: 7, offset: 12 });
    expect(l.map(([c]) => c)).toEqual(["a", "b"]);
    expect(chatPlaceOf(l, "a")).toEqual({ atEnd: false, row: 7, offset: 12 });
    expect(chatPlaceOf(l, "z")).toBeNull();
  });
  it("is capped", () => {
    let l = withChatPlace([], "x0", { atEnd: true });
    for (let i = 1; i < CHAT_PLACES_CAP + 10; i++) l = withChatPlace(l, `x${i}`, { atEnd: true });
    expect(l).toHaveLength(CHAT_PLACES_CAP);
    expect(chatPlaceOf(l, "x0")).toBeNull();
  });
  it("reads back only what is whole", () => {
    expect(readChatPlaces(null)).toEqual([]);
    expect(readChatPlaces("not json")).toEqual([]);
    expect(readChatPlaces(JSON.stringify({}))).toEqual([]);
    const raw = JSON.stringify([["a", { atEnd: true }], ["b", { atEnd: false, row: 1.5, offset: 0 }], ["c", { atEnd: false, row: 2, offset: -8 }], [1, { atEnd: true }]]);
    expect(readChatPlaces(raw)).toEqual([["a", { atEnd: true }], ["c", { atEnd: false, row: 2, offset: -8 }]]);
  });
});
