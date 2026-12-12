import { dc } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import type { ApprovalChange } from "../approvalPresentation";

const changedFirst = (changes: ApprovalChange[]): ApprovalChange[] => [
    ...changes.filter((change) => change.changed),
    ...changes.filter((change) => !change.changed),
];

/** Compact current -> proposed rows for the approvals table. */
export const ApprovalChangeSummary = dc(
    (
        props: { changes?: ApprovalChange[]; limit?: number },
        _expose,
        { attrs },
    ) => {
        const { t } = useLocale();
        const ordered = () => changedFirst(props.changes ?? []);
        const shown = () => ordered().slice(0, props.limit ?? 3);
        const remaining = () => Math.max(0, ordered().length - shown().length);
        return () => (
            <div {...attrs} class={["pg-approval-change-summary", attrs.class].filter(Boolean).join(" ")}>
                {shown().map((change) => (
                    <div key={change.key} class="pg-approval-change-summary__row">
                        <span class="pg-approval-change-summary__label">{change.label}</span>
                        <span class="pg-approval-change-summary__from">{change.from}</span>
                        <span class="pg-approval-change-summary__arrow" aria-hidden="true">→</span>
                        <span class="pg-approval-change-summary__to">{change.to}</span>
                    </div>
                ))}
                {remaining() > 0 && (
                    <div class="pg-approval-change-summary__more">+{remaining()} {t("more")}</div>
                )}
            </div>
        );
    },
    { props: { changes: { type: Array as () => ApprovalChange[], default: () => [] }, limit: { type: Number, default: 3 } }, inheritAttrs: true },
);

/** Full Field / Current / Proposed table for the approval drawer. */
export const ApprovalChangeTable = dc(
    (
        props: { changes?: ApprovalChange[] },
        _expose,
        { attrs },
    ) => {
        const { t } = useLocale();
        const ordered = () => changedFirst(props.changes ?? []);
        return () => (
            <div {...attrs} class={["pg-approval-change-table-wrap", attrs.class].filter(Boolean).join(" ")}>
                <table class="pg-unified-table pg-approval-change-table">
                    <thead>
                        <tr>
                            <th scope="col">{t("Field")}</th>
                            <th scope="col">{t("Current")}</th>
                            <th scope="col">{t("Proposed")}</th>
                        </tr>
                    </thead>
                    <tbody>
                        {ordered().map((change) => (
                            <tr key={change.key} class={change.changed ? "is-changed" : ""}>
                                <th scope="row">{change.label}</th>
                                <td>{change.from}</td>
                                <td>
                                    <span class="pg-approval-change-table__to">{change.to}</span>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
        );
    },
    { props: { changes: { type: Array as () => ApprovalChange[], default: () => [] } }, inheritAttrs: true },
);
