export interface Receipt {
    merchant: string;
    amount: string;
    reference: string;
    sandbox: boolean;
}

function downloadBlob(blob: Blob, filename: string) {
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = filename;
    link.rel = "noopener";
    link.style.display = "none";
    document.body.appendChild(link);
    try {
        link.click();
    } finally {
        link.remove();
        window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
    }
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
                        resolve(dataUrlToBlob(canvas.toDataURL("image/jpeg", 0.95)));
                    } catch (err) {
                        reject(err instanceof Error ? err : new Error("JPEG unavailable"));
                    }
                },
                "image/jpeg",
                0.95,
            );
            return;
        }
        try {
            resolve(dataUrlToBlob(canvas.toDataURL("image/jpeg", 0.95)));
        } catch (err) {
            reject(err instanceof Error ? err : new Error("JPEG unavailable"));
        }
    });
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

async function waitForFonts(timeoutMs = 1500) {
    if (typeof document === "undefined" || !("fonts" in document) || !document.fonts?.ready) {
        return;
    }
    await Promise.race([
        document.fonts.ready.catch(() => undefined),
        new Promise<void>((resolve) => window.setTimeout(resolve, timeoutMs)),
    ]);
}

// One A4 page with a high-resolution JPEG. Browser text shaping keeps Arabic
// joining, bidi runs and local checkout fonts identical across PDF viewers.
export async function buildReceiptPdf(canvas: HTMLCanvasElement): Promise<Blob> {
    const jpeg = await canvasToJpegBlob(canvas);
    const parts: BlobPart[] = [];
    let size = 0;
    const offsets = [0];
    const append = (part: string | Blob) => {
        // All PDF syntax is ASCII. User-provided text stays inside the rendered image.
        parts.push(part);
        size += typeof part === "string" ? part.length : part.size;
    };
    const object = (body: string, stream?: Blob) => {
        offsets.push(size);
        append(`${offsets.length - 1} 0 obj\n<< ${body}${stream ? ` /Length ${stream.size}` : ""} >>\n`);
        if (stream) {
            append("stream\n");
            append(stream);
            append("\nendstream\n");
        }
        append("endobj\n");
    };
    append("%PDF-1.4\n");
    object("/Type /Catalog /Pages 2 0 R");
    object("/Type /Pages /Kids [3 0 R] /Count 1");
    object("/Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /XObject << /Receipt 4 0 R >> >> /Contents 5 0 R");
    object(
        `/Type /XObject /Subtype /Image /Width ${canvas.width} /Height ${canvas.height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode`,
        jpeg,
    );
    object("", new Blob(["q 595 0 0 842 0 0 cm /Receipt Do Q"]));
    const xref = size;
    append(`xref\n0 ${offsets.length}\n0000000000 65535 f \n`);
    for (const offset of offsets.slice(1)) append(`${String(offset).padStart(10, "0")} 00000 n \n`);
    append(`trailer\n<< /Size ${offsets.length} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`);
    return new Blob(parts, { type: "application/pdf" });
}

export async function downloadReceipt(data: Receipt, ar: boolean, t: (key: string) => string) {
    const canvas = document.createElement("canvas");
    canvas.width = 595 * 3;
    canvas.height = 842 * 3;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("Canvas unavailable");
    await waitForFonts();
    ctx.scale(3, 3);
    ctx.fillStyle = "#fff";
    ctx.fillRect(0, 0, 595, 842);
    const hero = ctx.createLinearGradient(0, 0, 595, 240);
    hero.addColorStop(0, "#112f63");
    hero.addColorStop(1, "#096366");
    ctx.fillStyle = hero;
    ctx.fillRect(0, 0, 595, 235);
    const line = (text: string, y: number, size: number, color: string, ltr = false) => {
        ctx.direction = ar && !ltr ? "rtl" : "ltr";
        ctx.textAlign = ar ? "right" : "left";
        ctx.fillStyle = color;
        ctx.font = `600 ${size}px "Plus Jakarta Sans", Cairo, sans-serif`;
        ctx.fillText(text, ar ? 547 : 48, y, 499);
    };
    line(t("Payment Gateway"), 60, 16, "#d5f6fa");
    line(t("Payment Receipt"), 119, 32, "#fff");
    line(data.sandbox ? t("Test payment · Sandbox") : t("Payment Complete"), 184, 20, "#fff");
    const rows = [
        [t("Amount paid"), data.amount],
        [t("Merchant"), data.merchant],
        [t("Payment Reference"), data.reference],
        [t("Receipt generated"), new Date().toLocaleString(ar ? "ar" : "en", { timeZone: "UTC" }) + " UTC"],
    ] as const;
    rows.forEach(([label, value], index) => {
        const y = 292 + index * 112;
        line(label, y, 14, "#475569");
        line(value, y + 42, index === 0 ? 27 : 18, "#112f63", index === 0 || index === 2);
        ctx.fillStyle = "#dbe4eb";
        ctx.fillRect(48, y + 68, 499, 1);
    });
    if (data.sandbox) line(t("This is a test payment. No real money will be charged."), 779, 14, "#874208");
    const pdfBlob = await buildReceiptPdf(canvas);
    downloadBlob(pdfBlob, data.sandbox ? "test-payment-receipt.pdf" : "payment-receipt.pdf");
}
