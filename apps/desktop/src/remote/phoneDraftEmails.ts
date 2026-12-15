/*
 * The phone's hands for the email draft card (item 1259): the Mac's card (`DraftEmailCard`, drawn inline in the
 * phone's replies and asides by `installDraftEmails`) with every connector action run on the Mac through the
 * listener, 993f's way (`phoneRefAct.ts`):
 *
 * - **The phone's tap is his click.** Save as draft takes the Mac's one-time tap for exactly that call, then lets it
 *   go. Send takes its tap as the card's 5 s hold starts (`arm`), and lets it go only when the hold ends; his Undo
 *   drops it (`disarm`). The Mac redeems a mail's tap only after its own 5 s, once, through 993d/e's pass.
 * - **The tap is signed by this phone** (993g), with the key only this page holds; a phone he has not allowed on the
 *   Mac (the typed link's sheet asks for that) cannot save or send, and the card says why.
 * - A request whose answer never came back is "may have gone" for a mail (Send waits until he checked Sent).
 */
import type { RefActItem } from "../lib/api";
import { MaybeSent } from "../lib/mailHold";
import { composeItem, composeLockKey, newMailAct, type DraftDeps, type DraftVia, type OutMail } from "../lib/draftEmailState.svelte";
import { gmailAccounts, receiptWords } from "../lib/draftEmailDeps";
import { ApiError, Unreachable, type Client, type RefWireAct } from "./client";
import { checkedMessage, tapMessage, webSigner, type PhoneSigner } from "./phoneKey";
import { LOST_AS_ACTED, LOST_AS_SENT, NO_KEY, NO_MAC } from "./phoneRefAct";

interface Tap {
  tap: string;
  challenge: string;
  item: RefActItem;
  wire: RefWireAct;
}

const said = (e: unknown) => (e instanceof ApiError ? e.message || `the Mac answered ${e.status}` : String(e instanceof Error ? e.message : e));

export function phoneDraftDeps(mac: () => Client | null, signer: PhoneSigner = webSigner()): DraftDeps {
  const need = () => {
    const c = mac();
    if (!c) throw new Error(NO_MAC);
    return c;
  };
  /** This phone's key id on the Mac, when he allowed it there. */
  const keyId = async (c: Client): Promise<string> => {
    if (signer.cannot()) throw new Error(NO_KEY);
    const pub = await signer.have();
    if (!pub) throw new Error(NO_KEY);
    const s = await c.refKey(pub);
    if (s.state !== "allowed") throw new Error(NO_KEY);
    return s.id;
  };
  /** His tap for exactly this call, minted on the Mac. Nothing is sent by it. */
  const mint = async (c: Client, m: OutMail, via: DraftVia, send: boolean): Promise<Tap> => {
    const item = composeItem(via, m.subject);
    const wire = newMailAct(m, send) as unknown as RefWireAct;
    try {
      const id = await keyId(c);
      const t = await c.refTap(item, wire, id);
      return { tap: t.tap, challenge: t.challenge, item, wire };
    } catch (e) {
      throw new Error(e instanceof Unreachable ? "Your phone could not reach your Mac, so nothing was sent." : said(e));
    }
  };
  /** The let-go: this phone's signature over the tap and its challenge, then the one request. */
  const letGo = async (c: Client, t: Tap, mail: boolean): Promise<string> => {
    let sig: string;
    try {
      sig = await signer.sign(tapMessage(t.tap, t.challenge));
    } catch (e) {
      void c.refUndo(t.tap).catch(() => {});
      throw new Error(`This phone could not sign your tap, so nothing was sent (${e instanceof Error ? e.message : String(e)}).`);
    }
    let r;
    try {
      r = await c.refAct(t.tap, t.item, t.wire, sig);
    } catch (e) {
      if (e instanceof Unreachable) throw mail ? new MaybeSent(LOST_AS_SENT) : new Error(LOST_AS_ACTED);
      throw new Error(said(e));
    }
    return receiptWords(r);
  };
  return {
    openUrl: async (url) => void window.open(url, "_blank", "noopener"),
    copy: (text) => navigator.clipboard.writeText(text),
    accounts: async () => gmailAccounts(await need().refReach()),
    saveDraft: async (m, via) => {
      const c = need();
      return letGo(c, await mint(c, m, via, false), false);
    },
    arm: async (m, via) => mint(need(), m, via, true),
    disarm: (armed) => void mac()?.refUndo((armed as Tap).tap).catch(() => {}),
    send: async (m, via, armed) => {
      const t = armed as Tap | undefined;
      if (!t) throw new Error("This mail has no tap of yours behind it, so nothing was sent.");
      return letGo(need(), t, true);
    },
    lockOf: async (via) => (await need().refLock(composeLockKey(via))).maybe ?? null,
    checked: (via) =>
      void (async () => {
        const c = mac();
        if (!c) return;
        const key = composeLockKey(via);
        const id = await keyId(c);
        const { challenge } = await c.refChecking(key, id);
        await c.refChecked(key, id, challenge, await signer.sign(checkedMessage(key, challenge)));
      })().catch(() => {}),
  };
}
