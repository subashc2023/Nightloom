// Item 622b: first, so its startup-log mark is the window's first script line.
import "./bootMark";
import { mount } from "svelte";
import App from "./App.svelte";
// The three faces the redesign uses, bundled rather than fetched: a desktop
// app's type must not depend on the network. Latin subsets only for the two
// Plex faces (the package has no Latin-only sheet for the variable serif,
// whose other scripts are small); the serif carries its own italic file.
import "@fontsource-variable/newsreader/wght.css";
import "@fontsource-variable/newsreader/wght-italic.css";
import "@fontsource/ibm-plex-sans/latin-300.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import "@fontsource/ibm-plex-mono/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-500.css";
// Item 716: the composer's controls, lifted out of Composer.svelte so Settings' previews can
// draw them; before app.css, where the scoped rules sat in the bundle, so app.css keeps its ties.
import "./composerControls.css";
import "./filGo.css";
import "./app.css";
// Item 884: the question box in Jarvis, right after app.css so it wins the ties with app.css's .nl-ask rules.
import "./askLook.css";
// Item 618b: the composer row's looks, after app.css (the designs harness's order, so app.css never wins a tie).
import "./composerRow.css";
// Item 596: the cache on the message box's frame, after the row's looks.
import "./cacheLook.css";
// Item 644: the box by the chat's model family (Opus Copper, Fable Lilac glass), last, so it wins the card's ties.
import "./modelFamily.css";
import { app as state, applyPalette } from "./lib/state.svelte";
import { applyLayout } from "./lib/layout.svelte";
import { installMathCopy, installMathSelection } from "./lib/mathCopy";
import { installTableSelection } from "./lib/tableSelection";
import { installFieldUndo } from "./lib/fieldUndo";
import { installSumGhost } from "./lib/sumGhostField";
import { installSelectScope } from "./lib/selectScope";
import { installDiagrams } from "./lib/diagrams";
import { installEvidence } from "./lib/evidenceTables";
import { installDraftEmails } from "./lib/draftEmails.svelte";
import { draftEmailDeps } from "./lib/draftEmailApp";
import { copyText } from "./lib/clipRing.svelte";
import { installErrorWatch } from "./lib/errorWatch.svelte";
import { installLoadCalm } from "./lib/loadCalm";

// Item 874: every uncaught error to logs/frontend-errors.log, and a Reload view bar if Svelte stops drawing.
installErrorWatch();

// Item 1360: decorative loops stop while the Mac is overloaded; late page ticks are logged.
installLoadCalm();

// Item 352: copying a rendered formula gives its TeX.
installMathCopy();
// Item 838: a selected formula highlights as one box.
installMathSelection();
// Item 1144: a selection across table rows highlights each row as one band.
installTableSelection();

// Item 421: ⌘Z in a plain field undoes that field, never another box.
installFieldUndo();
// Item 1135: a sum ending in = shows its answer in every text box (Tab takes it).
installSumGhost();

// Item 821: a ```mermaid or ```svg block draws as its diagram, wherever markdown is shown.
installDiagrams({ copy: (t) => void copyText(t) });
// Item 798: evidence tables in replies, notes and file tabs.
installEvidence();
// Item 1259: an email the model drafted (`<draft-email>`) is a card in the reply, an aside, Home's strip.
installDraftEmails(draftEmailDeps);

// Item 646: ⌘A outside a text box selects the pane he is in, never the whole app.
installSelectScope();

// The saved palette, before the first paint.
applyPalette(state.palette);

// The saved layout (item 542): Filament IV, or Classic — the look before
// item 525 — which stamps `data-layout` and re-stamps the palette.
applyLayout();

// Filament IV's strength, before the first paint (item 525): lit (IV+) is the
// default and needs no attribute; "calm" turns the light, the brackets and
// the dot ground off (`[data-light="calm"]` in app.css). Read from
// localStorage until the Appearance stage gives it a switch.
try {
  if (localStorage.getItem("nightloom.light") === "calm") document.documentElement.dataset.light = "calm";
} catch {
  // No storage (a harness, a private window): the default stands.
}

const app = mount(App, {
  target: document.getElementById("app")!,
});

export default app;

// Item 1186: the tab-switch bench, only in a bundle built with `VITE_TAB_BENCH=<rounds>` (a release roll never sets it).
if (import.meta.env.VITE_TAB_BENCH) {
  void import("./lib/bench1186").then((b) =>
    b.runTabBench(Number(import.meta.env.VITE_TAB_BENCH) || 5, import.meta.env.VITE_TAB_BENCH_FILE || null),
  );
}
