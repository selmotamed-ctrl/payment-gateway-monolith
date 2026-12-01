import { describe, expect, test } from "bun:test";
import { requestsFor } from "./collection";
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
