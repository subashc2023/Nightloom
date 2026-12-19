/**
 * The tab workspace's keeper (nightshift backlog 201): watches the panes,
 * their tabs and the terminal docks' shells, and writes the workspace to
 * localStorage under its project, debounced — the way
 * `asides.svelte.ts` writes the aside threads — and at once on
 * `pagehide`. `tabsStore.ts` is the pure part; `state.svelte.ts` holds
 * the owner and does the write (`flushTabs`) and the read-back
 * (`restoreTabs`). Imported for its effect, from `App.svelte`.
 */
import { untrack } from "svelte";
import { app, flushNewProject, flushTabs } from "./state.svelte";
import { term } from "./terminal.svelte";
import { closedChats, forgetOpened } from "./openedLogs";

const SAVE_DELAY_MS = 250;
let lastProject: string | null = null;
let lastChats: ReadonlySet<string> = new Set();
let timer: ReturnType<typeof setTimeout> | null = null;

function flush(): void {
  if (timer !== null) clearTimeout(timer);
  timer = null;
  flushTabs();
}

function schedule(): void {
  if (timer !== null) clearTimeout(timer);
  timer = setTimeout(flush, SAVE_DELAY_MS);
}

if (typeof window !== "undefined") {
  $effect.root(() => {
    $effect(() => {
      // Read what a save depends on: every pane, its tabs' contents in
      // order, its front tab, the focus, and which dock each shell is in.
      const ws = app.tabs;
      void ws.focused;
      for (const p of ws.panes) {
        void p.active;
        for (const t of p.tabs) void JSON.stringify(t.content);
      }
      for (const s of term.shells) void s.pane;
      // Item 1360: a chat whose tab closed (same project) lets its kept log go.
      const chats = new Set<string>();
      for (const p of ws.panes)
        for (const t of p.tabs) if (t.content.kind === "chat" && t.content.session) chats.add(t.content.session);
      const proj = app.project?.id ?? null;
      untrack(() => {
        if (proj === lastProject) for (const id of closedChats(lastChats, chats)) forgetOpened(id);
        lastProject = proj;
        lastChats = chats;
      });
      // Item 1219: the side panel's aside is kept with the tabs.
      void app.asidePanel;
      void app.asidePanelThread;
      untrack(schedule);
    });
    // The New project form (backlog 394): open, in front, and its draft,
    // written as it changes — a keystroke's write is one small key.
    $effect(() => {
      void app.newProjectOpen;
      void app.view;
      const d = app.newProjectDraft;
      void d.name;
      void d.instructions;
      void d.pickedPath;
      void d.claudeMd;
      untrack(flushNewProject);
    });
  });
  window.addEventListener("pagehide", flush);
  window.addEventListener("beforeunload", flush);
}
