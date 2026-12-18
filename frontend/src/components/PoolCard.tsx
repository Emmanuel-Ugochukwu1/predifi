/**
 * PoolCard — renders pool metadata for display.
 *
 * Localization policy:
 * - `contractId` and `poolId` are NEVER localized; they are always rendered
 *   verbatim so users can copy and verify them on-chain.
 * - `totalLiquidity` is a raw decimal string from the API (base units); it is
 *   NEVER modified for display — the amount is passed through unchanged.
 * - Only UI copy (status labels, relative time text) is localized via the
 *   IntlProvider context.
 */

import React from "react";
import { useIntl } from "react-intl";

export interface PoolCardProps {
  pool: {
    contractId: string;
    poolId: string;
    totalLiquidity: string;
    createdAt: string;
    status: "active" | "closed" | "resolved" | "cancelled";
  };
}

export function PoolCard({ pool }: PoolCardProps) {
  const intl = useIntl();

  const statusLabel = intl.formatMessage({
    id: `pool.status.${pool.status}`,
    defaultMessage: pool.status,
  });

  return (
    <div data-testid="pool-card">
      {/* Contract and pool identifiers are NEVER localized */}
      <span data-testid="contract-id">{pool.contractId}</span>
      <span data-testid="pool-id">{pool.poolId}</span>

      {/* Amount is passed through verbatim — no locale-specific number formatting */}
      <span data-testid="total-liquidity">{pool.totalLiquidity}</span>

      {/* Only UI copy is localized */}
      <span data-testid="pool-status">{statusLabel}</span>
    </div>
  );
}
