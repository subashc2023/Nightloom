// Item 1235: assembly code blocks are coloured, by name only.
import { describe, expect, it } from "vitest";
import { guessLanguage, languageForPath, languageOf, segments } from "./codeHighlight";

const MIPS = "main:\n    li   $t0, 5   # five\n    addi $t1, $t0, 1\n    jr   $ra\n";
const X86 = "section .text\nglobal _start\n_start:\n    mov eax, 1   ; exit\n    int 0x80\n";

describe("assembly fences (1235)", () => {
  it("names every common tag", () => {
    for (const t of ["asm", "nasm", "masm", "gas", "x86", "x86asm", "s"]) expect(languageOf(t)?.id).toBe("x86asm");
    for (const t of ["mips", "mipsasm", "MIPS"]) expect(languageOf(t)?.id).toBe("mipsasm");
    for (const t of ["arm", "armasm"]) expect(languageOf(t)?.id).toBe("armasm");
  });
  it("colours the code and keeps every character", () => {
    for (const [code, tag] of [[MIPS, "mips"], [X86, "asm"]] as const) {
      const segs = segments(code, tag);
      expect(segs.map((s) => s.text).join("")).toBe(code);
      expect(segs.some((s) => s.cls.includes("hljs-"))).toBe(true);
    }
  });
  it("is never guessed from an unlabelled paste", () => {
    for (const code of [MIPS, X86]) expect(guessLanguage(code)?.id ?? null).not.toMatch(/asm$/);
  });
  it("colours .asm and .s file tabs", () => {
    expect(languageForPath("lab3.asm")).toBe("x86asm");
    expect(languageForPath("lab3.s")).toBe("x86asm");
  });
});
