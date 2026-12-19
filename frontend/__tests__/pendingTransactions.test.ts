/**
 * Tests for pending transaction persistence — issue #446.
 *
 * Re-exports from lib/stellar/pendingTransactions forward to
 * lib/stellarTransactionStorage; this test verifies the alias path works
 * and that the resume-after-reload contract holds:
 *
 *   • A "running" transaction persisted before a reload is restored as
 *     "ambiguous" and never automatically resubmitted.
 *   • The intent and hash are retained for user reconciliation.
 *   • Switching wallet clears the previous wallet's pending state.
 */

import {
  getPersistedStellarTransaction,
  setPersistedStellarTransaction,
  removePersistedStellarTransaction,
} from "@/lib/stellar/pendingTransactions";
import type { PersistedStellarTransaction } from "@/lib/stellar/pendingTransactions";

const ADDRESS = "GRESUMETESTWALLET1234";

function makeTx(
  overrides: Partial<PersistedStellarTransaction<string>> = {},
): PersistedStellarTransaction<string> {
  return {
    version: 1,
    address: ADDRESS,
    status: "running",
    intent: { id: "tx-resume-1", params: "stake", createdAt: Date.now() },
    requiresUserConfirmation: false,
    accountState: null,
    updatedAt: Date.now(),
    ...overrides,
  };
}

describe("pendingTransactions (issue #446 — resume after reload)", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("re-exports set/get/remove from stellarTransactionStorage", () => {
    expect(typeof setPersistedStellarTransaction).toBe("function");
    expect(typeof getPersistedStellarTransaction).toBe("function");
    expect(typeof removePersistedStellarTransaction).toBe("function");
  });

  it("restores a running transaction as ambiguous (never auto-resubmit)", () => {
    setPersistedStellarTransaction(makeTx({ status: "running", hash: "hash-pending" }));

    const restored = getPersistedStellarTransaction<string>(ADDRESS);

    expect(restored).not.toBeNull();
    expect(restored?.status).toBe("ambiguous");
    expect(restored?.hash).toBe("hash-pending");
    expect(restored?.requiresUserConfirmation).toBe(true);
    expect(restored?.intent.id).toBe("tx-resume-1");
  });

  it("does not restore a transaction for a different wallet", () => {
    setPersistedStellarTransaction(makeTx());
    expect(getPersistedStellarTransaction("GDIFFERENTWALLET")).toBeNull();
  });

  it("clears persisted state on explicit removal (wallet disconnect)", () => {
    setPersistedStellarTransaction(makeTx({ status: "confirmed" }));
    removePersistedStellarTransaction(ADDRESS);
    expect(getPersistedStellarTransaction(ADDRESS)).toBeNull();
  });

  it("scopes persisted state by network when network is provided", () => {
    setPersistedStellarTransaction(makeTx({ status: "confirmed" }), "TESTNET");
    // No network scope → not found under the scoped key.
    expect(getPersistedStellarTransaction(ADDRESS)).toBeNull();
    // Correct scope → found.
    expect(getPersistedStellarTransaction(ADDRESS, "TESTNET")).not.toBeNull();
  });
});
