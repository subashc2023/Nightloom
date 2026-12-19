/*
 * A write-mode helper's card (nightshift item 1216, review 1216d): a helper on another engine asks for each edit or
 * command on the calling chat's ordinary approval card, whose id the app makes `helper:<run>:<call>`
 * (`commands/helper_cards.rs`) and whose input carries `helper`, the engine. The app takes "always" on such a card as
 * this one call (a standing grant would let the helper's later calls skip his card), so the card offers no "Always":
 * it would promise what the app will not do.
 */

const ENGINES: Record<string, string> = {
  claude: "Claude",
  openrouter: "OpenRouter",
  chatgpt: "ChatGPT",
  gemini: "Gemini",
};

/** The asking helper's engine as he reads it, or null for any card that is not a helper's. */
export function helperOf(req: { id?: string; input?: unknown }): string | null {
  if (typeof req.id !== "string" || !req.id.startsWith("helper:")) return null;
  const engine = (req.input as { helper?: unknown } | null | undefined)?.helper;
  if (typeof engine !== "string" || !engine) return "A helper";
  return ENGINES[engine] ?? engine;
}

/** The card's line for a helper's call. */
export function helperNote(engine: string): string {
  return `${engine === "A helper" ? engine : `A ${engine} helper`} asks for this — this one call, once. The next one asks again.`;
}
