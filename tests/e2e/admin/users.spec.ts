import { expect, test } from "@playwright/test";
import { ADMIN_KEY, adminSession, seedSession } from "../fixtures";

const user = {
    id: "01a255b3-f1ad-74be-9134-77a5f673b86f",
    version: 42,
    email: "o@pg.dev",
    phone: null,
    role: "OPERATOR",
    merchantId: null,
    authoritiesMap: { "user:read": true },
    status: "INVITED",
    isMaker: false,
    isChecker: false,
    mfaRequired: true,
    passwordSet: true,
    invitationAccepted: true,
    invitationExpiresAt: null,
    createdAt: "2026-12-08T04:49:00.000Z",
    updatedAt: "2026-12-08T05:17:00.000Z",
    invitedById: null,
    invitedByEmail: null,
    lastActivityAt: null,
    academyProgressJson: null,
};

const detail = {
    user,
    capabilities: { manageAccess: true, manageSecurity: true, viewSecurity: true, viewApprovals: true },
    approvalHistory: [],
    auditTrail: [
        {
            id: "audit-1",
            createdAt: "2026-12-08T04:50:00.000Z",
            action: "INTERNAL_USER_INVITATION_ACCEPTED",
            role: "OPERATOR",
            entityType: "USER",
            entityId: user.id,
            beforeJson: {},
            afterJson: {},
            approvalRequestId: null,
        },
    ],
    auditSubjectTrail: [],
    authenticationEvents: [],
};

test("users console shows filter-matching cards and a working inspect footer", async ({ page }) => {
    await seedSession(page, ADMIN_KEY, adminSession);
    await page.route("**/api/v1/**", (route) => {
        const path = new URL(route.request().url()).pathname;
        const body =
            path === "/api/v1/admin/users/summary"
                ? {
                      summary: {
                          total: 29,
                          active: 19,
                          invited: 9,
                          activationPending: 1,
                          suspended: 0,
                          disabled: 1,
                          makers: 17,
                          checkers: 17,
                          fourEyes: 9,
                          byRole: {},
                          byStatus: { ACTIVE: 19, INVITED: 9, DISABLED: 1 },
                      },
                  }
                : path === "/api/v1/admin/users"
                  ? { users: [user], total: 1, page: 1, pageSize: 20 }
                  : path.startsWith("/api/v1/admin/users/")
                    ? detail
                    : {};
        void route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
    });

    await page.goto("/users");
    await expect(page.getByText("Suspended", { exact: true }).first()).toBeVisible();
    await expect(page.getByText("0", { exact: true }).first()).toBeVisible();
    await expect(page.getByText("Disabled", { exact: true }).first()).toBeVisible();

    await page.locator("table tbody tr").first().getByRole("button", { name: "Open", exact: true }).click();
    const modal = page.locator(".pg-form-modal").last();
    await expect(modal.getByRole("button", { name: "Save changes", exact: true })).toBeVisible();
    await expect(modal.getByText("Require MFA", { exact: true })).toBeVisible();
    await expect(modal.getByText("Invitation accepted", { exact: true }).first()).toBeVisible();
    await expect(modal.getByText("Password set", { exact: true })).toBeVisible();
    await expect(modal.getByRole("button", { name: "Request activation", exact: true })).toBeVisible();

    await modal.getByRole("button", { name: "View full profile", exact: true }).click();
    await expect(page).toHaveURL(/\/users\/01a255b3/);
    await expect(page.getByText("Access management", { exact: true })).toBeVisible();
    await expect(page.getByText("Changes to this user", { exact: true })).toBeVisible();
    await expect(page.getByText("Authentication events", { exact: true }).nth(1)).toBeVisible();
});

test("a user with an open activation request shows the pending approval instead of another request", async ({ page }) => {
    await seedSession(page, ADMIN_KEY, adminSession);
    await page.route("**/api/v1/**", (route) => {
        const path = new URL(route.request().url()).pathname;
        const body =
            path === "/api/v1/admin/users/summary"
                ? {
                      summary: {
                          total: 1,
                          active: 0,
                          invited: 1,
                          activationPending: 1,
                          suspended: 0,
                          disabled: 0,
                          makers: 0,
                          checkers: 0,
                          fourEyes: 0,
                          byRole: {},
                          byStatus: { INVITED: 1 },
                      },
                  }
                : path === "/api/v1/admin/users"
                  ? { users: [user], total: 1, page: 1, pageSize: 20 }
                  : path.startsWith("/api/v1/admin/users/")
                    ? {
                          ...detail,
                          pendingApproval: {
                              id: "apr-user-1",
                              subjectType: "USER",
                              subjectId: user.id,
                              state: "PENDING_REVIEW",
                              mode: "STANDARD",
                              makerUserId: "security-1",
                              makerEmail: "security@pg.dev",
                              makerReason: "activate an accepted staff invitation",
                              createdAt: "2026-12-08T05:20:00.000Z",
                              expiresAt: "2026-12-15T05:20:00.000Z",
                          },
                      }
                    : {};
        void route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
    });

    await page.goto("/users");
    await page.locator("table tbody tr").first().getByRole("button", { name: "Open", exact: true }).click();
    const modal = page.locator(".pg-form-modal").last();
    await expect(modal.getByText("Activation already requested", { exact: true })).toBeVisible();
    await expect(modal.getByText("security@pg.dev", { exact: false })).toBeVisible();
    await expect(modal.getByRole("button", { name: "Open approval", exact: true })).toBeVisible();
    await expect(modal.getByRole("button", { name: "Request activation", exact: true })).toHaveCount(0);
});
