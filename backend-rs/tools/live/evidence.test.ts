import { describe, expect, test } from "bun:test";
import { requestsFor } from "./collection";
import { resolveCoreRsCommand, resolveFakeRailsCommand } from "./lib/binaries";
import { evidenceBase } from "./run";

describe("live shadow evidence base", () => {
  test("a fixture-variable URL does not throw before the request runs", () => {
    const request = requestsFor(null).find((entry) =>
      entry.url.includes("{{walletId}}"),
    );
    expect(request).toBeDefined();
    // Regression: `evidenceBase` resolved the URL with only the collection variables and threw
    // MISSING_VARIABLE: walletId, aborting the matrix after merchant.wallets.
    const evidence = evidenceBase(request!);
    expect(evidence.path).toBe(request!.url);
    expect(evidence.id).toBe(request!.id);
  });
});

describe("live smoke binary env overrides", () => {
  test("LIVE_* env names select the configured binaries", () => {
    const previousCore = process.env.LIVE_RS_CORE_BIN;
    const previousFakeRails = process.env.LIVE_FAKE_RAILS_BIN;
    process.env.LIVE_RS_CORE_BIN = "/tmp/live-core-rs";
    process.env.LIVE_FAKE_RAILS_BIN = "/tmp/live-fake-rails-rs";
    try {
      expect(resolveCoreRsCommand().command).toEqual(["/tmp/live-core-rs"]);
      expect(resolveFakeRailsCommand().command).toEqual(["/tmp/live-fake-rails-rs"]);
    } finally {
      if (previousCore === undefined) delete process.env.LIVE_RS_CORE_BIN;
      else process.env.LIVE_RS_CORE_BIN = previousCore;
      if (previousFakeRails === undefined) delete process.env.LIVE_FAKE_RAILS_BIN;
      else process.env.LIVE_FAKE_RAILS_BIN = previousFakeRails;
    }
  });
});
