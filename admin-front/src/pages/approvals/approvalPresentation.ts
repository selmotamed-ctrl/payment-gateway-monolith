import type { ApprovalRow, ApprovalSubjectContext } from "./types";

export type ApprovalChange = {
    key: string;
    label: string;
    from: string;
    to: string;
    changed: boolean;
};

export type ApprovalPresentation = {
    title: string;
    subjectLabel: string;
    subjectMeta: string;
    badges: string[];
    changes: ApprovalChange[];
    impact: string;
};

type RecordValue = Record<string, unknown>;

const record = (value: unknown): RecordValue | null =>
    value && typeof value === "object" && !Array.isArray(value) ? (value as RecordValue) : null;

const text = (value: unknown): string | null => {
    if (typeof value === "string" && value.trim()) return value.trim();
    if (typeof value === "number" || typeof value === "boolean") return String(value);
    return null;
};

const flag = (value: unknown): boolean | null => (typeof value === "boolean" ? value : null);

const yesNo = (value: unknown): string | null => {
    const bool = flag(value);
    return bool === null ? text(value) : bool ? "Yes" : "No";
};

const date = (value: unknown): string | null => {
    if (typeof value !== "string" || !value) return null;
    const at = new Date(value);
    if (Number.isNaN(at.getTime())) return value;
    return new Intl.DateTimeFormat("en", {
        year: "numeric",
        month: "short",
        day: "2-digit",
        hour: "2-digit",
        minute: "2-digit",
    }).format(at);
};

const money = (amount: unknown, currency: unknown): string | null => {
    const amountText = text(amount);
    if (!amountText) return null;
    return `${amountText}${typeof currency === "string" && currency ? ` ${currency}` : ""}`;
};

export const approvalAuthorityKeys = (map: unknown): string[] => {
    if (Array.isArray(map)) return map.filter((value): value is string => typeof value === "string");
    const values = record(map);
    if (!values) return [];
    const keys: string[] = [];
    for (const [key, value] of Object.entries(values)) {
        if (value === true) keys.push(key);
        else if (Array.isArray(value)) {
            for (const entry of value) if (typeof entry === "string" && entry) keys.push(key.includes(":") ? key : `${key}:${entry}`);
        }
    }
    return keys;
};

const authoritySummary = (value: unknown): string | null => {
    const keys = approvalAuthorityKeys(value);
    return keys.length > 0 ? `${keys.length} keys` : null;
};

const roleNames = (value: unknown): string[] => {
    if (!Array.isArray(value)) return [];
    const names: string[] = [];
    for (const entry of value) {
        if (typeof entry === "string") names.push(entry);
        else {
            const role = record(entry);
            const name = text(role?.name);
            if (name) names.push(name);
        }
    }
    return names;
};

const short = (value: string, length = 8): string => value.length > length ? value.slice(0, length) : value;

const humanize = (value: string): string =>
    value
        .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
        .replaceAll("_", " ")
        .trim()
        .replace(/\b\w/g, (letter) => letter.toUpperCase());

const asSubjectLabel = (context: ApprovalSubjectContext | null, payload: RecordValue, type: string): string => {
    const ctx = context ?? {};
    const candidates = [
        ctx.email,
        ctx.tradeName,
        ctx.legalName,
        ctx.displayName,
        ctx.name,
        ctx.workerName,
        ctx.flagKey,
        ctx.configKey,
        ctx.settingKey,
        ctx.reportCode,
        ctx.periodKey,
        ctx.caseRef,
        ctx.subjectLabel,
        ctx.originalFilename,
        ctx.code,
        ctx.key,
        payload.email,
        payload.tradeName,
        payload.legalName,
        payload.displayName,
        payload.name,
        payload.title,
        payload.workerName,
        payload.flagKey,
        payload.configKey,
        payload.settingKey,
        payload.reportCode,
        payload.periodKey,
        payload.caseRef,
        payload.subjectLabel,
        payload.code,
        payload.key,
        payload.reference,
    ];
    for (const candidate of candidates) {
        const value = text(candidate);
        if (value) return value;
    }
    return type === "USER" ? "Staff user" : humanize(type);
};

const genericChanges = (payload: RecordValue, context: ApprovalSubjectContext | null, limit = 8): ApprovalChange[] => {
    const ctx = context ?? {};
    const ignored = new Set(["id", "checklist", "baseVersion", "reason", "kind", "action", "op", "path"]);
    const changes: ApprovalChange[] = [];
    for (const [key, value] of Object.entries(payload)) {
        if (ignored.has(key) || value === null || value === undefined) continue;
        if (Array.isArray(value) && value.length === 0) continue;
        const fromValue = ctx[key];
        changes.push({
            key,
            label: humanize(key),
            from: fromValue === undefined || fromValue === null ? "—" : formatValue(fromValue),
            to: formatValue(value),
            changed: JSON.stringify(fromValue) !== JSON.stringify(value),
        });
        if (changes.length >= limit) break;
    }
    return changes;
};

export const formatApprovalValue = (value: unknown): string => formatValue(value);

const formatValue = (value: unknown): string => {
    if (value === null || value === undefined || value === "") return "—";
    if (typeof value === "boolean") return value ? "Yes" : "No";
    if (typeof value === "string") return value;
    if (typeof value === "number") return String(value);
    if (Array.isArray(value)) {
        const simple = value.filter((entry) => ["string", "number", "boolean"].includes(typeof entry));
        return simple.length === value.length ? simple.map(String).join(", ") : `${value.length} items`;
    }
    const rec = record(value);
    if (rec) {
        const label = text(rec.name) ?? text(rec.title) ?? text(rec.code) ?? text(rec.key);
        return label ?? `${Object.keys(rec).length} fields`;
    }
    return String(value);
};

const change = (key: string, label: string, from: unknown, to: unknown): ApprovalChange => ({
    key,
    label,
    from: formatValue(from),
    to: formatValue(to),
    changed: JSON.stringify(from) !== JSON.stringify(to),
});

const pushStatus = (changes: ApprovalChange[], context: ApprovalSubjectContext | null, payload: RecordValue, target: unknown) => {
    const from = text(context?.status) ?? "—";
    const to = text(target) ?? "—";
    changes.push(change("status", "Status", from, to));
};

const userPresentation = (row: ApprovalRow, context: ApprovalSubjectContext | null, payload: RecordValue): ApprovalPresentation => {
    const currentStatus = text(context?.status);
    const proposedStatus = text(payload.status);
    const role = text(context?.role) ?? text(payload.role);
    const changes: ApprovalChange[] = [];

    if (proposedStatus && proposedStatus !== currentStatus) pushStatus(changes, context, payload, proposedStatus);
    if (payload.role !== undefined && text(payload.role) !== text(context?.role)) {
        changes.push(change("role", "Role", context?.role ?? "—", payload.role));
    }
    if (payload.authoritiesMap !== undefined) {
        const fromKeys = approvalAuthorityKeys(context?.authoritiesMap);
        const toKeys = approvalAuthorityKeys(payload.authoritiesMap);
        const added = toKeys.filter((key) => !fromKeys.includes(key));
        const removed = fromKeys.filter((key) => !toKeys.includes(key));
        changes.push({
            key: "authorities",
            label: "Authorities",
            from: `${fromKeys.length} keys`,
            to: `${toKeys.length} keys`,
            changed: JSON.stringify(fromKeys.sort()) !== JSON.stringify(toKeys.sort()),
        });
        if (added.length > 0) changes.push(change("authorities_added", "Authorities added", "—", added.join(", ")));
        if (removed.length > 0) changes.push(change("authorities_removed", "Authorities removed", "—", removed.join(", ")));
    }
    const effectiveBefore = Array.isArray(payload.effectiveAuthoritiesBefore) ? approvalAuthorityKeys(payload.effectiveAuthoritiesBefore) : [];
    const effectiveAfter = Array.isArray(payload.effectiveAuthoritiesAfter) ? approvalAuthorityKeys(payload.effectiveAuthoritiesAfter) : [];
    if (Array.isArray(payload.effectiveAuthoritiesBefore) || Array.isArray(payload.effectiveAuthoritiesAfter)) {
        const added = effectiveAfter.filter((key) => !effectiveBefore.includes(key));
        const removed = effectiveBefore.filter((key) => !effectiveAfter.includes(key));
        changes.push({
            key: "effective_authorities",
            label: "Effective authorities",
            from: `${effectiveBefore.length} keys`,
            to: `${effectiveAfter.length} keys`,
            changed: added.length > 0 || removed.length > 0,
        });
        if (added.length > 0) changes.push(change("effective_added", "Effective authorities added", "—", added.join(", ")));
        if (removed.length > 0) changes.push(change("effective_removed", "Effective authorities removed", "—", removed.join(", ")));
    }
    const rolesBefore = roleNames(payload.rolesBefore ?? context?.assignedRoles);
    const rolesAfter = roleNames(payload.rolesAfter ?? context?.assignedRoles);
    if (rolesBefore.length > 0 || rolesAfter.length > 0 || payload.roleIds !== undefined) {
        const added = rolesAfter.filter((name) => !rolesBefore.includes(name));
        const removed = rolesBefore.filter((name) => !rolesAfter.includes(name));
        changes.push({
            key: "assigned_roles",
            label: "Assigned roles",
            from: rolesBefore.join(", ") || "—",
            to: rolesAfter.join(", ") || (Array.isArray(payload.roleIds) ? `${payload.roleIds.length} roles` : "—"),
            changed: added.length > 0 || removed.length > 0,
        });
    }
    if (payload.directAuthorities !== undefined) {
        const beforeDirect = approvalAuthorityKeys(context?.directAuthorities);
        const afterDirect = approvalAuthorityKeys(payload.directAuthorities);
        changes.push(
            change(
                "directAuthorities",
                "Direct grants",
                beforeDirect.length ? `${beforeDirect.length} keys` : "—",
                `${afterDirect.length} keys`,
            ),
        );
    }
    if (payload.deniedAuthorities !== undefined) {
        const beforeDenied = approvalAuthorityKeys(context?.deniedAuthorities);
        const afterDenied = approvalAuthorityKeys(payload.deniedAuthorities);
        changes.push(
            change(
                "deniedAuthorities",
                "Denied overrides",
                beforeDenied.length ? `${beforeDenied.length} keys` : "—",
                `${afterDenied.length} keys`,
            ),
        );
    }
    if (payload.isMaker !== undefined) {
        changes.push(change("isMaker", "Maker flag", context?.isMaker ?? "—", payload.isMaker));
    }
    if (payload.isChecker !== undefined) {
        changes.push(change("isChecker", "Checker flag", context?.isChecker ?? "—", payload.isChecker));
    }
    if (payload.mfaRequired !== undefined) {
        changes.push(change("mfaRequired", "MFA required", context?.mfaRequired ?? "—", payload.mfaRequired));
    }
    if (changes.length === 0) changes.push(...genericChanges(payload, context));

    let title = "Update staff user";
    if (proposedStatus === "ACTIVE" && currentStatus === "INVITED") title = "Activate staff user";
    else if (proposedStatus === "SUSPENDED") title = "Suspend staff user";
    else if (proposedStatus === "DISABLED") title = "Disable staff user";
    else if (proposedStatus === "INVITED") title = "Return staff user to invited";
    else if (payload.mfaRequired === false) title = "Disable MFA for staff user";
    else if (payload.mfaRequired === true) title = "Enable MFA for staff user";
    else if (
        payload.role !== undefined ||
        payload.authoritiesMap !== undefined ||
        payload.roleIds !== undefined ||
        payload.directAuthorities !== undefined ||
        payload.deniedAuthorities !== undefined
    ) {
        title = "Update staff user access";
    }
    else if (payload.isMaker !== undefined || payload.isChecker !== undefined) title = "Update staff user flags";

    const meta = [
        role,
        currentStatus,
        context?.invitationAccepted === true ? "invitation accepted" : context?.passwordSet === true ? "invitation pending" : null,
        context?.passwordSet === true ? "password set" : null,
        context?.mfaRequired === true ? "MFA required" : null,
    ].filter((value): value is string => Boolean(value));

    const impact =
        title === "Activate staff user"
            ? "Grants back-office sign-in access after a different security administrator approves."
            : title === "Suspend staff user" || title === "Disable staff user"
              ? "Blocks back-office sign-in while the account is restricted."
              : title === "Disable MFA for staff user"
                ? "Allows password-only sign-in until MFA is enabled again."
                : "Changes the operator's access to the back office.";

    const badges = [
        context?.invitationAccepted === true ? "Invitation accepted" : context?.passwordSet === true ? "Invitation pending" : null,
        context?.passwordSet === true ? "Password set" : "No password",
        context?.mfaRequired === true ? "MFA required" : "MFA optional",
    ].filter((value): value is string => Boolean(value));

    return {
        title,
        subjectLabel: asSubjectLabel(context, payload, "USER"),
        subjectMeta: meta.join(" · "),
        badges,
        changes,
        impact,
    };
};

const accessRolePresentation = (
    row: ApprovalRow,
    context: ApprovalSubjectContext | null,
    payload: RecordValue,
): ApprovalPresentation => {
    const action = (text(payload.action) ?? row.kind ?? "UPDATE").toUpperCase();
    const authorities = approvalAuthorityKeys(payload.authorities);
    const added = approvalAuthorityKeys(payload.addedAuthorities);
    const removed = approvalAuthorityKeys(payload.removedAuthorities);
    const changes: ApprovalChange[] = [];
    const name = text(payload.name) ?? text(context?.name) ?? "—";
    changes.push(change("name", "Role name", context?.name ?? "—", name));
    if (payload.governanceTrack !== undefined) {
        changes.push(change("governance_track", "Governance track", context?.governanceTrack ?? "—", payload.governanceTrack));
    }
    if (payload.status !== undefined) {
        changes.push(change("status", "Status", context?.status ?? "—", payload.status));
    }
    const fromCount = action === "CREATE" ? 0 : authorities.length - added.length + removed.length;
    changes.push({
        key: "authorities",
        label: "Authorities",
        from: `${fromCount} keys`,
        to: `${authorities.length} keys`,
        changed: added.length > 0 || removed.length > 0 || action === "CREATE",
    });
    if (added.length > 0) changes.push(change("authorities_added", "Authorities granted", "—", added.join(", ")));
    if (removed.length > 0) changes.push(change("authorities_removed", "Authorities revoked", "—", removed.join(", ")));
    if (action !== "UPDATE" && action !== "CREATE") changes.push(change("action", "Action", "—", action));

    const title =
        action === "CREATE"
            ? "Create access role"
            : action === "DELETE"
              ? "Delete access role"
              : action === "ARCHIVE"
                ? "Archive access role"
                : action === "UNARCHIVE"
                  ? "Restore access role"
                  : "Update access role";
    const affected = Number(payload.affectedUserCount ?? 0);
    const impact =
        action === "CREATE"
            ? "Creates a reusable authority bundle after a different security administrator approves."
            : action === "DELETE"
              ? "Deletes an unused access role permanently."
              : affected > 0
                ? `Updates effective authorities for ${affected} assigned user${affected === 1 ? "" : "s"} immediately after approval.`
                : "Updates the reusable role after a different security administrator approves.";

    return {
        title,
        subjectLabel: `${name}${payload.slug ? ` · ${payload.slug}` : ""}`,
        subjectMeta: [text(payload.governanceTrack), text(payload.status), text(payload.action)].filter(Boolean).join(" · "),
        badges: [text(payload.action), text(payload.status), authorities.length > 0 ? `${authorities.length} authorities` : null].filter(
            (value): value is string => Boolean(value),
        ),
        changes,
        impact,
    };
};


const merchantPresentation = (row: ApprovalRow, context: ApprovalSubjectContext | null, payload: RecordValue): ApprovalPresentation => {
    const action = (text(payload.action) ?? text(payload.kind) ?? "EDIT").toUpperCase();
    const title =
        action === "SUSPEND" || action === "SUSPEND_EMERGENCY"
            ? "Suspend merchant"
            : action === "REINSTATE"
              ? "Reinstate merchant"
              : action === "CLOSE"
                ? "Close merchant"
                : "Update merchant details";
    const changes: ApprovalChange[] = [];
    if (action === "SUSPEND" || action === "SUSPEND_EMERGENCY") {
        changes.push(change("status", "Status", context?.status ?? "ACTIVE", "SUSPENDED"));
    } else if (action === "REINSTATE") {
        changes.push(change("status", "Status", context?.status ?? "SUSPENDED", "ACTIVE"));
    } else if (action === "CLOSE") {
        changes.push(change("status", "Status", context?.status ?? "ACTIVE", "CLOSED"));
    }
    const patch = Array.isArray(payload.patch) ? payload.patch : [];
    for (const entry of patch) {
        const op = record(entry);
        if (!op) continue;
        const path = text(op.path)?.replace(/^\//, "");
        if (path) changes.push(change(path, humanize(path), context?.[path] ?? "—", op.value));
    }
    for (const key of ["tradeName", "legalName", "displayName", "status", "riskTier", "onboardingChannel"]) {
        if (payload[key] !== undefined && changes.every((entry) => entry.key !== key)) {
            changes.push(change(key, humanize(key), context?.[key] ?? "—", payload[key]));
        }
    }
    if (changes.length === 0) changes.push(...genericChanges(payload, context));
    const label = asSubjectLabel(context, payload, "MERCHANT");
    return {
        title,
        subjectLabel: label,
        subjectMeta: [context?.status, context?.kybStatus ? `KYB ${formatValue(context.kybStatus)}` : null].filter(Boolean).join(" · "),
        badges: [
            text(context?.status) ? `Status ${formatValue(context?.status)}` : null,
            context?.kybStatus ? `KYB ${formatValue(context?.kybStatus)}` : null,
            context?.riskTier ? `Risk ${formatValue(context?.riskTier)}` : null,
        ].filter((value): value is string => Boolean(value)),
        changes,
        impact: "Changes the merchant lifecycle or profile after a different checker approves.",
    };
};

const cashoutPresentation = (_row: ApprovalRow, context: ApprovalSubjectContext | null, payload: RecordValue): ApprovalPresentation => {
    const decision = (text(payload.decision) ?? text(payload.nextState) ?? text(payload.nextStatus) ?? "PROCESS").toUpperCase();
    const action = decision === "HOLD" ? "Hold cash-out" : decision === "REJECT" ? "Reject cash-out" : "Process cash-out";
    const merchant = record(context?.merchant);
    const label = text(merchant?.tradeName) ?? text(merchant?.legalName) ?? asSubjectLabel(context, payload, "CASHOUT_REQUEST");
    const amount = money(payload.amount ?? context?.amount, payload.currency ?? context?.currency);
    const changes: ApprovalChange[] = [];
    if (text(context?.state) || decision) changes.push(change("state", "State", context?.state ?? "PENDING", decision));
    if (amount) changes.push(change("amount", "Amount", money(context?.amount, context?.currency) ?? "—", amount));
    if (payload.reason !== undefined) changes.push(change("reason", "Reason", "—", payload.reason));
    if (changes.length === 0) changes.push(...genericChanges(payload, context));
    return {
        title: action,
        subjectLabel: label,
        subjectMeta: [amount, text(context?.state)].filter(Boolean).join(" · "),
        badges: [amount, text(context?.state) ? `State ${formatValue(context?.state)}` : null].filter((value): value is string => Boolean(value)),
        changes,
        impact: "Moves wallet funds through the cash-out process; verify the merchant, amount and destination.",
    };
};

const adjustmentPresentation = (_row: ApprovalRow, context: ApprovalSubjectContext | null, payload: RecordValue): ApprovalPresentation => {
    const type = (text(payload.type) ?? text(context?.type) ?? "ADJUSTMENT").toUpperCase();
    const title = type === "REFUND" ? "Refund adjustment" : type === "CHARGEBACK" ? "Chargeback adjustment" : type === "MANUAL_CREDIT" ? "Manual credit" : type === "MANUAL_DEBIT" ? "Manual debit" : type === "CORRECTION" ? "Correction" : type === "CASHOUT_SUBTRACTION" ? "Cash-out subtraction" : "Adjustment";
    const amount = money(payload.amount ?? context?.amount, payload.currency ?? context?.currency);
    const changes: ApprovalChange[] = [];
    if (payload.type !== undefined) changes.push(change("type", "Adjustment type", context?.type ?? "—", payload.type));
    if (payload.amount !== undefined) changes.push(change("amount", "Amount", money(context?.amount, context?.currency) ?? "—", amount));
    if (payload.reason !== undefined) changes.push(change("reason", "Reason", context?.reason ?? "—", payload.reason));
    if (changes.length === 0) changes.push(...genericChanges(payload, context));
    return {
        title,
        subjectLabel: amount ? `Adjustment · ${amount}` : asSubjectLabel(context, payload, "ADJUSTMENT"),
        subjectMeta: [type, text(context?.state), amount].filter(Boolean).join(" · "),
        badges: [type, amount, text(context?.state) ? `State ${formatValue(context?.state)}` : null].filter((value): value is string => Boolean(value)),
        changes,
        impact: "Posts or reverses a ledger adjustment after approval; verify the amount, currency and target account.",
    };
};

const genericPresentation = (row: ApprovalRow, context: ApprovalSubjectContext | null): ApprovalPresentation => {
    const payload = record(row.payloadDiff) ?? {};
    const type = row.subjectType;
    const titleMap: Record<string, string> = {
        APPLICATION: "Update application",
        WALLET: "Update wallet",
        POS_TERMINAL: "Update POS terminal",
        JOIN_REQUEST: "Update join request",
        COMMISSION_PROFILE: "Update commission profile",
        VELOCITY_RULE: "Update velocity rule",
        AML_CASE: "Update AML case",
        AML_RULE: "Update AML rule",
        REPORTING_RULE: "Update reporting rule",
        REPORTING_RULE_SCHEMA_BINDING: "Bind reporting rule to schema",
        REGULATORY_REPORT: "Update regulatory report",
        REGULATORY_REPORT_SCHEMA: "Update regulatory report schema",
        FILING_ADAPTER: "Update filing adapter",
        PLATFORM_SETTING: "Change platform setting",
        FEATURE_FLAG: "Update feature flag",
        CONFIG_DEFINITION_OVERRIDE: "Set configuration override",
        WORKER_CONTROL: "Update worker",
        BACKUP_POLICY: "Update backup policy",
        STORAGE_LEGAL_HOLD: "Update legal hold",
        ROUTE_HEALTH_OVERRIDE: "Override route health",
        GATEWAY_VERSION: "Update gateway version",
        GATEWAY: "Update gateway",
        CREDENTIAL_SET: "Update credential set",
        GL_SHARD_REPAIR: "Repair ledger shard",
    };
    const action = (text(payload.kind) ?? text(payload.action) ?? "").toUpperCase();
    let title = titleMap[type] ?? "Review approval";
    if (type === "PLATFORM_SETTING" || type === "CONFIG_DEFINITION_OVERRIDE") title = "Change platform setting";
    if (type === "FEATURE_FLAG") title = payload.enabled === true ? "Enable feature flag" : payload.enabled === false ? "Disable feature flag" : title;
    if (type === "WORKER_CONTROL") title = payload.enabled === true ? "Enable worker" : payload.enabled === false ? "Disable worker" : title;
    if (type === "STORAGE_LEGAL_HOLD") title = action === "LIFT" || action === "RELEASE" ? "Lift legal hold" : "Place legal hold";
    if (type === "COMMISSION_PROFILE") title = action === "CREATE" ? "Create commission profile" : action === "EXPIRE" ? "Expire commission profile" : title;
    if (type === "VELOCITY_RULE") title = action === "CREATE" ? "Create velocity rule" : action === "DEACTIVATE" ? "Deactivate velocity rule" : title;
    if (type === "AML_CASE") {
        title = action === "RELEASE" ? "Release AML case" : action === "REJECT" ? "Reject AML case" : action === "HOLD" ? "Hold AML case" : action === "ESCALATE" ? "Escalate AML case" : title;
    }
    const changes = genericChanges(payload, context);
    if (type === "PLATFORM_SETTING" && payload.value !== undefined) {
        changes.unshift(change("value", "Value", context?.currentValue ?? "—", payload.value));
    }
    if (type === "CONFIG_DEFINITION_OVERRIDE" && payload.value !== undefined) {
        changes.unshift(change("value", "Value", context?.currentValue ?? "—", payload.value));
    }
    if (type === "FEATURE_FLAG" && payload.enabled !== undefined) {
        changes.unshift(change("enabled", "Enabled", context?.enabled ?? "—", payload.enabled));
    }
    if (type === "WORKER_CONTROL") {
        for (const [key, label] of [["enabled", "Enabled"], ["intervalMs", "Interval (ms)"], ["batchSize", "Batch size"], ["concurrency", "Concurrency"], ["dryRun", "Dry run"], ["pausedUntil", "Paused until"]] as const) {
            if (payload[key] !== undefined) changes.unshift(change(key, label, context?.[key] ?? "—", payload[key]));
        }
    }
    const subjectMeta = [
        text(context?.status),
        text(context?.severity),
        text(context?.authority),
        type === "WORKER_CONTROL"
            ? context?.enabled === true
                ? "Enabled"
                : context?.enabled === false
                  ? "Disabled"
                  : null
            : null,
        type === "WORKER_CONTROL" && context?.dryRun === true ? "Dry run" : null,
        type === "FEATURE_FLAG"
            ? context?.enabled === true
                ? "Enabled"
                : context?.enabled === false
                  ? "Disabled"
                  : null
            : null,
        type === "CONFIG_DEFINITION_OVERRIDE" || type === "PLATFORM_SETTING"
            ? text(context?.scopeType ?? context?.scope)
            : null,
    ]
        .filter((value): value is string => Boolean(value))
        .join(" · ");
    return {
        title,
        subjectLabel: asSubjectLabel(context, payload, type),
        subjectMeta,
        badges: [text(context?.status), text(context?.severity), text(context?.authority)].filter((value): value is string => Boolean(value)),
        changes: changes.length > 0 ? changes : [change("payload", "Payload", "—", "See technical details")],
        impact: "Applies the proposed change after a different checker approves.",
    };
};

export const describeApproval = (row: ApprovalRow): ApprovalPresentation => {
    const context = (row.subjectContext ?? null) as ApprovalSubjectContext | null;
    const payload = record(row.payloadDiff) ?? {};
    switch (row.subjectType) {
        case "USER":
            return userPresentation(row, context, payload);
        case "ACCESS_ROLE":
            return accessRolePresentation(row, context, payload);
        case "MERCHANT":
            return merchantPresentation(row, context, payload);
        case "CASHOUT_REQUEST":
            return cashoutPresentation(row, context, payload);
        case "ADJUSTMENT":
            return adjustmentPresentation(row, context, payload);
        default:
            return genericPresentation(row, context);
    }
};
