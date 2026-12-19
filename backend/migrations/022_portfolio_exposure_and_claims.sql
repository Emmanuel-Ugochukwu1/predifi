-- 022_portfolio_exposure_and_claims.sql
--
-- Expand-only migration supporting:
--   #261 Portfolio exposure by market and outcome
--   #262 Claimable-rewards work queue
--   #263 Claim-to-position reconciliation
--   #410 Claim expiry and unclaimed-funds disposition
--   #414 Compensation semantics for emergency cancellation
--
-- All changes are additive and backward compatible. No columns are dropped,
-- renamed, or made NOT NULL on existing tables.

BEGIN;

-- ---------------------------------------------------------------------------
-- (a) Claim reconciliation ledger
-- ---------------------------------------------------------------------------
-- One row per originating claim event. The composite primary key makes
-- ledger credits idempotent: replaying the same event (retries, reordering,
-- or re-indexing) cannot create a duplicate payout credit.
CREATE TABLE IF NOT EXISTS portfolio_claim_reconciliation (
    network             TEXT        NOT NULL,
    contract_id         TEXT        NOT NULL,
    ledger              BIGINT      NOT NULL,
    tx_hash             TEXT        NOT NULL,
    event_index         INTEGER     NOT NULL,
    user_address        TEXT        NOT NULL,

    -- Canonical market / pool identity and outcome the claim belongs to.
    market_id           TEXT,
    pool_id             TEXT,
    outcome             TEXT,

    -- Payout details.
    claim_tx_hash       TEXT,
    payout_amount       NUMERIC(38, 18),
    payout_asset        TEXT,

    -- Source event identity (canonical event key for cross-referencing).
    source_event_id     TEXT,

    -- Reconciliation lifecycle: pending -> reconciled | delayed.
    reconciliation_status TEXT NOT NULL DEFAULT 'pending'
        CHECK (reconciliation_status IN ('pending', 'reconciled', 'delayed')),

    -- Optional linkage to the originating position, when known.
    position_id         TEXT,

    -- Diagnostics for delayed reconciliation.
    reconciliation_error TEXT,
    attempts            INTEGER     NOT NULL DEFAULT 0,

    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    reconciled_at       TIMESTAMPTZ,

    CONSTRAINT portfolio_claim_reconciliation_pkey
        PRIMARY KEY (network, contract_id, ledger, tx_hash, event_index, user_address)
);

-- Idempotency guard for ledger credits keyed on the source event identity.
CREATE UNIQUE INDEX IF NOT EXISTS ux_portfolio_claim_reconciliation_source_event
    ON portfolio_claim_reconciliation (network, contract_id, source_event_id)
    WHERE source_event_id IS NOT NULL;

-- Lookup by wallet for portfolio views.
CREATE INDEX IF NOT EXISTS ix_portfolio_claim_reconciliation_user
    ON portfolio_claim_reconciliation (network, user_address, reconciliation_status);

-- Lookup by claim transaction for reconciliation from wallet activity.
CREATE INDEX IF NOT EXISTS ix_portfolio_claim_reconciliation_claim_tx
    ON portfolio_claim_reconciliation (network, claim_tx_hash)
    WHERE claim_tx_hash IS NOT NULL;

-- Lookup by canonical market/outcome for exposure aggregation.
CREATE INDEX IF NOT EXISTS ix_portfolio_claim_reconciliation_market_outcome
    ON portfolio_claim_reconciliation (network, market_id, outcome)
    WHERE market_id IS NOT NULL;

-- Work queue for pending/delayed reconciliation.
CREATE INDEX IF NOT EXISTS ix_portfolio_claim_reconciliation_status
    ON portfolio_claim_reconciliation (reconciliation_status, updated_at);

-- ---------------------------------------------------------------------------
-- (b) Supporting indexes for exposure aggregation by (pool_id, outcome)
-- ---------------------------------------------------------------------------
-- Group open positions per wallet by canonical market and outcome. The
-- `positions` relation is populated by the indexer projection, which can be
-- deployed after this migration, so the indexes are created only when it
-- already exists.
DO $$
BEGIN
    IF to_regclass('public.positions') IS NOT NULL THEN
        EXECUTE 'CREATE INDEX IF NOT EXISTS ix_positions_wallet_pool_outcome '
                'ON positions (user_address, pool_id, outcome)';

        IF EXISTS (
            SELECT 1
              FROM information_schema.columns
             WHERE table_schema = 'public'
               AND table_name = 'positions'
               AND column_name = 'closed_at'
        ) THEN
            EXECUTE 'CREATE INDEX IF NOT EXISTS ix_positions_open_wallet_pool_outcome '
                    'ON positions (user_address, pool_id, outcome) '
                    'WHERE closed_at IS NULL';
        END IF;
    END IF;
END $$;

-- Predictions grouped by pool/outcome for exposure estimates.
CREATE INDEX IF NOT EXISTS ix_predictions_pool_outcome
    ON predictions (pool_id, outcome);

CREATE INDEX IF NOT EXISTS ix_predictions_wallet_pool_outcome
    ON predictions (user_address, pool_id, outcome);

-- ---------------------------------------------------------------------------
-- (c) Claimable-rewards queue status on the existing claims table
-- ---------------------------------------------------------------------------
-- Additive columns only; defaults keep existing rows valid.
--
-- The `claims` relation is provisioned by the deployment that owns the claim
-- queue, so the changes below are guarded: they apply wherever the relation
-- exists and are skipped on databases that have not created it yet.
DO $$
BEGIN
    IF to_regclass('public.claims') IS NULL THEN
        RETURN;
    END IF;

    EXECUTE 'ALTER TABLE claims ADD COLUMN IF NOT EXISTS claim_status TEXT NOT NULL DEFAULT ''eligible''';
    EXECUTE 'ALTER TABLE claims ADD COLUMN IF NOT EXISTS simulation_error TEXT';
    EXECUTE 'ALTER TABLE claims ADD COLUMN IF NOT EXISTS estimated_amount NUMERIC(38, 18)';
    EXECUTE 'ALTER TABLE claims ADD COLUMN IF NOT EXISTS claim_tx_hash TEXT';
    EXECUTE 'ALTER TABLE claims ADD COLUMN IF NOT EXISTS last_simulated_at TIMESTAMPTZ';
    EXECUTE 'ALTER TABLE claims ADD COLUMN IF NOT EXISTS updated_at TIMESTAMPTZ NOT NULL DEFAULT now()';
    EXECUTE 'ALTER TABLE claims ADD COLUMN IF NOT EXISTS claim_deadline TIMESTAMPTZ';
    EXECUTE 'ALTER TABLE claims ADD COLUMN IF NOT EXISTS deadline_extension_count INTEGER NOT NULL DEFAULT 0';
    EXECUTE 'ALTER TABLE claims ADD COLUMN IF NOT EXISTS residual_disposition TEXT NOT NULL DEFAULT ''none''';

    -- Constrain status values without breaking existing data.
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'claims_claim_status_check'
    ) THEN
        EXECUTE 'ALTER TABLE claims ADD CONSTRAINT claims_claim_status_check '
                'CHECK (claim_status IN (''eligible'', ''ineligible'', ''simulating'', ''simulation_failed'', ''claimed''))';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'claims_residual_disposition_check'
    ) THEN
        EXECUTE 'ALTER TABLE claims ADD CONSTRAINT claims_residual_disposition_check '
                'CHECK (residual_disposition IN (''none'', ''pending'', ''swept'', ''retained''))';
    END IF;

    -- Queue lookup: eligible claims per wallet, ordered for bounded selection.
    EXECUTE 'CREATE INDEX IF NOT EXISTS ix_claims_wallet_status '
            'ON claims (user_address, claim_status)';
    EXECUTE 'CREATE INDEX IF NOT EXISTS ix_claims_status_updated '
            'ON claims (claim_status, updated_at)';
    -- Link a claim row to its reconciliation record.
    EXECUTE 'CREATE INDEX IF NOT EXISTS ix_claims_claim_tx '
            'ON claims (claim_tx_hash) WHERE claim_tx_hash IS NOT NULL';
    -- Sweep work queue: expired claims awaiting a governance disposition decision.
    EXECUTE 'CREATE INDEX IF NOT EXISTS ix_claims_expired_residual '
            'ON claims (claim_deadline, residual_disposition) '
            'WHERE claim_deadline IS NOT NULL AND residual_disposition IN (''none'', ''pending'')';
END
$$;

-- Audit trail of deadline extensions (outage windows, governance decisions).
-- Append-only: one row per approved extension.
CREATE TABLE IF NOT EXISTS claim_deadline_extensions (
    network             TEXT        NOT NULL,
    contract_id         TEXT        NOT NULL,
    claim_id            TEXT        NOT NULL,

    -- Reason category for the extension (e.g. 'outage', 'governance').
    reason              TEXT        NOT NULL,

    -- Previous and new deadlines so the effective deadline is reconstructable.
    previous_deadline   TIMESTAMPTZ,
    new_deadline        TIMESTAMPTZ NOT NULL,

    -- Governance approval reference (proposal id, tx hash, or ticket).
    approval_ref        TEXT,

    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT claim_deadline_extensions_pkey
        PRIMARY KEY (network, contract_id, claim_id, created_at)
);

CREATE INDEX IF NOT EXISTS ix_claim_deadline_extensions_claim
    ON claim_deadline_extensions (network, contract_id, claim_id);

-- ---------------------------------------------------------------------------
-- (e) Emergency-cancellation compensation records (#414)
-- ---------------------------------------------------------------------------
-- One row per participant compensation entry produced by an emergency
-- cancellation. The composite primary key makes compensation credits
-- idempotent: replaying the same cancellation event cannot double-credit.
--
-- Conservation invariant: for a given (network, contract_id, cancellation_id)
-- the sum of refund_amount + fee_amount + referral_amount across all rows
-- must equal the escrowed total recorded on the cancellation header row.
CREATE TABLE IF NOT EXISTS emergency_cancellation_compensations (
    network             TEXT        NOT NULL,
    contract_id         TEXT        NOT NULL,
    cancellation_id     TEXT        NOT NULL,
    participant_address TEXT        NOT NULL,

    -- Role of the participant in the cancelled market/pool.
    participant_role    TEXT        NOT NULL
        CHECK (participant_role IN ('staker', 'trader', 'referrer', 'treasury')),

    -- Compensation breakdown. All amounts are in the payout asset's base unit.
    refund_amount       NUMERIC(38, 18) NOT NULL DEFAULT 0,
    fee_amount          NUMERIC(38, 18) NOT NULL DEFAULT 0,
    referral_amount     NUMERIC(38, 18) NOT NULL DEFAULT 0,
    payout_asset        TEXT,

    -- Lifecycle: pending -> credited | failed.
    compensation_status TEXT        NOT NULL DEFAULT 'pending'
        CHECK (compensation_status IN ('pending', 'credited', 'failed')),

    -- Transaction that credited the compensation, when known.
    compensation_tx_hash TEXT,
    compensation_error   TEXT,

    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    credited_at         TIMESTAMPTZ,

    CONSTRAINT emergency_cancellation_compensations_pkey
        PRIMARY KEY (network, contract_id, cancellation_id, participant_address, participant_role)
);

-- Lookup by participant wallet for portfolio views.
CREATE INDEX IF NOT EXISTS ix_emergency_compensations_participant
    ON emergency_cancellation_compensations (network, participant_address, compensation_status);

-- Work queue for pending/failed compensation credits.
CREATE INDEX IF NOT EXISTS ix_emergency_compensations_status
    ON emergency_cancellation_compensations (compensation_status, updated_at);

-- Lookup by cancellation for conservation checks and reconciliation.
CREATE INDEX IF NOT EXISTS ix_emergency_compensations_cancellation
    ON emergency_cancellation_compensations (network, contract_id, cancellation_id);

-- Cancellation header row: records the escrowed total that compensation rows
-- must conserve, plus the governance decision authorizing the cancellation.
CREATE TABLE IF NOT EXISTS emergency_cancellations (
    network             TEXT        NOT NULL,
    contract_id         TEXT        NOT NULL,
    cancellation_id     TEXT        NOT NULL,

    market_id           TEXT,
    pool_id             TEXT,

    -- Total escrowed amount that must be fully conserved across compensations.
    escrowed_total      NUMERIC(38, 18) NOT NULL,
    payout_asset        TEXT,

    -- Governance approval reference authorizing the emergency cancellation.
    approval_ref        TEXT        NOT NULL,

    -- Lifecycle: pending -> compensated | failed.
    cancellation_status TEXT        NOT NULL DEFAULT 'pending'
        CHECK (cancellation_status IN ('pending', 'compensated', 'failed')),

    -- Event identity for idempotent ingestion.
    source_event_id     TEXT,

    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    compensated_at      TIMESTAMPTZ,

    CONSTRAINT emergency_cancellations_pkey
        PRIMARY KEY (network, contract_id, cancellation_id)
);

CREATE UNIQUE INDEX IF NOT EXISTS ux_emergency_cancellations_source_event
    ON emergency_cancellations (network, contract_id, source_event_id)
    WHERE source_event_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS ix_emergency_cancellations_status
    ON emergency_cancellations (cancellation_status, updated_at);

COMMIT;