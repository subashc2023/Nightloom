// Item 1120 — see accounts1120.html.
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-400.css";
import "../src/app.css";
import { mount, flushSync } from "svelte";
import SettingsModal from "../src/lib/SettingsModal.svelte";
import { setLayout } from "../src/lib/layout.svelte";
import { app } from "../src/lib/state.svelte";

setLayout("filament");
(app as unknown as { searchBackends: unknown[] }).searchBackends = [];
app.settingsOpenOn = "accounts";
mount(SettingsModal, { target: document.getElementById("root")!, props: {} as never });
flushSync();
if (new URLSearchParams(location.search).get("s") === "confirm") {
  // bin/snap's off-screen WebKit draws no animation frames, so the dialog's 90 ms rise would stay at its
  // first frame (opacity 0); the shot shows its end state. Harness only.
  const st = document.createElement("style");
  st.textContent = '[role="dialog"] { animation: none !important; }';
  document.head.append(st);
  setTimeout(() => {
    const b = [...document.querySelectorAll<HTMLButtonElement>('[aria-label="Claude account"] button')].find((x) => x.textContent?.trim() === "Sign out");
    b?.click();
  }, 800);
}
