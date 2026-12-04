/**
 * Item 1155: on the phone, a reply's link to a file on the Mac (`[the exam](/Users/…/Exam 4.pdf)`) loaded the path
 * from the Away server — an error page, the chat gone. The phone has no view for an arbitrary file on the Mac's disk
 * (pictures and videos a reply places are drawn by `replyMediaInline`; the rest stay chips, as item 1070 decided), so
 * the tap stays on the page and says where the file is.
 */
import { localHrefPath } from "../lib/localLink";

export const ON_YOUR_MAC = "This file is on your Mac";

/** A capture-phase click listener for the phone's document: a local-file link never navigates. */
export function phoneLocalLinkTap(say: (text: string) => void): (e: MouseEvent) => void {
  return (e: MouseEvent) => {
    const a = e.target instanceof Element ? e.target.closest("a[href]") : null;
    if (!a) return;
    const path = localHrefPath(a.getAttribute("href"));
    if (path === null) return;
    e.preventDefault();
    e.stopPropagation();
    const name = path.slice(path.lastIndexOf("/") + 1);
    say(name ? `${ON_YOUR_MAC}: ${name}` : ON_YOUR_MAC);
  };
}
