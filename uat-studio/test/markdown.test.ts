import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { getStepMarkdown } from "../catalog/content/index.ts";
import { renderMarkdownToHtml } from "../web/src/v3/markdown.ts";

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
});
