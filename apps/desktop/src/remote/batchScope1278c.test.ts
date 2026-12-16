/* Item 1278c: the phone asks its host for one chat's batches and stops only as that chat. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { Client } from "./client";

afterEach(() => vi.unstubAllGlobals());

function recording(body: string): string[] {
  const urls: string[] = [];
  vi.stubGlobal("fetch", async (url: string) => {
    urls.push(String(url));
    return new Response(body, { status: 200 });
  });
  return urls;
}

describe("1278c: batch list and Stop name the chat", () => {
  it("lists with ?chat=", async () => {
    const urls = recording("[]");
    expect(await new Client("ab".repeat(16), "").batches("c 1")).toEqual([]);
    expect(urls[0]).toMatch(/\/api\/batches\?chat=c%201$/);
  });

  it("stops with ?chat=", async () => {
    const urls = recording('"ok"');
    await new Client("ab".repeat(16), "").batchStop("f00d", "c1");
    expect(urls[0]).toMatch(/\/api\/batches\/f00d\/stop\?chat=c1$/);
  });
});
