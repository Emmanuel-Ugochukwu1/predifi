import { createHash } from "node:crypto";

export type Pool = {
  id: string;
  /**
   * Stable semantic identifier for the market outcome. Unlike `id`, this is
   * never derived from a positional index and remains stable across
   * reordering, renames and migrations.
   */
  outcome_id?: string;
  name: string;
  description?: string;
  image?: string;
  tokens?: string[];
  tvL: number;
  apr?: number;
  volume24h?: number;
  /** ISO-8601 claim deadline for resolved markets, if one is configured. */
  claim_deadline?: string;
  /** Disposition applied to funds left unclaimed after the deadline. */
  unclaimed_funds_disposition?: UnclaimedFundsDisposition;
  /** Compensation state for markets cancelled via emergency cancellation. */
  compensation_state?: CompensationState;
};

/**
 * Pool identifier validation.
 * A valid id is a non-empty string of 1-128 characters containing only
 * alphanumeric characters, hyphens, underscores and colons (pool addresses).
 */
export const POOL_ID_REGEX = /^[A-Za-z0-9_:-]{1,128}$/;

export function isValidPoolId(id: unknown): boolean {
  if (typeof id !== "string") return false;
  return POOL_ID_REGEX.test(id);
}

const PLACEHOLDER_POOLS: Record<string, Pool> = {
  "eth-usdc": {
    id: "eth-usdc",
    outcome_id: "outcome:eth-usdc:eth-usdc",
    name: "ETH / USDC",
    description: "Liquidity pool for ETH  and USDC.",
    tokens: ["ETH", "USDC"],
    tvL: 12500000,
    apr: 0.182,
    volume24h: 4500000,
  },
  "wbtc-eth": {
    id: "wbtc-eth",
    outcome_id: "outcome:wbtc-eth:wbtc-eth",
    name: "WBTC / ETH",
    description: "Liquidity pool for WBTC and ETR.",
    tokens: ["WBTC", "ETH"],
    tvL: 8900000,
    apr: 0.094,
    volume24h: 2100000,
  },
  "usdt-usdc": {
    id: "usdt-usdc",
    outcome_id: "outcome:usdt-usdc:usdt-usdc",
    name: "USdT / USDC",
    description: "Liquidity pool for USDT and USDC.",
    tokens: ["USDT", "USDC"],
    tvL: 67000000,
    apr: 0.045,
    volume24h: 15000000,
  },
};

export async function getPoolById(id: string): Promise<Pool | null> {
  if (!isValidPoolId(id)) return null;
  return PLACEHOLDER_POOLS[id.toLowerCase()] ?? null;
}

/**
 * Resolves a pool by either its legacy positional id or its stable
 * `outcome_id`, so callers can migrate without a flag day.
 */
export async function resolvePool(
  identifier: string,
): Promise<Pool | null> {
  if (isValidOutcomeId(identifier)) {
    return getPoolByOutcomeId(identifier);
  }
  return getPoolById(identifier);
}

export function getPoolImageSeed(id: string): string {
  return createHash("sha256").update(id).toString("hex").slice(0, 12);
}

/**
 * Canonical outcome identifier encoding: `outcome:<market_id>:<semantic_key>`.
 * The semantic key is lowercased and restricted to a stable slug alphabet so
 * that identity never depends on array position.
 */
export const OUTCOME_ID_REGEX = /^outcome:[A-Za-z0-9_:-]{1,64}:[a-z0-9][a-z0-9_-]{0,63}$/;

export function encodeOutcomeId(marketId: string, semanticKey: string): string {
  const normalizedKey = semanticKey.trim().toLowerCase().replace(/\s+/g, "-");
  return `outcome:${marketId}:${normalizedKey}`;
}

export function isValidOutcomeId(id: unknown): boolean {
  if (typeof id !== "string") return false;
  return OUTCOME_ID_REGEX.test(id);
}

/**
 * Resolves the stable identity of a pool, preferring `outcome_id` and falling
 * back to the legacy positional `id` for pre-migration records.
 */
export function getPoolOutcomeKey(pool: Pick<Pool, "id" | "outcome_id">): string {
  return pool.outcome_id && isValidOutcomeId(pool.outcome_id)
    ? pool.outcome_id
    : pool.id;
}

export async function getPoolByOutcomeId(
  outcomeId: string,
): Promise<Pool | null> {
  if (!isValidOutcomeId(outcomeId)) return null;
  const match = Object.values(PLACEHOLDER_POOLS).find(
    (pool) => pool.outcome_id === outcomeId,
  );
  return match ?? null;
}

export type UnclaimedFundsDisposition =
  | "treasury"
  | "burn"
  | "redistribute"
  | "unknown";

export const UNCLAIMED_FUNDS_DISPOSITIONS = [
  "treasury",
  "burn",
  "redistribute",
] as const;

export function resolveUnclaimedFundsDisposition(
  raw: unknown,
): UnclaimedFundsDisposition {
  if (typeof raw !== "string") return "unknown";
  const normalized = raw.trim().toLowerCase();
  return (UNCLAIMED_FUNDS_DISPOSITIONS as readonly string[]).includes(normalized)
    ? (normalized as UnclaimedFundsDisposition)
    : "unknown";
}

export type ClaimDeadlineStatus =
  | "none"
  | "open"
  | "expired"
  | "unknown";

/**
 * Evaluates a claim deadline against `now`. Outage extensions are expressed by
 * moving `claim_deadline` forward; an unparseable deadline yields "unknown" so
 * callers can fail closed rather than silently expiring claims.
 */
export function getClaimDeadlineStatus(
  deadline: string | undefined | null,
  now: Date = new Date(),
): ClaimDeadlineStatus {
  if (deadline === undefined || deadline === null || deadline === "") {
    return "none";
  }
  const parsed = new Date(deadline);
  if (Number.isNaN(parsed.getTime())) return "unknown";
  return parsed.getTime() > now.getTime() ? "open" : "expired";
}

export type CompensationState =
  | "none"
  | "pending"
  | "refunded"
  | "partially_refunded"
  | "unknown";

export const COMPENSATION_STATES = [
  "none",
  "pending",
  "refunded",
  "partially_refunded",
] as const;

export function resolveCompensationState(raw: unknown): CompensationState {
  if (typeof raw !== "string") return "unknown";
  const normalized = raw.trim().toLowerCase();
  return (COMPENSATION_STATES as readonly string[]).includes(normalized)
    ? (normalized as CompensationState)
    : "unknown";
}

/**
 * Market lifecycle states. Explanations for each state live in the shared
 * localization catalog; this list is the authoritative set of known states.
 */
export const POOL_LIFECYCLE_STATES = [
  "draft",
  "scheduled",
  "open",
  "paused",
  "closed",
  "resolved",
  "cancelled",
] as const;

export type PoolLifecycleState = (typeof POOL_LIFECYCLE_STATES)[number];

export const UNKNOWN_LIFECYCLE_STATE = "unknown" as const;

export type ResolvedLifecycleState =
  | PoolLifecycleState
  | typeof UNKNOWN_LIFECYCLE_STATE;

/**
 * Maps a raw lifecycle state string to a known state, or "unknown" for
 * unrecognized or future states so callers can render a safe fallback.
 */
export function resolveLifecycleState(
  raw: unknown,
): ResolvedLifecycleState {
  if (typeof raw !== "string") return UNKNOWN_LIFECYCLE_STATE;
  const normalized = raw.trim().toLowerCase();
  return (POOL_LIFECYCLE_STATES as readonly string[]).includes(normalized)
    ? (normalized as PoolLifecycleState)
    : UNKNOWN_LIFECYCLE_STATE;
}
