# Backend contracts: market filters, conditional GET, audit search, backpressure

Pure-logic modules under `backend/src/`; each is unit-tested and independent of the DB.

## Market filters (#423) — `market_filter.rs`
Existing `GET /api/v1/pools` params keep their meaning (see `MARKET_FILTERS.md`).
New: `status`, `category`, `creator`, `outcome` accept comma lists (OR within a field,
AND across fields; max 5 values each, 64 chars). Total predicate terms capped at 12.
Rejected with 400: unknown/duplicate params, `outcome` with non-settled status,
`min > max`, timestamps outside 2020–2100. Times here are unix seconds.
OpenAPI example: `GET /api/v1/pools?status=active,closed&category=Sports,Crypto&end_time_min=1700000000`.

## Conditional GET (#424) — `conditional_get.rs`
Weak ETag `W/"<aud>-<version>-<freshness bucket>"` from an authoritative version
(indexed ledger / row version). Authorization is evaluated first: denied callers get
their normal 401/403, never 304. Private audiences get `Cache-Control: private` and a
validator namespace distinct from public ones; `Vary: Authorization`.

## Audit search (#425) — `audit_search.rs`
Auditor/Admin only. Filters: time range (≤ 90 d), actor, action, target. Keyset
cursor `(ts,id)`, page ≤ 100. Auditors see actor/target redacted and cannot filter on
them (no oracle); `detail` is never returned. Read-only API: no update/delete path.

## Backpressure (#426) — `backpressure.rs`
`FairScheduler` bounds in-flight work, reserves `live_reserved` slots for live indexing
that bulk work can never take, and caps pending per class (excess is rejected, memory
stays bounded). `Saturation` exposes pending/in-flight/rejected/saturated for metrics.

## Validation
Verified in an isolated crate (the full backend crate does not build on current `main`):
`cargo test --lib` → 27 passed.
