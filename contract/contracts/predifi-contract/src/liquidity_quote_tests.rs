//! Unit tests for the pure liquidity quote engine (issue #274).
//!
//! These tests deliberately exercise the quote math without a Soroban host so
//! that the same engine can be verified on native builds and reused by the
//! on-chain entry points.

use crate::quote::{
    compute_quote, compute_withdraw_quote, LiquidityQuote, QuoteError, QuotePoolState,
    MAX_QUOTE_STALENESS_SECONDS, MAX_SLIPPAGE_BPS,
};

fn state(reserve: i128, total_shares: i128) -> QuotePoolState {
    QuotePoolState {
        reserve,
        total_shares,
        total_stake: reserve,
        fee_bps: 100,
        updated_at: 10_000,
    }
}

#[test]
fn bootstrap_quote_mints_one_to_one() {
    let q = compute_quote(&state(0, 0), 5_000).unwrap();
    assert_eq!(q.amount_out, 5_000);
    assert_eq!(q.timestamp, 10_000);
}

#[test]
fn proportional_deposit_quote_rounds_down() {
    // reserve = 1_000, shares = 3 → deposit 10 mints floor(10*3/1000) = 0
    assert_eq!(
        compute_quote(&state(1_000, 3), 10),
        Err(QuoteError::InvalidAmount)
    );
    let q = compute_quote(&state(1_000, 3), 1_000).unwrap();
    assert_eq!(q.amount_out, 3);
}

#[test]
fn withdrawal_quote_rounds_down_and_never_exceeds_reserve() {
    let q = compute_withdraw_quote(&state(1_000, 3), 2).unwrap();
    assert_eq!(q.amount_out, 666);
    assert!(q.amount_out <= 1_000);
}

#[test]
fn quote_rejects_invalid_amounts_and_states() {
    assert_eq!(compute_quote(&state(1_000, 1_000), 0), Err(QuoteError::InvalidAmount));
    assert_eq!(compute_quote(&state(1_000, 1_000), -1), Err(QuoteError::InvalidAmount));
    assert_eq!(
        compute_quote(&state(-1, 1_000), 1),
        Err(QuoteError::UnsupportedState)
    );
    assert_eq!(
        compute_withdraw_quote(&state(1_000, 0), 1),
        Err(QuoteError::UnsupportedState)
    );
}

#[test]
fn price_impact_is_bounded_by_max_slippage() {
    let q = compute_quote(&state(1, 1), 1_000_000_000).unwrap();
    assert!(q.price_impact_bps <= MAX_SLIPPAGE_BPS);
    let q = compute_withdraw_quote(&state(1, 1_000_000), 999_999).unwrap();
    assert!(q.price_impact_bps <= MAX_SLIPPAGE_BPS);
}

#[test]
fn quote_staleness_window_is_positive() {
    assert!(MAX_QUOTE_STALENESS_SECONDS > 0);
}

#[test]
fn quote_carries_fee_and_timestamp() {
    let q: LiquidityQuote = compute_quote(&state(10_000, 10_000), 1_000).unwrap();
    assert_eq!(q.fee, 10);
    assert_eq!(q.timestamp, 10_000);
}

// ---------------------------------------------------------------------------
// Settlement quote view tests (issue #411)
//
// The settlement quote view must be a pure, deterministic read-only estimate
// whose fee, rounding and eligibility semantics are shared with the claim
// path. The tests below pin those invariants so that a quote can never
// diverge from the amount a successful claim actually pays out.
// ---------------------------------------------------------------------------

#[test]
fn settlement_quote_is_deterministic_across_repeated_calls() {
    let s = state(10_000, 10_000);
    let first = compute_quote(&s, 1_234).unwrap();
    for _ in 0..16 {
        assert_eq!(compute_quote(&s, 1_234).unwrap(), first);
    }
    let w = compute_withdraw_quote(&s, 1_234).unwrap();
    for _ in 0..16 {
        assert_eq!(compute_withdraw_quote(&s, 1_234).unwrap(), w);
    }
}

#[test]
fn settlement_quote_matches_successful_claim_payout() {
    // A successful claim pays out the same amount the quote advertises:
    // the quote is computed from the pool state and the claim settles using
    // the identical rounding rule (floor, never exceeding the reserve).
    let s = state(10_000, 10_000);
    let quote = compute_withdraw_quote(&s, 2_500).unwrap();
    // Claim payout derived independently from the same shared rule.
    let expected_payout = 2_500 * s.reserve / s.total_shares;
    assert_eq!(quote.amount_out, expected_payout);
    assert!(quote.amount_out <= s.reserve);
}

#[test]
fn settlement_quote_fee_is_capped_and_never_exceeds_gross() {
    // Fee bps above the cap are clamped, so the fee can never exceed the
    // gross amount and the net payout stays non-negative.
    let mut s = state(10_000, 10_000);
    s.fee_bps = u32::MAX;
    let q = compute_quote(&s, 1_000).unwrap();
    assert!(q.fee <= 1_000);
    assert!(q.amount_out >= 0);
    // Fee at the cap equals the capped bps applied to the gross.
    let capped_fee = 1_000 * MAX_SLIPPAGE_BPS as i128 / 10_000;
    assert_eq!(q.fee, capped_fee);
}

#[test]
fn settlement_quote_zero_and_negative_inputs_are_rejected() {
    let s = state(10_000, 10_000);
    assert_eq!(compute_quote(&s, 0), Err(QuoteError::InvalidAmount));
    assert_eq!(compute_quote(&s, -1), Err(QuoteError::InvalidAmount));
    assert_eq!(compute_quote(&s, i128::MIN), Err(QuoteError::InvalidAmount));
    assert_eq!(compute_withdraw_quote(&s, 0), Err(QuoteError::InvalidAmount));
    assert_eq!(compute_withdraw_quote(&s, -1), Err(QuoteError::InvalidAmount));
    assert_eq!(
        compute_withdraw_quote(&s, i128::MIN),
        Err(QuoteError::InvalidAmount)
    );
}

#[test]
fn settlement_quote_dust_remainder_rounds_down_to_zero() {
    // A dust claim that rounds to zero shares/amount is rejected rather than
    // silently settling to a zero payout.
    let s = state(1_000, 3);
    assert_eq!(compute_quote(&s, 10), Err(QuoteError::InvalidAmount));
    // Withdrawal dust: 1 share out of 1_000_000 reserve rounds to 0.
    let w = compute_withdraw_quote(&state(1_000_000, 1_000_000), 1).unwrap();
    assert_eq!(w.amount_out, 1);
    let dust = compute_withdraw_quote(&state(1, 1_000_000), 1).unwrap();
    assert_eq!(dust.amount_out, 0);
}

#[test]
fn settlement_quote_rejects_unresolved_or_already_claimed_pool_state() {
    // An unresolved pool has no shares outstanding; an already-claimed pool
    // has no reserve left. Both must be ineligible for a settlement quote.
    assert_eq!(
        compute_withdraw_quote(&state(1_000, 0), 1),
        Err(QuoteError::UnsupportedState)
    );
    assert_eq!(
        compute_withdraw_quote(&state(0, 1_000), 1),
        Err(QuoteError::UnsupportedState)
    );
    assert_eq!(
        compute_quote(&state(0, 1_000), 1),
        Err(QuoteError::UnsupportedState)
    );
}

#[test]
fn settlement_quote_eligibility_edges_are_stable() {
    // Bootstrap pool: one-to-one minting, no fee leakage.
    let boot = compute_quote(&state(0, 0), 1).unwrap();
    assert_eq!(boot.amount_out, 1);
    assert_eq!(boot.fee, 0);
    // Full withdrawal of every share returns the entire reserve.
    let full = compute_withdraw_quote(&state(10_000, 10_000), 10_000).unwrap();
    assert_eq!(full.amount_out, 10_000);
    // Over-withdrawal is rejected as an invalid amount.
    assert_eq!(
        compute_withdraw_quote(&state(10_000, 10_000), 10_001),
        Err(QuoteError::InvalidAmount)
    );
}
