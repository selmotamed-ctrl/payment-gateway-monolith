import { describe, expect, it } from "vitest";
import { ref } from "vue";
import { dc } from "../src/lib/dc";
import { PgAuthorityMatrix, type PgAuthorityGroup } from "../src/inputs/PgAuthorityMatrix";
import { PgAuthorityDiff } from "../src/data/PgAuthorityDiff";
import { mount, nextFrame } from "./helpers/render";

const sampleCatalog: PgAuthorityGroup[] = [
    {
        id: "users",
        title: "Staff & Access",
        description: "Manage admin users and roles",
        icon: "mdi-shield-account-outline",
        accentToken: "--pg-cat-users",
        authorities: [
            {
                key: "users.read",
                title: "View users",
                description: "Read staff directory",
                level: "READ",
                sensitive: false,
                makerChecker: false,
                uiScreens: ["AdminUsers"],
            },
            {
                key: "users.write",
                title: "Manage users",
                description: "Create and update staff accounts",
                level: "ADMIN",
                sensitive: true,
                makerChecker: true,
                uiScreens: ["AdminUsers", "AdminUserDetail"],
            },
        ],
    },
    {
        id: "roles",
        title: "Roles",
        description: "Access role definitions",
        icon: "mdi-shield-key-outline",
        accentToken: "--pg-cat-settings",
        authorities: [
            {
                key: "roles.read",
                title: "View roles",
                description: "Inspect RBAC roles",
                level: "READ",
                sensitive: false,
                makerChecker: false,
                uiScreens: ["AdminRoles"],
            },
        ],
    },
];

describe("PgAuthorityMatrix", () => {
    it("toggles authorities in role mode and selects/clears unlocked keys", async () => {
        const value = ref<string[]>([]);
        const Host = dc(() => () => (
            <PgAuthorityMatrix
                mode="role"
                catalog={sampleCatalog}
                modelValue={value.value}
                grantableKeys={["users.read", "roles.read"]}
                onUpdate:modelValue={(next: string[]) => (value.value = next)}
            />
        ));

        const { el, unmount } = mount(Host, {});
        const initialCards = el.querySelectorAll<HTMLElement>(".pg-auth-card");
        expect(initialCards.length).toBe(3);

        // First card (users.read) toggles on
        initialCards[0].click();
        await nextFrame();
        expect(el.querySelectorAll(".pg-auth-card")[0].classList.contains("is-direct")).toBe(true);

        // Second card (users.write) is locked by grantableKeys -> clicking does nothing
        expect(el.querySelectorAll(".pg-auth-card")[1].getAttribute("aria-disabled")).toBe("true");
        el.querySelectorAll<HTMLElement>(".pg-auth-card")[1].click();
        await nextFrame();
        expect(el.querySelectorAll(".pg-auth-card")[1].classList.contains("is-direct")).toBe(false);

        // Clicking group "All" only selects unlocked keys in the group
        el.querySelectorAll<HTMLButtonElement>("[data-group='users'] .pg-auth-group__actions .pg-auth-linkbtn")[0].click();
        await nextFrame();
        expect(el.querySelectorAll(".pg-auth-card")[0].classList.contains("is-direct")).toBe(true);
        expect(el.querySelectorAll(".pg-auth-card")[1].classList.contains("is-direct")).toBe(false);

        // Clicking group "Clear" clears direct grants in the group
        el.querySelectorAll<HTMLButtonElement>("[data-group='users'] .pg-auth-group__actions .pg-auth-linkbtn")[1].click();
        await nextFrame();
        expect(el.querySelectorAll(".pg-auth-card")[0].classList.contains("is-direct")).toBe(false);
        unmount();
    });

    it("handles inherited, direct, and denied states in user mode", async () => {
        const directRef = ref<string[]>([]);
        const deniedRef = ref<string[]>([]);
        const Host = dc(() => () => (
            <PgAuthorityMatrix
                mode="user"
                catalog={sampleCatalog}
                modelValue={directRef.value}
                denied={deniedRef.value}
                inherited={{
                    "users.read": [{ roleId: "role-1", roleName: "Auditor" }],
                }}
                onUpdate:modelValue={(next: string[]) => (directRef.value = next)}
                onUpdate:denied={(next: string[]) => (deniedRef.value = next)}
            />
        ));

        const { el, unmount } = mount(Host, {});
        const firstCard = el.querySelectorAll(".pg-auth-card")[0];
        expect(firstCard.classList.contains("is-inherited")).toBe(true);
        expect(firstCard.textContent).toContain("Auditor");

        // Deny inherited users.read
        const denyBtn = firstCard.querySelector<HTMLButtonElement>("button");
        // Find the explicit Deny button inside .pg-auth-card__actions
        const actionButtons = firstCard.querySelectorAll<HTMLButtonElement>(".pg-auth-card__actions button");
        expect(actionButtons.length).toBe(1);
        actionButtons[0].click();
        await nextFrame();
        expect(deniedRef.value).toEqual(["users.read"]);
        expect(el.querySelectorAll(".pg-auth-card")[0].classList.contains("is-denied")).toBe(true);

        // Restore inherited users.read
        const restoreBtn = el.querySelectorAll(".pg-auth-card")[0].querySelector<HTMLButtonElement>(".pg-auth-card__actions button");
        restoreBtn?.click();
        await nextFrame();
        expect(deniedRef.value).toEqual([]);
        expect(el.querySelectorAll(".pg-auth-card")[0].classList.contains("is-inherited")).toBe(true);
        unmount();
    });
});

describe("PgAuthorityDiff", () => {
    it("renders added, removed, and role changes", () => {
        const Host = dc(() => () => (
            <PgAuthorityDiff
                catalog={sampleCatalog}
                beforeAuthorities={["users.read"]}
                afterAuthorities={["roles.read"]}
                rolesBefore={[{ name: "Viewer" }]}
                rolesAfter={[{ name: "Role Admin" }]}
            />
        ));
        const { el, unmount } = mount(Host, {});
        expect(el.textContent).toContain("View roles");
        expect(el.textContent).toContain("View users");
        expect(el.textContent).toContain("Role Admin");
        unmount();
    });
});
