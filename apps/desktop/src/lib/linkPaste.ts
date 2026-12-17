/**
 * Item 1338: the paste handler for a plain text box (the question card's Other field, a Needs-you reply, the
 * phone's composer) — copied text with hyperlinks goes in as Markdown links, as the main composer does
 * (`textPaste.ts`). Anything else (no HTML, no link, a file on the clipboard) is left to the browser's own
 * paste, unchanged.
 */
import { linkPasteText } from "./mathPaste";
import { normalizeNewlines } from "./pasteAttach";

/** The text a paste should put in, or null to leave it to the browser. */
export function linkedPasteOf(data: Pick<DataTransfer, "getData" | "files"> | null | undefined): string | null {
  if (!data || (data.files?.length ?? 0) > 0) return null;
  const html = data.getData("text/html");
  const text = linkPasteText(html);
  return text === null ? null : normalizeNewlines(text);
}

/** `onpaste` for a textarea: puts the Markdown in over the selection as one undoable edit, then tells its owner. */
export function pasteLinks(e: ClipboardEvent): boolean {
  const box = e.currentTarget;
  if (!(box instanceof HTMLTextAreaElement)) return false;
  const text = linkedPasteOf(e.clipboardData);
  if (text === null) return false;
  e.preventDefault();
  // `insertText` keeps ⌘Z and fires `input`, which any `bind:value`/`oninput` already reads.
  if (!document.execCommand("insertText", false, text)) {
    box.setRangeText(text, box.selectionStart, box.selectionEnd, "end");
    box.dispatchEvent(new Event("input", { bubbles: true }));
  }
  return true;
}
