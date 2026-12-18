import { computed } from "vue";
import { dc } from "@pg/ui";
import { parseMarkdown, parseInline, type InlineNode } from "@/utils/markdown";

const headingSize = (level: number): string =>
  level === 1 ? "22px" : level === 2 ? "18px" : level === 3 ? "15px" : "14px";

const inlineNodes = (nodes: InlineNode[]) =>
  nodes.map((node, index) => {
    if (node.kind === "text") return node.text;
    if (node.kind === "code") {
      return (
        <code key={`ic-${index}`} class="fr-code-inline" dir="ltr">
          {node.text}
        </code>
      );
    }
    if (node.kind === "strong") {
      return <strong key={`is-${index}`}>{inlineNodes(node.children)}</strong>;
    }
    if (node.kind === "em") {
      return <em key={`ie-${index}`}>{inlineNodes(node.children)}</em>;
    }
    const external = /^https?:/i.test(node.href);
    return (
      <a
        key={`ia-${index}`}
        href={node.href}
        target={external ? "_blank" : undefined}
        rel={external ? "noopener noreferrer" : undefined}
      >
        {node.text}
      </a>
    );
  });

export const MarkdownDoc = dc(
  (props: { source?: string }, _expose, { attrs }) => {
    const blocks = computed(() => parseMarkdown(props.source ?? ""));
    return () => (
      <div {...attrs} class={["pg-doc-markdown", attrs.class].filter(Boolean).join(" ")} dir="auto">
        {blocks.value.map((block, index) => {
          if (block.kind === "heading") {
            const level = Math.min(6, Math.max(1, block.level ?? 3));
            const style = {
              margin: index === 0 ? "0 0 10px" : "20px 0 8px",
              fontSize: headingSize(level),
              fontWeight: level <= 2 ? 650 : 620,
              color: "var(--pg-ink-primary)",
              lineHeight: 1.3,
            };
            const children = block.inline ? inlineNodes(block.inline) : block.text;
            if (level === 1) {
              return (
                <h1 key={`h-${index}`} class="pg-doc-heading" style={style}>
                  {children}
                </h1>
              );
            }
            if (level === 2) {
              return (
                <h2 key={`h-${index}`} class="pg-doc-heading" style={style}>
                  {children}
                </h2>
              );
            }
            if (level === 3) {
              return (
                <h3 key={`h-${index}`} class="pg-doc-heading" style={style}>
                  {children}
                </h3>
              );
            }
            if (level === 4) {
              return (
                <h4 key={`h-${index}`} class="pg-doc-heading" style={style}>
                  {children}
                </h4>
              );
            }
            if (level === 5) {
              return (
                <h5 key={`h-${index}`} class="pg-doc-heading" style={style}>
                  {children}
                </h5>
              );
            }
            return (
              <h6 key={`h-${index}`} class="pg-doc-heading" style={style}>
                {children}
              </h6>
            );
          }
          if (block.kind === "code") {
            return (
              <pre
                key={`c-${index}`}
                class="pg-code-block"
                dir="ltr"
                style={{ margin: "10px 0", maxHeight: "420px", overflow: "auto", whiteSpace: "pre" }}
              >
                {block.text}
              </pre>
            );
          }
          if (block.kind === "list") {
            const content = (block.itemInlines ?? (block.items ?? []).map((item) => parseInline(item))).map(
              (inline, itemIndex) => (
                <li key={`li-${itemIndex}`} style={{ color: "var(--pg-ink-secondary)" }}>
                  {inlineNodes(inline)}
                </li>
              ),
            );
            return block.ordered ? (
              <ol key={`l-${index}`} style={{ margin: "8px 0", paddingInlineStart: "20px", lineHeight: 1.65 }}>
                {content}
              </ol>
            ) : (
              <ul key={`l-${index}`} style={{ margin: "8px 0", paddingInlineStart: "20px", lineHeight: 1.65 }}>
                {content}
              </ul>
            );
          }
          if (block.kind === "table") {
            const header = block.tableHeader ?? (block.header ?? []).map((cell) => parseInline(cell));
            const body =
              block.tableBody ??
              (block.rows ?? []).map((row) => row.split(" | ").map((cell) => parseInline(cell)));
            return (
              <div key={`t-${index}`} class="table-wrapper" style={{ margin: "12px 0", overflowX: "auto" }}>
                <table class="pg-unified-table">
                  <thead>
                    <tr>
                      {header.map((cell, cellIndex) => (
                        <th key={`th-${cellIndex}`} scope="col">
                          {inlineNodes(cell)}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {body.map((row, rowIndex) => (
                      <tr key={`tr-${rowIndex}`} class="table-data-row">
                        {row.map((cell, cellIndex) => (
                          <td key={`td-${cellIndex}`}>{inlineNodes(cell)}</td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            );
          }
          if (block.kind === "quote") {
            return (
              <blockquote
                key={`q-${index}`}
                style={{
                  margin: "10px 0",
                  paddingInlineStart: "12px",
                  borderInlineStart: "3px solid var(--pg-border-default)",
                  color: "var(--pg-ink-muted)",
                }}
              >
                {block.inline ? inlineNodes(block.inline) : block.text}
              </blockquote>
            );
          }
          if (block.kind === "hr") {
            return <hr key={`hr-${index}`} style={{ border: 0, borderTop: "1px solid var(--pg-border-subtle)", margin: "16px 0" }} />;
          }
          return (
            <p key={`p-${index}`} style={{ margin: "8px 0", lineHeight: 1.65, color: "var(--pg-ink-secondary)" }}>
              {block.inline ? inlineNodes(block.inline) : block.text}
            </p>
          );
        })}
      </div>
    );
  },
  { props: ["source"], inheritAttrs: true },
);

export default MarkdownDoc;
