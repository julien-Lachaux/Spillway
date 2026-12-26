// The Markdown of docs/, only what its pages use, read into data. Nothing becomes HTML text: the
// view makes elements of it (DocumentationText.ts).

export type Inline =
  | { kind: "text"; text: string }
  | { kind: "code"; text: string }
  | { kind: "strong"; content: Inline[] }
  | { kind: "link"; to: string; content: Inline[] };

export type Block =
  | { kind: "heading"; level: number; id: string; content: Inline[] }
  | { kind: "paragraph"; content: Inline[] }
  /** `start`: the number of the first item, when numbered. */
  | { kind: "list"; start: number | null; items: Inline[][] }
  | { kind: "table"; head: Inline[][]; rows: Inline[][][] }
  | { kind: "code"; text: string };

export function inline(source: string): Inline[] {
  const out: Inline[] = [];
  const pattern = /`([^`]+)`|\*\*(.+?)\*\*|\[((?:[^\]`]|`[^`]*`)+)\]\(([^)\s]+)\)/g;
  let from = 0;
  for (const match of source.matchAll(pattern)) {
    if (match.index > from) out.push({ kind: "text", text: source.slice(from, match.index) });
    const [whole, code, strong, label, to] = match;
    if (code !== undefined) out.push({ kind: "code", text: code });
    else if (strong !== undefined) out.push({ kind: "strong", content: inline(strong) });
    else out.push({ kind: "link", to: to!, content: inline(label!) });
    from = match.index + whole.length;
  }
  if (from < source.length) out.push({ kind: "text", text: source.slice(from) });
  return out;
}

/** What is read, without the marks. */
export const plain = (content: Inline[]): string =>
  content.map((i) => ("text" in i ? i.text : plain(i.content))).join("");

/** The identifier mdBook gives a heading: the same link works in the application and online. */
export const slug = (heading: string): string =>
  heading
    .trim()
    .toLowerCase()
    .replace(/\s/g, "-")
    .replace(/[^\p{L}\p{N}_-]/gu, "");

const cells = (line: string): Inline[][] =>
  line
    .trim()
    .replace(/^\||\|$/g, "")
    .split("|")
    .map((cell) => inline(cell.trim()));

export function parse(source: string): Block[] {
  const blocks: Block[] = [];
  const lines = source.replace(/<!--[\s\S]*?-->/g, "").split(/\r?\n/);
  let at = 0;
  /** The lines from here on that go on with the same paragraph or item. */
  const rest = (stop: RegExp): string => {
    let text = "";
    while (at < lines.length && lines[at]!.trim() && !stop.test(lines[at]!)) text += ` ${lines[at++]!.trim()}`;
    return text;
  };
  while (at < lines.length) {
    const line = lines[at]!;
    const heading = /^(#+) (.+)$/.exec(line);
    const item = /^(?:[-*]|(\d+)\.) /.exec(line);
    if (!line.trim()) at += 1;
    else if (heading) {
      const content = inline(heading[2]!);
      blocks.push({ kind: "heading", level: heading[1]!.length, id: slug(plain(content)), content });
      at += 1;
    } else if (/^ *```/.test(line)) {
      // Indented under an item: it cuts the list, which goes on with its next number.
      const indent = line.indexOf("`");
      const end = lines.findIndex((l, index) => index > at && l.trim() === "```");
      const last = end < 0 ? lines.length : end;
      blocks.push({ kind: "code", text: lines.slice(at + 1, last).map((l) => l.slice(indent)).join("\n") });
      at = last + 1;
    } else if (line.startsWith("|")) {
      const rows: string[] = [];
      while (lines[at]?.startsWith("|")) rows.push(lines[at++]!);
      // The second line only draws the table.
      blocks.push({ kind: "table", head: cells(rows[0]!), rows: rows.slice(2).map(cells) });
    } else if (item) {
      const ordered = item[1] !== undefined;
      const mark = ordered ? /^\d+\. / : /^[-*] /;
      const items: Inline[][] = [];
      while (at < lines.length && mark.test(lines[at]!)) {
        const first = lines[at++]!.replace(mark, "");
        items.push(inline(first + rest(/^(?:[-*]|\d+\.) |^ *```|^\|/)));
      }
      blocks.push({ kind: "list", start: ordered ? Number(item[1]) : null, items });
    } else blocks.push({ kind: "paragraph", content: inline(rest(/^#+ |^ *```|^\||^(?:[-*]|\d+\.) /).trim()) });
  }
  return blocks;
}
