// Settings → Subscription, grouped and searchable (nightshift backlog 546,
// 2026-11-10). He: "i always get lost in all of the diff settings in
// there". The pane was four cards of controls with every explanation
// printed in full; now each group is a folded section whose header says
// what it is set to, a filter at the top narrows to matching controls,
// and the long explanations sit behind a "?" beside their control.
//
// This module is the pane's inventory and its pure logic: which controls
// exist, which group each is in, the words the filter matches, and the
// one-line summaries. `SettingsModal.svelte` renders it; the test checks
// every control here is still rendered and still bound.

export type GroupId = "handoff" | "models" | "subagents" | "updates" | "cache" | "bitwarden" | "tuning";

export interface Group {
  id: GroupId;
  title: string;
}

/** In the order he reaches for them: the hand-off most, updates least. */
export const GROUPS: readonly Group[] = [
  { id: "handoff", title: "Hand-off" },
  { id: "models", title: "Models" },
  { id: "subagents", title: "Subagent rules" },
  { id: "updates", title: "Updates" },
  // Item 608: keep-warm, on by default for every chat.
  { id: "cache", title: "Keeping caches warm" },
  // Item 766 part 2: the secret card's "Always for this command" rules.
  { id: "bitwarden", title: "Bitwarden" },
  // Item 1246: the numbers that used to need a build, read at use time.
  { id: "tuning", title: "Tuning" },
];

export interface Control {
  id: string;
  group: GroupId;
  label: string;
  /** Extra words the filter matches: what he might type looking for it. */
  terms: string;
}

export const CONTROLS: readonly Control[] = [
  { id: "handoff-default", group: "handoff", label: "Hand off at", terms: "percent mark threshold default every chat context window wrap up compact" },
  { id: "handoff-cap", group: "handoff", label: "or at k tokens", terms: "token cap limit 300k thousand whichever first" },
  { id: "handoff-chat", group: "handoff", label: "This chat's mark", terms: "this chat own mark percent open chat use the default" },
  { id: "handoff-away", group: "handoff", label: "When you are away", terms: "away queue wrap-up automatic present notice minute" },
  { id: "handoff-warm", group: "handoff", label: "Before the cache lapses", terms: "warm cache lapse cold wrap up early offer do it off idle keep-warm price" },
  { id: "handoff-warm-size", group: "handoff", label: "A big chat is over", terms: "big chat size tokens cold chip hand off keep cost" },
  { id: "handoff-message", group: "handoff", label: "The wrap-up message", terms: "wrap-up message handoff.md prompt start reset default text" },
  { id: "handoff-readorder", group: "handoff", label: "The read order", terms: "read order new chat continue prompt box reset default" },
  { id: "models-list", group: "models", label: "Model list", terms: "models picker order alias id fable opus sonnet haiku move up down remove reset built-in" },
  { id: "models-add", group: "models", label: "Add a model", terms: "add new model id alias" },
  { id: "models-away", group: "models", label: "Away server's default", terms: "away server phone model default --model" },
  { id: "subagents-default", group: "subagents", label: "Default subagent rules", terms: "subagents agents rules words limits default" },
  { id: "updates-cli", group: "updates", label: "Claude Code version", terms: "claude code cli version check now update installed newest release" },
  { id: "updates-binary", group: "updates", label: "Claude Code binary", terms: "binary path cli claude executable program location which" },
  { id: "updates-auto", group: "updates", label: "Keep Claude Code up to date", terms: "auto update automatic cold moment claude update" },
  { id: "updates-layers", group: "updates", label: "Changed memory or instructions files", terms: "memory instructions claude.md layer file cold running chats" },
  { id: "cache-keepers", group: "cache", label: "Chats kept warm now", terms: "keep warm cache keepers list open running extend stop hold ping all chats screen" },
  { id: "cache-keepwarm", group: "cache", label: "Keep chats' caches warm automatically", terms: "keep warm cache ping 1-hour hour 6 h six automatic default every chat cold" },
  // Item 1063: automatic compaction just before an idle chat's cache goes cold.
  { id: "cache-autocompact", group: "cache", label: "Compact idle chats automatically", terms: "auto compact compaction ledger idle cold undo 200k floor big chat" },
  // Item 1063b: the away server keeps chats warm while this Mac is closed.
  { id: "cache-flywarm", group: "cache", label: "Keep chats warm from the away server while this Mac is closed", terms: "away server fly lid closed remote cloud" },
  { id: "cache-holdrule", group: "cache", label: "When pinging stops", terms: "sleep asleep night stop rule policy 8 h eight scoreboard score overtake beats switch hours learned" },
  { id: "bitwarden-always", group: "bitwarden", label: "Secrets given without asking", terms: "bitwarden password manager secret token vault always allowed rule command remove revoke" },
  { id: "bitwarden-touch", group: "bitwarden", label: "Unlocking with Touch ID", terms: "bitwarden touch id fingerprint unlock master password keychain set up forget lock" },
  { id: "bitwarden-prearm", group: "bitwarden", label: "Secrets for an away run", terms: "bitwarden pre-arm prearm overnight async away run night secrets end time touch id" },
  { id: "bitwarden-session", group: "bitwarden", label: "Locked or unlocked", terms: "bitwarden session key unlock lock forget held bw vault" },
  // Item 1246: tuning values that change without a build.
  { id: "tuning-opus", group: "tuning", label: "Auto-compact floor, Opus", terms: "auto compact compaction floor opus tokens 150k unknown model threshold" },
  { id: "tuning-fable", group: "tuning", label: "Auto-compact floor, Fable", terms: "auto compact compaction floor fable tokens 125k threshold" },
  { id: "tuning-sonnet", group: "tuning", label: "Never auto-compact Sonnet", terms: "auto compact compaction sonnet never floor" },
  { id: "tuning-cap", group: "tuning", label: "OpenRouter helper cap", terms: "openrouter helper subagent cap budget dollars money max-budget-usd estimate" },
  { id: "tuning-turns", group: "tuning", label: "OpenRouter helper turn limit", terms: "openrouter helper subagent turns max-turns limit" },
  { id: "tuning-model", group: "tuning", label: "OpenRouter helper model", terms: "openrouter helper subagent model default glm z-ai" },
  { id: "tuning-batch-cap", group: "tuning", label: "Batch cap per output file", terms: "batch batch_llm ceiling max-usd dollars money rows spend output file" },
  { id: "tuning-prices", group: "tuning", label: "OpenRouter prices", terms: "openrouter prices price table fetched refresh models cost" },
];

/** The filter's words, lower-cased; empty when the box is blank. */
export function filterWords(filter: string): string[] {
  return filter.toLowerCase().split(/\s+/).filter(Boolean);
}

/** Every word appears in the control's label, terms or group title. */
export function controlMatches(c: Control, filter: string): boolean {
  const words = filterWords(filter);
  if (words.length === 0) return true;
  const group = GROUPS.find((g) => g.id === c.group)?.title ?? "";
  const hay = `${c.label} ${c.terms} ${group}`.toLowerCase();
  return words.every((w) => hay.includes(w));
}

/** The controls of a group that the filter keeps. */
export function matchingControls(group: GroupId, filter: string): Control[] {
  return CONTROLS.filter((c) => c.group === group && controlMatches(c, filter));
}

/** How many controls the filter keeps, over the whole pane. */
export function matchCount(filter: string): number {
  return CONTROLS.filter((c) => controlMatches(c, filter)).length;
}

// --- the one-line summaries on each folded header ---

export function handoffSummary(o: {
  pct: number;
  capK: number;
  chatPct: number | null;
  chatOwn: boolean;
  messageEdited: boolean;
  readOrderEdited: boolean;
}): string {
  const parts = [o.capK > 0 ? `${o.pct}% or ${o.capK}k` : `${o.pct}%, no cap`];
  if (o.chatPct !== null && o.chatOwn) parts.push(`this chat ${o.chatPct}%`);
  const edited = [o.messageEdited && "message", o.readOrderEdited && "read order"].filter(Boolean);
  if (edited.length) parts.push(`${edited.join(" and ")} edited`);
  return parts.join(" · ");
}

export function modelsSummary(models: readonly string[], awayDefault: string | null): string {
  const list = models.length > 4 ? `${models.slice(0, 4).join(", ")} +${models.length - 4}` : models.join(", ");
  return `${list} · away: ${awayDefault ?? "server's own"}`;
}

export function subagentsSummary(rules: string): string {
  const t = rules.trim().replace(/\s+/g, " ");
  if (!t) return "none set";
  return t.length > 48 ? `${t.slice(0, 47)}…` : t;
}

export function updatesSummary(o: {
  installed: string | null;
  latest: string | null;
  behind: boolean;
  auto: boolean;
  layersAtCold: boolean;
}): string {
  const version = o.installed ? (o.behind && o.latest ? `${o.installed} → ${o.latest}` : o.installed) : "not checked";
  return `${version} · auto-update ${o.auto ? "on" : "off"} · files at cold ${o.layersAtCold ? "on" : "off"}`;
}

/** Item 608: the keep-warm group's header. */
export function cacheSummary(on: boolean | null, keeping?: number): string {
  if (on === null) return "not read yet";
  const base = on ? "every chat kept warm, up to the cap" : "off unless a chat's switch is on";
  // Item 913: how many are kept warm now, first.
  return keeping == null ? base : `${keeping === 0 ? "none" : keeping} warm now · ${base}`;
}

/** Item 766 part 2: the Bitwarden group's header. */
export function bitwardenSummary(rules: number | null, session: boolean): string {
  if (rules === null) return "not read yet";
  // Item 917: in the words of the group's first heading.
  const r = rules === 0 ? "nothing given without asking" : rules === 1 ? "1 secret given without asking" : `${rules} secrets given without asking`;
  return `${r} · ${session ? "unlocked" : "locked"}`;
}
