import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAlert, PgButton, PgFileUpload, PgAutocomplete, PgTextField, PgTextarea, PgTimeline, PgTimelineItem, PgStack} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import {StateView} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { showConfirm } from "@/utils/confirm";
import { toDecimal } from "@/utils/money";

import {SurfaceCard} from "@pg/ui";
import {FormField} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {DescriptionList, type DescriptionItem} from "@pg/ui";
import {EmptyState} from "@pg/ui";
type BusinessProfile = {
    legalName: string;
    tradeName: string;
    registrationNumber: string;
    taxId: string;
    businessCategory: string;
    registeredAddress: string;
    contactPhone: string;
    contactEmail: string;
    expectedMonthlyVolume: string;
    currency: string;
    website: string;
    businessUseDescription: string;
};

type IdentityType = "NATIONAL_ID" | "PASSPORT";

/**
 * The edge `/onboarding/beneficial-owners` schema is strict: only `fullName`, `identityType`,
 * `identityNumber`, `nationality`, `dateOfBirth`, `ownershipPercent` and `position` are accepted
 * (`merchant-edge/src/schemas.rs::beneficial_owner_schema`). `nationalId`, `isPep` and
 * `isController` are not part of it, so they are not modelled here at all.
 */
type Owner = {
    id?: string;
    fullName: string;
    identityType: IdentityType;
    identityNumber: string;
    dateOfBirth: string;
    nationality: string;
    ownershipPercent: string;
    position: string;
};

type DocumentItem = {
    id?: string;
    docType: string;
    file: File | null;
    expiresOn: string;
};

type RevalidationRequest = {
    id: string;
    docType: string;
    message: string;
    dueAt: string | null;
    status: string;
    sourceDocument?: { id: string; docType: string; originalFileName: string | null } | null;
};

const STEPS = [
    { key: "profile", title: "Business Profile" },
    { key: "owners", title: "Beneficial Owners" },
    { key: "documents", title: "Documents" },
    { key: "payout", title: "Bank Details" },
    { key: "review", title: "Submit Application" },
];

const DOCUMENT_TYPES = [
    { title: "Commercial Registry", value: "COMMERCIAL_REGISTRY" },
    { title: "Tax Certificate", value: "TAX_CERTIFICATE" },
    { title: "Articles Of Association", value: "ARTICLES_OF_ASSOCIATION" },
    { title: "Proof Of Address", value: "PROOF_OF_ADDRESS" },
    { title: "Bank Letter", value: "BANK_LETTER" },
    { title: "Sector Licence", value: "SECTOR_LICENSE" },
    { title: "Owner ID", value: "OWNER_ID" },
    { title: "Signatory ID", value: "SIGNATORY_ID" },
    { title: "Other", value: "OTHER" },
];

const CATEGORIES = [
    "RETAIL",
    "WHOLESALE",
    "SERVICES",
    "TRANSPORT",
    "HOSPITALITY",
    "ELECTRONICS",
    "EDUCATION",
    "HEALTHCARE",
    "OTHER",
];

const emptyProfile = (): BusinessProfile => ({
    legalName: "",
    tradeName: "",
    registrationNumber: "",
    taxId: "",
    businessCategory: "",
    registeredAddress: "",
    contactPhone: "",
    contactEmail: "",
    expectedMonthlyVolume: "",
    currency: "LYD",
    website: "",
    businessUseDescription: "",
});

const OnboardingPage = dc(() => {
    const { t } = useLocale();
    const step = ref(1);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const saving = ref(false);
    const joinStatus = ref<string | null>(null);
    const requestedInfo = ref<string | null>(null);

    const profile = ref<BusinessProfile>(emptyProfile());
    const owners = ref<Owner[]>([]);
    const documents = ref<DocumentItem[]>([]);
    const revalidations = ref<RevalidationRequest[]>([]);
    const revalidationFiles = ref<Record<string, File | null>>({});
    const revalidationExpiry = ref<Record<string, string>>({});
    const payoutMaskedIban = ref("");
    const payout = ref({
        bankName: "",
        accountHolder: "",
        iban: "",
        accountNumber: "",
        swift: "",
    });

    const load = async () => {
        loading.value = true;
        error.value = null;
        try {
            const [response, revalidationResponse, ownersResponse] = await Promise.all([
                api.get(urlsMap.onboardingJoinRequest),
                api.get(urlsMap.onboardingKybRevalidations).catch(() => null),
                api.get(urlsMap.onboardingBeneficialOwners).catch(() => null),
            ]);
            const payload = response.data?.data ?? response.data ?? {};
            const joinRequest = payload.joinRequest ?? null;
            const merchantProfile = payload.merchantProfile ?? {};
            joinStatus.value = joinRequest?.status ?? null;
            requestedInfo.value = joinRequest?.infoRequestJson?.message ?? joinRequest?.infoRequestJson?.note ?? null;
            const stored = (joinRequest?.profileJson ?? {}) as Record<string, unknown>;
            const pick = (...values: unknown[]) => {
                const found = values.find((value) => typeof value === "string" && value.trim().length > 0);
                return typeof found === "string" ? found : "";
            };
            profile.value = {
                ...emptyProfile(),
                legalName: pick(merchantProfile.legalName, stored.legalName),
                tradeName: pick(merchantProfile.tradeName, stored.tradeName),
                registrationNumber: pick(merchantProfile.registrationNumber, stored.registrationNumber),
                taxId: pick(merchantProfile.taxId, stored.taxNumber),
                businessCategory: pick(merchantProfile.businessCategory, stored.businessType),
                // `merchants` has no address/website column: the profile reader exposes them on
                // `merchantProfile` once they are persisted, and older records keep them in the
                // open join request's `profileJson`.
                registeredAddress: pick(merchantProfile.address, stored.address),
                contactPhone: pick(merchantProfile.contactPhone, stored.phone),
                contactEmail: pick(merchantProfile.contactEmail, stored.email),
                website: pick(merchantProfile.website, stored.website),
            };
            const ownersPayload = ownersResponse?.data?.data ?? ownersResponse?.data ?? {};
            owners.value = ((ownersPayload.owners ?? []) as Array<Record<string, unknown>>)
                .filter((owner) => owner.active !== false)
                .map((owner) => ({
                    id: String(owner.id ?? ""),
                    fullName: pick(owner.fullNameEn, owner.fullNameAr, owner.fullName),
                    ownershipPercent: owner.ownershipPercent == null ? "" : String(owner.ownershipPercent),
                    // The GET response never returns identity documents; a stored owner is skipped
                    // on save, so an empty number here can never be written back.
                    identityType: owner.identityType === "PASSPORT" ? "PASSPORT" : "NATIONAL_ID",
                    identityNumber: "",
                    dateOfBirth: pick(owner.dateOfBirth),
                    nationality: pick(owner.nationality),
                    position: pick(owner.position),
                }));
            documents.value = ((joinRequest?.kybDocuments ?? []) as Array<Record<string, unknown>>).map((doc) => ({
                id: String(doc.id ?? ""),
                docType: pick(doc.docType),
                file: null,
                expiresOn: pick(doc.expiresOn),
            }));
            const revalidationPayload = revalidationResponse?.data?.data ?? revalidationResponse?.data ?? {};
            revalidations.value = (revalidationPayload.revalidations ?? []).filter(
                (request: RevalidationRequest) => request.status === "OPEN",
            );
            // Account identifiers come back masked; keep them as hints, never as editable values,
            // so a later save cannot overwrite the stored IBAN with the masked text.
            const savedPayout = (merchantProfile.payoutBankDetails ?? {}) as Record<string, string>;
            payout.value = {
                ...payout.value,
                bankName: savedPayout.bankName ?? payout.value.bankName,
                accountHolder: savedPayout.accountHolder ?? payout.value.accountHolder,
                swift: savedPayout.swift ?? payout.value.swift,
            };
            payoutMaskedIban.value = savedPayout.iban ?? "";
        } catch (e) {
            error.value = extractApiErrorMessage(e);
        } finally {
            loading.value = false;
        }
    };

    void load();

    const saveProfile = async () => {
        saving.value = true;
        try {
            const body: Record<string, unknown> = {};
            if (profile.value.legalName.trim().length >= 2) body.legalName = profile.value.legalName.trim();
            if (profile.value.tradeName.trim().length >= 2) body.tradeName = profile.value.tradeName.trim();
            if (profile.value.businessCategory.trim().length >= 2) body.businessType = profile.value.businessCategory.trim();
            if (profile.value.registrationNumber.trim().length >= 2) body.registrationNumber = profile.value.registrationNumber.trim();
            if (profile.value.taxId.trim().length >= 2) body.taxNumber = profile.value.taxId.trim();
            if (profile.value.registeredAddress.trim().length >= 4) body.address = profile.value.registeredAddress.trim();
            if (profile.value.contactPhone.trim().length >= 6) body.phone = profile.value.contactPhone.trim();
            if (profile.value.contactEmail.trim().length >= 3) body.email = profile.value.contactEmail.trim();
            if (profile.value.website.trim()) body.website = profile.value.website.trim();
            await api.put(urlsMap.onboardingJoinRequest, body);
            showSnackBar({ type: "success", message: t("Saved") });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            saving.value = false;
        }
    };

    const saveBankDetails = async () => {
        if (!payout.value.iban.trim() && payoutMaskedIban.value) {
            showSnackBar({ type: "error", message: t("Re-enter the full IBAN to change bank details") });
            return;
        }
        saving.value = true;
        try {
            await api.put(urlsMap.onboardingJoinRequest, {
                payoutBankDetails: {
                    bankName: payout.value.bankName.trim(),
                    accountHolder: payout.value.accountHolder.trim(),
                    iban: payout.value.iban.trim(),
                    accountNumber: payout.value.accountNumber.trim(),
                    swift: payout.value.swift.trim(),
                },
            });
            // The identifiers come back masked from the profile reader, so drop the plaintext we
            // just submitted and reload to show the stored (masked) values.
            payout.value.iban = "";
            payout.value.accountNumber = "";
            await load();
            showSnackBar({ type: "success", message: t("Bank details saved") });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            saving.value = false;
        }
    };

    const saveOwners = async () => {
        const pending = owners.value.filter((owner) => !owner.id);
        if (pending.length === 0) {
            showSnackBar({ type: "success", message: t("Saved") });
            return;
        }
        // Validate before the first request so a later owner cannot fail after an earlier one was
        // already stored (the endpoint has no bulk write).
        for (const owner of pending) {
            if (owner.fullName.trim().length < 2) {
                showSnackBar({ type: "error", message: t("Enter the owner's full name.") });
                return;
            }
            if (owner.identityNumber.trim().length < 4) {
                showSnackBar({ type: "error", message: t("Enter the owner's identity number.") });
                return;
            }
            const ownership = owner.ownershipPercent.trim();
            if (ownership && !/^\d{1,3}(\.\d{1,2})?$/.test(ownership)) {
                showSnackBar({
                    type: "error",
                    message: t("Ownership percent must look like 25 or 12.5."),
                });
                return;
            }
            const dateOfBirth = owner.dateOfBirth.trim();
            if (dateOfBirth && !/^\d{4}-\d{2}-\d{2}$/.test(dateOfBirth)) {
                showSnackBar({
                    type: "error",
                    message: t("Date of birth must look like 1990-01-31."),
                });
                return;
            }
        }
        saving.value = true;
        try {
            for (const owner of pending) {
                // Strict edge schema: only these seven keys are accepted. Empty optional values
                // are omitted (an empty string fails the ISO-date/percentage patterns).
                const fullName = owner.fullName.trim();
                const identityNumber = owner.identityNumber.trim();
                const nationality = owner.nationality.trim();
                const dateOfBirth = owner.dateOfBirth.trim();
                const ownershipPercent = owner.ownershipPercent.trim();
                const position = owner.position.trim();
                await api.post(urlsMap.onboardingBeneficialOwners, {
                    fullName,
                    identityType: owner.identityType,
                    identityNumber,
                    ...(nationality ? { nationality } : {}),
                    ...(dateOfBirth ? { dateOfBirth } : {}),
                    ...(ownershipPercent ? { ownershipPercent } : {}),
                    ...(position ? { position } : {}),
                });
            }
            await load();
            showSnackBar({ type: "success", message: t("Saved") });
        } catch (e) {
            // A later owner can fail after earlier ones were stored; reload so the saved rows are
            // not submitted twice on retry.
            await load();
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            saving.value = false;
        }
    };

    const removeOwner = async (owner: Owner, index: number) => {
        if (!owner.id) {
            owners.value = owners.value.filter((_, position) => position !== index);
            return;
        }
        const confirmed = await showConfirm({
            title: t("Remove this beneficial owner?"),
            message: t("The owner will be removed from the merchant file."),
            submitButtonLabel: t("Remove"),
            type: "error",
        }).catch(() => false);
        if (!confirmed) {
            return;
        }
        saving.value = true;
        try {
            await api.delete(`${urlsMap.onboardingBeneficialOwners}/${encodeURIComponent(owner.id)}`);
            await load();
            showSnackBar({ type: "success", message: t("Removed") });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            saving.value = false;
        }
    };

    const uploadDocument = async (document: DocumentItem) => {
        if (!document.file) {
            return;
        }
        saving.value = true;
        try {
            const body = new FormData();
            body.append("documentType", document.docType);
            if (document.expiresOn.trim()) {
                body.append("expiresAt", document.expiresOn.trim());
            }
            body.append("document", document.file);
            await api.post(urlsMap.onboardingKybDocuments, body, {
                headers: { "Content-Type": "multipart/form-data" },
            });
            showSnackBar({ type: "success", message: t("Uploaded File") });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            saving.value = false;
        }
    };

    const uploadRevalidation = async (request: RevalidationRequest) => {
        const file = revalidationFiles.value[request.id];
        if (!file) {
            showSnackBar({ type: "warning", message: t("Choose a replacement document first") });
            return;
        }
        saving.value = true;
        try {
            const body = new FormData();
            body.append("documentType", request.docType);
            const expiry = (revalidationExpiry.value[request.id] ?? "").trim();
            if (expiry) {
                body.append("expiresAt", expiry);
            }
            body.append("revalidationRequestId", request.id);
            body.append("document", file);
            await api.post(urlsMap.onboardingKybDocuments, body, {
                headers: { "Content-Type": "multipart/form-data" },
            });
            showSnackBar({ type: "success", message: t("Replacement uploaded") });
            await load();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            saving.value = false;
        }
    };

    const submit = async () => {
        saving.value = true;
        try {
            await api.post(urlsMap.onboardingSubmit, { acknowledgement: true });
            showSnackBar({ type: "success", message: t("Submit Application") });
            await load();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            saving.value = false;
        }
    };

    const withdraw = async () => {
        saving.value = true;
        try {
            await api.post(urlsMap.onboardingWithdraw, { reason: "Merchant withdrew the application to correct it" });
            showSnackBar({ type: "success", message: t("Application withdrawn") });
            await load();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            saving.value = false;
        }
    };

    const totalOwnership = computed(() =>
        owners.value.reduce((total, owner) => total.plus(toDecimal(owner.ownershipPercent)), toDecimal(0)),
    );

    const profileComplete = computed(
        () =>
            !!profile.value.legalName &&
            !!profile.value.tradeName &&
            !!profile.value.registrationNumber &&
            !!profile.value.taxId &&
            !!profile.value.businessCategory,
    );

    const ownersComplete = computed(() => owners.value.length > 0 && totalOwnership.value.greaterThanOrEqualTo(25));

    const documentsComplete = computed(() => documents.value.length > 0);

    const payoutComplete = computed(
        () => !!payout.value.bankName && !!payout.value.accountHolder && (!!payout.value.iban || !!payoutMaskedIban.value),
    );

    const stepValid = (index: number) => {
        switch (index) {
            case 1:
                return profileComplete.value;
            case 2:
                return ownersComplete.value;
            case 3:
                return documentsComplete.value;
            case 4:
                return payoutComplete.value;
            default:
                return true;
        }
    };

    const reviewItems = computed<DescriptionItem[]>(() => [
        { label: t("Legal Name"), value: profile.value.legalName || "-" },
        {
            label: t("Registration Number"),
            value: profile.value.registrationNumber ? (
                <MonoRef value={profile.value.registrationNumber} truncate={18} />
            ) : (
                "-"
            ),
        },
        {
            label: t("Tax ID"),
            value: profile.value.taxId ? <MonoRef value={profile.value.taxId} truncate={18} /> : "-",
        },
        { label: t("Business Category"), value: profile.value.businessCategory || "-" },
        {
            label: t("Expected Monthly Volume"),
            value: profile.value.expectedMonthlyVolume ? (
                <MoneyDisplay
                    amount={profile.value.expectedMonthlyVolume}
                    currency={profile.value.currency || "LYD"}
                    size="sm"
                />
            ) : (
                "-"
            ),
        },
        { label: t("Beneficial Owners"), value: owners.value.length },
        { label: t("Documents"), value: documents.value.length },
        { label: t("Bank Details"), value: payout.value.bankName || "-" },
    ]);

    const identityTypeItems = computed(() => [
        { title: t("National ID"), value: "NATIONAL_ID" },
        { title: t("Passport"), value: "PASSPORT" },
    ]);

    const addOwner = () => {
        owners.value = [
            ...owners.value,
            {
                fullName: "",
                identityType: "NATIONAL_ID",
                identityNumber: "",
                dateOfBirth: "",
                nationality: "",
                ownershipPercent: "",
                position: "",
            },
        ];
    };

    const addDocument = () => {
        documents.value = [
            ...documents.value,
            { docType: DOCUMENT_TYPES[0]?.value ?? "COMMERCIAL_REGISTRY", file: null, expiresOn: "" },
        ];
    };

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Merchant Onboarding")} subtitle={t("Complete KYB, payout, and storefront details for activation.")}>{joinStatus.value ? <StatusBadge status={joinStatus.value} toneOverride="info" /> : <></>}</PageHeader>

                {requestedInfo.value && (
                    <PgAlert tone="warning" density="compact">
                        {requestedInfo.value}
                    </PgAlert>
                )}

                {revalidations.value.length > 0 && (
                    <SurfaceCard variant="tonal" color="warning" bodyGap="12px">
                        <ThemedText type="defaultSemiBold" style={{ fontSize: "16px" }}>
                            {t("KYB re-verification required")}
                        </ThemedText>
                        {revalidations.value.map((request) => (
                            <ThemedView key={request.id} style={{ gap: "8px" }}>
                                <ThemedText style={{ fontSize: "13px" }}>
                                    {request.docType}: {request.message}
                                </ThemedText>
                                {request.dueAt && (
                                    <ThemedText style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>
                                        {t("Due")}: {new Date(request.dueAt).toLocaleDateString()}
                                    </ThemedText>
                                )}
                                <ThemedView style={{ flexDirection: "row", gap: "10px", flexWrap: "wrap", alignItems: "flex-end" }}>
                                    <FormField label={t("Replacement file")} style={{ minWidth: "260px" }}>
                                        <PgFileUpload
                                            modelValue={revalidationFiles.value[request.id] ?? null}
                                            onUpdate:modelValue={(value: File | File[] | null) => {
                                                revalidationFiles.value[request.id] = Array.isArray(value) ? (value[0] ?? null) : value;
                                            }}
                                            density="compact"
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Expiry date")} style={{ minWidth: "180px" }}>
                                        <PgTextField
                                            modelValue={revalidationExpiry.value[request.id] ?? ""}
                                            onUpdate:modelValue={(value: string) => (revalidationExpiry.value[request.id] = value)}
                                            density="compact"
                                            hideDetails
                                        />
                                    </FormField>
                                    <PgButton
                                        size="small"
                                        variant="flat"
                                        color="warning"
                                        loading={saving.value}
                                        onClick={() => void uploadRevalidation(request)}
                                    >
                                        {t("Upload replacement")}
                                    </PgButton>
                                </ThemedView>
                            </ThemedView>
                        ))}
                    </SurfaceCard>
                )}

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : loading.value ? (
                    <StateView loading={true} />
                ) : (
                    <>
                        <SurfaceCard>
                            <PgTimeline density="compact" side="end" align="start">
                                {STEPS.map((item, index) => (
                                    <PgTimelineItem key={item.key} size="small">
                                        <div style={{ display: "flex", gap: "10px", alignItems: "center" }}>
                                            <ThemedText
                                                style={{
                                                    fontWeight: index + 1 === step.value ? "800" : "500",
                                                    fontSize: "14px",
                                                }}
                                            >
                                                {t(item.title)}
                                            </ThemedText>
                                            {stepValid(index + 1) && (
                                                <StatusBadge status="APPROVED" label={t("Approved")} />
                                            )}
                                        </div>
                                    </PgTimelineItem>
                                ))}
                            </PgTimeline>
                        </SurfaceCard>

                        {step.value === 1 && (
                            <SurfaceCard title={t("Business Profile")} bodyGap="12px">
                                <ThemedView style={{ flexDirection: "row", gap: "14px", flexWrap: "wrap" }}>
                                    <FormField label={t("Legal Name")} required style={{ minWidth: "240px", flex: "1 1 240px" }}>
                                        <PgTextField
                                            modelValue={profile.value.legalName}
                                            onUpdate:modelValue={(v: string) => (profile.value.legalName = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Trade Name")} required style={{ minWidth: "240px", flex: "1 1 240px" }}>
                                        <PgTextField
                                            modelValue={profile.value.tradeName}
                                            onUpdate:modelValue={(v: string) => (profile.value.tradeName = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Registration Number")} required style={{ minWidth: "220px", flex: "1 1 220px" }}>
                                        <PgTextField
                                            modelValue={profile.value.registrationNumber}
                                            onUpdate:modelValue={(v: string) => (profile.value.registrationNumber = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Tax ID")} required style={{ minWidth: "200px", flex: "1 1 200px" }}>
                                        <PgTextField
                                            modelValue={profile.value.taxId}
                                            onUpdate:modelValue={(v: string) => (profile.value.taxId = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Business Category")} required style={{ minWidth: "220px", flex: "1 1 220px" }}>
                                        <PgAutocomplete
                                            items={CATEGORIES}
                                            modelValue={profile.value.businessCategory}
                                            onUpdate:modelValue={(v: string) => (profile.value.businessCategory = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Phone")} style={{ minWidth: "180px", flex: "1 1 180px" }}>
                                        <PgTextField
                                            modelValue={profile.value.contactPhone}
                                            onUpdate:modelValue={(v: string) => (profile.value.contactPhone = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Email")} style={{ minWidth: "220px", flex: "1 1 220px" }}>
                                        <PgTextField
                                            modelValue={profile.value.contactEmail}
                                            onUpdate:modelValue={(v: string) => (profile.value.contactEmail = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Expected Monthly Volume")} style={{ minWidth: "220px", flex: "1 1 220px" }}>
                                        <PgTextField
                                            modelValue={profile.value.expectedMonthlyVolume}
                                            onUpdate:modelValue={(v: string) => (profile.value.expectedMonthlyVolume = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Currency")} style={{ minWidth: "130px", flex: "0 1 130px" }}>
                                        <PgTextField
                                            modelValue={profile.value.currency}
                                            onUpdate:modelValue={(v: string) => (profile.value.currency = v.toUpperCase())}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Website")} style={{ minWidth: "220px", flex: "1 1 220px" }}>
                                        <PgTextField
                                            modelValue={profile.value.website}
                                            onUpdate:modelValue={(v: string) => (profile.value.website = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                </ThemedView>
                                <FormField label={t("Registered Address")}>
                                    <PgTextField
                                        modelValue={profile.value.registeredAddress}
                                        onUpdate:modelValue={(v: string) => (profile.value.registeredAddress = v)}
                                        hideDetails
                                    />
                                </FormField>
                                <FormField label={t("Sales Channel Description")}>
                                    <PgTextarea
                                        modelValue={profile.value.businessUseDescription}
                                        onUpdate:modelValue={(v: string) => (profile.value.businessUseDescription = v)}
                                        rows={3}
                                        hideDetails
                                    />
                                </FormField>
                                <PgButton variant="tonal" loading={saving.value} onClick={() => void saveProfile()}>
                                    {t("Save")}
                                </PgButton>
                            </SurfaceCard>
                        )}

                        {step.value === 2 && (
                            <SurfaceCard
                                title={t("Beneficial Owners")}
                                bodyGap="12px"
                                v-slots={{
                                    headerActions: () => (
                                        <PgButton variant="tonal" size="small" onClick={addOwner}>
                                            {t("Add")}
                                        </PgButton>
                                    ),
                                }}
                            >
                                {owners.value.length === 0 ? (
                                    <EmptyState
                                        title={t("No beneficial owners yet")}
                                        description={t("Add each owner with 25% or more ownership.")}
                                    />
                                ) : (
                                    owners.value.map((owner, index) => (
                                        <ThemedView
                                            key={index}
                                            style={{ flexDirection: "row", gap: "10px", flexWrap: "wrap", alignItems: "flex-end" }}
                                        >
                                            <FormField label={t("Full Name")} required style={{ minWidth: "200px", flex: "1 1 200px" }}>
                                                <PgTextField
                                                    modelValue={owner.fullName}
                                                    onUpdate:modelValue={(v: string) => (owners.value[index]!.fullName = v)}
                                                    disabled={Boolean(owner.id)}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <FormField label={t("Identity Type")} required style={{ minWidth: "170px", flex: "0 1 170px" }}>
                                                <PgAutocomplete
                                                    items={identityTypeItems.value}
                                                    itemTitle="title"
                                                    itemValue="value"
                                                    modelValue={owner.identityType}
                                                    onUpdate:modelValue={(v: string) =>
                                                        (owners.value[index]!.identityType =
                                                            v === "PASSPORT" ? "PASSPORT" : "NATIONAL_ID")
                                                    }
                                                    disabled={Boolean(owner.id)}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <FormField
                                                label={t("Identity Number")}
                                                required
                                                hint={owner.id ? t("Saved owners cannot be edited here.") : undefined}
                                                style={{ minWidth: "190px", flex: "1 1 190px" }}
                                            >
                                                <PgTextField
                                                    modelValue={owner.identityNumber}
                                                    onUpdate:modelValue={(v: string) =>
                                                        (owners.value[index]!.identityNumber = v)
                                                    }
                                                    disabled={Boolean(owner.id)}
                                                    placeholder={owner.id ? "••••••" : undefined}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <FormField label={t("Ownership Percent")} required style={{ minWidth: "160px", flex: "0 1 160px" }}>
                                                <PgTextField
                                                    modelValue={owner.ownershipPercent}
                                                    onUpdate:modelValue={(v: string) =>
                                                        (owners.value[index]!.ownershipPercent = v)
                                                    }
                                                    disabled={Boolean(owner.id)}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <FormField label={t("Date Of Birth")} style={{ minWidth: "170px", flex: "0 1 170px" }}>
                                                <PgTextField
                                                    modelValue={owner.dateOfBirth}
                                                    onUpdate:modelValue={(v: string) =>
                                                        (owners.value[index]!.dateOfBirth = v)
                                                    }
                                                    disabled={Boolean(owner.id)}
                                                    placeholder="YYYY-MM-DD"
                                                    hideDetails
                                                />
                                            </FormField>
                                            <FormField label={t("Nationality")} style={{ minWidth: "150px", flex: "0 1 150px" }}>
                                                <PgTextField
                                                    modelValue={owner.nationality}
                                                    onUpdate:modelValue={(v: string) => (owners.value[index]!.nationality = v)}
                                                    disabled={Boolean(owner.id)}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <FormField label={t("Position")} style={{ minWidth: "160px", flex: "1 1 160px" }}>
                                                <PgTextField
                                                    modelValue={owner.position}
                                                    onUpdate:modelValue={(v: string) => (owners.value[index]!.position = v)}
                                                    disabled={Boolean(owner.id)}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <PgButton
                                                size="x-small"
                                                variant="text"
                                                color="error"
                                                loading={saving.value}
                                                onClick={() => void removeOwner(owner, index)}
                                            >
                                                {t("Remove")}
                                            </PgButton>
                                        </ThemedView>
                                    ))
                                )}

                                <ThemedText style={{ fontSize: "13px", color: "var(--pg-ink-muted)" }}>
                                    {t("Ownership Percent")}: {totalOwnership.value.toString()}%
                                </ThemedText>
                                <PgButton variant="tonal" loading={saving.value} onClick={() => void saveOwners()}>
                                    {t("Save")}
                                </PgButton>
                            </SurfaceCard>
                        )}

                        {step.value === 3 && (
                            <SurfaceCard
                                title={t("Documents")}
                                bodyGap="12px"
                                v-slots={{
                                    headerActions: () => (
                                        <PgButton variant="tonal" size="small" onClick={addDocument}>
                                            {t("Add")}
                                        </PgButton>
                                    ),
                                }}
                            >
                                {documents.value.length === 0 ? (
                                    <EmptyState
                                        title={t("No documents uploaded yet")}
                                        description={t("Add the KYB documents required for activation.")}
                                    />
                                ) : (
                                    documents.value.map((document, index) => (
                                        <ThemedView
                                            key={index}
                                            style={{ flexDirection: "row", gap: "10px", flexWrap: "wrap", alignItems: "flex-end" }}
                                        >
                                            <FormField label={t("Document Type")} style={{ minWidth: "220px", flex: "1 1 220px" }}>
                                                <PgAutocomplete
                                                    items={DOCUMENT_TYPES}
                                                    itemTitle="title"
                                                    itemValue="value"
                                                    modelValue={document.docType}
                                                    onUpdate:modelValue={(v: string) => (documents.value[index]!.docType = v)}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <FormField label={t("Uploaded File")} style={{ minWidth: "260px", flex: "1 1 260px" }}>
                                                <PgFileUpload
                                                    modelValue={document.file}
                                                    onUpdate:modelValue={(v: File | File[] | null) => {
                                                        documents.value[index]!.file = Array.isArray(v) ? (v[0] ?? null) : v;
                                                    }}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <FormField label={t("Expiry Date")} style={{ minWidth: "170px", flex: "0 1 170px" }}>
                                                <PgTextField
                                                    modelValue={document.expiresOn}
                                                    onUpdate:modelValue={(v: string) => (documents.value[index]!.expiresOn = v)}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <PgButton
                                                size="small"
                                                variant="tonal"
                                                loading={saving.value}
                                                onClick={() => void uploadDocument(document)}
                                            >
                                                {t("Upload")}
                                            </PgButton>
                                        </ThemedView>
                                    ))
                                )}
                            </SurfaceCard>
                        )}

                        {step.value === 4 && (
                            <SurfaceCard title={t("Bank Details")} bodyGap="12px">
                                <ThemedView style={{ flexDirection: "row", gap: "14px", flexWrap: "wrap" }}>
                                    <FormField label={t("Bank")} style={{ minWidth: "220px", flex: "1 1 220px" }}>
                                        <PgTextField
                                            modelValue={payout.value.bankName}
                                            onUpdate:modelValue={(v: string) => (payout.value.bankName = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Account Holder")} style={{ minWidth: "220px", flex: "1 1 220px" }}>
                                        <PgTextField
                                            modelValue={payout.value.accountHolder}
                                            onUpdate:modelValue={(v: string) => (payout.value.accountHolder = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("IBAN")} style={{ minWidth: "220px", flex: "1 1 220px" }}>
                                        <PgTextField
                                            modelValue={payout.value.iban}
                                            onUpdate:modelValue={(v: string) => (payout.value.iban = v.toUpperCase())}
                                            placeholder={payoutMaskedIban.value || undefined}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("Account Number")} style={{ minWidth: "200px", flex: "1 1 200px" }}>
                                        <PgTextField
                                            modelValue={payout.value.accountNumber}
                                            onUpdate:modelValue={(v: string) => (payout.value.accountNumber = v)}
                                            hideDetails
                                        />
                                    </FormField>
                                    <FormField label={t("SWIFT")} style={{ minWidth: "170px", flex: "0 1 170px" }}>
                                        <PgTextField
                                            modelValue={payout.value.swift}
                                            onUpdate:modelValue={(v: string) => (payout.value.swift = v.toUpperCase())}
                                            hideDetails
                                        />
                                    </FormField>
                                </ThemedView>
                                <PgButton variant="tonal" loading={saving.value} onClick={() => void saveBankDetails()}>
                                    {t("Save Bank Details")}
                                </PgButton>
                            </SurfaceCard>
                        )}

                        {step.value === 5 && (
                            <SurfaceCard title={t("Submit Application")} bodyGap="12px">
                                <DescriptionList items={reviewItems.value} columns={2} />
                                <div style={{ display: "flex", gap: "10px", flexWrap: "wrap" }}>
                                    <PgButton color="primary" loading={saving.value} onClick={() => void submit()}>
                                        {t("Submit Application")}
                                    </PgButton>
                                    {joinStatus.value && !["DRAFT", "APPROVED", "REJECTED", "WITHDRAWN"].includes(joinStatus.value) && (
                                        <PgButton variant="tonal" color="warning" loading={saving.value} onClick={() => void withdraw()}>
                                            {t("Withdraw application")}
                                        </PgButton>
                                    )}
                                </div>
                            </SurfaceCard>
                        )}

                        <ThemedView style={{ flexDirection: "row", justifyContent: "space-between" }}>
                            <PgButton variant="tonal" disabled={step.value <= 1} onClick={() => (step.value -= 1)}>
                                {t("Back")}
                            </PgButton>
                            {step.value < STEPS.length ? (
                                <PgButton
                                    color="primary"
                                    disabled={!stepValid(step.value)}
                                    onClick={() => (step.value += 1)}
                                >
                                    {t("Continue")}
                                </PgButton>
                            ) : (
                                <span />
                            )}
                        </ThemedView>
                    </>
                )}
            </PgStack>
        </ScreenContainer>
    );
});

export default OnboardingPage;
