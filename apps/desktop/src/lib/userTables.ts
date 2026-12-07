/**
 * Item 1210 (his "i send an aside w a table in it and as usual the fuckign thing doesn't work"): a Markdown
 * table in his own words — a header line with `|`, the `|---|` rule under it, and the `|` lines that follow —
 * is drawn as a table in his sent message, as a reply's table is. Everything else stays his text as typed.
 * Pure; `parts.map(p => p.text).join("\n")` gives the text back exactly.
 */
export interface UserPart {
  kind: "text" | "table";
  text: string;
}

const RULE = /^[ \t]*\|?[ \t]*:?-+:?[ \t]*(\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;

function isRule(line: string): boolean {
  return line.includes("|") && line.includes("-") && RULE.test(line);
}

export function splitTables(text: string): UserPart[] {
  if (!text.includes("|") || !text.includes("-")) return [{ kind: "text", text }];
  const lines = text.split("\n");
  const out: UserPart[] = [];
  let buf: string[] = [];
  const flushText = () => {
    if (buf.length) out.push({ kind: "text", text: buf.join("\n") });
    buf = [];
  };
  let i = 0;
  while (i < lines.length) {
    const head = lines[i];
    if (head.includes("|") && !isRule(head) && i + 1 < lines.length && isRule(lines[i + 1])) {
      let j = i + 2;
      while (j < lines.length && lines[j].includes("|") && lines[j].trim() !== "") j++;
      flushText();
      out.push({ kind: "table", text: lines.slice(i, j).join("\n") });
      i = j;
      continue;
    }
    buf.push(head);
    i++;
  }
  flushText();
  return out;
}
