import { afterEach, describe, expect, test } from "bun:test";
import {
  api,
  buildPortalHeaders,
  clearSession,
  getCsrfToken,
  getUser,
  isAuthenticated,
  logoutSession,
  setCsrfToken,
  setUser,
} from "../src/utils/api";

const createMemoryStorage = (): Storage => {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    clear: () => values.clear(),
    getItem: (key: string) => values.get(key) ?? null,
    key: (index: number) => [...values.keys()][index] ?? null,
    removeItem: (key: string) => {
      values.delete(key);
    },
    setItem: (key: string, value: string) => {
      values.set(key, String(value));
    },
  };
};

const installStorage = (memory: Storage): void => {
  Object.defineProperty(globalThis, "localStorage", { value: memory, configurable: true });
};

describe("portal cookie session CSRF and logout", () => {
  const originalFetch = globalThis.fetch;
  const originalStorage = Object.getOwnPropertyDescriptor(globalThis, "localStorage");

  afterEach(() => {
    globalThis.fetch = originalFetch;
    if (originalStorage) {
      Object.defineProperty(globalThis, "localStorage", originalStorage);
    } else {
      delete (globalThis as { localStorage?: Storage }).localStorage;
    }
  });

  test("portal headers never send a bearer token and carry X-CSRF-Token on mutations", () => {
    const post = buildPortalHeaders("POST", { "x-custom": "1" }, true, "csrf-123");
    expect(post["X-CSRF-Token"]).toBe("csrf-123");
    expect(post.authorization).toBeUndefined();
    expect(post["Idempotency-Key"]).toBeTruthy();
    expect(post["x-custom"]).toBe("1");
    for (const method of ["PUT", "PATCH", "DELETE"]) {
      expect(buildPortalHeaders(method, undefined, false, "csrf-123")["X-CSRF-Token"]).toBe("csrf-123");
    }
    // Reads never need the CSRF header and no header is added without a token.
    expect(buildPortalHeaders("GET", undefined, true, "csrf-123")["X-CSRF-Token"]).toBeUndefined();
    expect(buildPortalHeaders("POST", undefined, true, "")["X-CSRF-Token"]).toBeUndefined();
    // Explicit caller headers win over the stored token.
    expect(
      buildPortalHeaders("POST", { "x-csrf-token": "explicit" }, true, "csrf-123")["x-csrf-token"],
    ).toBe("explicit");
  });

  test("api uses the HttpOnly cookie (credentials same-origin) and sends CSRF on mutations", async () => {
    const memory = createMemoryStorage();
    installStorage(memory);
    setCsrfToken("csrf-abc");
    setUser({ username: "portal_admin", role: "FAKE_RAILS_ADMIN" });
    expect(getCsrfToken()).toBe("csrf-abc");
    expect(getUser()?.username).toBe("portal_admin");
    expect(isAuthenticated()).toBe(true);

    const calls: Array<{ url: string; init: RequestInit }> = [];
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      calls.push({ url: String(input), init: init ?? {} });
      return new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }) as typeof fetch;

    await api("/portal-api/scenarios/edfali", { method: "PUT", body: { enabled: true } });
    expect(calls).toHaveLength(1);
    expect(calls[0]!.init.credentials).toBe("same-origin");
    const headers = calls[0]!.init.headers as Record<string, string>;
    expect(headers.authorization).toBeUndefined();
    expect(headers["X-CSRF-Token"]).toBe("csrf-abc");
    expect(headers["Idempotency-Key"]).toBeTruthy();
  });

  test("logoutSession revokes the server cookie session before clearing local state", async () => {
    const memory = createMemoryStorage();
    installStorage(memory);
    setCsrfToken("session-csrf");
    setUser({ username: "portal_admin", role: "FAKE_RAILS_ADMIN" });

    const calls: Array<{ url: string; init: RequestInit }> = [];
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      calls.push({ url: String(input), init: init ?? {} });
      return new Response(JSON.stringify({ ok: true, loggedOut: true }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }) as typeof fetch;

    await logoutSession();
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url).toBe("/portal-api/auth/logout");
    expect(calls[0]!.init.method).toBe("POST");
    expect(calls[0]!.init.credentials).toBe("same-origin");
    const headers = calls[0]!.init.headers as Record<string, string>;
    expect(headers.authorization).toBeUndefined();
    expect(headers["X-CSRF-Token"]).toBe("session-csrf");
    expect(getCsrfToken()).toBe("");
    expect(getUser()).toBeNull();
    expect(isAuthenticated()).toBe(false);
  });

  test("logoutSession clears local credentials even when the API call fails", async () => {
    const memory = createMemoryStorage();
    installStorage(memory);
    memory.setItem("fake-rails-token", "legacy-token");
    setCsrfToken("stale-csrf");
    globalThis.fetch = (async () => {
      throw new Error("offline");
    }) as typeof fetch;
    await logoutSession();
    expect(getCsrfToken()).toBe("");
    expect(memory.getItem("fake-rails-token")).toBeNull();
    // Clearing an already-empty session is a no-op.
    clearSession();
    expect(getUser()).toBeNull();
    expect(isAuthenticated()).toBe(false);
  });
});
