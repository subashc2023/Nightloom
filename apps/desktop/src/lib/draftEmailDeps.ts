/*
 * The email draft card's hands (item 1259): the Gmail accounts it may go from, and the receipt of the one connector
 * call — shared by the Mac (`draftEmailApp.ts`) and the phone (`remote/phoneDraftEmails.ts`).
 */
import type { HomeReach } from "./home";
import { reachName } from "./home";
import type { RefActReceipt } from "./api";
import { MaybeSent } from "./mailHold";
import type { DraftAccount } from "./draftEmailState.svelte";

/** The Gmail accounts a new mail can go from: his claude.ai Gmail connectors, connected and on for Home. */
export function gmailAccounts(r: HomeReach): DraftAccount[] {
  return r.accounts
    .filter((a) => a.claude_ai && a.on && a.status === "connected" && a.kind === "mail" && /gmail/i.test(a.service))
    .map((a) => ({ connector: a.connector, address: a.address, label: reachName(a) }));
}

/** The connector's answer as the card's stamp: done → its words; "may have gone" → MaybeSent; else thrown. */
export function receiptWords(r: RefActReceipt): string {
  if (r.outcome === "done") return r.text;
  if (r.outcome === "unknown") throw new MaybeSent(r.text);
  throw new Error(r.text);
}
