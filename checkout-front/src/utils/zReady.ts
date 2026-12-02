import { z } from "zod";
import { normalizeArabicDigits, normalizePhone } from "@/utils/arabic";
import { i18n } from "@/plugins/i18n";
import type { RailFieldDescriptor } from "@/components/renderers/types";

const tr = (key: string): string => (i18n.global.t as (k: string) => string)(key);

/** A required free-text field. A function (not a module constant) so the
 * message is translated when a form is built, never at import time. */
export const zRequiredText = (): z.ZodType<string> => z.string().min(1, tr("this field is required"));

/** The seeded NeomPay rail used `NP-` wallet ids; every other rail must rely on
 * its own server-provided `regex` instead of inheriting that format. */
export const DEFAULT_WALLET_ID_PATTERN = /^NP-\d{12}$/;
export const DEFAULT_WALLET_ID_RAIL = "neompay_wallet";

const compilePattern = (pattern: string | null | undefined): RegExp | null => {
    if (!pattern) {
        return null;
    }
    try {
        return new RegExp(pattern);
    } catch {
        return null;
    }
};

export type RailFieldSchemaOptions = {
    /** The rail code, so a legacy default only applies to the rail it belongs to. */
    railCode?: string | null;
};

/**
 * Builds the client-side schema for one rail field.
 *
 * The server descriptor is authoritative: when the rail supplies a `regex` it is
 * the only format rule, so a rail with a different wallet-id shape is not blocked
 * by the NeomPay pattern. Optional fields are only checked when they have a value
 * (an empty optional wallet id is valid, which is what `required: false` means).
 */
export const buildRailFieldSchema = (
    field: RailFieldDescriptor,
    options: RailFieldSchemaOptions = {},
): z.ZodType<string> => {
    const walletFallback =
        field.inputType === "wallet_id" && !field.regex && options.railCode === DEFAULT_WALLET_ID_RAIL
            ? DEFAULT_WALLET_ID_PATTERN
            : null;
    const serverPattern = compilePattern(field.regex);

    return z.string().superRefine((raw, ctx) => {
        const value = raw ?? "";
        if (!value) {
            if (field.required) {
                ctx.addIssue({ code: "custom", message: tr("this field is required") });
            }
            return;
        }
        if (field.minLength != null && value.length < field.minLength) {
            ctx.addIssue({
                code: "custom",
                message: `${tr("minimum length is")} ${field.minLength}`,
            });
        }
        if (field.maxLength != null && value.length > field.maxLength) {
            ctx.addIssue({
                code: "custom",
                message: `${tr("maximum length is")} ${field.maxLength}`,
            });
        }
        if (serverPattern && !serverPattern.test(value)) {
            ctx.addIssue({ code: "custom", message: tr("the format is not valid") });
        }
        switch (field.inputType) {
            case "numeric":
                if (!/^\d+(\.\d+)?$/.test(value)) {
                    ctx.addIssue({ code: "custom", message: tr("only digits are allowed") });
                }
                break;
            case "phone":
                if (!/^0\d{8,9}$/.test(value)) {
                    ctx.addIssue({
                        code: "custom",
                        message: tr("enter a valid local mobile number"),
                    });
                }
                break;
            case "wallet_id":
                if (!serverPattern && walletFallback && !walletFallback.test(value)) {
                    ctx.addIssue({ code: "custom", message: tr("enter a valid wallet id") });
                }
                break;
            case "otp":
                if (!/^\d{4,8}$/.test(value)) {
                    ctx.addIssue({ code: "custom", message: tr("enter a valid code") });
                }
                break;
            default:
                break;
        }
    });
};

export const buildRailFormSchema = (
    fields: RailFieldDescriptor[],
    options: RailFieldSchemaOptions = {},
) => {
    const shape: Record<string, z.ZodType<string>> = {};
    for (const field of fields) {
        shape[field.key] = buildRailFieldSchema(field, options);
    }
    return z.object(shape);
};

export const normalizeFieldValue = (field: RailFieldDescriptor, value: string | null | undefined): string => {
    let normalized = normalizeArabicDigits(value ?? "").trim();
    if (field.inputType === "phone") {
        normalized = normalizePhone(normalized, "LOCAL_09");
    }
    if (field.inputType === "numeric" || field.inputType === "otp") {
        normalized = normalized.replace(/[^\d.]/g, "");
    }
    return normalized;
};

export const normalizeFormValues = (
    fields: RailFieldDescriptor[],
    values: Record<string, string>,
): Record<string, string> => {
    const output: Record<string, string> = {};
    for (const field of fields) {
        output[field.key] = normalizeFieldValue(field, values[field.key]);
    }
    return output;
};

export const zAttemptId = z.string().min(1);
export const zLinkKey = z.string().min(4).max(120);
export const zIdempotencyKey = z.string().min(8).max(120);
