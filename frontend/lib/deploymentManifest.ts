/**
 * Deployment-manifest verification.
 *
 * Issue #450 — Map contract errors to actionable recovery steps.
 *
 * The manifest pins the expected contract ID and network for each
 * deployment environment. `verifyContractIdentity` compares the app's
 * runtime configuration against the manifest and returns a diagnostic
 * when they differ.  Mutations must stay disabled until the check passes.
 *
 * Returning `null` means the identity is verified and mutations are safe.
 */

import type {
  ContractIdentityDiagnostic,
  ContractIdentityKind,
} from "@/lib/contractIdentity";

export type { ContractIdentityDiagnostic };

/** Shape of a versioned deployment manifest file. */
export interface DeploymentManifest {
  version: number;
  network: string;
  contractId: string;
  /** ISO-8601 timestamp of the last deployment. */
  deployedAt: string;
}

/** URL of the pinned manifest; override per environment. */
const MANIFEST_URL =
  process.env.NEXT_PUBLIC_DEPLOYMENT_MANIFEST_URL ??
  "/deployment-manifest.json";

/** Seconds before a successfully loaded manifest is considered stale. */
const MANIFEST_MAX_AGE_SECONDS = 60 * 60 * 24; // 24 hours

function isManifest(value: unknown): value is DeploymentManifest {
  if (!value || typeof value !== "object") return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.version === "number" &&
    typeof v.network === "string" &&
    typeof v.contractId === "string" &&
    typeof v.deployedAt === "string"
  );
}

function manifestDiagnostic(
  kind: ContractIdentityKind,
  message: string,
  details?: Partial<
    Pick<
      ContractIdentityDiagnostic,
      | "expectedContractId"
      | "actualContractId"
      | "expectedNetwork"
      | "actualNetwork"
    >
  >,
): ContractIdentityDiagnostic {
  return { kind, message, ...details };
}

/**
 * Load and verify the deployment manifest.
 *
 * Returns `null` when identity is confirmed.  Returns a
 * `ContractIdentityDiagnostic` for every failure case — the caller must
 * treat any non-null return as a reason to block mutations.
 */
export async function verifyContractIdentity(): Promise<ContractIdentityDiagnostic | null> {
  const configuredContractId =
    process.env.NEXT_PUBLIC_CONTRACT_ID ?? null;
  const configuredNetwork =
    process.env.NEXT_PUBLIC_STELLAR_NETWORK ?? "TESTNET";

  let manifest: DeploymentManifest;
  try {
    const res = await fetch(MANIFEST_URL, {
      cache: "no-store",
      headers: { Accept: "application/json" },
    });
    if (!res.ok) {
      return manifestDiagnostic(
        "UNAVAILABLE",
        "Deployment manifest could not be loaded. Contract identity is unverified.",
        { expectedContractId: configuredContractId, actualNetwork: configuredNetwork },
      );
    }
    const body: unknown = await res.json();
    if (!isManifest(body)) {
      return manifestDiagnostic(
        "UNAVAILABLE",
        "Deployment manifest has an unexpected format. Contract identity is unverified.",
        { expectedContractId: configuredContractId, actualNetwork: configuredNetwork },
      );
    }
    manifest = body;
  } catch {
    return manifestDiagnostic(
      "UNAVAILABLE",
      "Deployment manifest could not be loaded. Contract identity is unverified.",
      { expectedContractId: configuredContractId, actualNetwork: configuredNetwork },
    );
  }

  // Staleness check.
  const deployedAt = Date.parse(manifest.deployedAt);
  if (
    !Number.isFinite(deployedAt) ||
    Date.now() - deployedAt > MANIFEST_MAX_AGE_SECONDS * 1_000
  ) {
    return manifestDiagnostic(
      "STALE_MANIFEST",
      "The deployment manifest is older than 24 hours. Re-deploy or update the manifest before submitting transactions.",
      {
        expectedContractId: manifest.contractId,
        actualContractId: configuredContractId,
        expectedNetwork: manifest.network,
        actualNetwork: configuredNetwork,
      },
    );
  }

  // Contract-ID mismatch.
  if (
    configuredContractId &&
    manifest.contractId &&
    configuredContractId !== manifest.contractId
  ) {
    return manifestDiagnostic(
      "MISMATCH",
      `The configured contract ID does not match the pinned manifest. Expected ${manifest.contractId}, got ${configuredContractId}.`,
      {
        expectedContractId: manifest.contractId,
        actualContractId: configuredContractId,
        expectedNetwork: manifest.network,
        actualNetwork: configuredNetwork,
      },
    );
  }

  // Network mismatch.
  const normalizedConfigured = configuredNetwork.toUpperCase().replace(/\s+/g, "");
  const normalizedManifest = manifest.network.toUpperCase().replace(/\s+/g, "");
  if (normalizedConfigured !== normalizedManifest) {
    return manifestDiagnostic(
      "MISMATCH",
      `The configured network (${configuredNetwork}) does not match the deployment manifest (${manifest.network}).`,
      {
        expectedContractId: manifest.contractId,
        actualContractId: configuredContractId,
        expectedNetwork: manifest.network,
        actualNetwork: configuredNetwork,
      },
    );
  }

  return null;
}
