import { ref } from "vue";
import { dc, PgButton, PgCard, copyToClipboard, showToast, useLocale } from "@pg/ui";
import { prettyJson } from "@/utils/format";

export const JsonBlock = dc(
  (props: { title?: string; value?: unknown; maxHeight?: number }, _expose, { attrs }) => {
    const { t } = useLocale();
    const copied = ref(false);
    const copy = async () => {
      const ok = await copyToClipboard(prettyJson(props.value ?? ""));
      if (ok) {
        copied.value = true;
        showToast({ tone: "success", message: t("Copied to clipboard") });
        setTimeout(() => {
          copied.value = false;
        }, 1500);
      } else {
        showToast({ tone: "danger", message: t("Copy failed") });
      }
    };
    return () => (
      <div {...attrs} class={attrs.class}>
        {props.title ? (
          <div class="d-flex align-center justify-space-between ga-2" style={{ marginBottom: "6px" }}>
            <span class="pg-text pg-text--label" style={{ color: "var(--pg-ink-muted)" }}>
              {props.title}
            </span>
            <PgButton size="sm" variant="text" prependIcon={copied.value ? "mdi-check" : "mdi-content-copy"} onClick={() => void copy()}>
              {copied.value ? t("Copied") : t("Copy")}
            </PgButton>
          </div>
        ) : null}
        <pre
          class="pg-code-block"
          dir="ltr"
          style={{
            margin: 0,
            maxHeight: props.maxHeight ? `${props.maxHeight}px` : "260px",
            overflow: "auto",
            whiteSpace: "pre-wrap",
            wordBreak: "break-word",
          }}
        >
          {prettyJson(props.value ?? "")}
        </pre>
      </div>
    );
  },
  { props: ["title", "value", "maxHeight"], inheritAttrs: true },
);

export const CodeCard = dc(
  (props: { title?: string; value?: unknown; maxHeight?: number }, _expose, { attrs }) => {
    const { t } = useLocale();
    const copied = ref(false);
    const copy = async () => {
      const ok = await copyToClipboard(prettyJson(props.value ?? ""));
      if (ok) {
        copied.value = true;
        showToast({ tone: "success", message: t("Copied to clipboard") });
        setTimeout(() => {
          copied.value = false;
        }, 1500);
      } else {
        showToast({ tone: "danger", message: t("Copy failed") });
      }
    };
    return () => (
      <PgCard
        {...attrs}
        title={props.title ?? ""}
        noPadding
        class={attrs.class}
        v-slots={{
          headerActions: () => (
            <PgButton size="sm" variant="text" prependIcon={copied.value ? "mdi-check" : "mdi-content-copy"} onClick={() => void copy()}>
              {copied.value ? t("Copied") : t("Copy")}
            </PgButton>
          ),
        }}
      >
        <pre
          class="pg-code-block"
          dir="ltr"
          style={{
            margin: 0,
            padding: "14px 16px",
            maxHeight: props.maxHeight ? `${props.maxHeight}px` : "320px",
            overflow: "auto",
            whiteSpace: "pre-wrap",
            wordBreak: "break-word",
          }}
        >
          {prettyJson(props.value ?? "")}
        </pre>
      </PgCard>
    );
  },
  { props: ["title", "value", "maxHeight"], inheritAttrs: true },
);

export default JsonBlock;
