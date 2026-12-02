/**
 * The line icons the Nightshift screens draw, as the path data of a 20×20
 * viewBox. Inline SVG rather than a font or an image: they take the current
 * colour and the palette tokens with it. Rendered by `Icon.svelte`.
 */
export const ICONS = {
  chat: '<path d="M3 5.5A2.5 2.5 0 0 1 5.5 3h9A2.5 2.5 0 0 1 17 5.5v6a2.5 2.5 0 0 1-2.5 2.5H8l-4 3v-3.2A2.5 2.5 0 0 1 3 11.5z"/>',
  note: '<path d="M5 3h7l4 4v10H5z"/><path d="M12 3v4h4M8 10h5M8 13h5"/>',
  moon: '<path d="M16 12.5A6.5 6.5 0 0 1 7.5 4a6.5 6.5 0 1 0 8.5 8.5z"/>',
  search: '<circle cx="9" cy="9" r="5.5"/><path d="m13 13 4 4"/>',
  plus: '<path d="M10 4v12M4 10h12"/>',
  chev: '<path d="m7 8 3 3 3-3"/>',
  chevl: '<path d="m12 6-4 4 4 4"/>',
  chevr: '<path d="m8 6 4 4-4 4"/>',
  ext: '<path d="M8 4H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h10a1 1 0 0 0 1-1v-3M12 4h4v4M16 4l-7 7"/>',
  /* Claude's browser (item 508): a globe, its meridian and equator. */
  globe: '<circle cx="10" cy="10" r="6.5"/><path d="M3.5 10h13M10 3.5c-1.9 1.9-2.8 4.1-2.8 6.5s.9 4.6 2.8 6.5c1.9-1.9 2.8-4.1 2.8-6.5s-.9-4.6-2.8-6.5z"/>',
  gear: '<circle cx="10" cy="10" r="2.5"/><path d="M10 3v2M10 15v2M3 10h2M15 10h2M5 5l1.4 1.4M13.6 13.6 15 15M5 15l1.4-1.4M13.6 6.4 15 5"/>',
  play: '<path d="M6 4.5v11l9-5.5z"/>',
  /* Send a waiting message now (item 549): an arrow up, the send of a chat box. */
  send: '<path d="M10 16V4.5M5 9.5l5-5 5 5"/>',
  /* Stop a turn (item 398): a filled rounded square, the media-stop shape,
     filled where the set is otherwise line — the one solid glyph, so it reads
     as an action at the size of the Send it replaces. */
  stop: '<rect x="4" y="4" width="12" height="12" rx="2.5" fill="currentColor" stroke="none"/>',
  revert: '<path d="M4 8h9a4 4 0 0 1 0 8H8M4 8l3-3M4 8l3 3"/>',
  check: '<path d="m4 10.5 4 4 8-9"/>',
  copy: '<rect x="7" y="7" width="9" height="10" rx="1.5"/><path d="M13 7V4.5A1.5 1.5 0 0 0 11.5 3h-6A1.5 1.5 0 0 0 4 4.5v8A1.5 1.5 0 0 0 5.5 14H7"/>',
  term: '<path d="M4 6l4 4-4 4M10 14h6"/>',
  cols: '<rect x="3" y="4" width="14" height="12" rx="1.5"/><path d="M10 4v12"/>',
  /* Item 992: full screen (four corners opening out) and back (the corners folding in). */
  full: '<path d="M4 8V4h4M12 4h4v4M16 12v4h-4M8 16H4v-4"/>',
  unfull: '<path d="M8 4v4H4M12 4v4h4M16 12h-4v4M4 12h4v4"/>',
  // The chat-surface redesign (nightshift notes/runner-design/surface-redesign-2026-09-13).
  home: '<path d="M3.5 9.5 10 4l6.5 5.5"/><path d="M5.5 8.2V16h3.2v-4h2.6v4h3.2V8.2"/>',
  folder: '<path d="M3 6a1.5 1.5 0 0 1 1.5-1.5H8l2 2h5.5A1.5 1.5 0 0 1 17 8v7a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 3 15z"/>',
  // Item 673: the aside head's "about its Nth reply" pill.
  reply: '<path d="M8 5 4 9l4 4"/><path d="M4 9h7a5 5 0 0 1 5 5v1"/>',
  pencil: '<path d="m4 16 3.5-.7 8-8-2.8-2.8-8 8zM11.5 5.7l2.8 2.8"/>',
  key: '<circle cx="7" cy="12" r="3.5"/><path d="M9.5 9.5 16 3M13 6l2 2M11 8l2 2"/>',
  x: '<path d="M5 5l10 10M15 5 5 15"/>',
  /* Remove-from-context on a turn: a minus in a ring, not a bin — the
     message stays in the log (backlog 062, icons 2026-09-15). */
  minus: '<circle cx="10" cy="10" r="6.5"/><path d="M7 10h6"/>',
  lock: '<rect x="5" y="9" width="10" height="8" rx="1.5"/><path d="M7 9V6.5a3 3 0 0 1 6 0V9"/>',
  refresh: '<path d="M16 10a6 6 0 0 1-10.4 4.1M4 10a6 6 0 0 1 10.4-4.1M14 3v3h-3M6 17v-3h3"/>',
  "eye-off": '<path d="M3 3l14 14M8.5 8.6A2 2 0 0 0 11.4 11.4M6.4 6.5C4.3 7.7 3 10 3 10s2.5 4.5 7 4.5c1.3 0 2.4-.3 3.4-.9M9 5.6c.3 0 .7-.1 1-.1 4.5 0 7 4.5 7 4.5s-.6 1.1-1.7 2.2"/>',
  download: '<path d="M10 3v9M6.5 8.5 10 12l3.5-3.5M4 15h12"/>',
  trash: '<path d="M4 6h12M8 6V4h4v2M6 6l.7 10h6.6L14 6M8.5 9v4M11.5 9v4"/>',
  updown: '<path d="m7 8 3-3 3 3M7 12l3 3 3-3"/>',
  /* The activity block's row icons (nightshift
     claude-code-ui-design-2026-09-16, board 1): one per kind of call, so a
     Read, a Grep, an Agent and an MCP tool read apart at a glance, and the
     spark for a thinking row. */
  read: '<path d="M4 4h5a2 2 0 0 1 2 2v11a1.5 1.5 0 0 0-1.5-1.5H4zM16 4h-5a2 2 0 0 0-2 2v11a1.5 1.5 0 0 1 1.5-1.5H16z"/>',
  grep: '<circle cx="8.5" cy="8.5" r="4.5"/><path d="m12 12 4.5 4.5M6.5 8.5h4"/>',
  edit: '<path d="m4 16 3.5-.7 8-8-2.8-2.8-8 8z"/>',
  agent: '<circle cx="10" cy="7" r="3"/><path d="M4 17c0-3 2.7-5 6-5s6 2 6 5"/>',
  mcp: '<rect x="3" y="4" width="14" height="5" rx="1.5"/><rect x="3" y="11" width="14" height="5" rx="1.5"/><path d="M6 6.5h.01M6 13.5h.01"/>',
  think: '<path d="M10 3l1.6 3.9L15.5 8.5l-3.9 1.6L10 14l-1.6-3.9L4.5 8.5l3.9-1.6z"/>',
  /* The branch: a chat continued from a full one (board 5b). */
  branch: '<circle cx="6" cy="5" r="2"/><circle cx="6" cy="15" r="2"/><circle cx="14" cy="8" r="2"/><path d="M6 7v6M14 10c0 3-8 2-8 5"/>',
  /* The link card under a reply (board 6). */
  link: '<path d="M8.5 11.5a3 3 0 0 0 4.2 0l2-2a3 3 0 0 0-4.2-4.2l-1 1M11.5 8.5a3 3 0 0 0-4.2 0l-2 2a3 3 0 0 0 4.2 4.2l1-1"/>',
  // The note toolbar (item 498).
  textstyle: '<path d="M3 5h8M7 5v10M11.5 9.5h5.5M14.25 9.5V15"/>',
  code: '<path d="m7 6-4 4 4 4M13 6l4 4-4 4"/>',
  table: '<rect x="3" y="4" width="14" height="12" rx="1.5"/><path d="M3 8h14M3 12h14M7.7 4v12M12.3 4v12"/>',
  image: '<rect x="3" y="4" width="14" height="12" rx="1.5"/><circle cx="7.5" cy="8" r="1.3"/><path d="m3.5 14.5 4-4 3 3 2-2 4 4"/>',
  checklist: '<path d="m3 5.5 1.5 1.5L7 4.5M3 12.5 4.5 14 7 11.5M10 6h7M10 13h7"/>',
  markdown: '<path d="m6.5 6-3.5 4 3.5 4M13.5 6l3.5 4-3.5 4M11 4.5l-2 11"/>',
  /* Home's Sources (item 873): one mark per kind of connector, drawn in its service's tint. */
  mail: '<rect x="3" y="5" width="14" height="10.5" rx="1.5"/><path d="m3.5 6 6.5 5 6.5-5"/>',
  calendar: '<rect x="3.5" y="4.5" width="13" height="12" rx="1.5"/><path d="M3.5 8.5h13M7 3v3M13 3v3M7 11.5h2M11 11.5h2M7 14h2"/>',
  drive: '<path d="M7.5 4h5l4.5 8-2.5 4.5h-9L3 12z"/><path d="M7.5 4 12 12h5M3 12h9l-3.5 4.5"/>',
  slides: '<rect x="3" y="4.5" width="14" height="10" rx="1.5"/><path d="M10 14.5V17M7 17h6M6.5 8h7M6.5 11h4.5"/>',
  sheet: '<rect x="4" y="3" width="12" height="14" rx="1.5"/><path d="M4 8h12M4 12.5h12M9 8v9"/>',
  spark: '<path d="M10 3v14M3 10h14M5.1 5.1l9.8 9.8M14.9 5.1l-9.8 9.8"/>',
  bubble: '<path d="M10 4c4 0 7 2.4 7 5.4s-3 5.4-7 5.4c-.9 0-1.8-.1-2.6-.4L4 16l.9-3C3.7 12 3 10.8 3 9.4 3 6.4 6 4 10 4z"/>',
  person: '<circle cx="10" cy="7.5" r="3"/><path d="M4.5 16.5c.6-2.8 2.8-4.5 5.5-4.5s4.9 1.7 5.5 4.5"/><rect x="2.5" y="2.5" width="15" height="15" rx="3"/>',
  // Item 1086: the Notes panel's three add buttons — a tray with an arrow up,
  // the folder with a plus in it, the note with a plus in it.
  upload: '<path d="M10 12.5V3.5M6.5 7 10 3.5 13.5 7"/><path d="M3.5 12v3a1.5 1.5 0 0 0 1.5 1.5h10a1.5 1.5 0 0 0 1.5-1.5v-3"/>',
  folderPlus: '<path d="M3 6a1.5 1.5 0 0 1 1.5-1.5H8l2 2h5.5A1.5 1.5 0 0 1 17 8v7a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 3 15z"/><path d="M10 9.25v4.5M7.75 11.5h4.5"/>',
  notePlus: '<path d="M5 3h7l4 4v10H5z"/><path d="M12 3v4h4"/><path d="M10.5 9.5v5M8 12h5"/>',
} as const;

export type IconName = keyof typeof ICONS;
