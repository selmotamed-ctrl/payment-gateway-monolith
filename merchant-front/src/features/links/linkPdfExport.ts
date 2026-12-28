import { formatAmount } from "@/utils/money";
import {
    attemptAmountOf,
    computeAvailableSlots,
    formatTimestamp,
    formatUses,
    railDisplayName,
    type LinkDetailPayload,
} from "./linkTypes";

const PAGE_WIDTH = 595;
const PAGE_HEIGHT = 842;
const SCALE = 2;
const MARGIN = 32;
const CONTENT_WIDTH = PAGE_WIDTH - MARGIN * 2;
const FONT_FAMILY = '"Plus Jakarta Sans", Cairo, sans-serif';

function downloadBlob(blob: Blob, filename: string) {
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = filename;
    anchor.rel = "noopener";
    anchor.style.display = "none";
    document.body.appendChild(anchor);
    try {
        anchor.click();
    } finally {
        anchor.remove();
        window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
    }
}

function dataUrlToBlob(dataUrl: string): Blob {
    const comma = dataUrl.indexOf(",");
    if (comma < 0) throw new Error("Invalid canvas image data");
    const binary = atob(dataUrl.slice(comma + 1));
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
        bytes[i] = binary.charCodeAt(i);
    }
    return new Blob([bytes], { type: "image/jpeg" });
}

function canvasToJpegBlob(canvas: HTMLCanvasElement): Promise<Blob> {
    return new Promise<Blob>((resolve, reject) => {
        if (typeof canvas.toBlob === "function") {
            canvas.toBlob(
                (blob) => {
                    if (blob && blob.size > 0) {
                        resolve(blob);
                        return;
                    }
                    try {
                        resolve(dataUrlToBlob(canvas.toDataURL("image/jpeg", 0.93)));
                    } catch (error) {
                        reject(error instanceof Error ? error : new Error("JPEG unavailable"));
                    }
                },
                "image/jpeg",
                0.93,
            );
            return;
        }
        try {
            resolve(dataUrlToBlob(canvas.toDataURL("image/jpeg", 0.93)));
        } catch (error) {
            reject(error instanceof Error ? error : new Error("JPEG unavailable"));
        }
    });
}

async function waitForFonts(timeoutMs = 1500) {
    if (typeof document === "undefined" || !("fonts" in document) || !document.fonts?.ready) {
        return;
    }
    await Promise.race([
        document.fonts.ready.catch(() => undefined),
        new Promise<void>((resolve) => window.setTimeout(resolve, timeoutMs)),
    ]);
}

/** Builds a valid multi-page A4 %PDF-1.4 document from rendered high-DPI canvases. */
export async function buildMultiPagePdf(canvases: HTMLCanvasElement[]): Promise<Blob> {
    const jpegs = await Promise.all(canvases.map((canvas) => canvasToJpegBlob(canvas)));
    const parts: BlobPart[] = [];
    let size = 0;
    const offsets = [0];
    const append = (part: string | Blob) => {
        parts.push(part);
        size += typeof part === "string" ? part.length : part.size;
    };
    const addObject = (body: string, stream?: Blob) => {
        offsets.push(size);
        const id = offsets.length - 1;
        append(`${id} 0 obj\n<< ${body}${stream ? ` /Length ${stream.size}` : ""} >>\n`);
        if (stream) {
            append("stream\n");
            append(stream);
            append("\nendstream\n");
        }
        append("endobj\n");
        return id;
    };

    append("%PDF-1.4\n");
    const pageIds: number[] = [];
    // Reserve catalog (1) and pages tree (2) by writing them after placeholders? Better: compute IDs deterministically!
    // Object layout: 1=Catalog, 2=Pages, then per page i: (3+3i)=Page, (4+3i)=Image, (5+3i)=Contents.
    for (let i = 0; i < canvases.length; i += 1) {
        pageIds.push(3 + i * 3);
    }
    addObject("/Type /Catalog /Pages 2 0 R");
    addObject(`/Type /Pages /Kids [${pageIds.map((id) => `${id} 0 R`).join(" ")}] /Count ${pageIds.length}`);

    for (let i = 0; i < canvases.length; i += 1) {
        const canvas = canvases[i]!;
        const jpeg = jpegs[i]!;
        const imgName = `P${i}`;
        const pageObj = 3 + i * 3;
        const imgObj = pageObj + 1;
        const contentObj = pageObj + 2;
        addObject(
            `/Type /Page /Parent 2 0 R /MediaBox [0 0 ${PAGE_WIDTH} ${PAGE_HEIGHT}] /Resources << /XObject << /${imgName} ${imgObj} 0 R >> >> /Contents ${contentObj} 0 R`,
        );
        addObject(
            `/Type /XObject /Subtype /Image /Width ${canvas.width} /Height ${canvas.height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode`,
            jpeg,
        );
        addObject("", new Blob([`q ${PAGE_WIDTH} 0 0 ${PAGE_HEIGHT} 0 0 cm /${imgName} Do Q`]));
    }

    const xref = size;
    append(`xref\n0 ${offsets.length}\n0000000000 65535 f \n`);
    for (const offset of offsets.slice(1)) {
        append(`${String(offset).padStart(10, "0")} 00000 n \n`);
    }
    append(`trailer\n<< /Size ${offsets.length} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`);
    return new Blob(parts, { type: "application/pdf" });
}

function makeCanvas(): { canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D } {
    const canvas = document.createElement("canvas");
    canvas.width = PAGE_WIDTH * SCALE;
    canvas.height = PAGE_HEIGHT * SCALE;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("Canvas unavailable");
    ctx.scale(SCALE, SCALE);
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, PAGE_WIDTH, PAGE_HEIGHT);
    return { canvas, ctx };
}

function truncateText(ctx: CanvasRenderingContext2D, text: string, maxWidth: number): string {
    const safe = String(text ?? "—");
    if (ctx.measureText(safe).width <= maxWidth) return safe;
    let out = safe;
    while (out.length > 1 && ctx.measureText(`${out}…`).width > maxWidth) {
        out = out.slice(0, -1);
    }
    return `${out}…`;
}

export async function exportPaymentLinkPdf(
    detail: LinkDetailPayload,
    options: { sandbox: boolean; checkoutUrl: string; locale: "ar" | "en"; t: (key: string) => string },
) {
    await waitForFonts();
    const { sandbox, checkoutUrl, locale, t } = options;
    const ar = locale === "ar";
    const link = detail.link;
    const summary = detail.attemptsSummary;
    const availableSlots = detail.availableSlots ?? computeAvailableSlots(link);

    const pages: Array<{ canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D }> = [];
    let current = makeCanvas();
    pages.push(current);
    let y = 0;

    const text = (
        ctx: CanvasRenderingContext2D,
        value: string,
        x: number,
        posY: number,
        fontSize: number,
        color: string,
        opts: { weight?: number; align?: CanvasTextAlign; ltr?: boolean; maxWidth?: number } = {},
    ) => {
        ctx.font = `${opts.weight ?? 500} ${fontSize}px ${FONT_FAMILY}`;
        ctx.direction = ar && !opts.ltr ? "rtl" : "ltr";
        ctx.textAlign = opts.align ?? (ar ? "right" : "left");
        ctx.fillStyle = color;
        const rendered = opts.maxWidth ? truncateText(ctx, value, opts.maxWidth) : value;
        ctx.fillText(rendered, x, posY, opts.maxWidth);
    };

    const startX = (offset = 0) => (ar ? PAGE_WIDTH - MARGIN - offset : MARGIN + offset);

    const drawHeaderBanner = (ctx: CanvasRenderingContext2D, compact: boolean) => {
        const bannerHeight = compact ? 52 : 94;
        const gradient = ctx.createLinearGradient(0, 0, PAGE_WIDTH, bannerHeight);
        gradient.addColorStop(0, "#112f63");
        gradient.addColorStop(1, sandbox ? "#9a5b13" : "#096366");
        ctx.fillStyle = gradient;
        ctx.fillRect(0, 0, PAGE_WIDTH, bannerHeight);

        if (compact) {
            text(ctx, `${t("Payment Link Report")} · ${link.key}`, startX(), 31, 12, "#ffffff", { weight: 650, maxWidth: CONTENT_WIDTH });
            return bannerHeight + 18;
        }
        text(ctx, t("Payment Gateway"), startX(), 28, 10, "#d5f6fa", { weight: 600 });
        text(ctx, t("Payment Link Report"), startX(), 52, 20, "#ffffff", { weight: 700, maxWidth: CONTENT_WIDTH - 110 });
        text(ctx, link.title || link.key, startX(), 74, 11, "#e2f1f8", { weight: 500, maxWidth: CONTENT_WIDTH - 110 });

        const badgeLabel = sandbox ? "SANDBOX" : "LIVE";
        const badgeX = ar ? MARGIN : PAGE_WIDTH - MARGIN - 74;
        ctx.fillStyle = "rgba(255,255,255,0.18)";
        ctx.fillRect(badgeX, 24, 74, 22);
        text(ctx, badgeLabel, badgeX + 37, 39, 9.5, "#ffffff", { weight: 700, align: "center", ltr: true });
        return bannerHeight + 22;
    };

    const drawTableHeader = (ctx: CanvasRenderingContext2D, topY: number) => {
        ctx.fillStyle = "#f1f5f9";
        ctx.fillRect(MARGIN, topY, CONTENT_WIDTH, 22);
        ctx.strokeStyle = "#cbd5e1";
        ctx.lineWidth = 0.75;
        ctx.strokeRect(MARGIN, topY, CONTENT_WIDTH, 22);
        const cols = [
            { label: t("Reference"), x: 6, width: 108, ltr: true },
            { label: t("Status"), x: 118, width: 76 },
            { label: t("Rail"), x: 198, width: 100 },
            { label: t("Amount"), x: 302, width: 72, ltr: true },
            { label: t("Net"), x: 378, width: 66, ltr: true },
            { label: t("Created At"), x: 448, width: 79 },
        ];
        for (const col of cols) {
            const drawX = ar ? PAGE_WIDTH - MARGIN - col.x : MARGIN + col.x;
            text(ctx, col.label, drawX, topY + 14.5, 8.2, "#334155", {
                weight: 700,
                maxWidth: col.width,
                ltr: col.ltr,
            });
        }
        return topY + 22;
    };

    const newPage = (withTableHeader: boolean) => {
        current = makeCanvas();
        pages.push(current);
        y = drawHeaderBanner(current.ctx, true);
        if (withTableHeader) {
            y = drawTableHeader(current.ctx, y);
        }
    };

    // Page 1 header
    y = drawHeaderBanner(current.ctx, false);

    // Summary metadata grid (2 columns)
    const fields: Array<[string, string, boolean]> = [
        [t("Link Key"), link.key, true],
        [t("Status"), link.state, true],
        [t("Amount"), formatAmount(link.amount, link.currency), true],
        [t("Fee Bearer"), link.feeBearer.replaceAll("_", " "), true],
        [t("Uses"), formatUses(link), true],
        [t("Infinite Use"), link.infiniteUse ? t("Yes") : t("No"), false],
        [t("Active locks"), String(link.activeLockedCount ?? 0), true],
        [t("Available slots"), availableSlots === null ? "∞" : String(availableSlots), true],
        [t("Application"), detail.application ? `${detail.application.name ?? "—"} (${detail.application.status})` : "—", false],
        [t("Wallet"), detail.wallet ? `${detail.wallet.name || detail.wallet.id.slice(0, 8)} (${detail.wallet.currency ?? link.currency} · ${detail.wallet.status})` : "—", false],
        [t("Merchant Status"), detail.merchantStatus ?? "—", true],
        [t("Expiry"), formatTimestamp(link.expiresAt, locale), false],
        [t("Allowed Rails"), link.railWhitelist?.length ? link.railWhitelist.join(", ") : t("All"), false],
        [t("Created At"), formatTimestamp(link.createdAt, locale), false],
        [t("Redirect URL"), link.redirectUrl ?? "—", true],
        [t("Checkout URL"), checkoutUrl || "—", true],
    ];

    const colW = (CONTENT_WIDTH - 14) / 2;
    const rowH = 34;
    const gridRows = Math.ceil(fields.length / 2);
    const cardHeight = gridRows * rowH + 18;
    current.ctx.fillStyle = "#f8fafc";
    current.ctx.fillRect(MARGIN, y, CONTENT_WIDTH, cardHeight);
    current.ctx.strokeStyle = "#e2e8f0";
    current.ctx.lineWidth = 0.75;
    current.ctx.strokeRect(MARGIN, y, CONTENT_WIDTH, cardHeight);

    fields.forEach(([label, value, ltr], idx) => {
        const row = Math.floor(idx / 2);
        const col = idx % 2;
        const offset = col * (colW + 14) + 10;
        const cellY = y + 14 + row * rowH;
        const drawX = startX(offset);
        text(current.ctx, label, drawX, cellY + 6, 8, "#64748b", { weight: 600, maxWidth: colW - 16 });
        text(current.ctx, value, drawX, cellY + 20, 9.5, "#0f172a", { weight: 600, ltr, maxWidth: colW - 16 });
    });
    y += cardHeight + 14;

    if (link.description) {
        text(current.ctx, t("Description"), startX(), y + 10, 8.5, "#64748b", { weight: 700 });
        text(current.ctx, link.description, startX(), y + 24, 9.2, "#334155", { maxWidth: CONTENT_WIDTH });
        y += 38;
    }

    // Attempts status summary strip
    text(current.ctx, t("Attempts Summary"), startX(), y + 10, 10.5, "#0f172a", { weight: 700 });
    y += 18;
    const kpis: Array<[string, number, string]> = [
        [t("Total"), summary.total, "#0f172a"],
        [t("Succeeded"), summary.succeeded, "#15803d"],
        [t("In Progress"), summary.inProgress, "#1d4ed8"],
        [t("Unknown"), summary.unknown, "#b45309"],
        [t("Failed"), summary.failed, "#b91c1c"],
        [t("Cancelled"), summary.cancelled, "#475569"],
        [t("Expired"), summary.expired, "#64748b"],
        [t("Blocked"), summary.blocked, "#991b1b"],
    ];
    const kpiW = CONTENT_WIDTH / kpis.length;
    current.ctx.fillStyle = "#ffffff";
    current.ctx.fillRect(MARGIN, y, CONTENT_WIDTH, 44);
    current.ctx.strokeStyle = "#cbd5e1";
    current.ctx.lineWidth = 0.75;
    current.ctx.strokeRect(MARGIN, y, CONTENT_WIDTH, 44);
    kpis.forEach(([label, count, color], idx) => {
        const cellLeft = ar ? PAGE_WIDTH - MARGIN - (idx + 1) * kpiW : MARGIN + idx * kpiW;
        if (idx > 0) {
            current.ctx.beginPath();
            current.ctx.moveTo(ar ? cellLeft + kpiW : cellLeft, y);
            current.ctx.lineTo(ar ? cellLeft + kpiW : cellLeft, y + 44);
            current.ctx.strokeStyle = "#e2e8f0";
            current.ctx.stroke();
        }
        text(current.ctx, String(count), cellLeft + kpiW / 2, y + 21, 13, color, { weight: 700, align: "center", ltr: true });
        text(current.ctx, label, cellLeft + kpiW / 2, y + 35, 7.2, "#64748b", { weight: 600, align: "center", maxWidth: kpiW - 6 });
    });
    y += 60;

    // Payment attempts table
    text(current.ctx, `${t("Payment attempts")} (${detail.attempts.length})`, startX(), y + 10, 10.5, "#0f172a", { weight: 700 });
    y += 18;

    if (detail.attempts.length === 0) {
        current.ctx.fillStyle = "#f8fafc";
        current.ctx.fillRect(MARGIN, y, CONTENT_WIDTH, 38);
        current.ctx.strokeStyle = "#e2e8f0";
        current.ctx.strokeRect(MARGIN, y, CONTENT_WIDTH, 38);
        text(current.ctx, t("No payment attempts yet"), PAGE_WIDTH / 2, y + 23, 9.5, "#64748b", { align: "center" });
    } else {
        y = drawTableHeader(current.ctx, y);
        const attemptRowH = 26;
        for (let idx = 0; idx < detail.attempts.length; idx += 1) {
            const attempt = detail.attempts[idx]!;
            if (y + attemptRowH > PAGE_HEIGHT - 48) {
                newPage(true);
            }
            const ctx = current.ctx;
            if (idx % 2 === 1) {
                ctx.fillStyle = "#f8fafc";
                ctx.fillRect(MARGIN, y, CONTENT_WIDTH, attemptRowH);
            }
            ctx.strokeStyle = "#e2e8f0";
            ctx.lineWidth = 0.6;
            ctx.beginPath();
            ctx.moveTo(MARGIN, y + attemptRowH);
            ctx.lineTo(PAGE_WIDTH - MARGIN, y + attemptRowH);
            ctx.stroke();

            const statusColor =
                attempt.status === "SUCCEEDED"
                    ? "#15803d"
                    : attempt.status === "UNKNOWN" || attempt.status === "VERIFYING"
                      ? "#b45309"
                      : ["FAILED", "BLOCKED"].includes(attempt.status)
                        ? "#b91c1c"
                        : "#334155";
            const statusText = attempt.canonicalError ? `${attempt.status} · ${attempt.canonicalError}` : attempt.status;
            const cols: Array<{ value: string; x: number; width: number; color?: string; weight?: number; ltr?: boolean }> = [
                { value: attempt.reference, x: 6, width: 108, weight: 600, ltr: true },
                { value: statusText, x: 118, width: 76, color: statusColor, weight: 650, ltr: true },
                { value: railDisplayName(attempt, ar), x: 198, width: 100 },
                { value: formatAmount(attemptAmountOf(attempt), attempt.currency), x: 302, width: 72, ltr: true },
                {
                    value: attempt.netMerchantAmount ? formatAmount(attempt.netMerchantAmount, attempt.currency) : "—",
                    x: 378,
                    width: 66,
                    ltr: true,
                },
                { value: formatTimestamp(attempt.createdAt, locale), x: 448, width: 79 },
            ];
            for (const col of cols) {
                const drawX = ar ? PAGE_WIDTH - MARGIN - col.x : MARGIN + col.x;
                text(ctx, col.value, drawX, y + 16.5, 7.6, col.color ?? "#0f172a", {
                    weight: col.weight ?? 500,
                    maxWidth: col.width,
                    ltr: col.ltr,
                });
            }
            y += attemptRowH;
        }
    }

    // Footers with page numbers + timestamp + sandbox disclaimer
    const generatedAt = `${new Date().toISOString().replace("T", " ").slice(0, 19)} UTC`;
    pages.forEach(({ ctx }, idx) => {
        ctx.strokeStyle = "#e2e8f0";
        ctx.lineWidth = 0.6;
        ctx.beginPath();
        ctx.moveTo(MARGIN, PAGE_HEIGHT - 34);
        ctx.lineTo(PAGE_WIDTH - MARGIN, PAGE_HEIGHT - 34);
        ctx.stroke();
        const footerNote = sandbox
            ? `${t("Sandbox test data — not real money")} · ${generatedAt}`
            : `${t("Generated")} ${generatedAt}`;
        text(ctx, footerNote, startX(), PAGE_HEIGHT - 20, 7.5, sandbox ? "#9a5b13" : "#64748b", { maxWidth: CONTENT_WIDTH - 90 });
        text(
            ctx,
            `${idx + 1} / ${pages.length}`,
            ar ? MARGIN : PAGE_WIDTH - MARGIN,
            PAGE_HEIGHT - 20,
            7.5,
            "#64748b",
            { align: ar ? "left" : "right", ltr: true },
        );
    });

    const blob = await buildMultiPagePdf(pages.map((page) => page.canvas));
    const safeKey = link.key.replace(/[^A-Za-z0-9_-]/g, "");
    downloadBlob(blob, `payment-link-${safeKey || "report"}.pdf`);
}
