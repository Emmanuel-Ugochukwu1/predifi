#![cfg(test)]

extern crate std;

use crate::test::ROLE_ADMIN;
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token, vec, Address, BytesN, Env, String, Symbol,
};

#[test]
fn test_set_fee_bps_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_fee_bps(&attacker, &500);
    assert!(result.is_err());
}

#[test]
fn test_set_treasury_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_treasury(&attacker, &Address::generate(&env));
    assert!(result.is_err());
}

#[test]
fn test_add_oracle_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_add_oracle(&attacker, &Address::generate(&env));
    assert!(result.is_err());
}

#[test]
fn test_remove_oracle_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);
    let attacker = Address::generate(&env);
    let oracle = Address::generate(&env);
    client.add_oracle(&admin, &oracle);
    let result = client.try_remove_oracle(&attacker, &oracle);
    assert!(result.is_err());
}

#[test]
fn test_upgrade_contract_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_upgrade_contract(&attacker, &BytesN::from_array(&env, &[0u8; 32]));
    assert!(result.is_err());
}

#[test]
fn test_withdraw_treasury_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_withdraw_treasury(
        &attacker,
        &_token_address,
        &1000,
        &Address::generate(&env),
    );
    assert!(result.is_err());
}

#[test]
fn test_pause_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.pause(&attacker);
    }));
    assert!(result.is_err());
}

#[test]
fn test_unpause_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.unpause(&attacker);
    }));
    assert!(result.is_err());
}

#[test]
fn test_set_resolution_delay_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_resolution_delay(&attacker, &3600);
    assert!(result.is_err());
}

#[test]
fn test_set_min_stake_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_min_stake(&attacker, &100);
    assert!(result.is_err());
}

#[test]
fn test_add_token_to_whitelist_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_add_token_to_whitelist(&attacker, &Address::generate(&env));
    assert!(result.is_err());
}

#[test]
fn test_remove_token_from_whitelist_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_remove_token_from_whitelist(&attacker, &Address::generate(&env));
    assert!(result.is_err());
}

#[test]
fn test_set_prediction_cooldown_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_prediction_cooldown(&attacker, &60);
    assert!(result.is_err());
}

#[test]
fn test_set_max_predictions_per_user_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_max_predictions_per_user(&attacker, &10);
    assert!(result.is_err());
}

#[test]
fn test_set_claim_window_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_claim_window(&attacker, &86400);
    assert!(result.is_err());
}

#[test]
fn test_set_min_pool_duration_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_min_pool_duration(&attacker, &7200);
    assert!(result.is_err());
}

#[test]
fn test_init_oracle_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_init_oracle(&attacker, &Address::generate(&env), &300, &100);
    assert!(result.is_err());
}

#[test]
fn test_set_fee_tiers_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let tier = crate::FeeTier {
        stake_threshold: 1000,
        fee_bps: 100,
    };
    let result = client.try_set_fee_tiers(&attacker, &vec![&env, tier]);
    assert!(result.is_err());
}

#[test]
fn test_set_referral_rate_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_referral_rate(&attacker, &500);
    assert!(result.is_err());
}

#[test]
fn test_set_referral_volume_threshold_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_set_referral_volume_threshold(&attacker, &1000);
    assert!(result.is_err());
}

#[test]
fn test_emergency_withdraw_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_emergency_withdraw(
        &attacker,
        &_token_address,
        &Address::generate(&env),
        &1000,
    );
    assert!(result.is_err());
}

#[test]
fn test_migrate_state_rejects_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let attacker = Address::generate(&env);
    let result = client.try_migrate_state(&attacker);
    assert!(result.is_err());
}

// ---------------------------------------------------------------------------
// #403: Threshold multisignature control for protocol administration
// ---------------------------------------------------------------------------

/// Helper: enroll `signers` as multisig signers with the given threshold.
fn setup_multisig(
    env: &Env,
    ac_client: &crate::access_control::AccessControlClient<'_>,
    client: &crate::PredifiContractClient<'_>,
    admin: &Address,
    signers: &[Address],
    threshold: u32,
) {
    for signer in signers {
        client.add_multisig_signer(admin, signer);
    }
    client.set_multisig_threshold(admin, &threshold);
    let _ = (env, ac_client);
}

#[test]
fn test_multisig_threshold_satisfied_executes_action() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    let s1 = Address::generate(&env);
    let s2 = Address::generate(&env);
    let s3 = Address::generate(&env);
    setup_multisig(&env, &ac_client, &client, &admin, &[s1.clone(), s2.clone(), s3.clone()], 2);

    let proposal_id = client.propose_admin_action(&s1, &Symbol::new(&env, "set_fee_bps"), &500);
    client.approve_admin_action(&s1, &proposal_id);
    client.approve_admin_action(&s2, &proposal_id);
    client.execute_admin_action(&s3, &proposal_id);

    assert_eq!(client.get_fee_bps(), 500);
}

#[test]
fn test_multisig_below_threshold_does_not_execute() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    let s1 = Address::generate(&env);
    let s2 = Address::generate(&env);
    let s3 = Address::generate(&env);
    setup_multisig(&env, &ac_client, &client, &admin, &[s1.clone(), s2.clone(), s3.clone()], 2);

    let proposal_id = client.propose_admin_action(&s1, &Symbol::new(&env, "set_fee_bps"), &500);
    client.approve_admin_action(&s1, &proposal_id);
    let result = client.try_execute_admin_action(&s3, &proposal_id);
    assert!(result.is_err());
    assert_ne!(client.get_fee_bps(), 500);
}

#[test]
fn test_multisig_duplicate_signer_approval_is_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    let s1 = Address::generate(&env);
    let s2 = Address::generate(&env);
    setup_multisig(&env, &ac_client, &client, &admin, &[s1.clone(), s2.clone()], 2);

    let proposal_id = client.propose_admin_action(&s1, &Symbol::new(&env, "set_fee_bps"), &500);
    client.approve_admin_action(&s1, &proposal_id);
    // Same signer approving twice must not count toward the threshold.
    let result = client.try_approve_admin_action(&s1, &proposal_id);
    assert!(result.is_err());
    let exec = client.try_execute_admin_action(&s2, &proposal_id);
    assert!(exec.is_err());
}

#[test]
fn test_multisig_unauthorized_proposal_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    let s1 = Address::generate(&env);
    setup_multisig(&env, &ac_client, &client, &admin, &[s1.clone()], 1);

    let attacker = Address::generate(&env);
    let result = client.try_propose_admin_action(&attacker, &Symbol::new(&env, "set_fee_bps"), &500);
    assert!(result.is_err());
}

#[test]
fn test_multisig_unauthorized_approval_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    let s1 = Address::generate(&env);
    let s2 = Address::generate(&env);
    setup_multisig(&env, &ac_client, &client, &admin, &[s1.clone(), s2.clone()], 2);

    let proposal_id = client.propose_admin_action(&s1, &Symbol::new(&env, "set_fee_bps"), &500);
    let attacker = Address::generate(&env);
    let result = client.try_approve_admin_action(&attacker, &proposal_id);
    assert!(result.is_err());
}

#[test]
fn test_multisig_unauthorized_execution_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    let s1 = Address::generate(&env);
    let s2 = Address::generate(&env);
    setup_multisig(&env, &ac_client, &client, &admin, &[s1.clone(), s2.clone()], 2);

    let proposal_id = client.propose_admin_action(&s1, &Symbol::new(&env, "set_fee_bps"), &500);
    client.approve_admin_action(&s1, &proposal_id);
    client.approve_admin_action(&s2, &proposal_id);

    let attacker = Address::generate(&env);
    let result = client.try_execute_admin_action(&attacker, &proposal_id);
    assert!(result.is_err());
}

#[test]
fn test_multisig_signer_enrollment_and_rotation() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    let s1 = Address::generate(&env);
    let s2 = Address::generate(&env);
    setup_multisig(&env, &ac_client, &client, &admin, &[s1.clone(), s2.clone()], 2);

    // Rotate: remove s2, enroll s3.
    let s3 = Address::generate(&env);
    client.remove_multisig_signer(&admin, &s2);
    client.add_multisig_signer(&admin, &s3);

    // Removed signer can no longer approve.
    let proposal_id = client.propose_admin_action(&s1, &Symbol::new(&env, "set_fee_bps"), &500);
    let removed_approval = client.try_approve_admin_action(&s2, &proposal_id);
    assert!(removed_approval.is_err());

    // New signer can approve and satisfy threshold.
    client.approve_admin_action(&s1, &proposal_id);
    client.approve_admin_action(&s3, &proposal_id);
    client.execute_admin_action(&s3, &proposal_id);
    assert_eq!(client.get_fee_bps(), 500);
}

#[test]
fn test_multisig_emergency_recovery_restores_control() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    let s1 = Address::generate(&env);
    let s2 = Address::generate(&env);
    setup_multisig(&env, &ac_client, &client, &admin, &[s1.clone(), s2.clone()], 2);

    // Emergency recovery is gated by the admin role and resets signers/threshold.
    let recovery_signer = Address::generate(&env);
    client.emergency_recover_multisig(&admin, &recovery_signer, &1);

    // Old signers are no longer authorized.
    let old_proposal = client.try_propose_admin_action(&s1, &Symbol::new(&env, "set_fee_bps"), &500);
    assert!(old_proposal.is_err());

    // Recovered signer can operate with the new threshold.
    let proposal_id =
        client.propose_admin_action(&recovery_signer, &Symbol::new(&env, "set_fee_bps"), &500);
    client.approve_admin_action(&recovery_signer, &proposal_id);
    client.execute_admin_action(&recovery_signer, &proposal_id);
    assert_eq!(client.get_fee_bps(), 500);
}

#[test]
fn test_multisig_replay_protection_prevents_double_execution() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    let s1 = Address::generate(&env);
    let s2 = Address::generate(&env);
    setup_multisig(&env, &ac_client, &client, &admin, &[s1.clone(), s2.clone()], 2);

    let proposal_id = client.propose_admin_action(&s1, &Symbol::new(&env, "set_fee_bps"), &500);
    client.approve_admin_action(&s1, &proposal_id);
    client.approve_admin_action(&s2, &proposal_id);
    client.execute_admin_action(&s2, &proposal_id);

    // Re-executing the same proposal must fail.
    let replay = client.try_execute_admin_action(&s2, &proposal_id);
    assert!(replay.is_err());
}

#[test]
fn test_multisig_legacy_single_admin_gated_by_compatibility_flag() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac_client, client, _token_address, _token, _token_admin, _treasury, _operator, _creator) =
        crate::test::setup(&env);
    let admin = Address::generate(&env);
    ac_client.grant_role(&admin, &ROLE_ADMIN);

    // With multisig disabled, legacy single-admin path remains available.
    client.set_multisig_enabled(&admin, &false);
    client.set_fee_bps(&admin, &250);
    assert_eq!(client.get_fee_bps(), 250);

    // Once enabled, legacy single-admin path is rejected.
    client.set_multisig_enabled(&admin, &true);
    let legacy = client.try_set_fee_bps(&admin, &300);
    assert!(legacy.is_err());
}
