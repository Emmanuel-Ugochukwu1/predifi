//! Reviewed-upgrade flow tests (#417).
#![cfg(test)]

use super::*;
use crate::constants::{UPGRADE_PROPOSAL_TTL_SECONDS, UPGRADE_TIMELOCK_SECONDS};
use crate::test::setup;
use soroban_sdk::{testutils::Address as _, String};

fn why(env: &Env) -> String {
    String::from_str(env, "fix oracle rounding; audit #123")
}

fn advance(env: &Env, secs: u64) {
    env.ledger().with_mut(|l| l.timestamp += secs);
}

#[test]
fn upgrade_without_proposal_is_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac, client, _, _, _, _, _, _) = setup(&env);
    let admin = Address::generate(&env);
    ac.grant_role(&admin, &0u32);
    let h = BytesN::from_array(&env, &[1u8; 32]);
    assert_eq!(
        client.try_upgrade_contract(&admin, &h),
        Err(Ok(PredifiError::UpgradeNotProposed))
    );
}

#[test]
fn upgrade_blocked_until_timelock_and_hash_must_match() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac, client, _, _, _, _, _, _) = setup(&env);
    let admin = Address::generate(&env);
    ac.grant_role(&admin, &0u32);
    let h = BytesN::from_array(&env, &[1u8; 32]);
    client.propose_upgrade(&admin, &h, &why(&env));
    assert_eq!(client.get_pending_upgrade().unwrap().wasm_hash, h);
    assert_eq!(
        client.try_upgrade_contract(&admin, &h),
        Err(Ok(PredifiError::UpgradeTimelockActive))
    );
    advance(&env, UPGRADE_TIMELOCK_SECONDS);
    let other = BytesN::from_array(&env, &[2u8; 32]);
    assert_eq!(
        client.try_upgrade_contract(&admin, &other),
        Err(Ok(PredifiError::UpgradeHashMismatch))
    );
}

#[test]
fn proposal_expires() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac, client, _, _, _, _, _, _) = setup(&env);
    let admin = Address::generate(&env);
    ac.grant_role(&admin, &0u32);
    let h = BytesN::from_array(&env, &[1u8; 32]);
    client.propose_upgrade(&admin, &h, &why(&env));
    advance(&env, UPGRADE_PROPOSAL_TTL_SECONDS + 1);
    assert_eq!(
        client.try_upgrade_contract(&admin, &h),
        Err(Ok(PredifiError::UpgradeProposalExpired))
    );
}

#[test]
fn rationale_is_required_and_bounded() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac, client, _, _, _, _, _, _) = setup(&env);
    let admin = Address::generate(&env);
    ac.grant_role(&admin, &0u32);
    let h = BytesN::from_array(&env, &[1u8; 32]);
    assert_eq!(
        client.try_propose_upgrade(&admin, &h, &String::from_str(&env, "")),
        Err(Ok(PredifiError::InvalidUpgradeRationale))
    );
    let long = "x".repeat(257);
    assert_eq!(
        client.try_propose_upgrade(&admin, &h, &String::from_str(&env, &long)),
        Err(Ok(PredifiError::InvalidUpgradeRationale))
    );
}

#[test]
fn cancel_clears_proposal_and_blocks_execution() {
    let env = Env::default();
    env.mock_all_auths();
    let (ac, client, _, _, _, _, _, _) = setup(&env);
    let admin = Address::generate(&env);
    ac.grant_role(&admin, &0u32);
    let h = BytesN::from_array(&env, &[1u8; 32]);
    assert_eq!(
        client.try_cancel_upgrade(&admin),
        Err(Ok(PredifiError::UpgradeNotProposed))
    );
    client.propose_upgrade(&admin, &h, &why(&env));
    client.cancel_upgrade(&admin);
    assert!(client.get_pending_upgrade().is_none());
    advance(&env, UPGRADE_TIMELOCK_SECONDS);
    assert_eq!(
        client.try_upgrade_contract(&admin, &h),
        Err(Ok(PredifiError::UpgradeNotProposed))
    );
}

#[test]
fn non_admin_cannot_propose_or_cancel() {
    let env = Env::default();
    env.mock_all_auths();
    let (_, client, _, _, _, _, operator, _) = setup(&env);
    let h = BytesN::from_array(&env, &[1u8; 32]);
    assert!(client.try_propose_upgrade(&operator, &h, &why(&env)).is_err());
    assert!(client.try_cancel_upgrade(&operator).is_err());
}
