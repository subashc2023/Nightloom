// Item 1059: an incognito chat's reads. A Read, Glob or Grep reaches a card
// only there (the Ask hook pauses them on no other chat), and the hook runs
// one only on its own answer (`--every-call`), so the card offers no
// standing allow: Allow is this one item, once. Shared by the window's
// card and the phone's so the two say the same.
export const INCOGNITO_READS = ["Read", "Glob", "Grep"] as const;

export function isIncognitoRead(name: string): boolean {
  return (INCOGNITO_READS as readonly string[]).includes(name);
}

export const INCOGNITO_READ_NOTE =
  "Incognito: the chat knows nothing about you unless you allow it. Allow shows it this one item, once; Deny tells it no.";
