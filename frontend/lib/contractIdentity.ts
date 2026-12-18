/**
 * Contract-identity types shared between the network guard and the error banner.
 *
 * Issue #450 — Map contract errors to actionable recovery steps.
 *
 * A `ContractIdentityDiagnostic` is produced when the configured contract
 * address or network does not match the pinned deployment manifest.  It is
 * surfaced through WalletErrorBanner so the user gets an actionable message
 * before any mutation is allowed.
 */

export type ContractIdentityKind =
  | "MISMATCH"
  | "UNAVAILABLE"
  | "STALE_MANIFEST";

export interface ContractIdentityDiagnostic {
  /** Machine-readable category surfaced in WalletErrorBanner headings. */
  kind: ContractIdentityKind;
  /** Human-readable explanation shown to the user. */
  message: string;
  /** Contract ID pinned in the deployment manifest (if known). */
  expectedContractId?: string | null;
  /** Contract ID the app is currently configured with (if known). */
  actualContractId?: string | null;
  /** Network name pinned in the manifest (if known). */
  expectedNetwork?: string | null;
  /** Network name the app is currently configured for (if known). */
  actualNetwork?: string | null;
}
