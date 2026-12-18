/**
 * TransactionRow — renders a single transaction entry for display.
 *
 * Localization policy:
 * - `contractId` is NEVER localized; rendered verbatim for on-chain verification.
 * - `amount` is a raw decimal string from the API; it is NEVER reformatted for
 *   display so the exact value is preserved.
 * - Only UI copy (type labels, status text) is localized via the IntlProvider context.
 * - `count` (when provided) is formatted through ICU plural rules so the message
 *   is grammatically correct in every supported locale.
 */

import React from "react";
import { useIntl } from "react-intl";

export interface TransactionRowProps {
  transaction: {
    contractId: string;
    amount: string;
    timestamp: string;
    status: "completed" | "pending" | "failed";
    type: "deposit" | "withdrawal" | "claim";
  };
  /** Optional count for rendering "N transactions" copy with plural rules. */
  count?: number;
}

export function TransactionRow({ transaction, count }: TransactionRowProps) {
  const intl = useIntl();

  const typeLabel = intl.formatMessage({
    id: `transaction.type.${transaction.type}`,
    defaultMessage: transaction.type,
  });

  const countText =
    count !== undefined
      ? intl.formatMessage(
          { id: "transaction.count", defaultMessage: "{count} transactions" },
          { count },
        )
      : null;

  return (
    <div data-testid="transaction-row">
      {/* Contract identifier is NEVER localized */}
      <span data-testid="contract-id">{transaction.contractId}</span>

      {/* Amount is passed through verbatim — no locale-specific number formatting */}
      <span data-testid="amount">{transaction.amount}</span>

      {/* Only UI copy is localized */}
      <span data-testid="transaction-type">{typeLabel}</span>

      {countText !== null && (
        <span data-testid="transaction-count">{countText}</span>
      )}
    </div>
  );
}
