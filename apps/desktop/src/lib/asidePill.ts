// Item 1284 (980 fix): what an aside's selection pill offers, decided here so a test can call it (item 980: no test reads
// a component's source as text). Reply goes into this aside's own box whether or not its chat is the open one; Ask aside
// is offered only on Claude Code, for a non-draft aside with an owning chat — never gated on the open chat.
export interface AsidePillInput {
  draft: boolean;
  onClaudeCode: boolean;
  owner: string | null | undefined;
}

export interface AsidePillOffer {
  reply: boolean;
  canAskFrom: boolean;
}

export function asidePillOffer({ draft, onClaudeCode, owner }: AsidePillInput): AsidePillOffer {
  return { reply: !draft, canAskFrom: onClaudeCode && !draft && !!owner };
}
