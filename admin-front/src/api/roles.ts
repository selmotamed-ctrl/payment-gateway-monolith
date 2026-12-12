import { ref } from "vue";
import { api } from "@/state/api";
import { user } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";

export type AuthorityItem = {
    key: string;
    title: string;
    description: string;
    level: "READ" | "WRITE" | "APPROVE" | "ADMIN";
    sensitive?: boolean;
    makerChecker?: boolean;
    uiScreens?: string[];
};

export type AuthorityGroup = {
    id: string;
    title: string;
    description?: string;
    icon: string;
    accentToken: string;
    authorityKeys: string[];
    authorities?: AuthorityItem[];
};

export type SodWarning = {
    code: string;
    severity: "warning" | "danger";
    title: string;
    description: string;
    authorities: string[];
};

export type AuthorityCatalog = {
    groups: AuthorityGroup[];
    authorities: AuthorityItem[];
    sodRules: { code: string; severity: string; title: string; description: string }[];
    grantableKeys: string[];
    total: number;
};

export type Role = {
    id: string;
    slug: string;
    name: string;
    description: string;
    governanceTrack: string | null;
    defaultIsMaker: boolean;
    defaultIsChecker: boolean;
    isSystem: boolean;
    status: string;
    version: number;
    authorityCount?: number;
    authorityKeys?: string[];
    assignedUserCount?: number;
    pendingApprovalId?: string | null;
    updatedAt?: string;
};

export type RoleDetail = Role & {
    authorities: string[];
    sodWarnings: SodWarning[];
    assignedUsers: { id: string; email: string; role: string; status: string }[];
    auditTrail: { id: string; createdAt: string; action: string; actorId: string; before: unknown; after: unknown }[];
};

export type RoleSummary = {
    total: number;
    system: number;
    custom: number;
    active: number;
    archived: number;
    usersWithDirectOverrides: number;
    pendingApprovals: number;
};

export type RoleHolderResponse = {
    key: string;
    roles: { id: string; name: string; slug: string; isSystem: boolean }[];
    users: {
        id: string;
        email: string;
        role: string;
        status: string;
        isDirect: boolean;
        isDenied: boolean;
        viaRoles: string[];
    }[];
};

let catalogCache: { owner: string; data: AuthorityCatalog } | null = null;
const catalogRequest = ref<Promise<AuthorityCatalog> | null>(null);

const catalogOwner = () => user.value?.userInfo?.id ?? "";

export const authorityCatalog = async (force = false): Promise<AuthorityCatalog> => {
    const owner = catalogOwner();
    if (catalogCache && catalogCache.owner === owner && !force) return catalogCache.data;
    if (!catalogRequest.value) {
        catalogRequest.value = api
            .get(urlsMap.rolesCatalog)
            .then((response) => {
                const data = response.data as AuthorityCatalog;
                const groups = (data.groups || []).map((group) => ({ ...group }));
                const catalog = { ...data, groups };
                catalogCache = { owner, data: catalog };
                return catalog;
            })
            .finally(() => {
                catalogRequest.value = null;
            });
    }
    return catalogRequest.value;
};

export const invalidateAuthorityCatalog = () => {
    catalogCache = null;
};

export const clearCatalog = () => {
    catalogCache = null;
};

export const fetchRoleSummary = async (): Promise<RoleSummary> => {
    const response = await api.get(urlsMap.rolesSummary);
    return (response.data as { summary: RoleSummary }).summary;
};

export const fetchRole = async (id: string): Promise<RoleDetail> => {
    const response = await api.get(urlsMap.roleDetail(id));
    const role = (response.data as { role: RoleDetail }).role;
    return {
        ...role,
        authorityKeys: role.authorities,
    };
};

export const fetchRoleExport = async (): Promise<Record<string, unknown>[]> => {
    const response = await api.get(urlsMap.rolesExport);
    return (response.data as { rows: Record<string, unknown>[] }).rows;
};

export const createRole = async (payload: Record<string, unknown>) => {
    const response = await api.post(urlsMap.rolesList, payload);
    invalidateAuthorityCatalog();
    return response.data as { approvalRequestId: string; roleId: string; status: string };
};

export const patchRole = async (id: string, payload: Record<string, unknown>) => {
    const response = await api.patch(urlsMap.roleDetail(id), payload);
    invalidateAuthorityCatalog();
    return response.data as { approvalRequestId: string; affectedUserCount: number };
};

export const archiveRole = async (id: string, payload: Record<string, unknown>) => {
    const response = await api.post(urlsMap.roleArchive(id), payload);
    invalidateAuthorityCatalog();
    return response.data as { approvalRequestId: string };
};

export const deleteRole = async (id: string) => {
    const response = await api.delete(urlsMap.roleDetail(id));
    invalidateAuthorityCatalog();
    return response.data as { approvalRequestId: string };
};

export const fetchAuthorityHolders = async (key: string): Promise<RoleHolderResponse> => {
    const response = await api.get(urlsMap.roleAuthorityHolders(key));
    return response.data as RoleHolderResponse;
};

/** Roles for selectors (cached per call; small list). */
export const loadRoles = async (): Promise<Role[]> => {
    const response = await api.get(urlsMap.rolesList, { params: { pageSize: 200 } });
    return (response.data as { roles: Role[] }).roles || [];
};

/** Compute inherited authorities and provenance for a user draft (client-side mirror). */
export const inheritFromRoles = (roles: Role[]) => {
    const inherited: Record<string, { roleId: string; roleName: string }[]> = {};
    const keys = new Set<string>();
    for (const role of roles) {
        for (const key of role.authorityKeys || []) {
            keys.add(key);
            inherited[key] = [...(inherited[key] || []), { roleId: role.id, roleName: role.name }];
        }
    }
    return { inherited, keys: Array.from(keys) };
};
