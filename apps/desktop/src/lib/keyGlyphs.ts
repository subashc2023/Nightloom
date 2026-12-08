/*
 * Item 1233 (his shot, 2026-12-08: a table cell filled with "□□□□□□□" after he pressed arrow keys in it).
 * macOS reports function keys (arrows, Home, End, Page Up/Down, F1…F35) as characters in the private-use
 * block U+F700–U+F747 (`NSUpArrowFunctionKey` = U+F700 … `NSModeSwitchFunctionKey` = U+F747). One that
 * reaches a text field as text draws as a box. None is ever text he meant: they are stripped wherever the
 * composer takes text. U+F8FF (the Apple logo, ⌥⇧K) is outside the range and kept.
 */
export const KEY_GLYPHS = /[-]/g;
const ANY = /[-]/;

export function hasKeyGlyphs(s: string): boolean {
  return ANY.test(s);
}

export function stripKeyGlyphs(s: string): string {
  return ANY.test(s) ? s.replace(KEY_GLYPHS, "") : s;
}
