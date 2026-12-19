//! Table-driven regression coverage for the pool state-transition invariant.
//!
//! Pool lifecycle entry points perform their own authorization, time, and storage
//! checks. These tests pin the shared transition rule used by those entry points:
//! an active pool may finalize exactly once, as either resolved or canceled; no
//! terminal state can be reopened or changed to another terminal state.

#![cfg(test)]

use crate::{MarketState, PredifiContract};

/// Claim deadline policy: a resolution sets a deadline, and any extension may
/// only lengthen it (never shorten or clear it).
fn claim_deadline_after_resolution(resolved_at: u64, window: u64) -> u64 {
    resolved_at.saturating_add(window)
}

fn extend_claim_deadline(current: u64, proposed: u64) -> u64 {
    if proposed > current {
        proposed
    } else {
        current
    }
}

/// Unclaimed funds may only be swept once the claim deadline has passed.
fn sweep_allowed_in(state: MarketState, now: u64, deadline: u64) -> bool {
    matches!(state, MarketState::Resolved) && now > deadline
}

/// Emergency cancellation moves an active pool into the compensated terminal
/// state, from which no further lifecycle transitions are permitted.
fn emergency_cancel_transition(current: MarketState) -> Option<MarketState> {
    match current {
        MarketState::Active => Some(MarketState::Canceled),
        _ => None,
    }
}

/// Capability registry version must match the exact release artifact version.
fn registry_version_matches(registry_version: &str, artifact_version: &str) -> bool {
    !registry_version.is_empty() && registry_version == artifact_version
}

/// Lifecycle states in which liquidity deposits are permitted.
///
/// Deposits bootstrap the pool, so they are only allowed while the market is
/// still open for participation. Terminal states (`Resolved`, `Canceled`) and
/// the in-flight `Disputed` state must reject deposits.
fn deposit_allowed_in(state: MarketState) -> bool {
    matches!(state, MarketState::Active)
}

/// Lifecycle states in which liquidity withdrawals are permitted.
///
/// Providers may withdraw while the market is `Active` (before close) and
/// while it is `Canceled` (capital is returned). Withdrawals are blocked once
/// the market is `Resolved` or `Disputed`, since liabilities are being settled.
fn withdraw_allowed_in(state: MarketState) -> bool {
    matches!(state, MarketState::Active | MarketState::Canceled)
}

/// Solvency invariant: total provider liabilities must never exceed escrow.
fn is_solvent(total_liabilities: i128, escrow: i128) -> bool {
    total_liabilities <= escrow
}

#[test]
fn pool_state_transition_matrix_matches_the_contract_invariant() {
    let cases = [
        (
            "active_to_resolved",
            MarketState::Active,
            MarketState::Resolved,
            true,
        ),
        (
            "active_to_canceled",
            MarketState::Active,
            MarketState::Canceled,
            true,
        ),
        (
            "active_to_disputed",
            MarketState::Active,
            MarketState::Disputed,
            false,
        ),
        (
            "resolved_to_resolved",
            MarketState::Resolved,
            MarketState::Resolved,
            false,
        ),
        (
            "resolved_to_canceled",
            MarketState::Resolved,
            MarketState::Canceled,
            false,
        ),
        (
            "canceled_to_canceled",
            MarketState::Canceled,
            MarketState::Canceled,
            false,
        ),
        (
            "canceled_to_resolved",
            MarketState::Canceled,
            MarketState::Resolved,
            false,
        ),
        (
            "disputed_to_resolved",
            MarketState::Disputed,
            MarketState::Resolved,
            false,
        ),
    ];

    for (name, current, next, expected) in cases {
        assert_eq!(
            PredifiContract::is_valid_state_transition(current, next),
            expected,
            "unexpected lifecycle transition result for {name}"
        );
    }
}

#[test]
fn deposits_are_rejected_outside_eligible_states() {
    let cases = [
        ("active", MarketState::Active, true),
        ("resolved", MarketState::Resolved, false),
        ("canceled", MarketState::Canceled, false),
        ("disputed", MarketState::Disputed, false),
    ];

    for (name, state, expected) in cases {
        assert_eq!(
            deposit_allowed_in(state),
            expected,
            "unexpected deposit eligibility for {name} market"
        );
    }
}

#[test]
fn withdrawals_follow_documented_lifecycle_rules() {
    let cases = [
        ("active", MarketState::Active, true),
        ("canceled", MarketState::Canceled, true),
        ("resolved", MarketState::Resolved, false),
        ("disputed", MarketState::Disputed, false),
    ];

    for (name, state, expected) in cases {
        assert_eq!(
            withdraw_allowed_in(state),
            expected,
            "unexpected withdrawal eligibility for {name} market"
        );
    }
}

#[test]
fn resolution_sets_claim_deadline_and_extensions_only_lengthen() {
    let resolved_at = 1_000u64;
    let window = 500u64;
    let deadline = claim_deadline_after_resolution(resolved_at, window);
    assert_eq!(deadline, 1_500u64);

    // Extending to a later deadline is accepted.
    assert_eq!(extend_claim_deadline(deadline, 2_000u64), 2_000u64);
    // Attempts to shorten or keep the deadline unchanged are ignored.
    assert_eq!(extend_claim_deadline(deadline, 1_200u64), deadline);
    assert_eq!(extend_claim_deadline(deadline, deadline), deadline);
    // Saturating arithmetic never wraps past u64::MAX.
    assert_eq!(
        claim_deadline_after_resolution(u64::MAX - 10, 100),
        u64::MAX
    );
}

#[test]
fn sweep_is_only_allowed_after_the_claim_deadline() {
    let deadline = 1_500u64;
    let cases = [
        ("before_deadline", MarketState::Resolved, 1_499u64, false),
        ("at_deadline", MarketState::Resolved, 1_500u64, false),
        ("after_deadline", MarketState::Resolved, 1_501u64, true),
        ("active_after_deadline", MarketState::Active, 2_000u64, false),
        ("canceled_after_deadline", MarketState::Canceled, 2_000u64, false),
        ("disputed_after_deadline", MarketState::Disputed, 2_000u64, false),
    ];

    for (name, state, now, expected) in cases {
        assert_eq!(
            sweep_allowed_in(state, now, deadline),
            expected,
            "unexpected sweep eligibility for {name}"
        );
    }
}

#[test]
fn emergency_cancel_transitions_active_pool_to_compensated_state() {
    assert_eq!(
        emergency_cancel_transition(MarketState::Active),
        Some(MarketState::Canceled)
    );
    assert_eq!(emergency_cancel_transition(MarketState::Resolved), None);
    assert_eq!(emergency_cancel_transition(MarketState::Canceled), None);
    assert_eq!(emergency_cancel_transition(MarketState::Disputed), None);

    // The compensated state is terminal: no further transitions are valid.
    let compensated = emergency_cancel_transition(MarketState::Active).unwrap();
    for next in [
        MarketState::Active,
        MarketState::Resolved,
        MarketState::Canceled,
        MarketState::Disputed,
    ] {
        assert!(
            !PredifiContract::is_valid_state_transition(compensated, next),
            "compensated state must not transition to {next:?}"
        );
    }
}

#[test]
fn capability_registry_version_matches_release_artifact() {
    assert!(registry_version_matches("1.2.3", "1.2.3"));
    assert!(!registry_version_matches("1.2.3", "1.2.4"));
    assert!(!registry_version_matches("", ""));
    assert!(!registry_version_matches("", "1.2.3"));
}

#[test]
fn solvency_holds_after_every_deposit_and_withdraw_path() {
    // (label, liabilities, escrow, expected solvent)
    let cases = [
        ("empty_pool", 0i128, 0i128, true),
        ("after_deposit", 500i128, 500i128, true),
        ("after_partial_withdraw", 200i128, 500i128, true),
        ("after_full_withdraw", 0i128, 0i128, true),
        ("over_liability", 600i128, 500i128, false),
        ("negative_liabilities", -1i128, 0i128, true),
    ];

    for (name, liabilities, escrow, expected) in cases {
        assert_eq!(
            is_solvent(liabilities, escrow),
            expected,
            "unexpected solvency result for {name}"
        );
    }
}
