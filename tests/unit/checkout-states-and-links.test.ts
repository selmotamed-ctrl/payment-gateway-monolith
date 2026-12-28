import { describe, expect, test } from "vitest";
import {
    ERROR_CATALOGUE_KEYS,
    declineMessageKey,
    errorKeyForCode,
    isDefinitivePreProviderRejection,
    isRetryableRailError,
    resolveUnavailabilityReason,
    unavailabilityCopyFor,
} from "../../checkout-front/src/utils/security/errorMessages";
import { appCatalogue as checkoutCatalogue } from "../../checkout-front/src/constants/i18nCatalogue";
import {
    computeAvailableSlots,
    formatUses,
    normalizeLinkDetailPayload,
    summarizeAttempts,
} from "../../merchant-front/src/features/links/linkTypes";

describe("checkout error, unavailability and decline mappings", () => {
    test("classifies definitive pre-provider 409 rejections separately from ambiguous failures", () => {
        for (const code of [
            "PAYMENT_IN_PROGRESS",
            "PAYMENT_LINK_SLOT_UNAVAILABLE",
            "PAYMENT_LINK_COMPLETED",
            "PAYMENT_LINK_CANCELLED",
            "PAYMENT_LINK_EXPIRED",
            "MERCHANT_NOT_ACTIVE",
            "APPLICATION_NOT_ACTIVE",
            "WALLET_NOT_ACTIVE",
        ]) {
            expect(isDefinitivePreProviderRejection(code), code).toBe(true);
        }
        expect(isDefinitivePreProviderRejection("CORE_TIMEOUT")).toBe(false);
        expect(isDefinitivePreProviderRejection("UNKNOWN")).toBe(false);
        expect(isRetryableRailError("NO_ELIGIBLE_ROUTE")).toBe(true);
        expect(isRetryableRailError("RAIL_NOT_AVAILABLE")).toBe(true);
        expect(isRetryableRailError("PAYMENT_IN_PROGRESS")).toBe(false);
    });

    test("resolves detailed reasons for slots, paid links and inactive commerce entities", () => {
        expect(resolveUnavailabilityReason("PAYMENT_IN_PROGRESS", { reason: "UNKNOWN_IN_PROGRESS" })).toBe(
            "UNKNOWN_IN_PROGRESS",
        );
        expect(resolveUnavailabilityReason("PAYMENT_IN_PROGRESS", { reason: "LINK_SLOTS_IN_PROGRESS" })).toBe(
            "LINK_SLOTS_IN_PROGRESS",
        );
        expect(resolveUnavailabilityReason("PAYMENT_IN_PROGRESS", { reason: "LINK_COMPLETED" })).toBe(
            "LINK_COMPLETED",
        );
        expect(resolveUnavailabilityReason("MERCHANT_NOT_ACTIVE", { merchantStatus: "SUSPENDED" })).toBe(
            "MERCHANT_SUSPENDED",
        );
        expect(resolveUnavailabilityReason("APPLICATION_NOT_ACTIVE", { applicationStatus: "CLOSED" })).toBe(
            "APPLICATION_CLOSED",
        );
        expect(resolveUnavailabilityReason("WALLET_NOT_ACTIVE", { walletStatus: "FROZEN" })).toBe("WALLET_FROZEN");
    });

    test("every mapped error, unavailability and decline key has EN and AR translations", () => {
        const catalogue = checkoutCatalogue as Record<string, [string, string]>;
        for (const key of ERROR_CATALOGUE_KEYS) {
            expect(catalogue[key], `missing error key: ${key}`).toBeDefined();
            expect(catalogue[key]![1].trim().length, `empty AR translation: ${key}`).toBeGreaterThan(0);
        }
        for (const reason of [
            "LINK_COMPLETED",
            "PAYMENT_IN_PROGRESS",
            "UNKNOWN_IN_PROGRESS",
            "LINK_SLOTS_IN_PROGRESS",
            "LINK_EXPIRED",
            "LINK_CANCELLED",
            "MERCHANT_SUSPENDED",
            "MERCHANT_BLOCKED",
            "APPLICATION_SUSPENDED",
            "WALLET_FROZEN",
            "ENVIRONMENT_PLANE_MISMATCH",
        ]) {
            const copy = unavailabilityCopyFor(reason);
            expect(catalogue[copy.titleKey], `missing title for ${reason}`).toBeDefined();
            expect(catalogue[copy.bodyKey], `missing body for ${reason}`).toBeDefined();
        }
        for (const decline of [
            "INSUFFICIENT_FUNDS",
            "LIMIT_EXCEEDED",
            "ACCOUNT_FROZEN",
            "CARD_EXPIRED",
            "INVALID_PIN",
            "OTP_EXPIRED",
            "USER_CANCELLED",
            "TERMINAL_DECLINE",
        ]) {
            const key = declineMessageKey(decline);
            expect(catalogue[key], `missing decline key for ${decline}`).toBeDefined();
            expect(catalogue[key]![1].trim().length, `empty AR decline translation: ${key}`).toBeGreaterThan(0);
        }
        expect(errorKeyForCode("PAYMENT_IN_PROGRESS", 409)).toBe("Payment In Progress");
        expect(errorKeyForCode("WALLET_NOT_ACTIVE", 409, { walletStatus: "FROZEN" })).toBe(
            "Payments are temporarily paused",
        );
    });
});

describe("merchant payment link detail helpers", () => {
    test("computes slot availability, uses label and attempt summary counts", () => {
        expect(formatUses({ confirmedCount: 1, useCount: 3, infiniteUse: false })).toBe("1/3");
        expect(formatUses({ confirmedCount: 5, useCount: 1000000, infiniteUse: true })).toBe("5/∞");
        expect(computeAvailableSlots({ confirmedCount: 1, activeLockedCount: 1, useCount: 2, infiniteUse: false })).toBe(0);
        expect(computeAvailableSlots({ confirmedCount: 5, activeLockedCount: 2, useCount: 10, infiniteUse: true })).toBeNull();

        const attempts = [
            { id: "1", reference: "R1", status: "SUCCEEDED", currency: "LYD", createdAt: "2026-12-27T00:00:00Z" },
            { id: "2", reference: "R2", status: "UNKNOWN", currency: "LYD", createdAt: "2026-12-27T00:01:00Z" },
            { id: "3", reference: "R3", status: "AWAITING_CUSTOMER", currency: "LYD", createdAt: "2026-12-27T00:02:00Z" },
            { id: "4", reference: "R4", status: "FAILED", currency: "LYD", createdAt: "2026-12-27T00:03:00Z" },
            { id: "5", reference: "R5", status: "PARTIALLY_REFUNDED", currency: "LYD", createdAt: "2026-12-27T00:04:00Z" },
        ];
        expect(summarizeAttempts(attempts)).toEqual({
            total: 5,
            succeeded: 1,
            inProgress: 2,
            unknown: 1,
            failed: 1,
            cancelled: 0,
            expired: 0,
            blocked: 0,
            refunded: 1,
            disputed: 0,
        });

        const normalized = normalizeLinkDetailPayload(
            {
                link: {
                    id: "l1",
                    key: "pl_1",
                    title: "Invoice",
                    description: null,
                    amount: "50.0000",
                    currency: "LYD",
                    state: "PENDING",
                    feeBearer: "MERCHANT_ABSORBS",
                    infiniteUse: false,
                    useCount: 2,
                    confirmedCount: 1,
                    activeLockedCount: 1,
                    expiresAt: null,
                    redirectUrl: null,
                    railWhitelist: null,
                    createdAt: "2026-12-27T00:00:00Z",
                },
                application: { id: "a1", name: "Web", status: "ACTIVE" },
                wallet: { id: "w1", name: "Main", status: "FROZEN", currency: "LYD" },
                merchantStatus: "ACTIVE",
            },
            attempts,
        );
        expect(normalized.availableSlots).toBe(0);
        expect(normalized.wallet?.status).toBe("FROZEN");
        expect(normalized.attemptsSummary.unknown).toBe(1);
    });
});
