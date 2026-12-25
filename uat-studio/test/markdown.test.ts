import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { getStepContent, getStepMarkdown, STEP_MARKDOWN } from "../catalog/content/index.ts";
import { renderMarkdownToHtml } from "../web/src/v3/markdown.ts";

const CONTENT_DIR = resolve(import.meta.dir, "..", "catalog", "content");

describe("v3.2 Markdown prose renderer", () => {
  test("renders headings, lists, tables, links, inline code and fenced code with a Copy button", () => {
    const html = renderMarkdownToHtml(
      [
        "# Title",
        "",
        "## Section",
        "",
        "Some **bold** and `inline` with [link](https://example.com) and https://example.org/path?x=1.",
        "",
        "- one",
        "- two",
        "",
        "1. first",
        "2. second",
        "",
        "| Action | Page |",
        "|---|---|",
        "| **Seed** | `/portal/x` |",
        "| Reset | `/sandbox/y` |",
        "",
        "```bash Example code",
        "curl -sS https://example.com",
        "```",
      ].join("\n"),
    );
    expect(html).toContain("<h1>Title</h1>");
    expect(html).toContain("<h2>Section</h2>");
    expect(html).toContain("<strong>bold</strong>");
    expect(html).toContain("<code>inline</code>");
    expect(html).toContain('<a href="https://example.com" target="_blank" rel="noopener noreferrer">link</a>');
    expect(html).toContain('<a href="https://example.org/path?x=1" target="_blank" rel="noopener noreferrer">');
    expect(html).toContain("<ul>");
    expect(html).toContain("<ol>");
    expect(html).toContain('<div class="v3-table-scroll"><table class="v3-table v3-md-table">');
    expect(html).toContain("<th>Action</th>");
    expect(html).toContain("<td><strong>Seed</strong></td>");
    expect(html).toContain('<div class="v3-code-block">');
    expect(html).toContain('<span class="v3-code-label">Example code</span>');
    expect(html).toContain('data-copy-code="true"');
    expect(html).toContain('<code class="language-bash">curl -sS https://example.com</code>');
    expect(html).toContain("</table></div>");
  });

  test("raw HTML is escaped, not rendered", () => {
    const html = renderMarkdownToHtml(
      '<script>alert("x")</script>\n\n<details><summary>raw</summary></details>',
    );
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<details>");
    expect(html).toContain("&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;");
    expect(html).toContain("&lt;details&gt;&lt;summary&gt;raw&lt;/summary&gt;&lt;/details&gt;");
  });

  test("renders ::: details and callout containers as trusted markup", () => {
    const html = renderMarkdownToHtml(
      [
        "::: warning Careful <tag>",
        "Hello **world**",
        ":::",
        "",
        "::: details More info",
        "Hidden text",
        ":::",
      ].join("\n"),
    );
    expect(html).toContain('<div class="v3-callout tone-warning">');
    expect(html).toContain('<strong class="v3-callout-title">Careful &lt;tag&gt;</strong>');
    expect(html).toContain("<strong>world</strong>");
    expect(html).toContain('<details class="v3-md-details"><summary>More info</summary>');
    expect(html).toContain("Hidden text");
    expect(html).not.toContain("<tag>");
  });

  test("act03-s01 prose is imported from its own .md file", () => {
    const source = readFileSync(
      resolve(import.meta.dir, "..", "catalog", "content", "act03-s01.md"),
      "utf8",
    );
    expect(getStepMarkdown("act03-s01")).toBe(source);
    expect(source).toContain("## What you'll do");
    expect(source).toContain("::: details");
  });

  test("every catalog/content/*.md file including pending drafts renders its prose and fenced blocks", () => {
    const files = readdirSync(CONTENT_DIR)
      .filter((name) => name.endsWith(".md"))
      .map((name) => name.slice(0, -3))
      .sort();
    expect(files).toEqual([
  "act01-s01",
  "act01-s02",
  "act01-s03",
  "act01-s04",
  "act01-s05",
  "act02-s01",
  "act02-s02",
  "act02-s03",
  "act02-s04",
  "act03-s01",
  "act03-s02",
  "act03-s03",
  "act03-s04",
  "act04-s01",
  "act04-s02",
  "act04-s03",
  "act04-s04",
  "act05-s01",
  "act05-s02",
  "act05-s03",
  "act05-s04",
  "act06-s01",
  "act06-s02",
  "act06-s03",
  "act06-s04",
  "act07-s01",
  "act07-s02",
  "act07-s03",
  "act07-s04",
  "act07-s05",
  "act07-s06",
  "act07-s07",
  "act07-s08",
  "act07-s09",
  "act07-s10",
  "act08-s01",
  "act08-s02",
  "act08-s03",
  "act08-s04",
  "act09-s01",
  "act09-s02",
  "act09-s03",
  "act09-s04",
  "act10-s01",
  "act10-s02",
  "act10-s03",
  "act10-s04",
  "act10-s05",
  "act11-s01",
  "act11-s02",
  "act11-s03",
  "act11-s04",
  "act12-s01",
  "act12-s02",
  "act12-s03",
  "act12-s04",
  "act13-s01",
  "act13-s02",
  "act13-s03",
  "act13-s04",
  "act14-s01",
  "act14-s02",
  "act14-s03",
  "act14-s04",
  "act15-s01",
  "act15-s02",
  "act15-s03",
  "act15-s04",
  "act15-s05",
  "act16-s01",
  "act16-s02",
  "act16-s03",
  "act16-s04",
  "act16-s05",
  "act16-s06",
  "act16-s07",
  "act17-s01",
  "act17-s02",
  "act17-s03",
  "act17-s04",
  "act17-s05",
  "act18-s01",
  "act18-s02",
  "act18-s03",
  "act18-s04",
  "act18-s05",
]);
    for (const stepId of files) {
      const source = readFileSync(resolve(CONTENT_DIR, `${stepId}.md`), "utf8");
      if (Object.hasOwn(STEP_MARKDOWN, stepId)) {
        expect(getStepMarkdown(stepId), stepId).toBe(source);
        expect(getStepContent(stepId)?.markdown, stepId).toBe(source);
      } else {
        expect(getStepContent(stepId), stepId).toBeNull();
      }
      const html = renderMarkdownToHtml(source);
      expect(html, `${stepId} rendered prose`).toContain('<h2>What you\'ll do</h2>');
      expect(html, `${stepId} rendered stages`).toContain("<h3>Stage ");
      expect(html, `${stepId} rendered tables`).toContain('class="v3-table-scroll"');
      expect(html, `${stepId} rendered details`).toContain('<details class="v3-md-details"><summary>');
      const fences = [...source.matchAll(/^```([^\n]*)\n([\s\S]*?)^```\s*$/gm)].length;
      expect((html.match(/data-copy-code="true"/g) ?? []).length, `${stepId} Copy buttons`).toBe(fences);
    }
  });
});
