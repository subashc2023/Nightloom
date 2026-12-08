/**
 * An aside's Rewind with its Undo toast (backlog 283, item 724), moved here
 * from `AsideTranscript.svelte` by item 966 so the message menu's Rewind and
 * a `/rewind` typed in the aside's box run the one path.
 */
import { addToast, asideAsking, restoreAsideTurns, rewindAside, setAsideUnsent, type Aside } from "./state.svelte";
import { scheduleAsideSave } from "./asides.svelte";
import { asideDraftKey } from "./asides";
import { dismissRewoundOffer, rewoundOffer } from "./rewindDraft.svelte";
import { asideEvents } from "./asideTranscript";
import { rewindAsideFiles, type FilesDone } from "./state/rewind.svelte";

/** Exchange `i` and the later ones leave; its question goes back into the
 *  aside's box. Undo on the notice. False when nothing went. */
export function rewindAsideWithUndo(aside: Aside, i: number): boolean {
  const before = aside.unsent ?? "";
  const offered = rewoundOffer.seq;
  // Items 1213 + 1214: a refusal says why in words, never a silent no-op.
  if (asideAsking(aside)) {
    addToast("Not rewound — an answer is still coming in this aside. Stop it first, then Rewind.");
    return false;
  }
  // Item 1192d: the files the rewound exchanges changed, read before they leave (as the chat's rewind reads its turns').
  const ev = asideEvents(aside);
  const from = ev.turnOf.findIndex((t) => t === i);
  const gone = rewindAside(aside, i);
  if (gone.length === 0) {
    addToast("Not rewound — that exchange is no longer in this aside.");
    return false;
  }
  // Item 1192d: put back what they changed, as the chat's Rewind does; the toast says so and Undo puts them back.
  let files: FilesDone | null = null;
  const uid = aside.uid;
  if (uid && from >= 0)
    void rewindAsideFiles(uid, ev.events, from).then((f) => {
      files = f;
      if (f?.line) addToast(`Rewound files: ${f.line}`);
    });
  scheduleAsideSave();
  const after = aside.unsent ?? "";
  const n = gone.length;
  // Item 724: a draft in the box stayed; the question is in its drafts.
  const where = rewoundOffer.seq !== offered ? "your draft stayed; the question is in drafts, above the box" : "the question is back in the box";
  addToast(n === 1 ? `Rewound 1 exchange — ${where}` : `Rewound ${n} exchanges — ${where}`, {
    label: "Undo",
    run: () => {
      dismissRewoundOffer(asideDraftKey(aside));
      if (!restoreAsideTurns(aside, i, gone)) {
        addToast("Not undone — the aside has moved on since");
        return;
      }
      // Item 1192d: the files come back with the exchanges.
      if (files) void files.undo();
      // The box back as it was, if he has not typed since.
      if ((aside.unsent ?? "") === after) setAsideUnsent(aside, before);
      scheduleAsideSave();
    },
  });
  return true;
}
