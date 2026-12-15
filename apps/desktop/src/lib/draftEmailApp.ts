/*
 * The Mac's hands for the email draft card (item 1259): Chrome for Open in Gmail, the clipboard, Home's accounts,
 * and the one command that reaches a connector (`api.refAct`, 993d/e's pinned one-time pass) on the rail's Claude
 * Code binary and safe mode. `saveDraft` and `send` are called only from the card's own buttons — Send only at the end
 * of the hold his "Send to …" started (`draftEmailState.svelte.ts`); nothing else in the app calls them.
 */
import * as api from "./api";
import { app } from "./state.svelte";
import { composeItem, composeLockKey, newMailAct, type DraftDeps, type DraftVia, type OutMail } from "./draftEmailState.svelte";
import { gmailAccounts, receiptWords } from "./draftEmailDeps";

type Act = Parameters<typeof api.refAct>[1];
const agent = () => ({ binary: app.draft.agentBinary.trim() || undefined, safeMode: app.draft.agentSafeMode });
const run = async (m: OutMail, via: DraftVia, send: boolean) => {
  const a = agent();
  return receiptWords(await api.refAct(composeItem(via, m.subject), newMailAct(m, send) as unknown as Act, a.binary, a.safeMode));
};

export const draftEmailDeps: DraftDeps = {
  openUrl: api.openUrl,
  copy: (text) => navigator.clipboard.writeText(text),
  accounts: async () => gmailAccounts(await api.homeReach()),
  saveDraft: (m, via) => run(m, via, false),
  send: (m, via) => run(m, via, true),
  lockOf: (via) => api.refLock(composeLockKey(via)),
  checked: (via) => void api.refChecked(composeLockKey(via)).catch(() => {}),
};
