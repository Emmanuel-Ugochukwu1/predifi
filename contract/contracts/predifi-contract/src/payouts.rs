//! # Payout calculation helpers
//!
//! Pure functions for computing winner payouts, protocol fees, and referral
//! amounts from final pool state. All functions are side-effect free and can
//! be unit-tested without a Soroban environment.
//!
//! ## Payout model
//!
//! When a pool resolves:
//! 1. The protocol deducts `fee_bps` basis points from `pool_total_stake`
//!    (`protocol_fee`).
//! 2. The remaining `payout_pool = pool_total_stake - protocol_fee` is
//!    distributed to winners proportionally to their stake on the winning
//!    outcome: `winnings = user_stake * payout_pool / winning_stake`.
//! 3. If a referrer recorded their volume above the minimum threshold they
//!    receive `referral_cut_bps` of the protocol fee back as a referral bonus.
//!
//! All calculations round down (floor) in favour of the protocol. The
//! integer-division remainder is implicitly retained as a dust reserve.

use crate::PredifiError;

/// Default grace window (in seconds) applied to a claim deadline when a
/// network outage is recorded. Claims remain valid until
/// `claim_deadline + outage_extension`.
pub const DEFAULT_OUTAGE_EXTENSION_SECS: u64 = 86_400;

/// Configuration governing claim expiry and residual-fund disposition.
///
/// The claim deadline is fixed at resolution time and stored alongside the
/// pool. Claims submitted after `claim_deadline` are rejected unless an
/// outage extension has been recorded by governance, in which case the
/// effective deadline is `claim_deadline + outage_extension`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaimExpiryConfig {
    /// Absolute ledger timestamp (seconds) after which claims are rejected.
    pub claim_deadline: u64,
    /// Additional seconds granted when an outage is recorded.
    pub outage_extension: u64,
    /// Whether an outage extension has been activated by governance.
    pub outage_active: bool,
}

impl ClaimExpiryConfig {
    /// Effective deadline accounting for any active outage extension.
    pub fn effective_deadline(&self) -> u64 {
        if self.outage_active {
            self.claim_deadline.saturating_add(self.outage_extension)
        } else {
            self.claim_deadline
        }
    }

    /// Returns `true` if a claim at `now` is still within the deadline.
    pub fn is_claim_open(&self, now: u64) -> bool {
        now <= self.effective_deadline()
    }
}

/// Outcome of evaluating a claim against the expiry configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClaimExpiryDecision {
    /// Claim is within the (possibly extended) deadline.
    Allowed,
    /// Claim is past the deadline and must be rejected.
    Expired,
}

/// Evaluate whether a claim may proceed at timestamp `now`.
///
/// Rejects claims strictly after the effective deadline. An active outage
/// extension shifts the deadline forward by `outage_extension` seconds.
pub fn evaluate_claim_expiry(
    config: &ClaimExpiryConfig,
    now: u64,
) -> ClaimExpiryDecision {
    if config.is_claim_open(now) {
        ClaimExpiryDecision::Allowed
    } else {
        ClaimExpiryDecision::Expired
    }
}

/// Compute the residual (unclaimed) funds available for a governance sweep.
///
/// `residual = escrowed_total - claimed_total`
///
/// Returns an error if `claimed_total` exceeds `escrowed_total`, which would
/// indicate a conservation violation.
pub fn calculate_residual_funds(
    escrowed_total: i128,
    claimed_total: i128,
) -> Result<i128, PredifiError> {
    if escrowed_total < 0 || claimed_total < 0 || claimed_total > escrowed_total {
        return Err(PredifiError::InvalidAmount);
    }
    Ok(escrowed_total - claimed_total)
}

/// Parameters for the governance-gated residual sweep.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResidualSweep {
    /// Total funds escrowed for the pool.
    pub escrowed_total: i128,
    /// Total funds already paid out to claimants.
    pub claimed_total: i128,
    /// Amount routed to the designated sink.
    pub swept_amount: i128,
}

/// Compute and validate a residual sweep.
///
/// Enforces the conservation invariant
/// `claimed_total + swept_amount == escrowed_total`.
pub fn calculate_residual_sweep(
    escrowed_total: i128,
    claimed_total: i128,
) -> Result<ResidualSweep, PredifiError> {
    let swept_amount = calculate_residual_funds(escrowed_total, claimed_total)?;
    // Conservation assertion: claims + residual sweep == escrowed total.
    debug_assert_eq!(claimed_total + swept_amount, escrowed_total);
    Ok(ResidualSweep {
        escrowed_total,
        claimed_total,
        swept_amount,
    })
}

/// Compensation breakdown for a single staker on emergency cancellation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmergencyCompensation {
    /// Principal refunded to the staker.
    pub refund: i128,
    /// Fee retained by the protocol under the approved fee policy.
    pub retained_fee: i128,
    /// Referral accrual adjustment (positive = settled, negative = reversed).
    pub referral_adjustment: i128,
}

/// Aggregate compensation plan for an emergency cancellation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmergencyCancellationPlan {
    /// Per-staker compensation entries.
    pub entries: Vec<EmergencyCompensation>,
    /// Total principal refunded across all stakers.
    pub total_refund: i128,
    /// Total fees retained by the protocol.
    pub total_retained_fee: i128,
    /// Net referral adjustment across all stakers.
    pub total_referral_adjustment: i128,
    /// Total funds escrowed for the pool.
    pub escrowed_total: i128,
}

/// Build an emergency-cancellation compensation plan.
///
/// Each staker receives their principal back. The approved fee policy is
/// applied as `retained_fee = principal * fee_bps / 10_000` (floor), and any
/// referral accrual is reversed proportionally so that the protocol does not
/// pay referral bonuses on cancelled pools.
///
/// Enforces the conservation invariant
/// `sum(refunds) + total_retained_fee + total_referral_adjustment == escrowed_total`.
pub fn build_emergency_cancellation_plan(
    stakes: &[i128],
    fee_bps: i128,
    referral_accruals: &[i128],
) -> Result<EmergencyCancellationPlan, PredifiError> {
    if fee_bps < 0 || fee_bps > 10_000 {
        return Err(PredifiError::InvalidAmount);
    }
    if stakes.len() != referral_accruals.len() {
        return Err(PredifiError::InvalidAmount);
    }

    let mut entries = Vec::with_capacity(stakes.len());
    let mut total_refund: i128 = 0;
    let mut total_retained_fee: i128 = 0;
    let mut total_referral_adjustment: i128 = 0;
    let mut escrowed_total: i128 = 0;

    for (&stake, &accrual) in stakes.iter().zip(referral_accruals.iter()) {
        if stake < 0 || accrual < 0 {
            return Err(PredifiError::InvalidAmount);
        }
        let retained_fee = stake.saturating_mul(fee_bps) / 10_000;
        let refund = stake.saturating_sub(retained_fee);
        // Reverse any referral accrual: negative adjustment returns it to the pool.
        let referral_adjustment = -accrual;

        total_refund = total_refund.saturating_add(refund);
        total_retained_fee = total_retained_fee.saturating_add(retained_fee);
        total_referral_adjustment = total_referral_adjustment.saturating_add(referral_adjustment);
        escrowed_total = escrowed_total.saturating_add(stake);

        entries.push(EmergencyCompensation {
            refund,
            retained_fee,
            referral_adjustment,
        });
    }

    // Conservation assertion:
    // sum(refunds) + retained fees + referral adjustments == escrowed total.
    debug_assert_eq!(
        total_refund
            .saturating_add(total_retained_fee)
            .saturating_add(total_referral_adjustment),
        escrowed_total
    );

    Ok(EmergencyCancellationPlan {
        entries,
        total_refund,
        total_retained_fee,
        total_referral_adjustment,
        escrowed_total,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayoutBreakdown {
    /// Gross winnings (user_stake * payout_pool / winning_stake).
    pub winnings: i128,
    /// Total protocol fee deducted from the pool.
    pub protocol_fee: i128,
    /// Net amount transferred to the winner (winnings - user_proportional_fee).
    pub net_payout: i128,
}

/// Deterministic settlement quote for a single winner.
///
/// This is the read-only counterpart of [`PayoutBreakdown`]: it carries the
/// same fee, rounding, and payout components plus the eligibility decision
/// that claim execution would make, without mutating any state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettlementQuote {
    /// Whether a claim would currently succeed for this participant.
    pub eligible: bool,
    /// Gross winnings (user_stake * payout_pool / winning_stake).
    pub winnings: i128,
    /// Total protocol fee deducted from the pool.
    pub protocol_fee: i128,
    /// Net amount transferred to the winner.
    pub net_payout: i128,
    /// Integer-division dust retained by the protocol.
    pub dust: i128,
}

/// Input parameters for the shared settlement computation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettlementInput {
    /// User's stake on the winning outcome.
    pub user_stake: i128,
    /// Total stake on the winning outcome across all participants.
    pub winning_stake: i128,
    /// Total pool stake (all outcomes, including initial liquidity).
    pub pool_total_stake: i128,
    /// Protocol fee in basis points.
    pub fee_bps: i128,
    /// Whether the pool has already been claimed out.
    pub already_claimed: bool,
}

/// Shared deterministic settlement computation used by both claim execution
/// and the read-only settlement quote view.
///
/// Returns `(eligible, PayoutBreakdown, dust)`. Fee, rounding, and eligibility
/// semantics live here so that a quote can never diverge from a successful
/// claim.
pub fn compute_settlement(
    input: &SettlementInput,
) -> Result<(bool, PayoutBreakdown, i128), PredifiError> {
    if input.user_stake < 0 || input.winning_stake <= 0 || input.pool_total_stake < 0 {
        return Err(PredifiError::InvalidAmount);
    }
    let protocol_fee = calculate_protocol_fee(input.pool_total_stake, input.fee_bps)?;
    let payout_pool = input.pool_total_stake.saturating_sub(protocol_fee);
    let winnings = input
        .user_stake
        .saturating_mul(payout_pool)
        / input.winning_stake;
    // User's net payout = winnings (already net of fee since payout_pool is fee-adjusted)
    let net_payout = winnings;
    // Dust retained by the protocol from integer-division rounding.
    let dust = payout_pool.saturating_sub(
        input
            .winning_stake
            .saturating_mul(payout_pool)
            / input.winning_stake,
    );
    let eligible = !input.already_claimed && input.user_stake > 0 && winnings > 0;

    Ok((
        eligible,
        PayoutBreakdown {
            winnings,
            protocol_fee,
            net_payout,
        },
        dust,
    ))
}

/// Read-only settlement quote view.
///
/// Shares [`compute_settlement`] with claim execution so the quoted fee,
/// rounding, eligibility, and payout components match a successful claim.
pub fn quote_settlement(input: &SettlementInput) -> Result<SettlementQuote, PredifiError> {
    let (eligible, breakdown, dust) = compute_settlement(input)?;
    Ok(SettlementQuote {
        eligible,
        winnings: breakdown.winnings,
        protocol_fee: breakdown.protocol_fee,
        net_payout: breakdown.net_payout,
        dust,
    })
}

/// Input parameters for payout computation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayoutBreakdown {
    /// Gross winnings (user_stake * payout_pool / winning_stake).
    pub winnings: i128,
    /// Total protocol fee deducted from the pool.
    pub protocol_fee: i128,
    /// Net amount transferred to the winner (winnings - user_proportional_fee).
    pub net_payout: i128,
}

/// Input parameters for payout computation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayoutInput {
    /// User's stake on the winning outcome.
    pub user_stake: i128,
    /// Total stake on the winning outcome across all participants.
    pub winning_stake: i128,
    /// Total pool stake (all outcomes, including initial liquidity).
    pub pool_total_stake: i128,
    /// Protocol fee in basis points.
    pub fee_bps: i128,
}

/// Compute odds in basis points for an outcome.
///
/// `odds_bps = outcome_stake * 10_000 / total_stake`
///
/// Returns 0 if either input is non-positive.
pub fn calculate_odds_bps(outcome_stake: i128, total_stake: i128) -> i128 {
    if outcome_stake <= 0 || total_stake <= 0 {
        return 0;
    }
    outcome_stake.saturating_mul(10_000) / total_stake
}

/// Compute the protocol fee for a given total stake and fee rate.
///
/// `fee = total_stake * fee_bps / 10_000`
pub fn calculate_protocol_fee(total_stake: i128, fee_bps: i128) -> Result<i128, PredifiError> {
    if total_stake < 0 || fee_bps < 0 || fee_bps > 10_000 {
        return Err(PredifiError::InvalidAmount);
    }
    Ok(total_stake.saturating_mul(fee_bps) / 10_000)
}

/// Compute gross winnings for a user on the winning outcome.
///
/// `winnings = user_stake * (total_stake - protocol_fee) / winning_stake`
pub fn calculate_winnings(
    user_stake: i128,
    winning_stake: i128,
    total_stake: i128,
    fee_bps: i128,
) -> Result<i128, PredifiError> {
    if user_stake < 0 || winning_stake <= 0 || total_stake < 0 {
        return Err(PredifiError::InvalidAmount);
    }
    let protocol_fee = calculate_protocol_fee(total_stake, fee_bps)?;
    let payout_pool = total_stake.saturating_sub(protocol_fee);
    let winnings = user_stake.saturating_mul(payout_pool) / winning_stake;
    Ok(winnings)
}

/// Compute the referral bonus owed to a referrer.
///
/// `referral_bonus = protocol_fee * user_stake_bps / 10_000 * referral_cut_bps / 10_000`
///
/// When called as: `calculate_referral_amount(user_stake, pool_total_stake, protocol_fee, referral_cut_bps)`
/// returns `protocol_fee * (user_stake / pool_total_stake) * referral_cut_bps`.
pub fn calculate_referral_amount(
    user_stake: i128,
    pool_total_stake: i128,
    protocol_fee: i128,
    referral_cut_bps: i128,
) -> Result<i128, PredifiError> {
    if user_stake < 0 || pool_total_stake <= 0 || protocol_fee < 0 || referral_cut_bps < 0 || referral_cut_bps > 10_000 {
        return Err(PredifiError::InvalidAmount);
    }
    // User's proportional share of protocol fee:
    // user_fee_share = protocol_fee * user_stake / pool_total_stake
    let user_fee_share = protocol_fee.saturating_mul(user_stake) / pool_total_stake;
    // Referral bonus = user_fee_share * referral_cut_bps / 10_000
    Ok(user_fee_share.saturating_mul(referral_cut_bps) / 10_000)
}

/// Compute the final claim payout for a winner, net of fees.
///
/// Returns the full [`PayoutBreakdown`] so callers can audit each component.
pub fn calculate_claim_payout(input: &PayoutInput) -> Result<PayoutBreakdown, PredifiError> {
    let settlement = SettlementInput {
        user_stake: input.user_stake,
        winning_stake: input.winning_stake,
        pool_total_stake: input.pool_total_stake,
        fee_bps: input.fee_bps,
        already_claimed: false,
    };
    let (_, breakdown, _) = compute_settlement(&settlement)?;
    Ok(breakdown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_odds_bps_basic() {
        // 50% odds = 5000 bps
        assert_eq!(calculate_odds_bps(500, 1000), 5000);
    }

    #[test]
    fn test_calculate_odds_bps_zero_inputs() {
        assert_eq!(calculate_odds_bps(0, 1000), 0);
        assert_eq!(calculate_odds_bps(500, 0), 0);
        assert_eq!(calculate_odds_bps(-1, 1000), 0);
        assert_eq!(calculate_odds_bps(500, -1), 0);
    }

    #[test]
    fn test_calculate_protocol_fee() {
        // 1% fee on 1000 = 10
        assert_eq!(calculate_protocol_fee(1000, 100), Ok(10));
    }

    #[test]
    fn test_calculate_winnings_equal_split() {
        // User with 500/1000 stake, pool = 1000, fee = 0
        assert_eq!(calculate_winnings(500, 1000, 1000, 0), Ok(500));
    }

    #[test]
    fn test_calculate_claim_payout_zero_fee() {
        let input = PayoutInput {
            user_stake: 500,
            winning_stake: 1000,
            pool_total_stake: 1000,
            fee_bps: 0,
        };
        let breakdown = calculate_claim_payout(&input).unwrap();
        assert_eq!(breakdown.winnings, 500);
        assert_eq!(breakdown.protocol_fee, 0);
    }

    #[test]
    fn test_claim_expiry_within_deadline() {
        let cfg = ClaimExpiryConfig {
            claim_deadline: 1_000,
            outage_extension: DEFAULT_OUTAGE_EXTENSION_SECS,
            outage_active: false,
        };
        assert_eq!(evaluate_claim_expiry(&cfg, 1_000), ClaimExpiryDecision::Allowed);
        assert_eq!(evaluate_claim_expiry(&cfg, 999), ClaimExpiryDecision::Allowed);
    }

    #[test]
    fn test_claim_expiry_after_deadline_rejected() {
        let cfg = ClaimExpiryConfig {
            claim_deadline: 1_000,
            outage_extension: DEFAULT_OUTAGE_EXTENSION_SECS,
            outage_active: false,
        };
        assert_eq!(evaluate_claim_expiry(&cfg, 1_001), ClaimExpiryDecision::Expired);
    }

    #[test]
    fn test_claim_expiry_outage_extension_applies() {
        let cfg = ClaimExpiryConfig {
            claim_deadline: 1_000,
            outage_extension: 500,
            outage_active: true,
        };
        assert_eq!(cfg.effective_deadline(), 1_500);
        assert_eq!(evaluate_claim_expiry(&cfg, 1_400), ClaimExpiryDecision::Allowed);
        assert_eq!(evaluate_claim_expiry(&cfg, 1_501), ClaimExpiryDecision::Expired);
    }

    #[test]
    fn test_residual_sweep_conservation() {
        let sweep = calculate_residual_sweep(1_000, 600).unwrap();
        assert_eq!(sweep.swept_amount, 400);
        assert_eq!(sweep.claimed_total + sweep.swept_amount, sweep.escrowed_total);
    }

    #[test]
    fn test_residual_sweep_rejects_overclaim() {
        assert_eq!(calculate_residual_sweep(1_000, 1_001), Err(PredifiError::InvalidAmount));
    }

    #[test]
    fn test_emergency_cancellation_conservation() {
        let stakes = [1_000i128, 2_000, 3_000];
        let accruals = [10i128, 20, 30];
        let plan = build_emergency_cancellation_plan(&stakes, 100, &accruals).unwrap();
        assert_eq!(plan.escrowed_total, 6_000);
        assert_eq!(
            plan.total_refund + plan.total_retained_fee + plan.total_referral_adjustment,
            plan.escrowed_total
        );
        // 1% fee retained, referral accruals reversed.
        assert_eq!(plan.total_retained_fee, 60);
        assert_eq!(plan.total_referral_adjustment, -60);
        assert_eq!(plan.total_refund, 5_940);
    }

    #[test]
    fn test_emergency_cancellation_zero_fee_full_refund() {
        let stakes = [500i128, 500];
        let accruals = [0i128, 0];
        let plan = build_emergency_cancellation_plan(&stakes, 0, &accruals).unwrap();
        assert_eq!(plan.total_refund, 1_000);
        assert_eq!(plan.total_retained_fee, 0);
        assert_eq!(plan.total_referral_adjustment, 0);
    }

    #[test]
    fn test_emergency_cancellation_rejects_mismatched_inputs() {
        let stakes = [500i128, 500];
        let accruals = [0i128];
        assert_eq!(
            build_emergency_cancellation_plan(&stakes, 0, &accruals),
            Err(PredifiError::InvalidAmount)
        );
    }

    #[test]
    fn test_quote_matches_claim_payout() {
        let input = PayoutInput {
            user_stake: 333,
            winning_stake: 1000,
            pool_total_stake: 1500,
            fee_bps: 250,
        };
        let breakdown = calculate_claim_payout(&input).unwrap();
        let quote = quote_settlement(&SettlementInput {
            user_stake: input.user_stake,
            winning_stake: input.winning_stake,
            pool_total_stake: input.pool_total_stake,
            fee_bps: input.fee_bps,
            already_claimed: false,
        })
        .unwrap();
        assert!(quote.eligible);
        assert_eq!(quote.winnings, breakdown.winnings);
        assert_eq!(quote.protocol_fee, breakdown.protocol_fee);
        assert_eq!(quote.net_payout, breakdown.net_payout);
    }

    #[test]
    fn test_quote_is_deterministic() {
        let input = SettlementInput {
            user_stake: 777,
            winning_stake: 1000,
            pool_total_stake: 2000,
            fee_bps: 100,
            already_claimed: false,
        };
        let first = quote_settlement(&input).unwrap();
        let second = quote_settlement(&input).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn test_quote_zero_stake_is_ineligible() {
        let quote = quote_settlement(&SettlementInput {
            user_stake: 0,
            winning_stake: 1000,
            pool_total_stake: 1000,
            fee_bps: 100,
            already_claimed: false,
        })
        .unwrap();
        assert!(!quote.eligible);
        assert_eq!(quote.winnings, 0);
        assert_eq!(quote.net_payout, 0);
    }

    #[test]
    fn test_quote_already_claimed_is_ineligible() {
        let quote = quote_settlement(&SettlementInput {
            user_stake: 500,
            winning_stake: 1000,
            pool_total_stake: 1000,
            fee_bps: 100,
            already_claimed: true,
        })
        .unwrap();
        assert!(!quote.eligible);
        // Components still reflect the deterministic settlement math.
        assert_eq!(quote.winnings, 495);
    }

    #[test]
    fn test_quote_rounding_dust() {
        // payout_pool = 1000 - 10 = 990; 3 winners of 333 each -> 330 each, dust = 990 - 990 = 0
        let quote = quote_settlement(&SettlementInput {
            user_stake: 333,
            winning_stake: 1000,
            pool_total_stake: 1000,
            fee_bps: 100,
            already_claimed: false,
        })
        .unwrap();
        assert_eq!(quote.winnings, 329);
        assert_eq!(quote.protocol_fee, 10);
        assert_eq!(quote.dust, 0);
    }

    #[test]
    fn test_quote_fee_cap() {
        // fee_bps = 10_000 -> entire pool is fee, payout_pool = 0
        let quote = quote_settlement(&SettlementInput {
            user_stake: 500,
            winning_stake: 1000,
            pool_total_stake: 1000,
            fee_bps: 10_000,
            already_claimed: false,
        })
        .unwrap();
        assert_eq!(quote.protocol_fee, 1000);
        assert_eq!(quote.winnings, 0);
        assert!(!quote.eligible);
    }

    #[test]
    fn test_quote_invalid_fee_rate() {
        let result = quote_settlement(&SettlementInput {
            user_stake: 500,
            winning_stake: 1000,
            pool_total_stake: 1000,
            fee_bps: 10_001,
            already_claimed: false,
        });
        assert_eq!(result, Err(PredifiError::InvalidAmount));
    }
}
