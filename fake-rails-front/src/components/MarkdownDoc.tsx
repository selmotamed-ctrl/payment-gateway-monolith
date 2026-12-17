import { computed } from "vue";
import { dc } from "@pg/ui";
import { parseMarkdown } from "@/utils/markdown";

export const MarkdownDoc = dc(
  (props: { source?: string }, _expose, { attrs }) => {
    const blocks = computed(() => parseMarkdown(props.source ?? ""));
    return () => (
      <div {...attrs} class={["pg-doc-markdown", attrs.class].filter(Boolean).join(" ")} dir="auto">
        {blocks.value.map((block, index) => {
          if (block.kind === "heading") {
            const size = block.level === 1 ? "22px" : block.level === 2 ? "18px" : "15px";
            return (
              <h3
                key={`h-${index}`}
                style={{
                  margin: index === 0 ? "0 0 10px" : "20px 0 8px",
                  fontSize: size,
                  fontWeight: 650,
                  color: "var(--pg-ink-primary)",
                  lineHeight: 1.3,
                }}
              >
                {block.text}
              </h3>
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
            return (
              <ul key={`l-${index}`} style={{ margin: "8px 0", paddingInlineStart: "20px", lineHeight: 1.65 }}>
                {(block.items ?? []).map((item, itemIndex) => (
                  <li key={`li-${itemIndex}`} style={{ color: "var(--pg-ink-secondary)" }}>
                    {item}
                  </li>
                ))}
              </ul>
            );
          }
          if (block.kind === "table") {
            return (
              <div key={`t-${index}`} class="table-wrapper" style={{ margin: "12px 0", overflowX: "auto" }}>
                <table class="pg-unified-table">
                  <thead>
                    <tr>
                      {(block.header ?? []).map((cell, cellIndex) => (
                        <th key={`th-${cellIndex}`} scope="col">
                          {cell}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {(block.rows ?? []).map((row, rowIndex) => (
                      <tr key={`tr-${rowIndex}`} class="table-data-row">
                        {row.split(" | ").map((cell, cellIndex) => (
                          <td key={`td-${cellIndex}`}>{cell}</td>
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
                {block.text}
              </blockquote>
            );
          }
          if (block.kind === "hr") {
            return <hr key={`hr-${index}`} style={{ border: 0, borderTop: "1px solid var(--pg-border-subtle)", margin: "16px 0" }} />;
          }
          return (
            <p key={`p-${index}`} style={{ margin: "8px 0", lineHeight: 1.65, color: "var(--pg-ink-secondary)" }}>
              {block.text}
            </p>
          );
        })}
      </div>
    );
  },
  { props: ["source"], inheritAttrs: true },
);

export default MarkdownDoc;
