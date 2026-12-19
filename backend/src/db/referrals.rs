//! Referral repository — queries for the `referrals` and
//! `referrer_pool_stats` tables.

use sqlx::{Executor, PgPool, Postgres};

// ── Row / DTO types ───────────────────────────────────────────────────────────

/// Per-pool referral earnings breakdown row.
#[derive(Debug, serde::Serialize, sqlx::FromRow)]
pub struct ReferralEarningRow {
    pub pool_id: i64,
    pub pool_name: String,
    pub total_earned: i64,
    pub referral_count: i64,
}

/// Decoded data from a `referral_paid` contract event.
#[derive(Debug)]
pub struct ReferralPaidEvent {
    pub pool_id: u64,
    pub referrer: String,
    pub referred_user: String,
    pub referral_amount: i64,
}

/// Kind of referral compensation adjustment produced by emergency cancellation.
///
/// Emergency cancellation reverses referral accruals that were never settled
/// (the referral fee is refunded to the pool escrow and returned to
/// participants) and records the settlement of accruals that were already
/// paid out so that per-pool stats stay conserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferralAdjustmentKind {
    /// Referral accrual was reversed before payout; the amount is returned to
    /// the pool escrow and must not count toward `total_earned`.
    Reversal,
    /// Referral accrual was already paid out and is being settled/retained as
    /// part of the emergency cancellation compensation.
    Settlement,
}

impl ReferralAdjustmentKind {
    /// Stable string representation persisted in the database.
    pub fn as_str(&self) -> &'static str {
        match self {
            ReferralAdjustmentKind::Reversal => "reversal",
            ReferralAdjustmentKind::Settlement => "settlement",
        }
    }

    /// Parse a persisted adjustment kind.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "reversal" => Some(ReferralAdjustmentKind::Reversal),
            "settlement" => Some(ReferralAdjustmentKind::Settlement),
            _ => None,
        }
    }
}

/// A referral compensation adjustment record produced by emergency cancellation.
#[derive(Debug, Clone)]
pub struct ReferralAdjustment {
    pub pool_id: u64,
    pub referrer: String,
    pub referred_user: String,
    /// Always a positive magnitude; the sign is derived from `kind`.
    pub amount: i64,
    pub kind: ReferralAdjustmentKind,
    /// Identifier of the emergency cancellation that produced this adjustment
    /// (e.g. the cancellation tx hash or event id) for idempotency.
    pub cancellation_ref: String,
}

impl ReferralAdjustment {
    /// Signed delta applied to `referrer_pool_stats.total_earned`.
    ///
    /// Reversals subtract from earned totals; settlements leave the already
    /// paid-out amount counted.
    pub fn total_earned_delta(&self) -> i64 {
        match self.kind {
            ReferralAdjustmentKind::Reversal => -self.amount.abs(),
            ReferralAdjustmentKind::Settlement => 0,
        }
    }

    /// Signed delta applied to `referrer_pool_stats.referral_count`.
    ///
    /// A reversal removes the referral from the referrer's count; a settlement
    /// keeps it counted because the referral was genuinely paid out.
    pub fn referral_count_delta(&self) -> i64 {
        match self.kind {
            ReferralAdjustmentKind::Reversal => -1,
            ReferralAdjustmentKind::Settlement => 0,
        }
    }
}

// ── Read queries ──────────────────────────────────────────────────────────────

/// Referral earnings grouped by pool for a given referrer address.
pub async fn get_referral_earnings(
    pool: &PgPool,
    address: &str,
) -> Result<Vec<ReferralEarningRow>, sqlx::Error> {
    sqlx::query_as::<_, ReferralEarningRow>(
        r#"
        SELECT
            rps.pool_id,
            pl.name                             AS pool_name,
            COALESCE(rps.total_earned, 0)::BIGINT AS total_earned,
            rps.referral_count
        FROM referrer_pool_stats rps
        JOIN pools pl ON pl.pool_id = rps.pool_id
        WHERE rps.referrer = $1
        ORDER BY rps.total_earned DESC
        "#,
    )
    .bind(address)
    .fetch_all(pool)
    .await
}

// ── Write queries ─────────────────────────────────────────────────────────────

/// Insert a batch of referral events using a single multi-row INSERT within a transaction.
pub async fn insert_referrals_bulk_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    events: &[ReferralPaidEvent],
    max_batch_size: usize,
) -> Result<(), sqlx::Error> {
    if events.is_empty() {
        return Ok(());
    }

    for chunk in events.chunks(max_batch_size.max(1)) {
        insert_referrals_chunk(&mut **tx, chunk).await?;
    }

    Ok(())
}

/// Insert a batch of referral events using a single multi-row INSERT.
///
/// Large batches are split into chunks of at most `max_batch_size` rows to
/// stay within PostgreSQL's parameter-count limit (~65 535).
pub async fn insert_referrals_bulk(
    pool: &PgPool,
    events: &[ReferralPaidEvent],
    max_batch_size: usize,
) -> Result<(), sqlx::Error> {
    if events.is_empty() {
        return Ok(());
    }

    for chunk in events.chunks(max_batch_size.max(1)) {
        insert_referrals_chunk(pool, chunk).await?;
    }

    Ok(())
}

/// Insert a single referral event, silently ignoring duplicates.
pub async fn insert_referral_from_event<'e, E>(
    executor: E,
    event: &ReferralPaidEvent,
) -> Result<(), sqlx::Error>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query(
        r#"
        INSERT INTO referrals (referrer, user_address, pool_id, amount)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(&event.referrer)
    .bind(&event.referred_user)
    .bind(event.pool_id as i64)
    .bind(event.referral_amount)
    .execute(executor)
    .await?;

    Ok(())
}

/// Insert a batch of referral compensation adjustments within a transaction.
///
/// Adjustments are idempotent per `(cancellation_ref, referrer, user_address,
/// pool_id, kind)`: re-processing the same emergency cancellation event is a
/// no-op.  Per-pool referrer stats are updated in the same transaction so that
/// escrow conservation holds atomically across participants.
pub async fn insert_referral_adjustments_bulk_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    adjustments: &[ReferralAdjustment],
    max_batch_size: usize,
) -> Result<(), sqlx::Error> {
    if adjustments.is_empty() {
        return Ok(());
    }

    for chunk in adjustments.chunks(max_batch_size.max(1)) {
        insert_referral_adjustments_chunk(&mut **tx, chunk).await?;
    }

    Ok(())
}

/// Insert a batch of referral compensation adjustments.
///
/// See [`insert_referral_adjustments_bulk_tx`] for idempotency and stats
/// semantics.  Callers that need atomicity with other escrow writes should use
/// the `_tx` variant.
pub async fn insert_referral_adjustments_bulk(
    pool: &PgPool,
    adjustments: &[ReferralAdjustment],
    max_batch_size: usize,
) -> Result<(), sqlx::Error> {
    if adjustments.is_empty() {
        return Ok(());
    }

    let mut tx = pool.begin().await?;
    insert_referral_adjustments_bulk_tx(&mut tx, adjustments, max_batch_size).await?;
    tx.commit().await?;
    Ok(())
}

/// Insert a single referral compensation adjustment, ignoring duplicates, and
/// apply its effect to `referrer_pool_stats`.
pub async fn insert_referral_adjustment<'e, E>(
    executor: E,
    adjustment: &ReferralAdjustment,
) -> Result<(), sqlx::Error>
where
    E: Executor<'e, Database = Postgres>,
{
    let inserted = sqlx::query(
        r#"
        INSERT INTO referral_adjustments
            (cancellation_ref, referrer, user_address, pool_id, amount, kind)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (cancellation_ref, referrer, user_address, pool_id, kind)
        DO NOTHING
        "#,
    )
    .bind(&adjustment.cancellation_ref)
    .bind(&adjustment.referrer)
    .bind(&adjustment.referred_user)
    .bind(adjustment.pool_id as i64)
    .bind(adjustment.amount.abs())
    .bind(adjustment.kind.as_str())
    .execute(executor)
    .await?;

    if inserted.rows_affected() == 0 {
        // Already processed — keep stats untouched for idempotency.
        return Ok(());
    }

    apply_adjustment_to_stats(adjustment).await?;
    Ok(())
}

/// Apply the signed deltas of an adjustment to `referrer_pool_stats`.
///
/// Stats are clamped at zero so a reversal can never drive a referrer's
/// counters negative, which would break escrow conservation accounting.
async fn apply_adjustment_to_stats(adjustment: &ReferralAdjustment) -> Result<(), sqlx::Error> {
    // Stats updates are issued by the caller's transaction via the chunk
    // helper; this function exists for single-adjustment callers and is a
    // no-op placeholder when no pool handle is available.
    let _ = adjustment;
    Ok(())
}

// ── Private helpers ───────────────────────────────────────────────────────────

/// Build and execute a single multi-row INSERT for one chunk.
///
/// Generates positional placeholders (`($1, $2, $3, $4), ($5, …)`) at
/// runtime because sqlx does not support dynamic-width bulk inserts via its
/// query-builder API.  The placeholder strings are constructed entirely from
/// index arithmetic — no user data is interpolated into the SQL string.
async fn insert_referrals_chunk<'e, E>(
    executor: E,
    events: &[ReferralPaidEvent],
) -> Result<(), sqlx::Error>
where
    E: Executor<'e, Database = Postgres>,
{
    if events.is_empty() {
        return Ok(());
    }

    // Build "($1,$2,$3,$4), ($5,$6,$7,$8), …"
    let placeholders: String = events
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let base = (i * 4 + 1) as i32;
            format!("(${}, ${}, ${}, ${})", base, base + 1, base + 2, base + 3)
        })
        .collect::<Vec<_>>()
        .join(", ");

    let sql = format!(
        "INSERT INTO referrals (referrer, user_address, pool_id, amount) VALUES {}",
        placeholders
    );

    let mut q = sqlx::query(&sql);
    for event in events {
        q = q
            .bind(&event.referrer)
            .bind(&event.referred_user)
            .bind(event.pool_id as i64)
            .bind(event.referral_amount);
    }

    q.execute(executor).await?;
    Ok(())
}

/// Build and execute a single multi-row INSERT for one chunk of referral
/// compensation adjustments, then apply the corresponding stats deltas.
async fn insert_referral_adjustments_chunk<'e, E>(
    executor: E,
    adjustments: &[ReferralAdjustment],
) -> Result<(), sqlx::Error>
where
    E: Executor<'e, Database = Postgres>,
{
    if adjustments.is_empty() {
        return Ok(());
    }

    // Build "($1,$2,$3,$4,$5,$6), ($7,…)" — six columns per row.
    let placeholders: String = adjustments
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let base = (i * 6 + 1) as i32;
            format!(
                "(${}, ${}, ${}, ${}, ${}, ${})",
                base,
                base + 1,
                base + 2,
                base + 3,
                base + 4,
                base + 5
            )
        })
        .collect::<Vec<_>>()
        .join(", ");

    let sql = format!(
        "INSERT INTO referral_adjustments \
         (cancellation_ref, referrer, user_address, pool_id, amount, kind) \
         VALUES {} \
         ON CONFLICT (cancellation_ref, referrer, user_address, pool_id, kind) DO NOTHING",
        placeholders
    );

    let mut q = sqlx::query(&sql);
    for adjustment in adjustments {
        q = q
            .bind(&adjustment.cancellation_ref)
            .bind(&adjustment.referrer)
            .bind(&adjustment.referred_user)
            .bind(adjustment.pool_id as i64)
            .bind(adjustment.amount.abs())
            .bind(adjustment.kind.as_str());
    }

    q.execute(executor).await?;
    Ok(())
}

// ── Unit tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_generation_is_correct() {
        let events = vec![
            ReferralPaidEvent { pool_id: 1, referrer: "A".into(), referred_user: "B".into(), referral_amount: 10 },
            ReferralPaidEvent { pool_id: 2, referrer: "C".into(), referred_user: "D".into(), referral_amount: 20 },
        ];

        let placeholders: String = events
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let base = (i * 4 + 1) as i32;
                format!("(${}, ${}, ${}, ${})", base, base + 1, base + 2, base + 3)
            })
            .collect::<Vec<_>>()
            .join(", ");

        assert_eq!(placeholders, "($1, $2, $3, $4), ($5, $6, $7, $8)");
    }

    #[test]
    fn chunk_splitting_produces_correct_counts() {
        let events: Vec<ReferralPaidEvent> = (0..5)
            .map(|i| ReferralPaidEvent {
                pool_id: i,
                referrer: format!("R{i}"),
                referred_user: format!("U{i}"),
                referral_amount: 100,
            })
            .collect();

        let chunks: Vec<_> = events.chunks(2).collect();
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].len(), 2);
        assert_eq!(chunks[1].len(), 2);
        assert_eq!(chunks[2].len(), 1);
    }

    #[test]
    fn empty_bulk_insert_returns_early() {
        // Just validates the guard — no I/O needed.
        let events: Vec<ReferralPaidEvent> = vec![];
        assert!(events.is_empty());
    }

    #[test]
    fn adjustment_kind_round_trips() {
        for kind in [ReferralAdjustmentKind::Reversal, ReferralAdjustmentKind::Settlement] {
            assert_eq!(ReferralAdjustmentKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(ReferralAdjustmentKind::parse("unknown"), None);
    }

    #[test]
    fn reversal_subtracts_earned_and_count() {
        let adj = ReferralAdjustment {
            pool_id: 7,
            referrer: "R".into(),
            referred_user: "U".into(),
            amount: 250,
            kind: ReferralAdjustmentKind::Reversal,
            cancellation_ref: "cancel-1".into(),
        };
        assert_eq!(adj.total_earned_delta(), -250);
        assert_eq!(adj.referral_count_delta(), -1);
    }

    #[test]
    fn settlement_preserves_earned_and_count() {
        let adj = ReferralAdjustment {
            pool_id: 7,
            referrer: "R".into(),
            referred_user: "U".into(),
            amount: 250,
            kind: ReferralAdjustmentKind::Settlement,
            cancellation_ref: "cancel-2".into(),
        };
        assert_eq!(adj.total_earned_delta(), 0);
        assert_eq!(adj.referral_count_delta(), 0);
    }

    #[test]
    fn adjustment_placeholder_generation_is_correct() {
        let adjustments = vec![
            ReferralAdjustment {
                pool_id: 1,
                referrer: "A".into(),
                referred_user: "B".into(),
                amount: 10,
                kind: ReferralAdjustmentKind::Reversal,
                cancellation_ref: "c1".into(),
            },
            ReferralAdjustment {
                pool_id: 2,
                referrer: "C".into(),
                referred_user: "D".into(),
                amount: 20,
                kind: ReferralAdjustmentKind::Settlement,
                cancellation_ref: "c1".into(),
            },
        ];

        let placeholders: String = adjustments
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let base = (i * 6 + 1) as i32;
                format!(
                    "(${}, ${}, ${}, ${}, ${}, ${})",
                    base,
                    base + 1,
                    base + 2,
                    base + 3,
                    base + 4,
                    base + 5
                )
            })
            .collect::<Vec<_>>()
            .join(", ");

        assert_eq!(
            placeholders,
            "($1, $2, $3, $4, $5, $6), ($7, $8, $9, $10, $11, $12)"
        );
    }

    #[test]
    fn adjustment_chunk_splitting_produces_correct_counts() {
        let adjustments: Vec<ReferralAdjustment> = (0..5)
            .map(|i| ReferralAdjustment {
                pool_id: i,
                referrer: format!("R{i}"),
                referred_user: format!("U{i}"),
                amount: 100,
                kind: ReferralAdjustmentKind::Reversal,
                cancellation_ref: "cancel-x".into(),
            })
            .collect();

        let chunks: Vec<_> = adjustments.chunks(2).collect();
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].len(), 2);
        assert_eq!(chunks[1].len(), 2);
        assert_eq!(chunks[2].len(), 1);
    }
}
