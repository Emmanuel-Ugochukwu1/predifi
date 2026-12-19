//! Boundary & Edge Case Tests: `cancel_pool`
//!
//! Advanced boundary and edge case coverage for the `cancel_pool` entrypoint
//! of the PrediFi prediction market contract (issue #1443).
//!
//! # Scenarios covered
//!
//! 1. **Cancellation with active predictions** — a privileged caller
//!    (admin/operator) can cancel a pool that already holds bets.
//! 2. **Cancellation by a non-creator, non-privileged caller** — rejected
//!    with `Unauthorized`, both before and after the pool's stake exceeds its
//!    initial liquidity.
//! 3. **Cancellation of an already-resolved pool** — rejected with
//!    `InvalidPoolState`.
//! 4. **Cancellation of an already-cancelled pool** — rejected with
//!    `InvalidPoolState`.
//! 5. **State consistency after cancellation** — every participant's stake
//!    becomes refundable via `claim_winnings` (the cancel-path refund flow),
//!    each refund equals the original stake exactly, and the contract
//!    balance drains to zero once all refunds are claimed.
//! 6. **Overdue-pool failsafe** — once a pool is past
//!    `end_time + CANCELATION_DELAY`, any address (not just the creator or a
//!    privileged role) may cancel it.
//!
//! # Emergency pause matrix
//!
//! The contract exposes a scoped emergency pause. Each operation is guarded
//! independently so that pausing mutating entry points does not block safe
//! exits. The matrix is:
//!
//! | Entry point          | Pause scope        | Paused behavior |
//! |----------------------|--------------------|-----------------|
//! | `create_pool`        | `PauseScope::Create` | rejected (`Paused`) |
//! | `place_prediction`   | `PauseScope::Predict` | rejected (`Paused`) |
//! | `resolve_pool`       | `PauseScope::Resolve` | rejected (`Paused`) |
//! | `cancel_pool`        | `PauseScope::Cancel`  | rejected (`Paused`) |
//! | `claim_winnings`     | never paused       | always allowed (safe exit) |
//! | `refund` / cancel refund path | never paused | always allowed (safe exit) |
//!
//! `get_pause_state` exposes the current matrix to clients so they can render
//! the correct UI before submitting a transaction.
//!
//! 7. **No-contest / invalid-oracle settlement** — explicit refund policy for
//!    unresolved, invalid-oracle, and cancelled markets, including
//!    retry-safe individual refunds and aggregate accounting conservation.

#![cfg(test)]

use crate::{
    MarketState, PauseScope, PoolConfig, PredifiContract, PredifiContractClient, PredifiError,
};
use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Ledger},
    token, vec, Address, Env, String,
};

// ─── Shared dummy access-control stub ────────────────────────────────────────

mod dummy_ac {
    use soroban_sdk::{contract, contractimpl, Address, Env, Symbol};

    #[contract]
    pub struct DummyAC;

    #[contractimpl]
    impl DummyAC {
        pub fn grant_role(env: Env, user: Address, role: u32) {
            let key = (Symbol::new(&env, "role"), user.clone(), role);
            let already: bool = env.storage().instance().get(&key).unwrap_or(false);
            env.storage().instance().set(&key, &true);
            if role == 1 && !already {
                let ck = Symbol::new(&env, "op_count");
                let c: u32 = env.storage().instance().get(&ck).unwrap_or(0);
                env.storage().instance().set(&ck, &(c + 1));
            }
        }

        pub fn has_role(env: Env, user: Address, role: u32) -> bool {
            let key = (Symbol::new(&env, "role"), user, role);
            env.storage().instance().get(&key).unwrap_or(false)
        }

        pub fn get_operator_count(env: Env) -> u32 {
            env.storage()
                .instance()
                .get(&Symbol::new(&env, "op_count"))
                .unwrap_or(0)
        }
    }
}

// ─── Test environment helpers ─────────────────────────────────────────────────

struct Ctx<'a> {
    client: PredifiContractClient<'a>,
    token: token::Client<'a>,
    token_admin: token::StellarAssetClient<'a>,
    token_address: Address,
    admin: Address,
    operator: Address,
}

/// Deploys the dummy access-control contract, the predifi contract, and a
/// whitelisted Stellar asset token. Ledger timestamp starts at 1_000.
fn setup(env: &Env) -> Ctx<'_> {
    env.mock_all_auths();
    env.ledger().with_mut(|li| {
        li.protocol_version = 23;
        li.timestamp = 1_000;
    });

    let admin = Address::generate(env);
    let operator = Address::generate(env);
    let treasury = Address::generate(env);

    let ac_id = env.register(dummy_ac::DummyAC, ());
    let ac_client = dummy_ac::DummyACClient::new(env, &ac_id);
    ac_client.grant_role(&admin, &0u32);
    ac_client.grant_role(&operator, &1u32);

    let contract_id = env.register(PredifiContract, ());
    let client = PredifiContractClient::new(env, &contract_id);
    // fee_bps = 0, resolution_delay = 0, min_pool_duration = 3600, max_pred_per_user = 0
    client.init(&ac_id, &treasury, &0u32, &0u64, &3600u64, &0u32);

    let token_deployer = Address::generate(env);
    let token_contract = env.register_stellar_asset_contract_v2(token_deployer);
    let token_address = token_contract.address();
    let token = token::Client::new(env, &token_address);
    let token_admin = token::StellarAssetClient::new(env, &token_address);

    client.add_token_to_whitelist(&admin, &token_address);

    Ctx {
        client,
        token,
        token_admin,
        token_address,
        admin,
        operator,
    }
}

fn base_config(env: &Env) -> PoolConfig {
    PoolConfig {
        start_time: 0,
        description: String::from_str(env, "cancel_pool boundary pool"),
        metadata_url: String::from_str(env, "ipfs://boundary-cancel-pool"),
        min_stake: 1i128,
        max_stake: 0i128,
        min_total_stake: 1i128,
        max_total_stake: 0i128,
        initial_liquidity: 0i128,
        required_resolutions: 1u32,
        private: false,
        whitelist_key: None,
        outcome_descriptions: vec![
            env,
            String::from_str(env, "No"),
            String::from_str(env, "Yes"),
        ],
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 1. CANCELLATION WITH ACTIVE PREDICTIONS
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_privileged_operator_can_cancel_pool_with_active_predictions() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let bettor = Address::generate(&env);
    ctx.token_admin.mint(&bettor, &500);

    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Sports"),
        &base_config(&env),
    );

    ctx.client
        .place_prediction(&bettor, &pool_id, &500, &0, &None, &None);

    let reason = String::from_str(&env, "resolved off-chain, refunding");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);

    assert_eq!(ctx.client.get_pool(&pool_id).state, MarketState::Canceled);
}

// ═══════════════════════════════════════════════════════════════════════════
// 7. NO-CONTEST / INVALID-ORACLE SETTLEMENT RULES
// ═══════════════════════════════════════════════════════════════════════════

/// No-contest settlement: the operator declares the market a no-contest via
/// `cancel_pool`, which is the single explicit refund entrypoint. Fees and
/// referrals must NOT apply on this path — every participant recovers their
/// exact stake.
#[test]
fn test_no_contest_settlement_refunds_full_stake_without_fees() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Sports"),
        &base_config(&env),
    );

    let stakes = [100i128, 250, 400, 50];
    let mut bettors: alloc::vec::Vec<(Address, i128)> = alloc::vec::Vec::new();
    for (i, &amount) in stakes.iter().enumerate() {
        let user = Address::generate(&env);
        ctx.token_admin.mint(&user, &amount);
        let outcome = (i % 2) as u32;
        ctx.client
            .place_prediction(&user, &pool_id, &amount, &outcome, &None, &None);
        bettors.push((user, amount));
    }

    let total_stake: i128 = stakes.iter().sum();
    assert_eq!(ctx.token.balance(&ctx.client.address), total_stake);

    // Operator declares no-contest.
    let reason = String::from_str(&env, "no-contest: oracle inconclusive");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);
    assert_eq!(ctx.client.get_pool(&pool_id).state, MarketState::Canceled);

    // No fees/referrals: each participant recovers exactly their stake.
    let mut refunded: i128 = 0;
    for (user, amount) in &bettors {
        let refund = ctx.client.claim_winnings(user, &pool_id);
        assert_eq!(refund, *amount, "no-contest refund must equal stake exactly");
        refunded += refund;
    }

    // Aggregate accounting conservation: refunded == escrowed pool value.
    assert_eq!(refunded, total_stake);
    assert_eq!(ctx.token.balance(&ctx.client.address), 0);
}

/// Invalid-oracle settlement: when the oracle cannot produce a valid outcome,
/// the market settles under the same explicit refund policy as no-contest.
#[test]
fn test_invalid_oracle_settlement_refunds_full_stake() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Crypto"),
        &base_config(&env),
    );

    let bettor = Address::generate(&env);
    ctx.token_admin.mint(&bettor, &750);
    ctx.client
        .place_prediction(&bettor, &pool_id, &750, &1, &None, &None);

    // Oracle fails to produce a valid outcome; operator settles as refund.
    let reason = String::from_str(&env, "invalid-oracle: no valid outcome");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);
    assert_eq!(ctx.client.get_pool(&pool_id).state, MarketState::Canceled);

    let refund = ctx.client.claim_winnings(&bettor, &pool_id);
    assert_eq!(refund, 750);
    assert_eq!(ctx.token.balance(&bettor), 750);
    assert_eq!(ctx.token.balance(&ctx.client.address), 0);
}

/// Retry-safe individual refunds: repeated `claim_winnings` calls on a
/// cancelled pool must not pay twice. The second call is rejected with
/// `AlreadyClaimed`, and the contract balance is unchanged.
#[test]
fn test_repeated_refund_claims_cannot_pay_twice() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Tech"),
        &base_config(&env),
    );

    let bettor = Address::generate(&env);
    ctx.token_admin.mint(&bettor, &300);
    ctx.client
        .place_prediction(&bettor, &pool_id, &300, &0, &None, &None);

    let reason = String::from_str(&env, "no-contest");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);

    let first = ctx.client.claim_winnings(&bettor, &pool_id);
    assert_eq!(first, 300);
    assert_eq!(ctx.token.balance(&bettor), 300);

    // Retry must be rejected and must not move any funds.
    let result = ctx.client.try_claim_winnings(&bettor, &pool_id);
    assert_eq!(result.unwrap_err().unwrap(), PredifiError::AlreadyClaimed);
    assert_eq!(ctx.token.balance(&bettor), 300);
    assert_eq!(ctx.token.balance(&ctx.client.address), 0);
}

/// Property-style assertion: total refundable value never exceeds pool escrow
/// across all terminal paths (cancel / no-contest / invalid-oracle).
#[test]
fn test_total_refundable_never_exceeds_pool_escrow() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Finance"),
        &base_config(&env),
    );

    let stakes = [10i128, 20, 30, 40, 50];
    let mut bettors: alloc::vec::Vec<(Address, i128)> = alloc::vec::Vec::new();
    for (i, &amount) in stakes.iter().enumerate() {
        let user = Address::generate(&env);
        ctx.token_admin.mint(&user, &amount);
        let outcome = (i % 2) as u32;
        ctx.client
            .place_prediction(&user, &pool_id, &amount, &outcome, &None, &None);
        bettors.push((user, amount));
    }

    let escrow = ctx.token.balance(&ctx.client.address);
    let total_stake: i128 = stakes.iter().sum();
    assert_eq!(escrow, total_stake);

    let reason = String::from_str(&env, "no-contest property test");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);

    let mut refundable: i128 = 0;
    for (user, _) in &bettors {
        // Each participant's refundable amount is bounded by their stake.
        let refund = ctx.client.claim_winnings(user, &pool_id);
        refundable += refund;
        assert!(
            refundable <= escrow,
            "total refundable value must never exceed pool escrow"
        );
    }
    assert_eq!(refundable, escrow);
    assert_eq!(ctx.token.balance(&ctx.client.address), 0);
}

// ═══════════════════════════════════════════════════════════════════════════
// 2. CANCELLATION BY A NON-CREATOR, NON-PRIVILEGED CALLER
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_cancel_by_random_non_creator_non_privileged_caller_is_rejected() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let random_caller = Address::generate(&env);

    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Finance"),
        &base_config(&env),
    );

    let reason = String::from_str(&env, "trying to cancel someone else's pool");
    let result = ctx.client.try_cancel_pool(&random_caller, &pool_id, &reason);
    assert_eq!(result.unwrap_err().unwrap(), PredifiError::Unauthorized);
}

#[test]
fn test_creator_cannot_cancel_once_bets_exceed_initial_liquidity() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let bettor = Address::generate(&env);
    ctx.token_admin.mint(&bettor, &200);

    let end_time = 10_000u64;
    // initial_liquidity = 0, so any bet at all pushes total_stake above it.
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Finance"),
        &base_config(&env),
    );

    ctx.client
        .place_prediction(&bettor, &pool_id, &200, &1, &None, &None);

    let reason = String::from_str(&env, "creator wants out after bets placed");
    let result = ctx.client.try_cancel_pool(&creator, &pool_id, &reason);
    assert_eq!(result.unwrap_err().unwrap(), PredifiError::Unauthorized);
}

#[test]
fn test_creator_can_cancel_when_no_bets_beyond_initial_liquidity() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Finance"),
        &base_config(&env),
    );

    // No predictions placed — total_stake (0) <= initial_liquidity (0).
    let reason = String::from_str(&env, "creator cancels their own empty pool");
    ctx.client.cancel_pool(&creator, &pool_id, &reason);

    assert_eq!(ctx.client.get_pool(&pool_id).state, MarketState::Canceled);
}

// ═══════════════════════════════════════════════════════════════════════════
// 3. CANCELLATION OF AN ALREADY-RESOLVED POOL
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_cancel_already_resolved_pool_is_rejected() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Crypto"),
        &base_config(&env),
    );

    env.ledger().with_mut(|li| li.timestamp = end_time);
    ctx.client.resolve_pool(&ctx.operator, &pool_id, &0u32);
    assert_eq!(ctx.client.get_pool(&pool_id).state, MarketState::Resolved);

    let reason = String::from_str(&env, "trying to cancel a resolved pool");
    let result = ctx.client.try_cancel_pool(&ctx.operator, &pool_id, &reason);
    assert_eq!(result.unwrap_err().unwrap(), PredifiError::InvalidPoolState);
}

// ═══════════════════════════════════════════════════════════════════════════
// 4. CANCELLATION OF AN ALREADY-CANCELLED POOL
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_cancel_already_cancelled_pool_is_rejected() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Tech"),
        &base_config(&env),
    );

    let reason1 = String::from_str(&env, "first cancellation");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason1);
    assert_eq!(ctx.client.get_pool(&pool_id).state, MarketState::Canceled);

    let reason2 = String::from_str(&env, "second cancellation attempt");
    let result = ctx
        .client
        .try_cancel_pool(&ctx.operator, &pool_id, &reason2);
    assert_eq!(result.unwrap_err().unwrap(), PredifiError::InvalidPoolState);
}

// ═══════════════════════════════════════════════════════════════════════════
// 5. STATE CONSISTENCY AFTER CANCELLATION — ALL BALANCES REFUNDABLE
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_all_participants_can_refund_their_exact_stake_after_cancellation() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Sports"),
        &base_config(&env),
    );

    let stakes = [100i128, 250, 400, 50];
    let mut bettors: alloc::vec::Vec<(Address, i128)> = alloc::vec::Vec::new();
    for (i, &amount) in stakes.iter().enumerate() {
        let user = Address::generate(&env);
        ctx.token_admin.mint(&user, &amount);
        let outcome = (i % 2) as u32;
        ctx.client
            .place_prediction(&user, &pool_id, &amount, &outcome, &None, &None);
        bettors.push((user, amount));
    }

    let total_stake: i128 = stakes.iter().sum();
    assert_eq!(ctx.client.get_pool(&pool_id).total_stake, total_stake);
    assert_eq!(ctx.token.balance(&ctx.client.address), total_stake);

    let reason = String::from_str(&env, "operator cancels pool with mixed stakes");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);
    assert_eq!(ctx.client.get_pool(&pool_id).state, MarketState::Canceled);

    // ── Pause matrix: cancel scope paused rejects cancel_pool ──────────────
    let pause_env = Env::default();
    let pause_ctx = setup(&pause_env);
    let pause_creator = Address::generate(&pause_env);
    let pause_pool = pause_ctx.client.create_pool(
        &pause_creator,
        &end_time,
        &pause_ctx.token_address,
        &2u32,
        &symbol_short!("Sports"),
        &base_config(&pause_env),
    );
    pause_ctx
        .client
        .set_pause(&pause_ctx.admin, &PauseScope::Cancel, &true);
    assert!(pause_ctx.client.get_pause_state(&PauseScope::Cancel));
    let paused_reason = String::from_str(&pause_env, "paused cancel");
    let paused_result =
        pause_ctx
            .client
            .try_cancel_pool(&pause_ctx.operator, &pause_pool, &paused_reason);
    assert_eq!(paused_result.unwrap_err().unwrap(), PredifiError::Paused);
    pause_ctx
        .client
        .set_pause(&pause_ctx.admin, &PauseScope::Cancel, &false);
    assert!(!pause_ctx.client.get_pause_state(&PauseScope::Cancel));
    pause_ctx
        .client
        .cancel_pool(&pause_ctx.operator, &pause_pool, &paused_reason);
    assert_eq!(
        pause_ctx.client.get_pool(&pause_pool).state,
        MarketState::Canceled
    );

    // Every bettor gets back exactly their original stake via claim_winnings
    // (the cancel-state branch pays 100% principal, no fee).
    for (user, amount) in &bettors {
        let refund = ctx.client.claim_winnings(user, &pool_id);
        assert_eq!(
            refund, *amount,
            "refund must equal the original stake exactly"
        );
        assert_eq!(ctx.token.balance(user), *amount);
    }

    // All funds have been returned; contract balance must be exactly zero.
    assert_eq!(
        ctx.token.balance(&ctx.client.address),
        0,
        "contract must hold zero residual balance once every refund is claimed"
    );

    // Double-claiming a refund must be rejected exactly like a double-claim
    // on a resolved pool (INV-3 applies uniformly to both pool outcomes).
    let (first_user, _) = &bettors[0];
    let result = ctx.client.try_claim_winnings(first_user, &pool_id);
    assert_eq!(result.unwrap_err().unwrap(), PredifiError::AlreadyClaimed);
}

// ═══════════════════════════════════════════════════════════════════════════
// 6. OVERDUE-POOL FAILSAFE CANCELLATION
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_overdue_pool_can_be_cancelled_by_any_address() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let random_caller = Address::generate(&env);

    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Politics"),
        &base_config(&env),
    );

    // CANCELATION_DELAY = 604_800 seconds (7 days) after end_time.
    env.ledger()
        .with_mut(|li| li.timestamp = end_time + 604_800 + 1);

    let reason = String::from_str(&env, "pool overdue, unlocking via failsafe");
    ctx.client.cancel_pool(&random_caller, &pool_id, &reason);

    assert_eq!(ctx.client.get_pool(&pool_id).state, MarketState::Canceled);
}

#[test]
fn test_pool_not_yet_overdue_still_rejects_random_caller() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let random_caller = Address::generate(&env);

    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Politics"),
        &base_config(&env),
    );

    // Exactly at the overdue boundary (not past it): end_time + CANCELATION_DELAY.
    // The check is `current_time > overdue_threshold`, so equality is NOT overdue.
    env.ledger()
        .with_mut(|li| li.timestamp = end_time + 604_800);

    let reason = String::from_str(&env, "not yet overdue");
    let result = ctx
        .client
        .try_cancel_pool(&random_caller, &pool_id, &reason);
    assert_eq!(result.unwrap_err().unwrap(), PredifiError::Unauthorized);
}

// ═══════════════════════════════════════════════════════════════════════════
// 8. EMERGENCY CANCELLATION COMPENSATION SEMANTICS (issue #414)
// ═══════════════════════════════════════════════════════════════════════════
//
// Compensation contract for emergency cancellation:
//
// * **Principal refund** — every staker, on every outcome, recovers their
//   exact stake. No stake is ever forfeited on the cancel path.
// * **Fee waiver / reversal** — cancellation waives the protocol fee. Even
//   when the pool was created with a non-zero `fee_bps`, the cancel path pays
//   out 100% of principal and never routes a fee to the treasury.
// * **Referral adjustment** — referral rewards are only paid on the resolved
//   payout path. On cancellation the referrer receives nothing and the
//   referred staker still recovers their full principal.
// * **Canonical event emission** — cancellation emits the canonical
//   `pool_cancelled` event exactly once per pool, and no payout event is
//   emitted for the cancel path.
// * **Atomicity** — a failed cancellation (unauthorized, invalid state,
//   paused) leaves pool state, escrow, and participant balances untouched.
// * **Escrow conservation** — across all participants, total refunds equal
//   total escrow exactly and the contract drains to zero.

/// Emergency cancellation must waive the protocol fee: with a non-zero
/// `fee_bps`, a resolved pool would route a fee to the treasury, but the
/// cancel path must pay out 100% of principal and leave the treasury at zero.
#[test]
fn test_emergency_cancel_waives_protocol_fee() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|li| {
        li.protocol_version = 23;
        li.timestamp = 1_000;
    });

    let admin = Address::generate(&env);
    let operator = Address::generate(&env);
    let treasury = Address::generate(&env);

    let ac_id = env.register(dummy_ac::DummyAC, ());
    let ac_client = dummy_ac::DummyACClient::new(&env, &ac_id);
    ac_client.grant_role(&admin, &0u32);
    ac_client.grant_role(&operator, &1u32);

    let contract_id = env.register(PredifiContract, ());
    let client = PredifiContractClient::new(&env, &contract_id);
    // fee_bps = 500 (5%), resolution_delay = 0, min_pool_duration = 3600
    client.init(&ac_id, &treasury, &500u32, &0u64, &3600u64, &0u32);

    let token_deployer = Address::generate(&env);
    let token_contract = env.register_stellar_asset_contract_v2(token_deployer);
    let token_address = token_contract.address();
    let token = token::Client::new(&env, &token_address);
    let token_admin = token::StellarAssetClient::new(&env, &token_address);
    client.add_token_to_whitelist(&admin, &token_address);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = client.create_pool(
        &creator,
        &end_time,
        &token_address,
        &2u32,
        &symbol_short!("Sports"),
        &base_config(&env),
    );

    let stakes = [100i128, 250, 400, 50];
    let mut bettors: alloc::vec::Vec<(Address, i128)> = alloc::vec::Vec::new();
    for (i, &amount) in stakes.iter().enumerate() {
        let user = Address::generate(&env);
        token_admin.mint(&user, &amount);
        let outcome = (i % 2) as u32;
        client.place_prediction(&user, &pool_id, &amount, &outcome, &None, &None);
        bettors.push((user, amount));
    }

    let total_stake: i128 = stakes.iter().sum();
    assert_eq!(token.balance(&client.address), total_stake);

    let reason = String::from_str(&env, "emergency: fee must be waived");
    client.cancel_pool(&operator, &pool_id, &reason);

    let mut refunded: i128 = 0;
    for (user, amount) in &bettors {
        let refund = client.claim_winnings(user, &pool_id);
        assert_eq!(refund, *amount, "cancel path must pay 100% principal");
        refunded += refund;
    }

    assert_eq!(refunded, total_stake);
    assert_eq!(
        token.balance(&treasury),
        0,
        "treasury must receive no fee on the cancel path"
    );
    assert_eq!(token.balance(&client.address), 0);
}

/// Referral adjustment: a staker who was referred still recovers their full
/// principal on cancellation, and the referrer receives no reward because
/// referral payouts only apply to the resolved payout path.
#[test]
fn test_emergency_cancel_referral_receives_no_reward() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let referrer = Address::generate(&env);
    let referred = Address::generate(&env);
    ctx.token_admin.mint(&referred, &600);

    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Sports"),
        &base_config(&env),
    );

    ctx.client.place_prediction(
        &referred,
        &pool_id,
        &600,
        &1,
        &Some(referrer.clone()),
        &None,
    );

    let reason = String::from_str(&env, "emergency: referral must not be paid");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);

    let refund = ctx.client.claim_winnings(&referred, &pool_id);
    assert_eq!(refund, 600, "referred staker recovers full principal");
    assert_eq!(ctx.token.balance(&referred), 600);
    assert_eq!(
        ctx.token.balance(&referrer),
        0,
        "referrer must receive no reward on the cancel path"
    );
    assert_eq!(ctx.token.balance(&ctx.client.address), 0);
}

/// Canonical event emission: cancellation emits `pool_cancelled` exactly once
/// for the pool, and the cancel path emits no payout event.
#[test]
fn test_emergency_cancel_emits_canonical_event_once() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let bettor = Address::generate(&env);
    ctx.token_admin.mint(&bettor, &200);

    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Tech"),
        &base_config(&env),
    );

    ctx.client
        .place_prediction(&bettor, &pool_id, &200, &0, &None, &None);

    let reason = String::from_str(&env, "emergency: canonical event check");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);

    let cancel_events = env.events().all().filter(|(_, topics, _)| {
        topics
            .get(0)
            .map(|t| t == symbol_short!("pool_cancelled").into())
            .unwrap_or(false)
    });
    assert_eq!(
        cancel_events.count(),
        1,
        "cancel_pool must emit exactly one canonical pool_cancelled event"
    );

    // Refund claims on the cancel path must not emit payout events.
    let _ = ctx.client.claim_winnings(&bettor, &pool_id);
    let payout_events = env.events().all().filter(|(_, topics, _)| {
        topics
            .get(0)
            .map(|t| t == symbol_short!("payout").into())
            .unwrap_or(false)
    });
    assert_eq!(
        payout_events.count(),
        0,
        "cancel refund path must not emit payout events"
    );
}

/// Atomicity: a rejected cancellation (unauthorized caller) must leave pool
/// state, escrow, and participant balances completely untouched.
#[test]
fn test_failed_emergency_cancel_leaves_state_and_escrow_untouched() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let bettor = Address::generate(&env);
    let random_caller = Address::generate(&env);
    ctx.token_admin.mint(&bettor, &350);

    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Finance"),
        &base_config(&env),
    );

    ctx.client
        .place_prediction(&bettor, &pool_id, &350, &1, &None, &None);

    let escrow_before = ctx.token.balance(&ctx.client.address);
    let bettor_before = ctx.token.balance(&bettor);
    let pool_before = ctx.client.get_pool(&pool_id);

    let reason = String::from_str(&env, "unauthorized emergency cancel");
    let result = ctx
        .client
        .try_cancel_pool(&random_caller, &pool_id, &reason);
    assert_eq!(result.unwrap_err().unwrap(), PredifiError::Unauthorized);

    // No partial state: pool, escrow, and balances are unchanged.
    let pool_after = ctx.client.get_pool(&pool_id);
    assert_eq!(pool_after.state, pool_before.state);
    assert_eq!(pool_after.state, MarketState::Active);
    assert_eq!(pool_after.total_stake, pool_before.total_stake);
    assert_eq!(ctx.token.balance(&ctx.client.address), escrow_before);
    assert_eq!(ctx.token.balance(&bettor), bettor_before);

    // The pool remains cancellable by a privileged caller afterwards.
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);
    assert_eq!(ctx.client.get_pool(&pool_id).state, MarketState::Canceled);
}

/// Escrow conservation across all participants: a single staker with multiple
/// predictions on different outcomes recovers the sum of all their stakes, and
/// the contract drains to zero once every participant has claimed.
#[test]
fn test_escrow_conservation_with_multi_prediction_participants() {
    let env = Env::default();
    let ctx = setup(&env);

    let creator = Address::generate(&env);
    let end_time = 10_000u64;
    let pool_id = ctx.client.create_pool(
        &creator,
        &end_time,
        &ctx.token_address,
        &2u32,
        &symbol_short!("Sports"),
        &base_config(&env),
    );

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    ctx.token_admin.mint(&alice, &1_000);
    ctx.token_admin.mint(&bob, &500);

    // Alice stakes on both outcomes; Bob stakes on one.
    ctx.client
        .place_prediction(&alice, &pool_id, &300, &0, &None, &None);
    ctx.client
        .place_prediction(&alice, &pool_id, &200, &1, &None, &None);
    ctx.client
        .place_prediction(&bob, &pool_id, &500, &1, &None, &None);

    let total_stake: i128 = 1_000;
    assert_eq!(ctx.token.balance(&ctx.client.address), total_stake);

    let reason = String::from_str(&env, "emergency: multi-prediction conservation");
    ctx.client.cancel_pool(&ctx.operator, &pool_id, &reason);

    let alice_refund = ctx.client.claim_winnings(&alice, &pool_id);
    assert_eq!(alice_refund, 500, "alice recovers sum of both stakes");
    let bob_refund = ctx.client.claim_winnings(&bob, &pool_id);
    assert_eq!(bob_refund, 500, "bob recovers his stake");

    assert_eq!(alice_refund + bob_refund, total_stake);
    assert_eq!(ctx.token.balance(&alice), 1_000);
    assert_eq!(ctx.token.balance(&bob), 500);
    assert_eq!(ctx.token.balance(&ctx.client.address), 0);
}

extern crate alloc;
