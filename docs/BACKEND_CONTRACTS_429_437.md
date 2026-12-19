# Digest, deprecation, checkpoint and query-budget contracts (#429 #431 #436 #437)

Pure-logic modules under `backend/src/`, unit-tested independently of the DB.

## Event-stream digests (#437) — `event_digest.rs`
Canonical length-prefixed encoding, events sorted by `(ledger, tx_hash, event_index)`,
folded with SHA-256. Order-independent and reproducible across independent reads;
duplicates change the digest. `verify_range` returns `Mismatch` with ledger range, counts,
12-char digest prefixes and the first divergent ledger (replay context) — never payloads.

## Deprecated API telemetry (#431) — `deprecation_telemetry.rs`
Only registered `(route template, field)` pairs get series; everything else increments one
counter. Clients are reduced to one of 16 hash buckets (no identities stored).
`sunset_status` (Announced / Imminent ≤ 30 d / Past) and `safe_to_remove` (past sunset and
zero hits) support the documented sunset windows.

## Checkpoint export/restore (#436) — `checkpoint_snapshot.rs`
Snapshot = cursor + projection from one consistent view (`cursor == projection_ledger + 1`),
schema version, network passphrase, contract id, SHA-256 digest. `restore` validates
format, digest, schema, network, contract before returning any state.
**Recovery procedure:** (1) stop the indexer; (2) `export` from a single transaction and
store the snapshot; (3) on recovery, deploy matching schema, `restore` — any error means
do not apply; (4) resume indexing from the returned cursor; (5) verify with
`event_digest::verify_range` over the overlap.

## Query-cost budgets (#429) — `query_budget.rs`
`CostMeter` (round trips, rows, downstream calls) vs approved `BUDGETS` per route template.
Unknown routes fail closed. Handler regression tests assert `check(route, &meter)` is `Ok`;
raising a budget requires editing `BUDGETS` in review.

## Validation
Isolated crate (full backend crate does not build on current `main`): `cargo test --lib` → 23 passed.
