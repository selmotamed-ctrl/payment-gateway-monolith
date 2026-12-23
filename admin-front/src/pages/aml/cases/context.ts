/** Display helpers for the AML case detail drawer's confidentiality context. */

/** Literal confidentiality flag text shown in the Case context row. */
export const confidentialFlagLabel = (value: boolean): string => `confidential: ${value}`;

/** Reviewer notes are confidential; an absent or blank value is shown as a dash. */
export const reviewerNotesDisplay = (value: string | null | undefined): string =>
    typeof value === "string" && value.trim().length > 0 ? value : "—";
