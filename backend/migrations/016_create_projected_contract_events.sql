-- migration-phase: expand
-- compatible-app-versions: previous and current release; adds a new table and a unique index the previous release's ON CONFLICT clause already expects.
--
-- Canonical deduplication keys for indexed contract events (#45).
--
-- A contract event is uniquely identified on-chain by its network, emitting
-- contract, ledger, transaction, and position within that transaction. The
-- event projector inserts the key in the same transaction as the domain writes
-- and skips the projection when the key already exists, so retries and
-- overlapping listener windows never duplicate pools, predictions, or
-- notifications.
--
-- Outcome identity (#409): market outcomes are identified by a stable semantic
-- `outcome_id` rather than a positional index. The projector records the
-- semantic identifier alongside the event so downstream projections never
-- depend on array ordering.
--
-- Additional projected event types:
--   * claim_deadline_set          (#410) safe claim deadline announced
--   * claim_outage_extension      (#410) deadline extended for an outage
--   * residual_funds_swept        (#410) unclaimed residual funds disposition
--   * emergency_cancel_compensation (#414) per-participant compensation
--   * capability_registry_published (#416) versioned capability registry

CREATE TABLE IF NOT EXISTS projected_contract_events (
    network      TEXT        NOT NULL,
    contract_id  TEXT        NOT NULL,
    ledger       BIGINT      NOT NULL CHECK (ledger >= 0),
    tx_hash      TEXT        NOT NULL,
    event_index  INTEGER     NOT NULL CHECK (event_index >= 0),
    event_type   TEXT        NOT NULL,
    outcome_id   TEXT,
    projected_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (network, contract_id, ledger, tx_hash, event_index),
    CONSTRAINT projected_contract_events_event_type_check CHECK (
        event_type IN (
            'pool_created',
            'pool_resolved',
            'prediction_placed',
            'claim_deadline_set',
            'claim_outage_extension',
            'residual_funds_swept',
            'emergency_cancel_compensation',
            'capability_registry_published'
        )
    ),
    CONSTRAINT projected_contract_events_outcome_id_check CHECK (
        outcome_id IS NULL OR length(btrim(outcome_id)) > 0
    )
);

-- Stable semantic outcome identifiers are unique per emitting contract so a
-- replayed or re-indexed event can never bind to a different outcome.
CREATE UNIQUE INDEX IF NOT EXISTS idx_projected_contract_events_outcome_id
    ON projected_contract_events (network, contract_id, outcome_id)
    WHERE outcome_id IS NOT NULL;

-- `notifications::enqueue_notification` uses
-- `ON CONFLICT (user_address, pool_id, notif_type)`, which requires a matching
-- unique index; this also caps the outbox at one intent per user/pool/type.
CREATE UNIQUE INDEX IF NOT EXISTS idx_notification_outbox_dedupe
    ON notification_outbox (user_address, pool_id, notif_type);