// UAT Studio v3.2 Markdown prose renderer.
// Raw HTML is disabled (`html: false`); callouts and collapsibles use markdown-it-container.
import MarkdownIt, { type MarkdownIt as MarkdownItInstance } from "markdown-it";
import container from "markdown-it-container";

const CALLOUT_TONES = ["info", "warning", "success", "danger"] as const;

function codeBlockHtml(md: MarkdownItInstance, content: string, info: string): string {
  const trimmed = content.endsWith("\n") ? content.slice(0, -1) : content;
  const parts = info.trim().split(/\s+/).filter(Boolean);
  const language = parts[0] ?? "";
  const label = parts.slice(1).join(" ") || language;
  const escaped = md.utils.escapeHtml(trimmed);
  const languageClass = language ? ` class="language-${md.utils.escapeHtml(language)}"` : "";
  return (
    `<div class="v3-code-block">` +
    `<div class="v3-code-head">` +
    `<span class="v3-code-label">${md.utils.escapeHtml(label)}</span>` +
    `<button type="button" class="v3-btn v3-btn-small" data-copy-code="true">Copy</button>` +
    `</div>` +
    `<pre><code${languageClass}>${escaped}</code></pre>` +
    `</div>\n`
  );
}

export function createMarkdownRenderer(): MarkdownItInstance {
  const md = new MarkdownIt({
    html: false,
    linkify: true,
    typographer: false,
    breaks: false,
  });

  const defaultLinkOpen =
    md.renderer.rules.link_open ??
    ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options));
  md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
    const rawHref = tokens[idx]?.attrGet("href");
    const href = typeof rawHref === "string" ? rawHref : "";
    if (/^https?:\/\//i.test(href)) {
      tokens[idx]?.attrSet("target", "_blank");
      tokens[idx]?.attrSet("rel", "noopener noreferrer");
    }
    return defaultLinkOpen(tokens, idx, options, env, self);
  };

  md.renderer.rules.table_open = () => '<div class="v3-table-scroll"><table class="v3-table v3-md-table">\n';
  md.renderer.rules.table_close = () => "</table></div>\n";

  md.renderer.rules.fence = (tokens, idx) => {
    const token = tokens[idx]!;
    return codeBlockHtml(md, token.content, token.info ?? "");
  };
  md.renderer.rules.code_block = (tokens, idx) => {
    const token = tokens[idx]!;
    return codeBlockHtml(md, token.content, "");
  };

  md.use(container, "details", {
    validate: (params: string) => /^details(?:\s|$)/i.test(params.trim()),
    render: (tokens, idx) => {
      if (tokens[idx]?.nesting === 1) {
        const title =
          (tokens[idx].info ?? "").trim().replace(/^details\s*/i, "").trim() || "More detail";
        return `<details class="v3-md-details"><summary>${md.utils.escapeHtml(title)}</summary>\n`;
      }
      return "</details>\n";
    },
  });

  for (const tone of CALLOUT_TONES) {
    md.use(container, tone, {
      validate: (params: string) => {
        const trimmed = params.trim();
        return trimmed === tone || trimmed.startsWith(`${tone} `);
      },
      render: (tokens, idx) => {
        if (tokens[idx]?.nesting === 1) {
          const info = (tokens[idx].info ?? "").trim();
          const title = info.slice(tone.length).trim();
          const titleHtml = title
            ? `<strong class="v3-callout-title">${md.utils.escapeHtml(title)}</strong>\n`
            : "";
          return `<div class="v3-callout tone-${tone}">${titleHtml}\n`;
        }
        return "</div>\n";
      },
    });
  }

  return md;
}

const markdownRenderer = createMarkdownRenderer();

export function renderMarkdownToHtml(markdown: string): string {
  return markdownRenderer.render(markdown);
}
