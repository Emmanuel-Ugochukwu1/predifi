use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Exposure by market & outcome (#261)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct PortfolioExposureRow {
    pub pool_id: Uuid,
    pub market_id: Option<Uuid>,
    pub market_name: Option<String>,
    pub outcome: String,
    pub amount: i64,
    pub share: f64,
    pub kind: String,
    pub price_available: bool,
    pub estimate_unavailable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioExposure {
    pub total: i64,
    pub rows: Vec<PortfolioExposureRow>,
}

/// Aggregate open positions by canonical market (`pool_id`) and outcome.
///
/// - Closed markets are excluded from open exposure.
/// - Each row carries its share of the indexed portfolio total.
/// - Rows are tagged `estimate` (open, priced) or `claimable` (settled/claimable).
/// - Missing price data sets `price_available = false` and `estimate_unavailable = true`.
pub async fn get_portfolio_exposure(
    pool: &PgPool,
    wallet: &str,
) -> Result<PortfolioExposure, sqlx::Error> {
    #[derive(FromRow)]
    struct RawRow {
        pool_id: Uuid,
        market_id: Option<Uuid>,
        market_name: Option<String>,
        outcome: String,
        amount: i64,
        kind: String,
        price_available: bool,
    }

    let raw = sqlx::query_as::<_, RawRow>(
        r#"
        SELECT
            p.pool_id AS pool_id,
            p.market_id AS market_id,
            m.name AS market_name,
            p.outcome AS outcome,
            SUM(p.amount)::BIGINT AS amount,
            CASE
                WHEN m.status IN ('settled', 'resolved', 'closed') THEN 'claimable'
                ELSE 'estimate'
            END AS kind,
            (m.price IS NOT NULL) AS price_available
        FROM portfolio_positions p
        LEFT JOIN markets m ON m.id = p.market_id
        WHERE p.wallet = $1
          AND p.amount > 0
          AND (m.status IS NULL OR m.status NOT IN ('closed'))
        GROUP BY p.pool_id, p.market_id, m.name, p.outcome, m.status, m.price
        ORDER BY amount DESC
        "#,
    )
    .bind(wallet)
    .fetch_all(pool)
    .await?;

    let total: i64 = raw.iter().map(|r| r.amount).sum();

    let rows = raw
        .into_iter()
        .map(|r| {
            let share = if total > 0 {
                r.amount as f64 / total as f64
            } else {
                0.0
            };
            let estimate_unavailable = r.kind == "estimate" && !r.price_available;
            PortfolioExposureRow {
                pool_id: r.pool_id,
                market_id: r.market_id,
                market_name: r.market_name,
                outcome: r.outcome,
                amount: r.amount,
                share,
                kind: r.kind,
                price_available: r.price_available,
                estimate_unavailable,
            }
        })
        .collect();

    Ok(PortfolioExposure { total, rows })
}

// ---------------------------------------------------------------------------
// Claimable rewards work queue (#262)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ClaimableReward {
    pub claim_id: Uuid,
    pub pool_id: Uuid,
    pub market_id: Option<Uuid>,
    pub market_name: Option<String>,
    pub outcome: Option<String>,
    pub estimated_amount: i64,
    pub status: String,
    pub tx_link: Option<String>,
    pub simulation_error: Option<String>,
}

/// List eligible claims for a wallet with bounded selection and cursor pagination.
pub async fn list_claimable_rewards(
    pool: &PgPool,
    wallet: &str,
    limit: i64,
    cursor: Option<Uuid>,
) -> Result<Vec<ClaimableReward>, sqlx::Error> {
    let limit = limit.clamp(1, 200);

    sqlx::query_as::<_, ClaimableReward>(
        r#"
        SELECT
            c.id AS claim_id,
            c.pool_id AS pool_id,
            c.market_id AS market_id,
            m.name AS market_name,
            c.outcome AS outcome,
            c.estimated_amount AS estimated_amount,
            c.status AS status,
            c.tx_link AS tx_link,
            c.simulation_error AS simulation_error
        FROM portfolio_claims c
        LEFT JOIN markets m ON m.id = c.market_id
        WHERE c.wallet = $1
          AND c.status IN ('eligible', 'simulation_failed', 'pending')
          AND ($2::uuid IS NULL OR c.id > $2)
        ORDER BY c.id ASC
        LIMIT $3
        "#,
    )
    .bind(wallet)
    .bind(cursor)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// Record a simulation failure without marking the claim complete.
pub async fn record_claim_simulation_failure(
    pool: &PgPool,
    claim_id: Uuid,
    error: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        UPDATE portfolio_claims
        SET status = 'simulation_failed',
            simulation_error = $2,
            updated_at = NOW()
        WHERE id = $1
          AND status <> 'complete'
        "#,
    )
    .bind(claim_id)
    .bind(error)
    .execute(pool)
    .await?;

    Ok(())
}

// ---------------------------------------------------------------------------
// Claim expiry & unclaimed-funds disposition (#410)
// ---------------------------------------------------------------------------

/// Governance-approved disposition for funds left unclaimed after the claim
/// deadline (plus any outage extensions) has elapsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnclaimedFundsDisposition {
    /// Return residual funds to the pool's liquidity providers.
    ReturnToPool,
    /// Transfer residual funds to the protocol treasury.
    Treasury,
    /// Burn residual funds permanently.
    Burn,
}

impl UnclaimedFundsDisposition {
    pub fn as_str(&self) -> &'static str {
        match self {
            UnclaimedFundsDisposition::ReturnToPool => "return_to_pool",
            UnclaimedFundsDisposition::Treasury => "treasury",
            UnclaimedFundsDisposition::Burn => "burn",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "return_to_pool" => Some(UnclaimedFundsDisposition::ReturnToPool),
            "treasury" => Some(UnclaimedFundsDisposition::Treasury),
            "burn" => Some(UnclaimedFundsDisposition::Burn),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ClaimDeadlineState {
    pub claim_id: Uuid,
    pub pool_id: Uuid,
    pub market_id: Option<Uuid>,
    pub outcome: Option<String>,
    pub estimated_amount: i64,
    pub status: String,
    /// Base claim deadline (UTC). `None` when the market has no deadline set.
    pub claim_deadline: Option<chrono::DateTime<chrono::Utc>>,
    /// Total outage extension applied to the deadline, in seconds.
    pub extension_seconds: i64,
    /// Effective deadline = `claim_deadline + extension_seconds`.
    pub effective_deadline: Option<chrono::DateTime<chrono::Utc>>,
    /// Governance-approved disposition once the effective deadline passes.
    pub disposition: Option<String>,
    /// Whether the claim is past its effective deadline and still unclaimed.
    pub expired: bool,
}

/// Return the claim deadline state for a claim, including outage extensions
/// and whether the claim has expired.
pub async fn get_claim_deadline_state(
    pool: &PgPool,
    claim_id: Uuid,
) -> Result<Option<ClaimDeadlineState>, sqlx::Error> {
    #[derive(FromRow)]
    struct Row {
        claim_id: Uuid,
        pool_id: Uuid,
        market_id: Option<Uuid>,
        outcome: Option<String>,
        estimated_amount: i64,
        status: String,
        claim_deadline: Option<chrono::DateTime<chrono::Utc>>,
        extension_seconds: Option<i64>,
        disposition: Option<String>,
    }

    let row = sqlx::query_as::<_, Row>(
        r#"
        SELECT
            c.id AS claim_id,
            c.pool_id AS pool_id,
            c.market_id AS market_id,
            c.outcome AS outcome,
            c.estimated_amount AS estimated_amount,
            c.status AS status,
            c.claim_deadline AS claim_deadline,
            COALESCE(c.extension_seconds, 0) AS extension_seconds,
            c.unclaimed_disposition AS disposition
        FROM portfolio_claims c
        WHERE c.id = $1
        "#,
    )
    .bind(claim_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let extension_seconds = row.extension_seconds.unwrap_or(0);
    let effective_deadline = row
        .claim_deadline
        .map(|d| d + chrono::Duration::seconds(extension_seconds));
    let now = chrono::Utc::now();
    let expired = matches!(effective_deadline, Some(d) if d <= now)
        && !matches!(row.status.as_str(), "complete" | "swept");

    Ok(Some(ClaimDeadlineState {
        claim_id: row.claim_id,
        pool_id: row.pool_id,
        market_id: row.market_id,
        outcome: row.outcome,
        estimated_amount: row.estimated_amount,
        status: row.status,
        claim_deadline: row.claim_deadline,
        extension_seconds,
        effective_deadline,
        disposition: row.disposition,
        expired,
    }))
}

/// Extend a claim deadline to cover an outage window. Extensions are additive
/// and idempotent per `extension_id` so repeated outage reports never
/// double-extend the deadline.
pub async fn extend_claim_deadline(
    pool: &PgPool,
    claim_id: Uuid,
    extension_seconds: i64,
    extension_id: &str,
    reason: &str,
) -> Result<Option<ClaimDeadlineState>, sqlx::Error> {
    if extension_seconds <= 0 {
        return get_claim_deadline_state(pool, claim_id).await;
    }

    let inserted = sqlx::query(
        r#"
        INSERT INTO portfolio_claim_deadline_extensions
            (id, claim_id, extension_seconds, extension_id, reason, created_at)
        VALUES ($1, $2, $3, $4, $5, NOW())
        ON CONFLICT (extension_id) DO NOTHING
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(claim_id)
    .bind(extension_seconds)
    .bind(extension_id)
    .bind(reason)
    .execute(pool)
    .await?
    .rows_affected();

    if inserted > 0 {
        sqlx::query(
            r#"
            UPDATE portfolio_claims
            SET extension_seconds = COALESCE(extension_seconds, 0) + $2,
                updated_at = NOW()
            WHERE id = $1
              AND status <> 'complete'
            "#,
        )
        .bind(claim_id)
        .bind(extension_seconds)
        .execute(pool)
        .await?;
    }

    get_claim_deadline_state(pool, claim_id).await
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ResidualSweepEntry {
    pub id: Uuid,
    pub claim_id: Uuid,
    pub pool_id: Uuid,
    pub market_id: Option<Uuid>,
    pub outcome: Option<String>,
    pub amount: i64,
    pub disposition: String,
    pub sweep_tx: Option<String>,
    pub source_event_id: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Record the disposition of residual unclaimed funds after the effective
/// claim deadline has elapsed.
///
/// Keyed on `source_event_id` with `ON CONFLICT DO NOTHING` so retries never
/// double-sweep. The caller must supply a governance-approved disposition and
/// a conservation proof (swept amount + claimed payouts == escrowed total).
pub async fn record_residual_sweep(
    pool: &PgPool,
    claim_id: Uuid,
    pool_id: Uuid,
    market_id: Option<Uuid>,
    outcome: Option<&str>,
    amount: i64,
    disposition: UnclaimedFundsDisposition,
    sweep_tx: Option<&str>,
    source_event_id: &str,
) -> Result<Option<ResidualSweepEntry>, sqlx::Error> {
    if amount <= 0 {
        return Ok(None);
    }

    let inserted = sqlx::query_as::<_, ResidualSweepEntry>(
        r#"
        INSERT INTO portfolio_residual_sweeps
            (id, claim_id, pool_id, market_id, outcome, amount, disposition, sweep_tx, source_event_id, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NOW())
        ON CONFLICT (source_event_id) DO NOTHING
        RETURNING id, claim_id, pool_id, market_id, outcome, amount, disposition, sweep_tx, source_event_id, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(claim_id)
    .bind(pool_id)
    .bind(market_id)
    .bind(outcome)
    .bind(amount)
    .bind(disposition.as_str())
    .bind(sweep_tx)
    .bind(source_event_id)
    .fetch_optional(pool)
    .await?;

    if inserted.is_some() {
        sqlx::query(
            r#"
            UPDATE portfolio_claims
            SET status = 'swept',
                unclaimed_disposition = $2,
                updated_at = NOW()
            WHERE id = $1
              AND status <> 'complete'
            "#,
        )
        .bind(claim_id)
        .bind(disposition.as_str())
        .execute(pool)
        .await?;
    }

    Ok(inserted)
}

// ---------------------------------------------------------------------------
// Emergency cancellation compensation (#414)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct EmergencyCancellationCompensation {
    pub id: Uuid,
    pub pool_id: Uuid,
    pub market_id: Option<Uuid>,
    pub wallet: String,
    pub outcome: Option<String>,
    /// Principal refunded to the participant.
    pub refund_amount: i64,
    /// Fees returned to the participant (protocol/creator fees are not retained
    /// on emergency cancellation).
    pub fee_refund_amount: i64,
    /// Referral share returned to the referrer, if any.
    pub referral_refund_amount: i64,
    /// Total credited to the participant (refund + fee + referral).
    pub total_credit: i64,
    pub cancel_tx: Option<String>,
    pub source_event_id: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Record a single participant's compensation for an emergency cancellation.
///
/// Conservation invariant: for every emergency cancellation, the sum of
/// `total_credit` across all participants plus any residual must equal the
/// escrowed total for the market. Keyed on `source_event_id` with
/// `ON CONFLICT DO NOTHING` so retries never double-credit.
pub async fn record_emergency_cancellation_compensation(
    pool: &PgPool,
    pool_id: Uuid,
    market_id: Option<Uuid>,
    wallet: &str,
    outcome: Option<&str>,
    refund_amount: i64,
    fee_refund_amount: i64,
    referral_refund_amount: i64,
    cancel_tx: Option<&str>,
    source_event_id: &str,
) -> Result<Option<EmergencyCancellationCompensation>, sqlx::Error> {
    let total_credit = refund_amount + fee_refund_amount + referral_refund_amount;
    if total_credit < 0 {
        return Ok(None);
    }

    let inserted = sqlx::query_as::<_, EmergencyCancellationCompensation>(
        r#"
        INSERT INTO portfolio_emergency_cancellation_compensations
            (id, pool_id, market_id, wallet, outcome, refund_amount, fee_refund_amount,
             referral_refund_amount, total_credit, cancel_tx, source_event_id, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, NOW())
        ON CONFLICT (source_event_id) DO NOTHING
        RETURNING id, pool_id, market_id, wallet, outcome, refund_amount, fee_refund_amount,
                  referral_refund_amount, total_credit, cancel_tx, source_event_id, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(pool_id)
    .bind(market_id)
    .bind(wallet)
    .bind(outcome)
    .bind(refund_amount)
    .bind(fee_refund_amount)
    .bind(referral_refund_amount)
    .bind(total_credit)
    .bind(cancel_tx)
    .bind(source_event_id)
    .fetch_optional(pool)
    .await?;

    Ok(inserted)
}

/// Sum of all compensation credits recorded for a market's emergency
/// cancellation, used to prove atomic escrow conservation.
pub async fn sum_emergency_cancellation_compensation(
    pool: &PgPool,
    pool_id: Uuid,
    market_id: Option<Uuid>,
) -> Result<i64, sqlx::Error> {
    let total: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(total_credit), 0)::BIGINT
        FROM portfolio_emergency_cancellation_compensations
        WHERE pool_id = $1
          AND ($2::uuid IS NULL OR market_id = $2)
        "#,
    )
    .bind(pool_id)
    .bind(market_id)
    .fetch_one(pool)
    .await?;

    Ok(total.unwrap_or(0))
}

// ---------------------------------------------------------------------------
// Claim reconciliation (#263)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ClaimReconciliation {
    pub id: Uuid,
    pub claim_id: Uuid,
    pub pool_id: Uuid,
    pub market_id: Option<Uuid>,
    pub outcome: Option<String>,
    pub claim_tx: String,
    pub payout_amount: i64,
    pub source_event_id: String,
    pub status: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimReconciliationStatus {
    pub claim_id: Uuid,
    pub status: String,
    pub reconciled: bool,
    pub payout_amount: Option<i64>,
    pub claim_tx: Option<String>,
}

/// Persist a claimed payout reconciled to its originating position and settlement event.
///
/// Keyed on `source_event_id` with `ON CONFLICT DO NOTHING` so retries and
/// claim-event reordering never double-credit the ledger.
pub async fn reconcile_claim_payout(
    pool: &PgPool,
    claim_id: Uuid,
    pool_id: Uuid,
    market_id: Option<Uuid>,
    outcome: Option<&str>,
    claim_tx: &str,
    payout_amount: i64,
    source_event_id: &str,
) -> Result<Option<ClaimReconciliation>, sqlx::Error> {
    let inserted = sqlx::query_as::<_, ClaimReconciliation>(
        r#"
        INSERT INTO portfolio_claim_reconciliation
            (id, claim_id, pool_id, market_id, outcome, claim_tx, payout_amount, source_event_id, status, created_at)
        VALUES
            ($1, $2, $3, $4, $5, $6, $7, $8, 'reconciled', NOW())
        ON CONFLICT (source_event_id) DO NOTHING
        RETURNING id, claim_id, pool_id, market_id, outcome, claim_tx, payout_amount, source_event_id, status, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(claim_id)
    .bind(pool_id)
    .bind(market_id)
    .bind(outcome)
    .bind(claim_tx)
    .bind(payout_amount)
    .bind(source_event_id)
    .fetch_optional(pool)
    .await?;

    Ok(inserted)
}

/// Return reconciliation status for a claim, surfacing `pending`/`delayed`
/// when indexing lags behind the wallet transaction.
pub async fn get_claim_reconciliation_status(
    pool: &PgPool,
    claim_id: Uuid,
) -> Result<ClaimReconciliationStatus, sqlx::Error> {
    #[derive(FromRow)]
    struct Row {
        claim_id: Uuid,
        claim_tx: Option<String>,
        payout_amount: Option<i64>,
        status: Option<String>,
    }

    let row = sqlx::query_as::<_, Row>(
        r#"
        SELECT
            c.id AS claim_id,
            c.tx_link AS claim_tx,
            r.payout_amount AS payout_amount,
            r.status AS status
        FROM portfolio_claims c
        LEFT JOIN portfolio_claim_reconciliation r ON r.claim_id = c.id
        WHERE c.id = $1
        "#,
    )
    .bind(claim_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(ClaimReconciliationStatus {
            claim_id,
            status: "pending".to_string(),
            reconciled: false,
            payout_amount: None,
            claim_tx: None,
        });
    };

    let reconciled = row.status.as_deref() == Some("reconciled");
    let status = if reconciled {
        "reconciled".to_string()
    } else if row.claim_tx.is_some() {
        // Wallet tx exists but indexing has not caught up yet.
        "delayed".to_string()
    } else {
        "pending".to_string()
    };

    Ok(ClaimReconciliationStatus {
        claim_id: row.claim_id,
        status,
        reconciled,
        payout_amount: row.payout_amount,
        claim_tx: row.claim_tx,
    })
}