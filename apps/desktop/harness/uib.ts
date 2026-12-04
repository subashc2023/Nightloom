// UI wave B harness — see uib.html. 1140: the sidebar's Home row ("16 need you") and the Nightshift row's badges;
// 1141: a reply's SVG and Mermaid blocks (879's adder, his shot's case) and the picture strip; 1142: his sent
// message with quoted replies (plain, maths, bullets) each followed by his line.
import "../src/app.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import "@fontsource/ibm-plex-mono/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-500.css";
import { mount, flushSync } from "svelte";
import AssistantMessage from "../src/lib/AssistantMessage.svelte";
import AssistantMessageClassic from "../src/lib/AssistantMessageClassic.svelte";
import PhoneUserText from "../src/remote/PhoneUserText.svelte";
import UserBubble from "../src/lib/UserBubble.svelte";
import UserBubbleClassic from "../src/lib/UserBubbleClassic.svelte";
import Sidebar from "../src/lib/Sidebar.svelte";
import SidebarClassic from "../src/lib/SidebarClassic.svelte";
import ReplyMedia from "../src/lib/ReplyMedia.svelte";
import { setMediaLoader } from "../src/lib/replyMediaStore.svelte";
import { installDiagrams } from "../src/lib/diagrams";
import { app } from "../src/lib/state.svelte";
import { home } from "../src/lib/home.svelte";
import { HOME_SOURCE } from "../src/lib/home";
import adder from "./adder879.svg?raw";

const q = new URLSearchParams((window as unknown as { __uibq: string }).__uibq);
const which = q.get("case") ?? "sidebar";
const classic = q.get("layout") === "classic";
const root = document.getElementById("root")!;
const cap = document.getElementById("cap")!;
const say = (s: string) => (cap.textContent += (cap.textContent ? "\n" : "") + s);

if (q.get("scheme") === "light") {
  document.documentElement.dataset.scheme = "light";
  document.documentElement.style.cssText =
    "--paper:#f6f4ef;--sheet:#efece5;--raised:#ffffff;--well:#e6e2d9;--term:#fbfaf7;--ink:#1d1b17;--ink2:#3d3a33;--dim:#6b665c;--line:#d9d4c8;--line2:#c9c2b3;--accent:#b8651b;--accent-ink:#8a4a10;--accent-soft:#f3e3cf;--signal:#1b6f8f;--signal-ink:#155a75;--signal-soft:#d9edf4;color-scheme:light";
}

const THEMED = [
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 90" width="300" height="90" font-family="Helvetica, Arial, sans-serif" font-size="14">',
  '  <g fill="none" stroke="currentColor" stroke-width="1.5"><rect x="10" y="20" width="100" height="50"/><rect x="190" y="20" width="100" height="50"/><path d="M110 45 H186"/></g>',
  '  <text x="60" y="50" text-anchor="middle" fill="currentColor">half adder</text><text x="240" y="50" text-anchor="middle" fill="currentColor">half adder</text>',
  "</svg>",
].join("\n");

async function main(): Promise<void> {
  if (which === "sidebar") {
    root.classList.add("side");
    const homeP = { id: "home", name: "Home", path: "/tmp/home", source: HOME_SOURCE };
    const proj = { id: "p1", name: "nightshift-code", path: "/tmp/ns" };
    app.projects = [homeP, proj] as unknown as typeof app.projects;
    app.project = proj as unknown as typeof app.project;
    app.nightshift.rows = [
      { id: "p1", nightshift: { open_blockers: 3, held_blockers: Number(q.get("held") ?? 3), newest_morning: "2026-12-04" } },
    ] as unknown as typeof app.nightshift.rows;
    const n = Number(q.get("n") ?? 16);
    const setCards = () => (home.cards = Array.from({ length: n }, (_, i) => ({ id: `c${i}` })) as unknown as typeof home.cards);
    setCards();
    mount(classic ? SidebarClassic : Sidebar, { target: root });
    flushSync();
    // refreshHome may read an empty backend and clear the cards: set them again once it settles.
    setTimeout(setCards, 300);
    setTimeout(() => {
      const need = document.querySelector(".home-row .need");
      const held = document.querySelector(".badge");
      say(`home count text="${need?.textContent?.trim()}" aria="${need?.getAttribute("aria-label")}" | badge="${held?.textContent?.trim()}"`);
    }, 900);
  } else if (which === "diagram") {
    installDiagrams();
    const TEXT = [
      "**Part 2: Chain four full adders and you get a 4-bit adder**",
      "",
      "```svg",
      adder.trim(),
      "```",
      "",
      "Drawn in currentColor:",
      "",
      "```svg",
      THEMED,
      "```",
    ].join("\n");
    const Reply = classic ? AssistantMessageClassic : AssistantMessage;
    mount(Reply, { target: root, props: { segs: [{ kind: "text", text: TEXT }], streaming: false, headed: false, since: Date.now() } as never });
  } else if (which === "media") {
    const cv = document.createElement("canvas");
    cv.width = 490;
    cv.height = 245;
    const c = cv.getContext("2d")!;
    const g = c.createLinearGradient(0, 0, 490, 245);
    g.addColorStop(0, "#1d3557");
    g.addColorStop(1, "#457b9d");
    c.fillStyle = g;
    c.fillRect(0, 0, 490, 245);
    c.strokeStyle = "#f1faee";
    c.lineWidth = 2;
    c.beginPath();
    for (let x = 0; x < 490; x += 5) c.lineTo(x, 130 - 70 * Math.sin(x / 40) * Math.exp(-x / 400));
    c.stroke();
    const png: Blob = await new Promise((ok) => cv.toBlob((b) => ok(b!), "image/png"));
    setMediaLoader(async (path: string) =>
      /svg$/.test(path)
        ? { kind: "image", mediaType: "image/svg+xml", size: adder.length, bytes: new Blob([adder], { type: "image/svg+xml" }) }
        : { kind: "image", mediaType: "image/png", size: png.size, bytes: png },
    );
    const items = ["plot-decay.png", "adder.svg"].map((n) => ({ written: n, path: `/tmp/${n}`, kind: "image", explicit: true }));
    mount(ReplyMedia, { target: root, props: { items, chat: null } as never });
  } else if (which === "phonequote") {
    // Item 1158: the phone's bubble (Remote.svelte's Jarvis `.bubble`, restated here) around PhoneUserText.
    const b = document.createElement("div");
    b.style.cssText =
      "width:340px;background:var(--raised);border:1px solid var(--line2);border-radius:var(--r2);box-shadow:inset -3px 0 0 var(--accent);padding:12px 18px 12px 16px;font-size:16px;white-space:pre-wrap;overflow-wrap:anywhere;font-family:var(--sans,inherit)";
    root.appendChild(b);
    mount(PhoneUserText, {
      target: b,
      props: { text: "> The ripple delay is $$t_{\\text{ripple}} = N \\cdot t_{FA}$$ for an N-bit adder.\nwhy is this linear in N?\n\n> So SUM = 0010 (that's 2) and Cout = 1.\nand the carry out?" },
    });
    flushSync();
  } else if (which === "quote") {
    const Bubble = classic ? UserBubbleClassic : UserBubble;
    const text = [
      "> The ripple delay is $$t_{\\text{ripple}} = N \\cdot t_{FA}$$ for an N-bit adder.",
      "why is this linear in N? each adder waits on the one before it?",
      "",
      "> So SUM = 0010 (that's 2) and Cout = 1.",
      "> - Cout carries out of the top bit",
      "> - it is the fifth bit of the answer",
      "ok that makes sense, so overflow is just Cout for unsigned",
      "",
      "> plain quote with no maths at all, the kind a Reply on a short line leaves",
      "and my reply to it",
    ].join("\n");
    const row = document.createElement("div");
    row.style.cssText = "display:flex;justify-content:flex-end";
    root.appendChild(row);
    mount(Bubble, { target: row, props: { text } as never });
    flushSync();
    setTimeout(() => {
      const qs = Array.from(document.querySelectorAll(".user-quote"));
      say(`quotes=${qs.length} | text: ${JSON.stringify((document.querySelector(".user-text") as HTMLElement | null)?.innerText.slice(0, 160))}`);
    }, 600);
  }
}
void main();
