import { expect, test } from "@playwright/test";
import { ADMIN_KEY, adminSession, mockApi, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

let changePasswordBody: Record<string, unknown> | null = null;

test.beforeEach(async ({ page }) => {
    changePasswordBody = null;
    await seedSession(page, ADMIN_KEY, adminSession);
    await mockApi(page);
    await page.route("**/api/v1/admin/auth/change-password", async (route) => {
        changePasswordBody = route.request().postDataJSON() as Record<string, unknown>;
        await route.fulfill(json(200, { loginRequired: false }));
    });
});

test("the profile menu changes the password after local validation", async ({ page }) => {
    await page.goto("/dashboard");
    await page.getByRole("button", { name: "Account" }).click();
    await page.getByRole("menuitem", { name: "Change password" }).last().click();

    const dialog = page.getByRole("dialog");
    await expect(dialog.getByText("Change password")).toBeVisible();

    await dialog.getByLabel("Current password", { exact: true }).fill("old-password");
    await dialog.getByLabel("New password", { exact: true }).fill("short");
    await dialog.getByLabel("Confirm new password", { exact: true }).fill("short");
    await dialog.getByRole("button", { name: "Update password" }).click();
    await expect(dialog.getByText("New password must be at least 12 characters")).toBeVisible();

    await dialog.getByLabel("New password", { exact: true }).fill("a-long-password-1");
    await dialog.getByLabel("Confirm new password", { exact: true }).fill("a-different-password");
    await dialog.getByRole("button", { name: "Update password" }).click();
    await expect(dialog.getByText("Passwords do not match")).toBeVisible();
    expect(changePasswordBody).toBeNull();

    await dialog.getByLabel("Confirm new password", { exact: true }).fill("a-long-password-1");
    await dialog.getByRole("button", { name: "Update password" }).click();

    await expect.poll(() => changePasswordBody).not.toBeNull();
    expect(changePasswordBody).toEqual({
        currentPassword: "old-password",
        newPassword: "a-long-password-1",
    });
    await expect(dialog).toBeHidden();
    await expect(page.getByText("Password updated")).toBeVisible();
});
