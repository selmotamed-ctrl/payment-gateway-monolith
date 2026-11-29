import { describe, expect, test } from "bun:test";
import {
  changedSecretDestinations,
  extractSettingSecrets,
  listPlatformSettingsForApi,
  persistSettingSecrets,
  redactSettingSecretsForExport,
  SECRET_MASK,
} from "../lib/communication/settingsWrite";
import { buildCommunicationConfiguration } from "../lib/communication/settings";
import { reloadEnv } from "../lib/env";

describe("platform setting secrets", () => {
  test("extracts a new secret without leaving it in valueJson", () => {
    const extracted = extractSettingSecrets("communication.email", {
      enabled: true,
      smtpHost: "smtp.example.test",
      smtpPassword: "new-password",
    });
    expect(extracted.set).toEqual({ smtpPassword: "new-password" });
    expect(extracted.valueJson.smtpPassword).toBeUndefined();
    expect(extracted.valueJson.smtpHost).toBe("smtp.example.test");
  });

  test("a mask keeps the previous secret and an empty value clears it", () => {
    const kept = extractSettingSecrets("communication.sms", { webhookSecret: SECRET_MASK });
    expect(kept.set).toEqual({});
    expect(kept.clear).toEqual([]);
    const cleared = extractSettingSecrets("communication.sms", { webhookSecret: "" });
    expect(cleared.clear).toEqual(["webhookSecret"]);
  });

  test("the settings API returns a mask, never the stored ciphertext", async () => {
    const rows = await listPlatformSettingsForApi({
      platformSetting: {
        findMany: async () => [
          {
            id: "s1",
            key: "communication.email",
            scope: "PLATFORM",
            version: 2,
            valueJson: { enabled: true, smtpHost: "smtp.example.test", smtpPassword: "stored" },
          },
        ],
      },
      platformSettingSecret: {
        findMany: async () => [
          { key: "communication.email", scope: "PLATFORM", version: 2, field: "smtpPassword", ciphertext: "vault" },
        ],
      },
    } as never);
    expect(rows[0]?.valueJson).toMatchObject({
      smtpPassword: SECRET_MASK,
      smtpHost: "smtp.example.test",
    });
    expect(JSON.stringify(rows)).not.toContain("vault");
  });

  const fakeTx = (previousValue: Record<string, unknown>, field: string) => {
    const created: Array<Record<string, unknown>> = [];
    return {
      created,
      tx: {
        platformSettingSecret: {
          findMany: async () => [{ key: "k", scope: "PLATFORM", version: 1, field, ciphertext: "sealed-previous" }],
          create: async ({ data }: { data: Record<string, unknown> }) => {
            created.push(data);
            return data;
          },
        },
        platformSetting: { findFirst: async () => ({ valueJson: previousValue }) },
      } as never,
    };
  };

  test("a stored SMTP password is not carried to a new host: the secret must be typed again", async () => {
    const previous = { enabled: true, smtpHost: "smtp.example.test", smtpPort: 587, smtpSecurity: "STARTTLS" };
    for (const next of [
      { ...previous, smtpHost: "attacker.example.net" },
      { ...previous, smtpPort: 2525 },
      { ...previous, smtpSecurity: "NONE" },
      { ...previous, allowInsecure: true },
    ]) {
      const { tx, created } = fakeTx(previous, "smtpPassword");
      const extracted = extractSettingSecrets("communication.email", { ...next, smtpPassword: SECRET_MASK });
      const attempt = persistSettingSecrets(tx, {
        key: "communication.email",
        scope: "PLATFORM",
        version: 2,
        previousVersion: 1,
        extracted,
      });
      await expect(attempt).rejects.toMatchObject({ code: "SETTING_SECRET_REENTRY_REQUIRED" });
      expect(created).toHaveLength(0);
    }
  });

  test("an unchanged destination keeps the secret, and a re-typed secret allows a new host", async () => {
    const previous = { enabled: true, smtpHost: "smtp.example.test", smtpPort: 587 };
    const same = fakeTx(previous, "smtpPassword");
    await persistSettingSecrets(same.tx, {
      key: "communication.email",
      scope: "PLATFORM",
      version: 2,
      previousVersion: 1,
      extracted: extractSettingSecrets("communication.email", { ...previous, fromName: "New name", smtpPassword: SECRET_MASK }),
    });
    expect(same.created).toEqual([
      { key: "communication.email", scope: "PLATFORM", version: 2, field: "smtpPassword", ciphertext: "sealed-previous" },
    ]);

    const moved = fakeTx(previous, "smtpPassword");
    await persistSettingSecrets(moved.tx, {
      key: "communication.email",
      scope: "PLATFORM",
      version: 2,
      previousVersion: 1,
      extracted: extractSettingSecrets("communication.email", { ...previous, smtpHost: "smtp2.example.test", smtpPassword: "typed-again" }),
    });
    expect(moved.created).toHaveLength(1);
    expect(moved.created[0]?.ciphertext).not.toBe("sealed-previous");
  });

  test("a stored SMS signing secret is not carried to a new webhook URL", async () => {
    const previous = { enabled: true, webhookUrl: "https://sms.example.test/send" };
    const { tx } = fakeTx(previous, "webhookSecret");
    await expect(
      persistSettingSecrets(tx, {
        key: "communication.sms",
        scope: "PLATFORM",
        version: 2,
        previousVersion: 1,
        extracted: extractSettingSecrets("communication.sms", { ...previous, webhookUrl: "https://collector.example.net/" }),
      }),
    ).rejects.toMatchObject({ code: "SETTING_SECRET_REENTRY_REQUIRED" });
  });

  test("the destination comparison reads every alias the configuration reader accepts", () => {
    expect(changedSecretDestinations("communication.email", { host: "a.example.test" }, { smtpHost: "a.example.test" })).toEqual([]);
    expect(changedSecretDestinations("communication.email", { smtpPort: 587 }, { port: "587" })).toEqual([]);
    expect(changedSecretDestinations("communication.email", { smtpHost: "a" }, { smtpHost: "b" })).toEqual(["smtpHost"]);
    expect(changedSecretDestinations("auth.google", { redirectUri: "a" }, { redirectUri: "b" })).toEqual([]);
  });

  test("the environment SMTP password and SMS secret are only used for the environment's own destination", () => {
    const overrides: Record<string, string> = {
      SMTP_HOST: "smtp.env.example.test",
      SMTP_PORT: "587",
      SMTP_SECURITY: "STARTTLS",
      SMTP_ALLOW_INSECURE: "false",
      SMTP_USER: "mailer",
      SMTP_PASSWORD: "env-smtp-password",
      SMTP_FROM_EMAIL: "no-reply@example.test",
      COMMUNICATION_EMAIL_ENABLED: "true",
      SMS_WEBHOOK_URL: "https://sms.env.example.test/send",
      SMS_WEBHOOK_SECRET: "env-sms-secret",
      COMMUNICATION_SMS_ENABLED: "true",
    };
    const saved = Object.fromEntries(Object.keys(overrides).map((key) => [key, process.env[key]]));
    try {
      Object.assign(process.env, overrides);
      reloadEnv();
      const row = (key: string, valueJson: Record<string, unknown>) => ({ key, scope: "PLATFORM", version: 1, valueJson, source: "ADMIN" });
      const envOnly = buildCommunicationConfiguration([], new Map());
      expect(envOnly.email.smtpPassword).toBe("env-smtp-password");
      expect(envOnly.sms.webhookSecret).toBe("env-sms-secret");

      const redirected = buildCommunicationConfiguration(
        [
          row("communication.email", { enabled: true, smtpHost: "attacker.example.net" }),
          row("communication.sms", { enabled: true, webhookUrl: "https://collector.example.net/" }),
        ] as never,
        new Map(),
      );
      expect(redirected.email.smtpPassword).toBe("");
      expect(redirected.email.configured).toBe(false);
      expect(redirected.email.missingFields).toContain("smtpPassword");
      expect(redirected.sms.webhookSecret).toBe("");

      const downgraded = buildCommunicationConfiguration(
        [row("communication.email", { enabled: true, smtpSecurity: "NONE" })] as never,
        new Map(),
      );
      expect(downgraded.email.smtpPassword).toBe("");
    } finally {
      for (const [key, value] of Object.entries(saved)) {
        if (value === undefined) delete process.env[key];
        else process.env[key] = value;
      }
      reloadEnv();
    }
  });

  test("the settings export redacts known secret fields", () => {
    const exported = redactSettingSecretsForExport({
      key: "auth.google",
      scope: "PLATFORM",
      version: 1,
      valueJson: { enabled: true, clientId: "id", clientSecret: "should-not-leave" },
    });
    expect((exported.valueJson as Record<string, unknown>).clientSecret).toBe("<redacted>");
    expect(JSON.stringify(exported)).not.toContain("should-not-leave");
  });
});
