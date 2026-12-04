// Item 795: the Quick Entry box's page — a third entry of the build
// (vite.config.ts), opened by `quick_entry.rs` as a non-activating panel.
import { mount } from "svelte";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import QuickEntry from "./QuickEntry.svelte";
import { swapNative } from "../lib/typedSwap";
import { installSumGhost } from "../lib/sumGhostField";

// Item 1127: `->` to →, `* ` to a bullet, as typed — through the browser's own editing (its ⌘Z takes it back).
window.addEventListener("input", (e) => void swapNative(e));
// Item 1135: a sum ending in = shows its answer here too (Tab takes it).
installSumGhost();

export default mount(QuickEntry, { target: document.getElementById("app")! });
