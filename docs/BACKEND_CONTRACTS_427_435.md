# Replay, freshness and cancellation contracts (#427 #428 #430 #435)

Pure-logic modules under `backend/src/`, unit-tested independently of the DB.

## Bounded event replay (#435) — `indexer_replay.rs`
`ReplayPlan { from, to, batch, batches_per_sec }`: range ≤ 1,000,000 ledgers, batch ≤ 1,000,
rate > 0. `dry_run()` returns ledgers/batches/min duration and creates no state.
`ReplayRun` replays into an **isolated** projection, checkpointing after each acked batch;
`resume(plan, checkpoint)` continues; stale acks never rewind. `promote()` requires
completion and returns `true` only the first time (idempotent).

## Field-level freshness (#428) — `field_freshness.rs`
Per field: `checkpoint_ledger`, `age_ledgers`, `max_age_ledgers`, status
`Fresh | Stale | Unknown (no checkpoint) | ChainUnavailable`. Bounds per field in
`FIELD_BOUNDS`; `overall()` reports the worst field. Unavailable chain or a missing
checkpoint is never reported as fresh.

## Cancellation (#430) — `cancellation.rs`
`run_cancellable(class, cancel, work)` drops cancellable work when the client disconnects;
open transactions roll back on drop, so no partial writes. **Consistency exceptions**
(`MustComplete`, never cancelled): idempotency-key claims, outbox inserts, event-projection
transactions, audit appends.

## Dead-letter replay (#427) — `dlq_replay.rs`
Batch ≤ 100, actor required, idempotent per job id, dry-run preview, every entry audited.
`externally_visible`/`destructive` jobs need `confirm_risky`.

## Validation
Isolated crate (the full backend crate does not build on current `main`): `cargo test --lib` → 24 passed.
