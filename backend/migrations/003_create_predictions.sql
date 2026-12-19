-- Migration: create predictions table
--
-- Indexes individual user predictions (stakes) from the Stellar/Soroban PrediFi contract.
-- Each row represents one user's stake on an outcome within a pool.

CREATE TABLE IF NOT EXISTS predictions (
    id           BIGSERIAL    PRIMARY KEY,
    pool_id      BIGINT       NOT NULL REFERENCES pools (pool_id) ON DELETE RESTRICT,
    user_address VARCHAR(56)  NOT NULL,
    outcome      INTEGER      NOT NULL,
    amount       BIGINT       NOT NULL DEFAULT 0,
    created_at   TIMESTAMPTZ  NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_predictions_pool_id      ON predictions (pool_id);
CREATE INDEX IF NOT EXISTS idx_predictions_user_address ON predictions (user_address);

-- ---------------------------------------------------------------------------
-- #409: Stable semantic identifiers for market outcomes
-- ---------------------------------------------------------------------------
-- Outcome identity is decoupled from positional indexes. `outcome_id` is a
-- canonical, stable identifier (e.g. a content-derived hash) that survives
-- outcome reordering and pool re-indexing. It is added nullable first so the
-- migration is safe for existing rows, then backfilled deterministically from
-- the legacy positional `outcome` index, and finally constrained to be unique
-- per pool.

ALTER TABLE pools
    ADD COLUMN IF NOT EXISTS outcome_id TEXT;

ALTER TABLE predictions
    ADD COLUMN IF NOT EXISTS outcome_id TEXT;

-- Backfill pools.outcome_id deterministically from the legacy positional index.
-- The canonical encoding is `outcome:<pool_id>:<outcome_index>`; this is
-- reproducible and collision-free for existing data.
UPDATE pools
   SET outcome_id = 'outcome:' || pool_id::TEXT || ':' || outcome::TEXT
 WHERE outcome_id IS NULL;

-- Backfill predictions.outcome_id from the legacy positional index, matching
-- the same canonical encoding used for pools.
UPDATE predictions
   SET outcome_id = 'outcome:' || pool_id::TEXT || ':' || outcome::TEXT
 WHERE outcome_id IS NULL;

-- Enforce uniqueness of the semantic identifier within each pool. Guarded so
-- the migration remains idempotent when re-run.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
          FROM pg_constraint
         WHERE conname = 'uq_predictions_pool_outcome_id'
    ) THEN
        ALTER TABLE predictions
            ADD CONSTRAINT uq_predictions_pool_outcome_id
            UNIQUE (pool_id, outcome_id);
    END IF;
END $$;

CREATE INDEX IF NOT EXISTS idx_predictions_outcome_id ON predictions (outcome_id);

-- ---------------------------------------------------------------------------
-- #410: Claim expiry and unclaimed-funds disposition
-- ---------------------------------------------------------------------------
-- `claim_deadline` is the safe deadline by which winners must claim.
-- `claim_deadline_extended_at` records any outage-driven extension.
-- `residual_swept_at` records when unclaimed residual funds were dispositioned
-- per the governance-approved conservation rule.

ALTER TABLE pools
    ADD COLUMN IF NOT EXISTS claim_deadline TIMESTAMPTZ;

ALTER TABLE pools
    ADD COLUMN IF NOT EXISTS claim_deadline_extended_at TIMESTAMPTZ;

ALTER TABLE pools
    ADD COLUMN IF NOT EXISTS residual_swept_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_pools_claim_deadline ON pools (claim_deadline);