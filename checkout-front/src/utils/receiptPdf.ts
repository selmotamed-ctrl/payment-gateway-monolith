import { saveAs } from "file-saver";

export interface Receipt {
    merchant: string;
    amount: string;
    reference: string;
    sandbox: boolean;
}

// One A4 page with a high-resolution JPEG. Browser text shaping keeps Arabic
// joining, bidi runs and local checkout fonts identical across PDF viewers.
async function pdfPage(canvas: HTMLCanvasElement) {
    const jpeg = await new Promise<Blob>((resolve, reject) =>
        canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("JPEG unavailable"))), "image/jpeg", 0.96),
    );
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
    await document.fonts.ready;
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
    saveAs(await pdfPage(canvas), data.sandbox ? "test-payment-receipt.pdf" : "payment-receipt.pdf");
}
