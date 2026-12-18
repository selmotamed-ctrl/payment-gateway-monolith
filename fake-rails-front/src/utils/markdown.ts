export type InlineNode =
  | { kind: "text"; text: string }
  | { kind: "code"; text: string }
  | { kind: "strong"; children: InlineNode[] }
  | { kind: "em"; children: InlineNode[] }
  | { kind: "link"; text: string; href: string };

export interface MarkdownBlock {
  kind: "heading" | "paragraph" | "list" | "code" | "table" | "quote" | "hr";
  level?: number;
  text?: string;
  inline?: InlineNode[];
  items?: string[];
  itemInlines?: InlineNode[][];
  ordered?: boolean;
  rows?: string[];
  header?: string[];
  tableHeader?: InlineNode[][];
  tableBody?: InlineNode[][][];
}

const isSafeHref = (raw: string): string | null => {
  const value = raw.trim();
  if (!value) return null;
  if (value.startsWith("#") || value.startsWith("/")) {
    return value.startsWith("//") ? null : value;
  }
  try {
    const url = new URL(value, "https://docs.invalid/");
    if (url.protocol === "http:" || url.protocol === "https:" || url.protocol === "mailto:") {
      return url.href;
    }
  } catch {
    return null;
  }
  return null;
};

const matchClosing = (source: string, marker: string, from: number): number => {
  let index = from;
  while (index < source.length) {
    const found = source.indexOf(marker, index);
    if (found < 0) return -1;
    if (found === 0 || source[found - 1] !== "\\") return found;
    index = found + marker.length;
  }
  return -1;
};

/** Parses inline markdown into safe renderable nodes (never raw HTML). */
export const parseInline = (source: string): InlineNode[] => {
  const nodes: InlineNode[] = [];
  let index = 0;
  const pushText = (text: string) => {
    if (!text) return;
    const last = nodes[nodes.length - 1];
    if (last && last.kind === "text") last.text += text;
    else nodes.push({ kind: "text", text });
  };
  while (index < source.length) {
    const rest = source.slice(index);
    if (rest.startsWith("\\") && index + 1 < source.length) {
      pushText(source[index + 1] ?? "");
      index += 2;
      continue;
    }
    if (source[index] === "`") {
      const end = source.indexOf("`", index + 1);
      if (end > index + 1) {
        nodes.push({ kind: "code", text: source.slice(index + 1, end) });
        index = end + 1;
        continue;
      }
    }
    if (rest.startsWith("![") || rest.startsWith("[")) {
      const image = rest.startsWith("![");
      const open = index + (image ? 1 : 0);
      const close = source.indexOf("]", open + 1);
      if (close > open && source[close + 1] === "(") {
        const end = source.indexOf(")", close + 2);
        if (end > close + 1) {
          const label = source.slice(open + 1, close);
          const target = source.slice(close + 2, end);
          const href = image ? null : isSafeHref(target);
          if (image) {
            pushText(label);
          } else if (href) {
            const children = parseInline(label);
            const text = inlinePlain(children) || label;
            nodes.push({ kind: "link", text, href });
          } else {
            const children = parseInline(label);
            nodes.push(...children);
          }
          index = end + 1;
          continue;
        }
      }
    }
    if (rest.startsWith("**") || rest.startsWith("__")) {
      const marker = rest.slice(0, 2);
      const end = matchClosing(source, marker, index + 2);
      if (end > index + 2) {
        nodes.push({ kind: "strong", children: parseInline(source.slice(index + 2, end)) });
        index = end + 2;
        continue;
      }
    }
    if (source[index] === "*" || source[index] === "_") {
      const marker = source[index]!;
      const end = matchClosing(source, marker, index + 1);
      if (end > index + 1) {
        nodes.push({ kind: "em", children: parseInline(source.slice(index + 1, end)) });
        index = end + 1;
        continue;
      }
    }
    pushText(source[index] ?? "");
    index += 1;
  }
  return nodes;
};

/** Plain text version of inline nodes; links include their destination. */
export const inlinePlain = (nodes: InlineNode[]): string =>
  nodes
    .map((node) => {
      switch (node.kind) {
        case "text":
        case "code":
          return node.text;
        case "strong":
        case "em":
          return inlinePlain(node.children);
        case "link":
          return `${node.text} (${node.href})`;
      }
    })
    .join("");

const stripInline = (value: string): string =>
  inlinePlain(parseInline(value))
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .trim();

/** Splits a markdown table row on unescaped pipes outside inline code spans. */
export const splitTableCells = (line: string): string[] => {
  let trimmed = line.trim();
  if (trimmed.startsWith("|")) trimmed = trimmed.slice(1);
  if (trimmed.endsWith("|") && !trimmed.endsWith("\\|")) trimmed = trimmed.slice(0, -1);
  const cells: string[] = [];
  let current = "";
  let inCode = false;
  for (let index = 0; index < trimmed.length; index += 1) {
    const ch = trimmed[index] ?? "";
    if (ch === "\\" && trimmed[index + 1] === "|") {
      current += "|";
      index += 1;
      continue;
    }
    if (ch === "`") inCode = !inCode;
    if (ch === "|" && !inCode) {
      cells.push(current.trim());
      current = "";
      continue;
    }
    current += ch;
  }
  cells.push(current.trim());
  return cells;
};

export const parseMarkdown = (source: string): MarkdownBlock[] => {
  const lines = String(source ?? "").replace(/\r\n/g, "\n").split("\n");
  const blocks: MarkdownBlock[] = [];
  let index = 0;
  while (index < lines.length) {
    const line = lines[index] ?? "";
    const trimmed = line.trim();
    if (!trimmed) {
      index += 1;
      continue;
    }
    if (trimmed.startsWith("```")) {
      const code: string[] = [];
      index += 1;
      while (index < lines.length && !(lines[index] ?? "").trim().startsWith("```")) {
        code.push(lines[index] ?? "");
        index += 1;
      }
      index += 1;
      blocks.push({ kind: "code", text: code.join("\n") });
      continue;
    }
    const heading = /^(#{1,6})\s+(.*)$/.exec(trimmed);
    if (heading) {
      const raw = heading[2] ?? "";
      blocks.push({
        kind: "heading",
        level: heading[1]!.length,
        text: stripInline(raw),
        inline: parseInline(raw),
      });
      index += 1;
      continue;
    }
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      blocks.push({ kind: "hr" });
      index += 1;
      continue;
    }
    if (trimmed.startsWith(">")) {
      const quote: string[] = [];
      while (index < lines.length && (lines[index] ?? "").trim().startsWith(">")) {
        quote.push((lines[index] ?? "").trim().replace(/^>\s?/, ""));
        index += 1;
      }
      const raw = quote.join(" ");
      blocks.push({ kind: "quote", text: stripInline(raw), inline: parseInline(raw) });
      continue;
    }
    if (trimmed.startsWith("|") && index + 1 < lines.length && /^\s*\|?[\s:|-]+\|?\s*$/.test(lines[index + 1] ?? "")) {
      const headerRaw = splitTableCells(trimmed);
      index += 2;
      const tableHeader = headerRaw.map((cell) => parseInline(cell));
      const tableBody: InlineNode[][][] = [];
      while (index < lines.length && (lines[index] ?? "").trim().startsWith("|")) {
        tableBody.push(splitTableCells(lines[index] ?? "").map((cell) => parseInline(cell)));
        index += 1;
      }
      blocks.push({
        kind: "table",
        header: headerRaw.map((cell) => stripInline(cell)),
        rows: tableBody.map((row) => row.map((cell) => inlinePlain(cell)).join(" | ")),
        tableHeader,
        tableBody,
      });
      continue;
    }
    if (/^\s*(?:[-*+]|\d+\.)\s+/.test(line)) {
      const ordered = /^\s*\d+\.\s+/.test(line);
      const items: string[] = [];
      const itemInlines: InlineNode[][] = [];
      const matcher = ordered ? /^\s*\d+\.\s+/ : /^\s*[-*+]\s+/;
      while (index < lines.length && /^\s*(?:[-*+]|\d+\.)\s+/.test(lines[index] ?? "")) {
        const raw = (lines[index] ?? "").replace(matcher, "");
        const inline = parseInline(raw);
        items.push(inlinePlain(inline).replace(/&lt;/g, "<").replace(/&gt;/g, ">").trim());
        itemInlines.push(inline);
        index += 1;
      }
      blocks.push({ kind: "list", items, itemInlines, ordered });
      continue;
    }
    const paragraph: string[] = [];
    while (
      index < lines.length &&
      (lines[index] ?? "").trim() &&
      !(lines[index] ?? "").trim().startsWith("```") &&
      !/^#{1,6}\s+/.test((lines[index] ?? "").trim()) &&
      !/^\s*(?:[-*+]|\d+\.)\s+/.test(lines[index] ?? "") &&
      !(lines[index] ?? "").trim().startsWith("|") &&
      !(lines[index] ?? "").trim().startsWith(">")
    ) {
      paragraph.push((lines[index] ?? "").trim());
      index += 1;
    }
    const raw = paragraph.join(" ");
    blocks.push({ kind: "paragraph", text: stripInline(raw), inline: parseInline(raw) });
  }
  return blocks;
};
