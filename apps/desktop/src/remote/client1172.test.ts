/* Item 1172: a send's 202 may name the chat the message went into — Away's copy of a Mac chat. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { Client, sendReply } from "./client";

afterEach(() => vi.unstubAllGlobals());

const replying = (body: string) => vi.stubGlobal("fetch", async () => new Response(body, { status: 202 }));

describe("1172: Client.send returns the 202's chat as well as its status", () => {
  it("a body with chat: the copy's id, status as before", async () => {
    replying('{"status":"sent","chat":"copy-1"}');
    expect(await new Client("ab".repeat(16), "").send("mac-1", "hi", { nonce: "n1" })).toEqual({ status: "sent", chat: "copy-1" });
    replying('{"status":"queued","chat":"copy-1"}');
    expect(await new Client("ab".repeat(16), "").send("mac-1", "hi", { nonce: "n2" })).toEqual({ status: "queued", chat: "copy-1" });
  });

  it("no chat: status unchanged, chat null", async () => {
    replying('{"status":"queued"}');
    expect(await new Client("ab".repeat(16), "").send("c1", "hi", { nonce: "n1" })).toEqual({ status: "queued", chat: null });
    replying('{"status":"sent"}');
    expect(await new Client("ab".repeat(16), "").send("c1", "hi", { nonce: "n2" })).toEqual({ status: "sent", chat: null });
    replying("");
    expect(await new Client("ab".repeat(16), "").send("c1", "hi", { nonce: "n3" })).toEqual({ status: "sent", chat: null });
  });

  it("a chat equal to the one sent to, empty, or not a string is no move", () => {
    expect(sendReply('{"status":"sent","chat":"c1"}', "c1")).toEqual({ status: "sent", chat: null });
    expect(sendReply('{"status":"sent","chat":""}', "c1")).toEqual({ status: "sent", chat: null });
    expect(sendReply('{"status":"sent","chat":7}', "c1")).toEqual({ status: "sent", chat: null });
    expect(sendReply("not json", "c1")).toEqual({ status: "sent", chat: null });
  });
});
