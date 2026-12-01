// Item 1059: an incognito chat's reads. A Read, Glob or Grep reaches a card
// only there (the Ask hook pauses them on no other chat), and the hook runs
// one only on its own answer (`--every-call`), so the card offers no
// standing allow: Allow is this one item, once. Shared by the window's
// card and the phone's so the two say the same.
//
// Phase 3 (2026-12-01): the API engine's readers too — `read_file`,
// `list_dir`, `glob`, `grep`, `search_chats`, `read_chat` are `ReadOnly`
// there and reach a card only from an incognito chat's policy
// (`incognito::EveryReadAsks`). A Claude Code past-chat read
// (`mcp__nightloom__read_chat`) is named by the card's `once` flag instead,
// because an ordinary chat in the Ask position cards it too.
export const INCOGNITO_READS = [
  "Read",
  "Glob",
  "Grep",
  "read_file",
  "list_dir",
  "glob",
  "grep",
  "search_chats",
  "read_chat",
] as const;

export function isIncognitoRead(name: string, once?: boolean): boolean {
  return once === true || (INCOGNITO_READS as readonly string[]).includes(name);
}

export const INCOGNITO_READ_NOTE =
  "Incognito: the chat knows nothing about you unless you allow it. Allow shows it this one item, once; Deny tells it no.";
