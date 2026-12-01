/**
 * Item 1057 (1052's fix 2, 2026-12-01): the main chat's context figure is
 * the newest reply's reading. When the chat's prompt changed since that
 * reply — a Nightloom update rewrites the appended system prompt — the
 * API drops the earlier turns' thinking on the next request, so the next
 * send comes in lower than the figure (chat 2d3881f4: the bar read 122k
 * from Nov 28; the aside after the update read 116.5k). The figure is
 * still the last reading, so it says "as of the last reply" rather than
 * changing to a guess. Pure: the words for the gauge's hover.
 */

/** The prefix parts (the service's names) told in plain words. */
const PART_WORDS: Record<string, string> = {
  system: "system prompt",
  append: "system prompt",
  tools: "tools",
  mcp_servers: "connectors",
  agents: "agents",
  model: "model",
};

/** What changed, in words, each once: "system prompt, tools". */
export function staleWhat(parts: readonly string[]): string {
  const words: string[] = [];
  for (const p of parts) {
    const w = PART_WORDS[p] ?? p;
    if (!words.includes(w)) words.push(w);
  }
  return words.join(", ");
}

/** The gauge hover's two short lines (776's rule) when stale; `head` is
 *  its usual first line. Unchanged when `parts` is empty. */
export function staleGaugeTip(head: string, parts: readonly string[]): string {
  if (parts.length === 0) return head;
  return `${head} · as of the last reply\n${staleWhat(parts)} changed since: the next send drops earlier thinking`;
}
