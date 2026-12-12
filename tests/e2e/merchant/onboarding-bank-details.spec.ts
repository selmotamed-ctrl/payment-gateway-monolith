import { expect, test, type Page } from "@playwright/test";
import { MERCHANT_KEY, merchantSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

type Owner = {
    id?: string;
    fullName: string;
    fullNameEn?: string;
    identityType: string;
    identityNumber: string;
    dateOfBirth: string;
    nationality: string;
    ownershipPercent: string;
    position: string;
};

const session = {
    ...merchantSession,
    userInfo: {
        ...merchantSession.userInfo,
        authoritiesMap: {
            ...merchantSession.userInfo.authoritiesMap,
            "merchant:write": true,
        },
    },
};

const mockApi = async (page: Page) => {
    const owners: Owner[] = [];
    const calls = {
        owners: [] as Array<Record<string, unknown>>,
        joinRequestPuts: [] as Array<Record<string, unknown>>,
        joinRequestGets: 0,
    };
    let payoutBankDetails: Record<string, string> = {};

    await seedSession(page, MERCHANT_KEY, session);
    await page.route("**/api/v1/merchant/**", async (route) => {
        const request = route.request();
        const url = new URL(request.url());
        const path = url.pathname.replace(/^.*\/api\/v1\/merchant/, "");

        if (request.method() === "GET" && path === "/onboarding/join-request") {
            calls.joinRequestGets += 1;
            await route.fulfill(json(200, {
                data: {
                    joinRequest: {
                        status: "DRAFT",
                        profileJson: {},
                        kybDocuments: [
                            { id: "doc-1", docType: "COMMERCIAL_REGISTRY", expiresOn: "2027-01-31" },
                        ],
                    },
                    merchantProfile: {
                        legalName: "",
                        tradeName: "",
                        payoutBankDetails,
                    },
                },
            }));
            return;
        }
        if (request.method() === "PUT" && path === "/onboarding/join-request") {
            const body = request.postDataJSON() as Record<string, unknown>;
            calls.joinRequestPuts.push(body);
            if (body.payoutBankDetails && typeof body.payoutBankDetails === "object") {
                const payout = body.payoutBankDetails as Record<string, string>;
                payoutBankDetails = {
                    bankName: payout.bankName,
                    accountHolder: payout.accountHolder,
                    iban: "LY** **** **** 4567",
                    swift: payout.swift,
                };
            }
            await route.fulfill(json(200, { data: {} }));
            return;
        }
        if (request.method() === "GET" && path === "/onboarding/beneficial-owners") {
            await route.fulfill(json(200, { data: { owners } }));
            return;
        }
        if (request.method() === "POST" && path === "/onboarding/beneficial-owners") {
            const body = request.postDataJSON() as Record<string, unknown>;
            calls.owners.push(body);
            owners.push({
                id: `owner-${owners.length + 1}`,
                fullName: String(body.fullName),
                fullNameEn: String(body.fullName),
                identityType: String(body.identityType),
                identityNumber: "",
                dateOfBirth: String(body.dateOfBirth ?? ""),
                nationality: String(body.nationality ?? ""),
                ownershipPercent: String(body.ownershipPercent ?? ""),
                position: String(body.position ?? ""),
            });
            await route.fulfill(json(201, { data: { owner: owners[owners.length - 1] } }));
            return;
        }
        if (path === "/onboarding/kyb-revalidations") {
            await route.fulfill(json(200, { data: { revalidations: [] } }));
            return;
        }
        return route.fulfill(json(200, {}));
    });
    return calls;
};

test("the five-step onboarding keeps owner identity fields and reloads saved bank details", async ({ page }) => {
    const calls = await mockApi(page);
    await page.goto("/portal/onboarding");
    await expect(page.getByRole("heading", { name: "Merchant Onboarding" })).toBeVisible();

    // Step 1 - business profile.
    await page.getByLabel("Legal Name").fill("Acme Trading LLC");
    await page.getByLabel("Trade Name").fill("Acme Store");
    await page.getByLabel("Registration Number").fill("LY-REG-1001");
    await page.getByLabel("Tax ID").fill("LY-TAX-2002");
    await page.getByRole("combobox", { name: "Business Category" }).click();
    await page.getByRole("option", { name: "RETAIL" }).click();
    await page.getByRole("button", { name: "Continue" }).click();

    // Step 2 - beneficial owner with passport identity details.
    await expect(page.getByRole("heading", { name: "Beneficial Owners" })).toBeVisible();
    await page.getByRole("button", { name: "Add" }).click();
    await page.getByLabel("Full Name").fill("Mariam Al-Sayed");
    await page.getByRole("combobox", { name: "Identity Type" }).click();
    await page.getByRole("option", { name: "Passport" }).click();
    await page.getByLabel("Identity Number").fill("P1234567");
    await page.getByLabel("Ownership Percent").fill("40");
    await page.getByLabel("Nationality").fill("Libyan");
    await page.getByRole("button", { name: "Save" }).click();

    await expect.poll(() => calls.owners.length).toBe(1);
    expect(calls.owners[0]).toMatchObject({
        fullName: "Mariam Al-Sayed",
        identityType: "PASSPORT",
        identityNumber: "P1234567",
        ownershipPercent: "40",
        nationality: "Libyan",
    });
    await page.getByRole("button", { name: "Continue" }).click();

    // Step 3 - one KYB document is already on file.
    await expect(page.getByRole("heading", { name: "Documents" })).toBeVisible();
    await page.getByRole("button", { name: "Continue" }).click();

    // Step 4 - bank details are saved and reloaded (masked) from the profile reader.
    await expect(page.getByRole("heading", { name: "Bank Details" })).toBeVisible();
    await page.getByLabel("Bank").fill("Bank of Libya");
    await page.getByLabel("Account Holder").fill("Acme Trading LLC");
    await page.getByLabel("IBAN").fill("LY830020304050607080901234");
    await page.getByLabel("SWIFT").fill("LIBYLYLT");
    const getsBeforeSave = calls.joinRequestGets;
    await page.getByRole("button", { name: "Save Bank Details" }).click();

    await expect.poll(() => calls.joinRequestPuts.length).toBe(1);
    expect(calls.joinRequestPuts[0]).toMatchObject({
        payoutBankDetails: {
            bankName: "Bank of Libya",
            accountHolder: "Acme Trading LLC",
            iban: "LY830020304050607080901234",
            swift: "LIBYLYLT",
        },
    });
    await expect.poll(() => calls.joinRequestGets).toBeGreaterThan(getsBeforeSave);
    await expect(page.getByText("Bank details saved")).toBeVisible();
    await expect(page.getByLabel("Bank")).toHaveValue("Bank of Libya");
    await expect(page.getByLabel("IBAN")).toHaveAttribute("placeholder", "LY** **** **** 4567");

    await page.getByRole("button", { name: "Continue" }).click();

    // Step 5 - application review.
    await expect(page.getByRole("heading", { name: "Submit Application" })).toBeVisible();
    await expect(page.getByText("Bank of Libya")).toBeVisible();
});
