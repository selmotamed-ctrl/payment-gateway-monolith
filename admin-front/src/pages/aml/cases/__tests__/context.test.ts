import { describe, expect, test } from "vitest";
import { confidentialFlagLabel, reviewerNotesDisplay } from "../context";

describe("AML case drawer confidentiality context", () => {
    test("renders the literal confidential flag", () => {
        expect(confidentialFlagLabel(true)).toBe("confidential: true");
        expect(confidentialFlagLabel(false)).toBe("confidential: false");
    });

    test("renders reviewer notes with a dash when absent or blank", () => {
        expect(reviewerNotesDisplay("Reviewed supporting documents")).toBe("Reviewed supporting documents");
        expect(reviewerNotesDisplay(null)).toBe("—");
        expect(reviewerNotesDisplay(undefined)).toBe("—");
        expect(reviewerNotesDisplay("   ")).toBe("—");
    });
});
