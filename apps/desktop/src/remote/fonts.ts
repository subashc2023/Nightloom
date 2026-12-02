// The phone page's type (item 246, item 1074): IBM Plex Sans and Mono,
// bundled so the phone draws them without a font request off the tailnet.
// Every weight the page's CSS asks for is here — a weight left out is drawn
// as a fake bold of the nearest one (Mono 500 was, on every chip, label and
// heading: his "the font jus look so much uglier on the built side"). Its
// own module so the harness builds the page with exactly these.
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import "@fontsource/ibm-plex-mono/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-500.css";
import "@fontsource/ibm-plex-mono/latin-600.css";
