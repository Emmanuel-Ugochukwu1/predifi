/**
 * Tests for contract identity verification — issue #450.
 *
 * verifyContractIdentity returns null when the manifest matches the
 * configured values, and a typed diagnostic for every failure case so
 * callers can surface actionable recovery steps without unsafe retry.
 */

import { verifyContractIdentity } from "@/lib/deploymentManifest";

function jsonResponse(body: unknown, status = 200): Response {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => body,
    headers: new Headers({ "content-type": "application/json" }),
  } as unknown as Response;
}

function freshManifest(overrides?: Record<string, unknown>) {
  return {
    version: 1,
    network: "TESTNET",
    contractId: process.env.NEXT_PUBLIC_CONTRACT_ID ?? "CONTRACT_A",
    // A timestamp within the last 24 hours is never stale.
    deployedAt: new Date(Date.now() - 60_000).toISOString(),
    ...overrides,
  };
}

describe("verifyContractIdentity", () => {
  it("returns null when the manifest matches the configured values", async () => {
    const original = global.fetch;
    global.fetch = jest.fn().mockResolvedValue(
      jsonResponse(freshManifest())
    );
    try {
      const result = await verifyContractIdentity();
      expect(result).toBeNull();
    } finally {
      global.fetch = original;
    }
  });

  it("returns UNAVAILABLE when the manifest endpoint returns a non-2xx status", async () => {
    const original = global.fetch;
    global.fetch = jest.fn().mockResolvedValue(jsonResponse({}, 404));
    try {
      const result = await verifyContractIdentity();
      expect(result?.kind).toBe("UNAVAILABLE");
      expect(typeof result?.message).toBe("string");
    } finally {
      global.fetch = original;
    }
  });

  it("returns UNAVAILABLE when fetch throws (network error)", async () => {
    const original = global.fetch;
    global.fetch = jest.fn().mockRejectedValue(new Error("Failed to fetch"));
    try {
      const result = await verifyContractIdentity();
      expect(result?.kind).toBe("UNAVAILABLE");
    } finally {
      global.fetch = original;
    }
  });

  it("returns UNAVAILABLE when the manifest body has an unexpected shape", async () => {
    const original = global.fetch;
    global.fetch = jest.fn().mockResolvedValue(jsonResponse({ notAManifest: true }));
    try {
      const result = await verifyContractIdentity();
      expect(result?.kind).toBe("UNAVAILABLE");
    } finally {
      global.fetch = original;
    }
  });

  it("returns STALE_MANIFEST when the manifest is older than 24 hours", async () => {
    const original = global.fetch;
    const stalePast = new Date(Date.now() - 25 * 60 * 60 * 1000).toISOString();
    global.fetch = jest.fn().mockResolvedValue(
      jsonResponse(freshManifest({ deployedAt: stalePast }))
    );
    try {
      const result = await verifyContractIdentity();
      expect(result?.kind).toBe("STALE_MANIFEST");
    } finally {
      global.fetch = original;
    }
  });

  it("returns MISMATCH when the manifest network differs from the configured network", async () => {
    const original = global.fetch;
    global.fetch = jest.fn().mockResolvedValue(
      jsonResponse(freshManifest({ network: "PUBLIC" }))
    );
    try {
      const result = await verifyContractIdentity();
      // NEXT_PUBLIC_STELLAR_NETWORK defaults to TESTNET in the module,
      // so PUBLIC != TESTNET => MISMATCH.
      expect(result?.kind).toBe("MISMATCH");
      expect(result?.expectedNetwork).toBe("PUBLIC");
    } finally {
      global.fetch = original;
    }
  });
});
