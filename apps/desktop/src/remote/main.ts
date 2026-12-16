// The phone page's entry (nightshift backlog 091, Shape B): `remote.html`
// mounts this; the desktop's `main.ts` is untouched. No Tauri API here —
// the page runs in Safari on the phone and talks HTTP to the listener.
import { mount } from "svelte";
import Remote from "./Remote.svelte";
import { installMathCopy } from "../lib/mathCopy";
import { installDiagrams } from "../lib/diagrams";
import { installSumGhost } from "../lib/sumGhostField";
import { applyDrawerMotion, applyLook, loadLook } from "./look";
import { hostsAtLoad, manifestHref, setManifest } from "./homeScreen";
import { loadHosts, pair } from "./hosts";
// The desktop's type (item 246), every weight the page uses (item 1074).
import "./fonts";
// Item 1048: the round-2 phone shell's shared recipe (glass, tiles, rail cards, dock, tree).
import "./phoneR2.css";
// Item 1065: New chat 1, Search 2, Notifications 2 (his round-2 picks), in their own file.
import "./screens1065.css";
// Item 1312: a reply's note to its own later run (`<continue-later>`), drawn as on the Mac.
import "./continueNote1312.css";

// Item 352: copying a rendered formula gives its TeX, as on the desktop.
installMathCopy();

// Item 821: a ```mermaid or ```svg block draws as its diagram, as on the desktop.
installDiagrams();
// Item 1250: a sum ending in = shows its answer in the phone's boxes too; a tap puts it in (no Tab on a phone).
installSumGhost(window, { tap: true });

// Item 572: the phone's own look on <html> before the first paint.
applyLook(loadLook());
applyDrawerMotion();

// Item 604: the manifest link before anything else can ask for it — the
// Home Screen icon's own manifest once paired (`homeScreen.ts`); WebKit
// loads a page's manifest once, from the link there when it is asked.
setManifest(document, manifestHref(hostsAtLoad(loadHosts(location.origin), location.hash, location.origin, pair), location.origin));

mount(Remote, { target: document.getElementById("app")! });
