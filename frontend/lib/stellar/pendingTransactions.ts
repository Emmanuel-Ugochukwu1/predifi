/**
 * Pending-transaction helpers — re-exported from stellarTransactionStorage
 * so callers can import from the more discoverable `lib/stellar/` path.
 *
 * Issue #446 — Resume pending wallet transactions after browser reload.
 */
export {
  getPersistedStellarTransaction,
  setPersistedStellarTransaction,
  removePersistedStellarTransaction,
  type PersistedStellarTransaction,
  type PersistedTransactionStatus,
  type RestoredStellarTransaction,
  type RestoredTransactionStatus,
  type PersistedTransactionError,
} from "@/lib/stellarTransactionStorage";
