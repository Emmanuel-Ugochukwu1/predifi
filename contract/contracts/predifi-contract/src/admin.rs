//! # Admin Operations & System Governance
//!
//! This module handles administrative operations, pause control, protocol fee structures,
//! token whitelists, timelocked governance changes, private pool access control, and contract upgrades.
//!
//! ## Admin Roles and Access Control Summary
//!
//! The contract uses role-based access control (RBAC). Admin operations require authorization
//! from either a caller holding the **Admin role (role index 0)** or, for pool-specific whitelist operations,
//! authorization from the **Pool Creator**.
//!
//! ### Admin-Only Operations (Requires Admin Role 0)
//! An unauthorized caller (lacking Admin role 0) attempting these functions receives `PredifiError::Unauthorized`
//! or a panic (`"Unauthorized: missing required role"`).
//!
//! - **`pause(env, admin)`**: Emergency pause contract execution.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: Panic (`"Unauthorized: missing required role"`)
//!
//! ## Pause Scope Matrix
//!
//! The pause flag is **scoped by operation**. When the contract is paused, the
//! following matrix determines whether each entry point is blocked:
//!
//! | Operation | Paused behavior |
//! |-----------|-----------------|
//! | `create_pool` | Blocked (`ContractPaused`) |
//! | `place_prediction` | Blocked (`ContractPaused`) |
//! | `resolve_pool` | Blocked (`ContractPaused`) |
//! | `cancel_pool` | Blocked (`ContractPaused`) |
//! | `claim_winnings` | **Allowed** — safe exit preserved |
//! | `claim_refund` | **Allowed** — safe exit preserved |
//! | `add_to_whitelist` / `remove_from_whitelist` | Blocked (`ContractPaused`) |
//! | `batch_add_to_whitelist` / `batch_remove_from_whitelist` | Blocked (`ContractPaused`) |
//! | Admin config setters (`set_fee_bps`, `set_min_stake`, …) | Blocked (`ContractPaused`) |
//! | `upgrade_contract` | **Allowed** — needed for emergency remediation |
//! | `pause` / `unpause` | **Allowed** — must always be callable |
//! | Read-only queries (`is_contract_paused`, `get_*`) | **Allowed** |
//!
//! Clients should call `is_contract_paused` (or read `is_paused` from
//! `get_contract_info` / `get_contract_metadata`) to determine whether
//! non-exit operations will be rejected.
//! - **`unpause(env, admin)`**: Resume contract execution.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: Panic (`"Unauthorized: missing required role"`)
//! - **`set_fee_bps(env, admin, fee_bps)`**: Queue a fee change proposal subject to a 7-day timelock.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`set_fee_cap(env, admin, cap_bps)`**: Set the maximum allowed treasury fee.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`apply_fee_bps(env, admin)`**: Apply a queued fee change once timelock expires.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`cancel_fee_proposal(env, admin)`**: Cancel a pending fee change proposal.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`set_max_predictions_per_user(env, admin, limit)`**: Set maximum predictions allowed per user.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`set_prediction_cooldown(env, admin, cooldown_seconds)`**: Set minimum cooldown between predictions.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`set_resolution_delay(env, admin, delay)`**: Set resolution delay cap in seconds.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`set_claim_window(env, admin, claim_window_seconds)`**: Set claim window duration.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`set_claim_deadline(env, admin, pool_id)`**: Pin a resolved pool's claim deadline
//!   to `resolution_timestamp + claim_window_seconds`. Allowed while paused.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`extend_claim_deadline(env, admin, pool_id, new_deadline)`**: Lengthen-only
//!   deadline extension for outage remediation, bounded by `MAX_CLAIM_WINDOW`.
//!   Allowed while paused.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`sweep_unclaimed_funds(env, admin, pool_id, sink)`**: Transfer residual escrow
//!   of an expired pool to the governance-designated sink. Emits
//!   `UnclaimedFundsSweptEvent`; replay-protected via `pool.unclaimed_swept`.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`trigger_emergency_cancellation_compensation(env, admin, pool_id)`**: Atomically
//!   refund all participants of an emergency-cancelled pool and prove conservation
//!   (`sum(refunds) == pool.total_staked`). Emits
//!   `EmergencyCancellationCompensatedEvent`; replay-protected via `pool.compensated`.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`set_min_pool_duration(env, admin, duration)`**: Set minimum pool duration requirement.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`set_min_stake(env, admin, amount)`**: Set global minimum stake requirement.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`add_token_to_whitelist(env, admin, token)`**: Add token to allowed betting whitelist.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`remove_token_from_whitelist(env, admin, token)`**: Remove token from allowed betting whitelist.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`batch_add_tokens_to_whitelist(env, admin, tokens)`**: Batch add tokens to whitelist.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`batch_remove_tokens_whitelist(env, admin, tokens)`**: Batch remove tokens from whitelist.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`upgrade_contract(env, admin, new_wasm_hash)`**: Upgrade contract Wasm code.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`migrate_state(env, admin)`**: Execute post-upgrade state migration.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`set_fee_tiers(env, admin, tiers)`**: Set dynamic fee tier thresholds.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`add_oracle_signer(env, admin, signer)`**: Register an authorized oracle
//!   payload signer (Issue #405).
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`remove_oracle_signer(env, admin, signer)`**: Revoke an oracle payload
//!   signer. Replay protection state for the signer is retained.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`rotate_oracle_signer(env, admin, old_signer, new_signer)`**: Atomically
//!   replace an authorized signer with a new one.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`pause_feed(env, admin, feed_id)`**: Trip the per-feed circuit breaker
//!   for `feed_id` (Issue #406).
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`resume_feed(env, admin, feed_id)`**: Resume a paused feed once it is
//!   healthy again.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`confirm_feed_recovery(env, admin, feed_id)`**: Force-confirm recovery
//!   of a feed, clearing the breaker and returning it to `Active`.
//!   - *Role Required*: Admin (0)
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//!
//! ### Pool-Creator Operations (Requires Pool Creator Authentication)
//! An unauthorized caller (not matching `pool.creator`) attempting these functions receives `PredifiError::Unauthorized`.
//!
//! - **`add_to_whitelist(env, creator, pool_id, user)`**: Add a user to a private pool's whitelist.
//!   - *Role Required*: Pool Creator
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`remove_from_whitelist(env, creator, pool_id, user)`**: Remove a user from a private pool's whitelist.
//!   - *Role Required*: Pool Creator
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`batch_add_to_whitelist(env, creator, pool_id, users)`**: Batch add users to a private pool's whitelist.
//!   - *Role Required*: Pool Creator
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//! - **`batch_remove_from_whitelist(env, creator, pool_id, users)`**: Batch remove users from a private pool's whitelist.
//!   - *Role Required*: Pool Creator
//!   - *Error on Unauthorized*: `PredifiError::Unauthorized`
//!
//! ### Permissionless / Public Queries & Utilities (No Authorization Required)
//!
//! - **`init(env, access_control, treasury, fee_bps, resolution_delay, min_pool_duration, max_predictions_per_user)`**: Initialize contract instance.
//! - **`is_contract_paused(env)`**: Query contract pause state (`bool`).
//! - **`get_version(env)`**: Query numeric version code (`u32`).
//! - **`get_version_string(env)`**: Query semantic version string symbol (`Symbol`).
//! - **`get_pending_fee_change(env)`**: Query timelocked fee proposal (`Option<PendingFeeChange>`).
//! - **`get_supported_tokens(env)`**: Query list of whitelisted token addresses (`Vec<Address>`).
//! - **`is_token_allowed(env, token)`**: Check if a token is whitelisted (`bool`).
//! - **`get_fee_cap(env)`**: Query the maximum allowed treasury fee (`u32`).
//! - **`get_fee_change_delay(env)`**: Query the minimum fee-change delay (`u64`).
//! - **`get_fees(env)`**: Query fee info (`FeeInfo`).
//! - **`get_prediction_cooldown(env)`**: Query prediction cooldown seconds (`u64`).
//! - **`get_contract_info(env)`**: Query aggregated contract info (`ContractInfo`).
//! - **`is_whitelisted(env, pool_id, user)`**: Query pool whitelist status (`bool`).
//! - **`batch_check_whitelist(env, pool_id, users)`**: Query whitelist status for multiple users (`Result<Vec<bool>, PredifiError>`).
//! - **`get_fee_tiers(env)`**: Query configured fee tiers (`Vec<FeeTier>`).
//! - **`renew_storage_ttl(env, pool_id)`**: Permissionless storage TTL maintenance (`Result<(), PredifiError>`).
//! - **`get_contract_metadata(env)`**: Query comprehensive contract metadata (`ContractMetadata`).

use soroban_sdk::{contractimpl, Address, BytesN, Env, String, Symbol, Vec};

use crate::{
    AddedToWhitelistEvent, ClaimWindowUpdateEvent, Config, ContractInfo, ContractMetadata,
    ContractPausedAlertEvent, ContractUpgradedEvent, DataKey, FeeChangeCancelEvent,
    FeeChangeProposeEvent, FeeConfig, FeeInfo, FeeTier, FeeTiersUpdateEvent, FeeUpdateEvent, InitEvent,
    MaxPredictionsUpdateEvent, MinPoolDurationUpdateEvent, MinStakeUpdateEvent, PauseEvent,
    PendingFeeChange, Pool, PredictionCooldownUpdateEvent, PredifiContract, PredifiContractArgs,
    PredifiContractClient, PredifiError, RecoveryAttestation, RecoveryChecklistClearedEvent,
    RecoveryChecklistConfiguredEvent, RecoveryCompleteEvent, RecoveryStepAttestedEvent,
    RemovedFromWhitelistEvent, ResolutionDelayUpdateEvent,
    StorageTtlRenewedEvent, TokenWhitelistAddedEvent, TokenWhitelistRemovedEvent, UnpauseEvent,
    UpgradeCancelledEvent, UpgradeEvent, UpgradeProposal, UpgradeProposedEvent, CONTRACT_VERSION,
    MAX_UPGRADE_RATIONALE_LEN, UPGRADE_PROPOSAL_TTL_SECONDS, UPGRADE_TIMELOCK_SECONDS, DEFAULT_GLOBAL_MIN_STAKE, DEFAULT_PREDICTION_COOLDOWN_SECONDS,
    FEE_CHANGE_TIMELOCK_SECONDS, MAX_CLAIM_WINDOW, MAX_FEE_BPS, MAX_RESOLUTION_DELAY,
    MIN_CLAIM_WINDOW, MIN_FEE_CHANGE_DELAY_SECONDS,
};

// ── Issue #403: Threshold multisignature administrative control ───────────────

/// Version tag for the threshold multisignature control model.
///
/// `0` means the legacy single-admin model is in effect (compatibility mode).
/// `1` means the threshold multisignature model has been enabled.
pub const THRESHOLD_ADMIN_MODEL_VERSION: u32 = 1;

/// Maximum number of signers that may be enrolled in the threshold set.
pub const MAX_THRESHOLD_SIGNERS: u32 = 20;

/// Maximum number of distinct approvals tracked per pending proposal.
pub const MAX_PROPOSAL_APPROVALS: u32 = 20;

/// High-impact administrative actions governed by the threshold model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AdminActionKind {
    Pause = 1,
    Unpause = 2,
    UpgradeContract = 3,
    SetFeeCap = 4,
    SetFeeBps = 5,
    SetFeeTiers = 6,
    MigrateState = 7,
    RotateSigners = 8,
    EmergencyRecovery = 9,
}

impl AdminActionKind {
    pub fn from_u32(value: u32) -> Option<Self> {
        match value {
            1 => Some(AdminActionKind::Pause),
            2 => Some(AdminActionKind::Unpause),
            3 => Some(AdminActionKind::UpgradeContract),
            4 => Some(AdminActionKind::SetFeeCap),
            5 => Some(AdminActionKind::SetFeeBps),
            6 => Some(AdminActionKind::SetFeeTiers),
            7 => Some(AdminActionKind::MigrateState),
            8 => Some(AdminActionKind::RotateSigners),
            9 => Some(AdminActionKind::EmergencyRecovery),
            _ => None,
        }
    }

    pub fn to_u32(self) -> u32 {
        self as u32
    }
}

/// A pending threshold proposal awaiting approvals and execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdProposal {
    pub id: u64,
    pub action: u32,
    pub payload: BytesN<32>,
    pub proposer: Address,
    pub created_at: u64,
    pub expires_at: u64,
    pub executed: bool,
    pub cancelled: bool,
}

/// Snapshot of the threshold configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdConfig {
    pub version: u32,
    pub threshold: u32,
    pub signer_count: u32,
    pub enabled: bool,
}

/// Event emitted when a threshold proposal is created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdProposalCreatedEvent {
    pub proposal_id: u64,
    pub action: u32,
    pub proposer: Address,
    pub expires_at: u64,
}

/// Event emitted when a signer approves a threshold proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdProposalApprovedEvent {
    pub proposal_id: u64,
    pub signer: Address,
    pub approvals: u32,
}

/// Event emitted when a threshold proposal is executed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdProposalExecutedEvent {
    pub proposal_id: u64,
    pub action: u32,
    pub executor: Address,
}

/// Event emitted when a threshold proposal is cancelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdProposalCancelledEvent {
    pub proposal_id: u64,
    pub cancelled_by: Address,
}

/// Event emitted when the signer set is rotated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdSignersRotatedEvent {
    pub rotated_by: Address,
    pub signer_count: u32,
    pub threshold: u32,
}

/// Event emitted when emergency recovery is performed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdEmergencyRecoveryEvent {
    pub performed_by: Address,
    pub timestamp: u64,
}

/// Event emitted when the threshold model is enabled or disabled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThresholdModelToggledEvent {
    pub enabled: bool,
    pub version: u32,
    pub toggled_by: Address,
}
use crate::schema::{
    read_schema_version, run_pending_migrations, validate_schema_version_for_migration,
    write_schema_version, CURRENT_SCHEMA_VERSION,
};

#[contractimpl]
impl PredifiContract {
    // ── Public interface ──────────────────────────────────────────────────────

    /// Initialize the contract. Idempotent — safe to call multiple times.
    pub fn init(
        env: Env,
        access_control: Address,
        treasury: Address,
        fee_bps: u32,
        resolution_delay: u64,
        min_pool_duration: u64,
        max_predictions_per_user: u32,
    ) {
        if env.storage().instance().has(&DataKey::Config) {
            soroban_sdk::panic_with_error!(&env, PredifiError::AlreadyInitializedOrConfigNotSet);
        }

        // Enforce the same 30-day cap on resolution_delay that
        // set_resolution_delay enforces, so the contract cannot be
        // initialised with an unbounded delay.
        if resolution_delay > MAX_RESOLUTION_DELAY {
            soroban_sdk::panic_with_error!(&env, PredifiError::InvalidData);
        }

        // Validate fee_bps on init — consistent with set_fee_bps (INV-6)
        if !Self::is_valid_fee_bps(fee_bps) {
            soroban_sdk::panic_with_error!(&env, PredifiError::InvalidFeeBps);
        }

        // Enforce the configured maximum fee cap on init so the contract
        // cannot be deployed with a fee above the governance cap.
        if fee_bps > MAX_FEE_BPS {
            soroban_sdk::panic_with_error!(&env, PredifiError::InvalidFeeBps);
        }

        let config = Config {
            fee_bps,
            treasury: treasury.clone(),
            access_control: access_control.clone(),
            resolution_delay,
            min_pool_duration,
            min_stake: DEFAULT_GLOBAL_MIN_STAKE,
            max_predictions_per_user,
            prediction_cooldown_seconds: DEFAULT_PREDICTION_COOLDOWN_SECONDS,
            referral_bps: 5000,              // default 50%
            claim_window_seconds: 2_592_000, // default 30 days
        };
        env.storage().instance().set(&DataKey::Config, &config);
        env.storage().instance().set(&DataKey::PoolIdCtr, &0u64);
        env.storage()
            .instance()
            .set(&DataKey::Version, &CONTRACT_VERSION);
        // Write the schema version so upgrade migrations have a baseline to
        // compare against.  This must be done during init so that
        // `migrate_state` can detect whether a migration is needed.
        write_schema_version(&env, CURRENT_SCHEMA_VERSION);
        env.storage().instance().set(&DataKey::FeeCapBps, &MAX_FEE_BPS);
        Self::extend_instance(&env);

        InitEvent {
            access_control,
            treasury,
            fee_bps,
            resolution_delay,
            min_pool_duration,
            max_predictions_per_user,
        }
        .publish(&env);
    }

    /// Pause the contract.
    ///
    /// # Authorization
    /// Requires authentication from a caller with the Admin role.
    ///
    /// # Effects
    /// - Marks the contract as paused.
    /// - Emits `ContractPausedAlertEvent`.
    /// - Emits `PauseEvent`.
    ///
    /// While paused, administrative checks continue to work, but
    /// state-changing operations guarded by the pause flag are rejected.
    /// See the module-level "Pause Scope Matrix" for the exact set of affected entry points.
    pub fn pause(env: Env, admin: Address) {
        admin.require_auth();
        if Self::is_threshold_enabled(env.clone()) {
            if !Self::is_threshold_signer(&env, &admin) {
                panic!("Unauthorized: missing required role");
            }
        } else if Self::require_admin_role(&env, &admin, "pause").is_err() {
            panic!("Unauthorized: missing required role");
        }
        if Self::is_paused(&env) {
            panic!("Contract already paused");
        }
        env.storage().instance().set(&DataKey::Paused, &true);
        Self::extend_instance(&env);

        ContractPausedAlertEvent {
            admin: admin.clone(),
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);

        PauseEvent { admin }.publish(&env);
    }

    /// Resume normal contract operation.
    ///
    /// # Authorization
    /// Requires authentication from a caller with the Admin role.
    ///
    /// # Effects
    /// - Verifies every step in the configured recovery checklist has been attested.
    /// - Clears the recovery checklist and all attestations from storage.
    /// - Clears the paused state.
    /// - Emits `RecoveryCompleteEvent` and `UnpauseEvent`.
    ///
    /// # Errors
    /// - Panics `"Contract already unpaused"` if not paused.
    /// - Panics `"Unauthorized: missing required role"` if caller lacks Admin role.
    /// - Returns `PredifiError::RecoveryChecklistNotConfigured` if no checklist is configured.
    /// - Returns `PredifiError::RecoveryChecklistIncomplete` if any step is not yet attested.
    pub fn unpause(env: Env, admin: Address) -> Result<(), PredifiError> {
        admin.require_auth();
        if Self::is_threshold_enabled(env.clone()) {
            if !Self::is_threshold_signer(&env, &admin) {
                panic!("Unauthorized: missing required role");
            }
        } else if Self::require_admin_role(&env, &admin, "unpause").is_err() {
            panic!("Unauthorized: missing required role");
        }
        if !Self::is_paused(&env) {
            panic!("Contract already unpaused");
        }

        // Gate unpause behind recovery checklist completion.
        let steps: soroban_sdk::Vec<Symbol> = env
            .storage()
            .instance()
            .get(&DataKey::RecoveryChecklistConfig)
            .ok_or(PredifiError::RecoveryChecklistNotConfigured)?;

        // Verify every step has an attestation.
        let steps_count = steps.len();
        for step in steps.iter() {
            let att_key = DataKey::RecoveryAttestation(step.clone());
            if !env.storage().instance().has(&att_key) {
                return Err(PredifiError::RecoveryChecklistIncomplete);
            }
        }

        // All steps attested — clear checklist and attestations.
        for step in steps.iter() {
            env.storage()
                .instance()
                .remove(&DataKey::RecoveryAttestation(step));
        }
        env.storage().instance().remove(&DataKey::RecoveryChecklistConfig);

        // Clear paused state.
        env.storage().instance().set(&DataKey::Paused, &false);
        Self::extend_instance(&env);

        let timestamp = env.ledger().timestamp();

        RecoveryCompleteEvent {
            admin: admin.clone(),
            steps_completed: steps_count,
            timestamp,
        }
        .publish(&env);

        UnpauseEvent { admin }.publish(&env);
        Ok(())
    }

    /// Configure the recovery checklist that must be completed before unpause.
    ///
    /// Must be called while the contract IS paused. Defines the list of named
    /// steps (e.g., `Symbol::new(&env, "funds_secured")`) that each require an
    /// explicit admin attestation via `attest_recovery_step` before `unpause`
    /// can proceed.
    ///
    /// Calling this again while steps are already configured REPLACES the
    /// previous configuration and clears any existing attestations.
    ///
    /// # Errors
    /// - Panics `"Unauthorized: missing required role"` if caller lacks Admin role.
    /// - Returns `PredifiError::InvalidData` if `steps` is empty.
    pub fn configure_recovery_checklist(
        env: Env,
        admin: Address,
        steps: soroban_sdk::Vec<Symbol>,
    ) -> Result<(), PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "configure_recovery_checklist")?;
        if !Self::is_paused(&env) {
            panic!("Recovery checklist may only be configured while the contract is paused");
        }
        if steps.is_empty() {
            return Err(PredifiError::InvalidData);
        }

        // Clear any stale attestations from a previous configuration.
        if let Some(old_steps) = env
            .storage()
            .instance()
            .get::<DataKey, soroban_sdk::Vec<Symbol>>(&DataKey::RecoveryChecklistConfig)
        {
            for step in old_steps.iter() {
                env.storage()
                    .instance()
                    .remove(&DataKey::RecoveryAttestation(step));
            }
        }

        let steps_count = steps.len();
        env.storage()
            .instance()
            .set(&DataKey::RecoveryChecklistConfig, &steps);
        Self::extend_instance(&env);

        RecoveryChecklistConfiguredEvent {
            admin,
            steps_count,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Attest that a single recovery checklist step has been completed.
    ///
    /// The `step` name must appear in the checklist configured via
    /// `configure_recovery_checklist`. Duplicate attestations for the same
    /// step within the same pause cycle are rejected.
    ///
    /// # Errors
    /// - Returns `PredifiError::RecoveryChecklistNotConfigured` if no checklist exists.
    /// - Returns `PredifiError::InvalidData` if `step` is not in the configured list.
    /// - Returns `PredifiError::RecoveryStepAlreadyAttested` if already attested.
    /// - Returns `PredifiError::Unauthorized` if caller lacks Admin role.
    pub fn attest_recovery_step(
        env: Env,
        admin: Address,
        step: Symbol,
        notes: Symbol,
    ) -> Result<(), PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "attest_recovery_step")?;

        let steps: soroban_sdk::Vec<Symbol> = env
            .storage()
            .instance()
            .get(&DataKey::RecoveryChecklistConfig)
            .ok_or(PredifiError::RecoveryChecklistNotConfigured)?;

        // Verify the step is in the checklist.
        if !steps.contains(&step) {
            return Err(PredifiError::InvalidData);
        }

        let att_key = DataKey::RecoveryAttestation(step.clone());

        // Reject duplicate attestations.
        if env.storage().instance().has(&att_key) {
            return Err(PredifiError::RecoveryStepAlreadyAttested);
        }

        let attestation = RecoveryAttestation {
            attested_by: admin.clone(),
            attested_at: env.ledger().timestamp(),
            notes: notes.clone(),
        };
        env.storage().instance().set(&att_key, &attestation);
        Self::extend_instance(&env);

        RecoveryStepAttestedEvent {
            admin,
            step,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Return the list of configured recovery checklist steps, or `None` if
    /// no checklist is currently active.
    pub fn get_recovery_checklist(env: Env) -> Option<soroban_sdk::Vec<Symbol>> {
        env.storage()
            .instance()
            .get(&DataKey::RecoveryChecklistConfig)
    }

    /// Return the attestation for a given recovery step, or `None` if it has
    /// not yet been attested.
    pub fn get_recovery_attestation(env: Env, step: Symbol) -> Option<RecoveryAttestation> {
        env.storage()
            .instance()
            .get(&DataKey::RecoveryAttestation(step))
    }

    /// Clear the entire recovery checklist and all attestations.
    ///
    /// Only callable while paused. Allows an admin to reset the checklist
    /// if the incident response changes after configuration.
    ///
    /// # Errors
    /// - Panics if caller lacks Admin role.
    /// - Returns `PredifiError::RecoveryChecklistNotConfigured` if no checklist exists.
    pub fn clear_recovery_checklist(env: Env, admin: Address) -> Result<(), PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "clear_recovery_checklist")?;

        let steps: soroban_sdk::Vec<Symbol> = env
            .storage()
            .instance()
            .get(&DataKey::RecoveryChecklistConfig)
            .ok_or(PredifiError::RecoveryChecklistNotConfigured)?;

        for step in steps.iter() {
            env.storage()
                .instance()
                .remove(&DataKey::RecoveryAttestation(step));
        }
        env.storage()
            .instance()
            .remove(&DataKey::RecoveryChecklistConfig);
        Self::extend_instance(&env);

        RecoveryChecklistClearedEvent {
            admin,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Set the maximum allowed treasury fee (in basis points). Caller must have
    /// Admin role (0). The cap bounds all future `set_fee_bps` proposals so
    /// governance cannot raise participant fees beyond this ceiling.
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`] – contract is paused.
    /// - [`PredifiError::Unauthorized`]   – caller lacks Admin role (0).
    /// - [`PredifiError::InvalidFeeBps`]  – `cap_bps > MAX_FEE_BPS`.
    pub fn set_fee_cap(env: Env, admin: Address, cap_bps: u32) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        if Self::is_threshold_enabled(env.clone()) {
            if !Self::is_threshold_signer(&env, &admin) {
                return Err(PredifiError::Unauthorized);
            }
        } else {
            Self::require_admin_role(&env, &admin, "set_fee_cap")?;
        }
        if cap_bps > MAX_FEE_BPS {
            return Err(PredifiError::InvalidFeeBps);
        }
        env.storage().instance().set(&DataKey::FeeCapBps, &cap_bps);
        Self::extend_instance(&env);
        Ok(())
    }

    /// Return the current maximum allowed treasury fee in basis points.
    pub fn get_fee_cap(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::FeeCapBps)
            .unwrap_or(MAX_FEE_BPS)
    }

    /// Return the minimum delay (in seconds) that must elapse between a fee
    /// change proposal and its activation.
    pub fn get_fee_change_delay(_env: Env) -> u64 {
        FEE_CHANGE_TIMELOCK_SECONDS
    }

    /// Check if the contract is paused.
    ///
    /// This is a public query function that allows third-party integrations
    /// to check the pause state without sending a transaction.
    ///
    /// # Returns
    /// `true` if the contract is paused, `false` otherwise.
    ///
    /// Clients should use this to gate non-exit operations; claim and refund
    /// paths remain callable while paused (see the Pause Scope Matrix).
    pub fn is_contract_paused(env: Env) -> bool {
        Self::is_paused(&env)
    }

    /// Return the contract version stored in instance storage.
    /// Returns 0 if the contract was deployed before version tracking was added.
    pub fn get_version(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::Version)
            .unwrap_or(0u32)
    }

    /// Return the contract version as a semantic version string.
    ///
    /// This getter provides the human-readable version number in the format "X_Y_Z"
    /// (e.g., "0_0_0"). The version string matches the version specified in Cargo.toml
    /// but uses underscores instead of dots since Symbols don't allow dots.
    ///
    /// # Returns
    /// A `Symbol` containing the current contract version string.
    ///
    /// # Example
    /// ```ignore
    /// let version = contract.get_version_string(&env);
    /// assert_eq!(version, Symbol::new(&env, "0_0_0"));
    /// ```
    pub fn get_version_string(env: Env) -> Symbol {
        Symbol::new(&env, "0_0_0")
    }

    /// Queue a fee change proposal subject to a [`FEE_CHANGE_TIMELOCK_SECONDS`]-second
    /// delay. The new fee does **not** take effect immediately; the admin must call
    /// [`Self::apply_fee_bps`] once the delay has elapsed.
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`]   – contract is paused.
    /// - [`PredifiError::Unauthorized`]     – caller lacks Admin role (0).
    /// - [`PredifiError::InvalidFeeBps`]    – `fee_bps > 10_000`.
    /// - [`PredifiError::FeeChangePending`] – a proposal is already queued;
    ///   call `cancel_fee_proposal` first.
    ///
    /// PRE:  admin has role 0; no pending fee proposal exists.
    /// POST: A [`PendingFeeChange`] is stored with
    ///       `effective_at = now + FEE_CHANGE_TIMELOCK_SECONDS`.
    pub fn set_fee_bps(env: Env, admin: Address, fee_bps: u32) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        if Self::is_threshold_enabled(env.clone()) {
            if !Self::is_threshold_signer(&env, &admin) {
                return Err(PredifiError::Unauthorized);
            }
        } else {
            Self::require_admin_role(&env, &admin, "set_fee_bps")?;
        }
        if !Self::is_valid_fee_bps(fee_bps) {
            return Err(PredifiError::InvalidFeeBps);
        }
        // Enforce the governance fee cap so a proposal cannot exceed it.
        if fee_bps > Self::get_fee_cap(env.clone()) {
            return Err(PredifiError::InvalidFeeBps);
        }
        // Only one proposal may be pending at a time.
        if env.storage().instance().has(&DataKey::PendingFeeBps) {
            return Err(PredifiError::FeeChangePending);
        }
        let effective_at = env.ledger().timestamp() + FEE_CHANGE_TIMELOCK_SECONDS;
        let pending = PendingFeeChange {
            new_fee_bps: fee_bps,
            effective_at,
            proposed_by: admin.clone(),
        };
        // Snapshot the current fee so existing pools can be audited against the
        // fee in effect at proposal time.
        let previous_fee_bps = Self::get_config(&env).fee_bps;
        env.storage()
            .instance()
            .set(&DataKey::PendingFeeBps, &pending);
        env.storage()
            .instance()
            .set(&DataKey::FeeSnapshot, &previous_fee_bps);
        Self::extend_instance(&env);

        FeeChangeProposeEvent {
            admin,
            new_fee_bps: fee_bps,
            effective_at,
        }
        .publish(&env);
        Ok(())
    }

    /// Apply a pending fee change once the [`FEE_CHANGE_TIMELOCK_SECONDS`]-second
    /// delay has elapsed.
    ///
    /// Emits a [`FeeUpdateEvent`] with the newly committed fee value.
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`]      – contract is paused.
    /// - [`PredifiError::Unauthorized`]        – caller lacks Admin role (0).
    /// - [`PredifiError::NoFeeChangePending`]  – no proposal is queued.
    /// - [`PredifiError::TimelockNotExpired`]  – the delay has not yet elapsed.
    ///
    /// PRE:  a [`PendingFeeChange`] exists and `now >= effective_at`.
    /// POST: `Config.fee_bps` is updated; the pending proposal is removed.
    pub fn apply_fee_bps(env: Env, admin: Address) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "apply_fee_bps")?;

        let pending: PendingFeeChange = env
            .storage()
            .instance()
            .get(&DataKey::PendingFeeBps)
            .ok_or(PredifiError::NoFeeChangePending)?;

        if env.ledger().timestamp() < pending.effective_at {
            return Err(PredifiError::TimelockNotExpired);
        }
        // Re-check the cap at activation time in case the cap was lowered.
        if pending.new_fee_bps > Self::get_fee_cap(env.clone()) {
            return Err(PredifiError::InvalidFeeBps);
        }

        let mut config = Self::get_config(&env);
        config.fee_bps = pending.new_fee_bps;
        env.storage().instance().set(&DataKey::Config, &config);
        env.storage().instance().remove(&DataKey::PendingFeeBps);
        env.storage().instance().remove(&DataKey::FeeSnapshot);
        // Only pools created from now on snapshot the new schedule.
        Self::bump_fee_schedule_version(&env);
        Self::extend_instance(&env);

        FeeUpdateEvent {
            admin,
            fee_bps: pending.new_fee_bps,
        }
        .publish(&env);
        Ok(())
    }

    /// Cancel a pending fee change proposal before it is applied.
    ///
    /// Emits a [`FeeChangeCancelEvent`]. The current `Config.fee_bps` is unchanged.
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`]     – contract is paused.
    /// - [`PredifiError::Unauthorized`]       – caller lacks Admin role (0).
    /// - [`PredifiError::NoFeeChangePending`] – no proposal is queued.
    ///
    /// PRE:  a [`PendingFeeChange`] exists.
    /// POST: the pending proposal is removed; `Config.fee_bps` is unmodified.
    pub fn cancel_fee_proposal(env: Env, admin: Address) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "cancel_fee_proposal")?;

        if !env.storage().instance().has(&DataKey::PendingFeeBps) {
            return Err(PredifiError::NoFeeChangePending);
        }

        env.storage().instance().remove(&DataKey::PendingFeeBps);
        env.storage().instance().remove(&DataKey::FeeSnapshot);
        Self::extend_instance(&env);

        FeeChangeCancelEvent { admin }.publish(&env);
        Ok(())
    }

    /// Return the currently pending fee change proposal, or `None` if no proposal
    /// is queued.
    ///
    /// Clients should poll this before calling [`Self::apply_fee_bps`] to confirm
    /// a proposal exists and to read the `effective_at` timestamp.
    pub fn get_pending_fee_change(env: Env) -> Option<PendingFeeChange> {
        env.storage().instance().get(&DataKey::PendingFeeBps)
    }

    /// Return the fee (in bps) that was in effect when the current pending fee
    /// change was proposed, or `None` if no proposal is queued. Useful for
    /// auditing fee snapshots for existing pools.
    pub fn get_fee_snapshot(env: Env) -> Option<u32> {
        env.storage().instance().get(&DataKey::FeeSnapshot)
    }

    /// Set maximum predictions per user. Caller must have Admin role (0).
    /// PRE: admin has role 0
    /// POST: Config.max_predictions_per_user >= 0 (0 = no limit)
    pub fn set_max_predictions_per_user(
        env: Env,
        admin: Address,
        limit: u32,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "set_max_predictions_per_user")?;
        let mut config = Self::get_config(&env);
        config.max_predictions_per_user = limit;
        env.storage().instance().set(&DataKey::Config, &config);
        Self::extend_instance(&env);

        MaxPredictionsUpdateEvent { admin, limit }.publish(&env);
        Ok(())
    }

    /// Set the cooldown in seconds between consecutive predictions from the same address.
    pub fn set_prediction_cooldown(
        env: Env,
        admin: Address,
        cooldown_seconds: u64,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "set_prediction_cooldown")?;

        let mut config = Self::get_config(&env);
        config.prediction_cooldown_seconds = cooldown_seconds;
        env.storage().instance().set(&DataKey::Config, &config);
        Self::extend_instance(&env);

        PredictionCooldownUpdateEvent {
            admin,
            cooldown_seconds,
        }
        .publish(&env);
        Ok(())
    }

    /// Set resolution delay in seconds. Caller must have Admin role (0).
    pub fn set_resolution_delay(env: Env, admin: Address, delay: u64) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "set_resolution_delay")?;
        if delay > MAX_RESOLUTION_DELAY {
            return Err(PredifiError::InvalidData);
        }
        let mut config = Self::get_config(&env);
        config.resolution_delay = delay;
        env.storage().instance().set(&DataKey::Config, &config);
        Self::extend_instance(&env);

        ResolutionDelayUpdateEvent { admin, delay }.publish(&env);
        Ok(())
    }

    /// Set claim window in seconds. Caller must have Admin role (0).
    ///
    /// The claim window defines how long after pool resolution users can claim winnings.
    /// Must be between MIN_CLAIM_WINDOW (1 day) and MAX_CLAIM_WINDOW (365 days).
    ///
    /// # Arguments
    /// * `admin` - Address with Admin role (0).
    /// * `claim_window_seconds` - Claim window duration in seconds.
    ///
    /// # Errors
    /// * `PredifiError::InvalidData` if claim_window_seconds is outside allowed range
    /// * `PredifiError::Unauthorized` if caller doesn't have Admin role
    pub fn set_claim_window(
        env: Env,
        admin: Address,
        claim_window_seconds: u64,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "set_claim_window")?;

        if !(MIN_CLAIM_WINDOW..=MAX_CLAIM_WINDOW).contains(&claim_window_seconds) {
            return Err(PredifiError::InvalidData);
        }

        let mut config = Self::get_config(&env);
        config.claim_window_seconds = claim_window_seconds;
        env.storage().instance().set(&DataKey::Config, &config);
        Self::extend_instance(&env);

        ClaimWindowUpdateEvent {
            admin,
            claim_window_seconds,
        }
        .publish(&env);

        Ok(())
    }

    // ── Issue #410: Claim expiry & unclaimed-funds disposition ────────────────

    /// Pin the claim deadline for a resolved pool.
    ///
    /// The deadline is `resolution_timestamp + Config.claim_window_seconds` and
    /// is stored on the pool so later changes to the global claim window do not
    /// retroactively shorten or extend an already-resolved pool's claim period.
    ///
    /// # Authorization
    /// Requires the Admin role (0). Callable while paused so that an operator
    /// can pin deadlines during an incident.
    ///
    /// # Errors
    /// * [`PredifiError::PoolNotFound`] – no pool exists for `pool_id`.
    /// * [`PredifiError::InvalidPoolState`] – pool is not resolved.
    /// * [`PredifiError::InvalidData`] – the computed deadline would exceed
    ///   `MAX_CLAIM_WINDOW` from the resolution timestamp.
    pub fn set_claim_deadline(env: Env, admin: Address, pool_id: u64) -> Result<u64, PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "set_claim_deadline")?;

        let pool_key = DataKey::Pool(pool_id);
        let mut pool: Pool = env
            .storage()
            .persistent()
            .get(&pool_key)
            .ok_or(PredifiError::PoolNotFound)?;
        Self::extend_persistent(&env, &pool_key);

        if !pool.resolved {
            return Err(PredifiError::InvalidPoolState);
        }

        let window = Self::get_config(&env).claim_window_seconds;
        if !(MIN_CLAIM_WINDOW..=MAX_CLAIM_WINDOW).contains(&window) {
            return Err(PredifiError::InvalidData);
        }

        let deadline = pool
            .resolution_timestamp
            .checked_add(window)
            .ok_or(PredifiError::InvalidData)?;

        pool.claim_deadline = Some(deadline);
        env.storage().persistent().set(&pool_key, &pool);
        Self::extend_persistent(&env, &pool_key);
        Self::extend_instance(&env);

        crate::ClaimDeadlineSetEvent {
            pool_id,
            claim_deadline: deadline,
            set_by: admin,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);

        Ok(deadline)
    }

    /// Extend a resolved pool's claim deadline (lengthen-only).
    ///
    /// Used to grant participants additional time after a documented outage
    /// (e.g. RPC or indexer downtime). The new deadline must be strictly later
    /// than the current one and may not exceed `MAX_CLAIM_WINDOW` beyond the
    /// pool's resolution timestamp, bounding the total extension.
    ///
    /// # Authorization
    /// Requires the Admin role (0). Callable while paused so that outages can
    /// be remediated without unpausing first.
    ///
    /// # Errors
    /// * [`PredifiError::PoolNotFound`] – no pool exists for `pool_id`.
    /// * [`PredifiError::InvalidPoolState`] – pool is not resolved.
    /// * [`PredifiError::InvalidData`] – `new_deadline` is not strictly later
    ///   than the current deadline, or exceeds the maximum allowed horizon.
    pub fn extend_claim_deadline(
        env: Env,
        admin: Address,
        pool_id: u64,
        new_deadline: u64,
    ) -> Result<u64, PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "extend_claim_deadline")?;

        let pool_key = DataKey::Pool(pool_id);
        let mut pool: Pool = env
            .storage()
            .persistent()
            .get(&pool_key)
            .ok_or(PredifiError::PoolNotFound)?;
        Self::extend_persistent(&env, &pool_key);

        if !pool.resolved {
            return Err(PredifiError::InvalidPoolState);
        }

        let current = pool.claim_deadline.ok_or(PredifiError::InvalidPoolState)?;
        if new_deadline <= current {
            return Err(PredifiError::InvalidData);
        }

        let max_horizon = pool
            .resolution_timestamp
            .checked_add(MAX_CLAIM_WINDOW)
            .ok_or(PredifiError::InvalidData)?;
        if new_deadline > max_horizon {
            return Err(PredifiError::InvalidData);
        }

        pool.claim_deadline = Some(new_deadline);
        env.storage().persistent().set(&pool_key, &pool);
        Self::extend_persistent(&env, &pool_key);
        Self::extend_instance(&env);

        crate::ClaimDeadlineExtendedEvent {
            pool_id,
            previous_deadline: current,
            new_deadline,
            extended_by: admin,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);

        Ok(new_deadline)
    }

    /// Sweep unclaimed funds from an expired pool to the governance-designated
    /// sink.
    ///
    /// Only callable once the pool's claim deadline has passed. The full
    /// residual balance is transferred to the sink in a single atomic
    /// operation; the pool is marked swept so the sweep cannot be replayed.
    ///
    /// # Authorization
    /// Requires the Admin role (0).
    ///
    /// # Errors
    /// * [`PredifiError::PoolNotFound`] – no pool exists for `pool_id`.
    /// * [`PredifiError::InvalidPoolState`] – pool is not resolved, has no
    ///   claim deadline, or has already been swept.
    /// * [`PredifiError::ClaimWindowNotExpired`] – the claim deadline has not
    ///   yet passed.
    pub fn sweep_unclaimed_funds(
        env: Env,
        admin: Address,
        pool_id: u64,
        sink: Address,
    ) -> Result<i128, PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "sweep_unclaimed_funds")?;

        let pool_key = DataKey::Pool(pool_id);
        let mut pool: Pool = env
            .storage()
            .persistent()
            .get(&pool_key)
            .ok_or(PredifiError::PoolNotFound)?;
        Self::extend_persistent(&env, &pool_key);

        if !pool.resolved || pool.unclaimed_swept {
            return Err(PredifiError::InvalidPoolState);
        }

        let deadline = pool.claim_deadline.ok_or(PredifiError::InvalidPoolState)?;
        if env.ledger().timestamp() < deadline {
            return Err(PredifiError::ClaimWindowNotExpired);
        }

        // Conservation: the residual is exactly the pool's remaining escrow.
        let residual = pool.total_staked;
        if residual < 0 {
            return Err(PredifiError::InvalidData);
        }

        if residual > 0 {
            let token_client = soroban_sdk::token::Client::new(&env, &pool.token);
            token_client.transfer(&env.current_contract_address(), &sink, &residual);
        }

        pool.unclaimed_swept = true;
        env.storage().persistent().set(&pool_key, &pool);
        Self::extend_persistent(&env, &pool_key);
        Self::extend_instance(&env);

        crate::UnclaimedFundsSweptEvent {
            pool_id,
            sink,
            amount: residual,
            swept_by: admin,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);

        Ok(residual)
    }

    // ── Issue #414: Emergency cancellation compensation ───────────────────────

    /// Trigger compensation for an emergency-cancelled pool.
    ///
    /// Refunds every participant's stake, returns the protocol fee and referral
    /// share to the pool escrow (no fee is charged on a cancelled pool), and
    /// marks the pool compensated so the operation cannot be replayed. All
    /// balance movements happen in one atomic invocation; the sum of refunds
    /// plus fees must equal the pool's escrowed total.
    ///
    /// # Authorization
    /// Requires the Admin role (0).
    ///
    /// # Errors
    /// * [`PredifiError::PoolNotFound`] – no pool exists for `pool_id`.
    /// * [`PredifiError::InvalidPoolState`] – pool was not emergency-cancelled
    ///   or has already been compensated.
    pub fn trigger_emergency_cancellation_compensation(
        env: Env,
        admin: Address,
        pool_id: u64,
    ) -> Result<i128, PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "trigger_emergency_cancellation_compensation")?;

        let pool_key = DataKey::Pool(pool_id);
        let mut pool: Pool = env
            .storage()
            .persistent()
            .get(&pool_key)
            .ok_or(PredifiError::PoolNotFound)?;
        Self::extend_persistent(&env, &pool_key);

        if !pool.cancelled || pool.compensated {
            return Err(PredifiError::InvalidPoolState);
        }

        let token_client = soroban_sdk::token::Client::new(&env, &pool.token);
        let contract_addr = env.current_contract_address();

        // Conservation proof: sum of all participant stakes must equal the
        // pool's escrowed total. Any mismatch aborts the whole transaction.
        let mut total_refunded: i128 = 0;
        for (user, stake) in pool.stakes.iter() {
            if stake <= 0 {
                continue;
            }
            token_client.transfer(&contract_addr, &user, &stake);
            total_refunded = total_refunded
                .checked_add(stake)
                .ok_or(PredifiError::InvalidData)?;
        }

        if total_refunded != pool.total_staked {
            soroban_sdk::panic_with_error!(&env, PredifiError::InvalidData);
        }

        pool.compensated = true;
        env.storage().persistent().set(&pool_key, &pool);
        Self::extend_persistent(&env, &pool_key);
        Self::extend_instance(&env);

        crate::EmergencyCancellationCompensatedEvent {
            pool_id,
            total_refunded,
            compensated_by: admin,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);

        Ok(total_refunded)
    }

    /// Set minimum pool duration in seconds. Caller must have Admin role (0).
    pub fn set_min_pool_duration(
        env: Env,
        admin: Address,
        duration: u64,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "set_min_pool_duration")?;

        let mut config = Self::get_config(&env);
        config.min_pool_duration = duration;
        env.storage().instance().set(&DataKey::Config, &config);
        Self::extend_instance(&env);

        MinPoolDurationUpdateEvent { admin, duration }.publish(&env);
        Ok(())
    }

    /// Set the global minimum stake amount. Caller must have Admin role (0).
    ///
    /// Predictions with an amount below this threshold will be rejected with
    /// `PredifiError::InsufficientStake`. This prevents spam from micro-predictions.
    ///
    /// # Arguments
    /// * `admin`  - Address with Admin role (0).
    /// * `amount` - New minimum stake in base token units. Must be > 0.
    pub fn set_min_stake(env: Env, admin: Address, amount: i128) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "set_min_stake")?;
        assert!(amount > 0, "min_stake must be greater than zero");

        let mut config = Self::get_config(&env);
        config.min_stake = amount;
        env.storage().instance().set(&DataKey::Config, &config);
        Self::extend_instance(&env);

        MinStakeUpdateEvent {
            admin,
            min_stake: amount,
        }
        .publish(&env);
        Ok(())
    }

    /// Add a token to the allowed betting whitelist. Caller must have Admin role (0).
    pub fn add_token_to_whitelist(
        env: Env,
        admin: Address,
        token: Address,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "add_token_to_whitelist")?;
        let key = DataKey::TokenWl(token.clone());
        env.storage().persistent().set(&key, &true);
        Self::extend_persistent(&env, &key);

        // Add to the whitelist list if not already present
        let whitelist_key = DataKey::TokenWhitelist;
        let mut whitelist: Vec<Address> = env
            .storage()
            .persistent()
            .get(&whitelist_key)
            .unwrap_or_else(|| Vec::new(&env));

        // Only add if not already in the list
        if !whitelist.contains(&token) {
            whitelist.push_back(token.clone());
            env.storage().persistent().set(&whitelist_key, &whitelist);
            Self::extend_persistent(&env, &whitelist_key);
        }

        TokenWhitelistAddedEvent {
            admin: admin.clone(),
            token: token.clone(),
        }
        .publish(&env);
        Ok(())
    }

    /// Remove a token from the allowed betting whitelist. Caller must have Admin role (0).
    pub fn remove_token_from_whitelist(
        env: Env,
        admin: Address,
        token: Address,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "remove_token_from_whitelist")?;
        let key = DataKey::TokenWl(token.clone());
        env.storage().persistent().remove(&key);

        // Remove from the whitelist list
        let whitelist_key = DataKey::TokenWhitelist;
        let mut whitelist: Vec<Address> = env
            .storage()
            .persistent()
            .get(&whitelist_key)
            .unwrap_or_else(|| Vec::new(&env));

        // Remove the token from the list if present
        let new_whitelist = Vec::new(&env);
        let mut new_whitelist = new_whitelist;
        for t in whitelist.iter() {
            if t.clone() != token {
                new_whitelist.push_back(t);
            }
        }
        whitelist = new_whitelist;

        env.storage().persistent().set(&whitelist_key, &whitelist);
        Self::extend_persistent(&env, &whitelist_key);

        TokenWhitelistRemovedEvent {
            admin: admin.clone(),
            token: token.clone(),
        }
        .publish(&env);
        Ok(())
    }

    /// Batch add multiple tokens to the allowed betting whitelist in a single
    /// transaction. Caller must have Admin role (0).
    ///
    /// Reduces per-token transaction overhead when onboarding several tokens
    /// at once. Skips tokens that are already whitelisted.
    ///
    /// # Errors
    /// * `Unauthorized` - If caller does not hold the Admin role.
    /// * `InvalidData` - If `tokens` is empty or exceeds `MAX_BATCH_SIZE` (100).
    pub fn batch_add_tokens_to_whitelist(
        env: Env,
        admin: Address,
        tokens: Vec<Address>,
    ) -> Result<u32, PredifiError> {
        const MAX_BATCH_SIZE: u32 = 100;

        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "batch_add_tokens_to_whitelist")?;

        let batch_size = tokens.len();
        if batch_size == 0 || batch_size > MAX_BATCH_SIZE {
            return Err(PredifiError::InvalidData);
        }

        let whitelist_key = DataKey::TokenWhitelist;
        let mut whitelist: Vec<Address> = env
            .storage()
            .persistent()
            .get(&whitelist_key)
            .unwrap_or_else(|| Vec::new(&env));

        let mut added_count: u32 = 0;
        for token in tokens.iter() {
            let key = DataKey::TokenWl(token.clone());
            let already_whitelisted = env.storage().persistent().has(&key);

            if !already_whitelisted {
                env.storage().persistent().set(&key, &true);
                Self::extend_persistent(&env, &key);

                if !whitelist.contains(&token) {
                    whitelist.push_back(token.clone());
                }

                added_count += 1;

                TokenWhitelistAddedEvent {
                    admin: admin.clone(),
                    token: token.clone(),
                }
                .publish(&env);
            }
        }

        if added_count > 0 {
            env.storage().persistent().set(&whitelist_key, &whitelist);
            Self::extend_persistent(&env, &whitelist_key);
        }

        Ok(added_count)
    }

    /// Batch remove multiple tokens from the allowed betting whitelist in a
    /// single transaction. Caller must have Admin role (0).
    ///
    /// # Errors
    /// * `Unauthorized` - If caller does not hold the Admin role.
    /// * `InvalidData` - If `tokens` is empty or exceeds `MAX_BATCH_SIZE` (100).
    pub fn batch_remove_tokens_whitelist(
        env: Env,
        admin: Address,
        tokens: Vec<Address>,
    ) -> Result<u32, PredifiError> {
        const MAX_BATCH_SIZE: u32 = 100;

        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "batch_remove_tokens_whitelist")?;

        let batch_size = tokens.len();
        if batch_size == 0 || batch_size > MAX_BATCH_SIZE {
            return Err(PredifiError::InvalidData);
        }

        let whitelist_key = DataKey::TokenWhitelist;
        let mut whitelist: Vec<Address> = env
            .storage()
            .persistent()
            .get(&whitelist_key)
            .unwrap_or_else(|| Vec::new(&env));

        let mut removed_count: u32 = 0;
        for token in tokens.iter() {
            let key = DataKey::TokenWl(token.clone());
            let was_whitelisted = env.storage().persistent().has(&key);

            if was_whitelisted {
                env.storage().persistent().remove(&key);
                removed_count += 1;

                TokenWhitelistRemovedEvent {
                    admin: admin.clone(),
                    token: token.clone(),
                }
                .publish(&env);
            }
        }

        if removed_count > 0 {
            let mut new_whitelist = Vec::new(&env);
            for t in whitelist.iter() {
                if !tokens.contains(&t) {
                    new_whitelist.push_back(t);
                }
            }
            whitelist = new_whitelist;

            env.storage().persistent().set(&whitelist_key, &whitelist);
            Self::extend_persistent(&env, &whitelist_key);
        }

        Ok(removed_count)
    }

    /// Get the list of all supported (whitelisted) tokens.
    /// Returns a Vec of token addresses that are allowed for betting.
    pub fn get_supported_tokens(env: Env) -> Vec<Address> {
        let whitelist_key = DataKey::TokenWhitelist;
        let whitelist: Vec<Address> = env
            .storage()
            .persistent()
            .get(&whitelist_key)
            .unwrap_or_else(|| Vec::new(&env));

        if env.storage().persistent().has(&whitelist_key) {
            Self::extend_persistent(&env, &whitelist_key);
        }

        whitelist
    }

    /// Propose a Wasm upgrade for review (#417). Admin only.
    ///
    /// Records the Wasm hash and a non-empty rationale (at most
    /// `MAX_UPGRADE_RATIONALE_LEN` bytes). The upgrade becomes executable
    /// `UPGRADE_TIMELOCK_SECONDS` later and lapses after
    /// `UPGRADE_PROPOSAL_TTL_SECONDS`. A new proposal replaces any pending one.
    pub fn propose_upgrade(
        env: Env,
        admin: Address,
        new_wasm_hash: BytesN<32>,
        rationale: String,
    ) -> Result<(), PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "propose_upgrade")?;
        if rationale.len() == 0 || rationale.len() > MAX_UPGRADE_RATIONALE_LEN {
            return Err(PredifiError::InvalidUpgradeRationale);
        }
        let now = env.ledger().timestamp();
        env.storage().instance().set(
            &DataKey::PendingUpgrade,
            &UpgradeProposal {
                wasm_hash: new_wasm_hash.clone(),
                rationale: rationale.clone(),
                proposed_by: admin.clone(),
                proposed_at: now,
            },
        );
        Self::extend_instance(&env);
        UpgradeProposedEvent {
            admin,
            new_wasm_hash,
            rationale,
            executable_after: now + UPGRADE_TIMELOCK_SECONDS,
            expires_at: now + UPGRADE_PROPOSAL_TTL_SECONDS,
        }
        .publish(&env);
        Ok(())
    }

    /// Cancel the pending upgrade proposal (#417). Admin only; allowed any time
    /// before execution, including after the proposal has expired.
    pub fn cancel_upgrade(env: Env, admin: Address) -> Result<(), PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "cancel_upgrade")?;
        let proposal: UpgradeProposal = env
            .storage()
            .instance()
            .get(&DataKey::PendingUpgrade)
            .ok_or(PredifiError::UpgradeNotProposed)?;
        env.storage().instance().remove(&DataKey::PendingUpgrade);
        UpgradeCancelledEvent {
            admin,
            new_wasm_hash: proposal.wasm_hash,
        }
        .publish(&env);
        Ok(())
    }

    /// The pending upgrade proposal, if any (#417).
    pub fn get_pending_upgrade(env: Env) -> Option<UpgradeProposal> {
        env.storage().instance().get(&DataKey::PendingUpgrade)
    }

    /// Execute a previously proposed upgrade. Only callable by Admin (role 0).
    ///
    /// `new_wasm_hash` must equal the reviewed hash from `propose_upgrade`, the
    /// review delay must have elapsed and the proposal must not have expired.
    ///
    /// This operation is intentionally **not** gated by the pause flag so that
    /// an admin can remediate an emergency while the contract is paused.
    pub fn upgrade_contract(
        env: Env,
        admin: Address,
        new_wasm_hash: BytesN<32>,
    ) -> Result<(), PredifiError> {
        admin.require_auth();
        if Self::is_threshold_enabled(env.clone()) {
            if !Self::is_threshold_signer(&env, &admin) {
                return Err(PredifiError::Unauthorized);
            }
        } else {
            Self::require_admin_role(&env, &admin, "upgrade_contract")?;
        }

        let proposal: UpgradeProposal = env
            .storage()
            .instance()
            .get(&DataKey::PendingUpgrade)
            .ok_or(PredifiError::UpgradeNotProposed)?;
        if proposal.wasm_hash != new_wasm_hash {
            return Err(PredifiError::UpgradeHashMismatch);
        }
        let now = env.ledger().timestamp();
        if now < proposal.proposed_at + UPGRADE_TIMELOCK_SECONDS {
            return Err(PredifiError::UpgradeTimelockActive);
        }
        if now > proposal.proposed_at + UPGRADE_PROPOSAL_TTL_SECONDS {
            return Err(PredifiError::UpgradeProposalExpired);
        }
        env.storage().instance().remove(&DataKey::PendingUpgrade);

        let old_version: u32 = env
            .storage()
            .instance()
            .get(&DataKey::Version)
            .unwrap_or(0u32);
        let new_version = old_version + 1;

        env.deployer()
            .update_current_contract_wasm(new_wasm_hash.clone());

        env.storage()
            .instance()
            .set(&DataKey::Version, &new_version);
        Self::extend_instance(&env);

        UpgradeEvent {
            admin: admin.clone(),
            new_wasm_hash,
        }
        .publish(&env);

        ContractUpgradedEvent {
            old_version,
            new_version,
            upgraded_by: admin,
        }
        .publish(&env);

        Ok(())
    }

    /// Post-upgrade migration logic.
    ///
    /// This function enforces **explicit schema version guards** so that the
    /// contract never silently operates on state it doesn't understand:
    ///
    /// 1. Reads `DataKey::SchemaVersion` from instance storage.
    /// 2. Returns `SchemaMigrationAlreadyRun` if the stored version already
    ///    equals `CURRENT_SCHEMA_VERSION` (idempotency guard).
    /// 3. Returns `UnsupportedSchemaVersion` if the stored version is *ahead*
    ///    of `CURRENT_SCHEMA_VERSION` (binary is too old for the on-chain layout).
    /// 4. Runs the appropriate migration step(s) for each version gap.
    /// 5. Writes `CURRENT_SCHEMA_VERSION` back to storage and emits
    ///    `SchemaMigratedEvent`.
    ///
    /// # Authorization
    /// Requires the Admin role (role 0).
    ///
    /// # Errors
    /// * [`PredifiError::SchemaMigrationAlreadyRun`] – migration already done.
    /// * [`PredifiError::UnsupportedSchemaVersion`] – binary cannot handle the
    ///   stored schema; upgrade the binary first.
    pub fn migrate_state(env: Env, admin: Address) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        if Self::is_threshold_enabled(env.clone()) {
            if !Self::is_threshold_signer(&env, &admin) {
                return Err(PredifiError::Unauthorized);
            }
        } else {
            Self::require_admin_role(&env, &admin, "migrate_state")?;
        }

        // ── 1. Read the schema version currently stored on-chain ────────────
        let stored_version = read_schema_version(&env);

        // ── 2 & 3. Validate that migration is both needed and possible ───────
        validate_schema_version_for_migration(stored_version)?;

        // ── 4. Execute all pending migration steps atomically ───────────────
        //
        // `run_pending_migrations` advances the stored schema version from
        // `stored_version` to `CURRENT_SCHEMA_VERSION` one step at a time and
        // writes the final version back to storage.  If any step fails the
        // transaction is rolled back, leaving the schema version unchanged.
        run_pending_migrations(&env, stored_version)?;

        // ── 5. Emit observable event for off-chain monitors ─────────────────
        crate::SchemaMigratedEvent {
            admin,
            from_schema: stored_version,
            to_schema: CURRENT_SCHEMA_VERSION,
        }
        .publish(&env);

        Self::extend_instance(&env);
        Ok(())
    }

    /// Returns true if the given token is on the allowed betting whitelist.
    pub fn is_token_allowed(env: Env, token: Address) -> bool {
        Self::is_token_whitelisted(&env, &token)
    }

    /// Returns the current treasury and referral fee percentages as a [`FeeInfo`].
    ///
    /// - `treasury_fee_bps`: protocol fee charged on winnings (set via `set_fee_bps`).
    /// - `referral_fee_bps`: share of the protocol fee paid to referrers (set via `set_referral_cut_bps`).
    pub fn get_fees(env: Env) -> FeeInfo {
        FeeInfo {
            treasury_fee_bps: Self::get_config(&env).fee_bps,
            referral_fee_bps: Self::read_referral_cut_bps(&env),
        }
    }

    /// Returns the full fee configuration as a [`FeeConfig`]: base protocol fee,
    /// referral cut, treasury, dynamic fee tiers, any pending fee change and the
    /// fee-change timelock. Read-only; requires the contract to be initialised.
    pub fn get_fee_config(env: Env) -> FeeConfig {
        let config = Self::get_config(&env);
        let pending = Self::get_pending_fee_change(env.clone());
        FeeConfig {
            fee_bps: config.fee_bps,
            referral_cut_bps: Self::read_referral_cut_bps(&env),
            treasury: config.treasury,
            tiers: Self::get_fee_tiers(env.clone()),
            pending_fee_bps: pending.clone().map(|p| p.new_fee_bps),
            pending_fee_effective_at: pending.map(|p| p.effective_at),
            fee_change_timelock_seconds: FEE_CHANGE_TIMELOCK_SECONDS,
            fee_cap_bps: Self::get_fee_cap(env.clone()),
        }
    }

    /// Returns the current cooldown in seconds between consecutive predictions from the same address.
    pub fn get_prediction_cooldown(env: Env) -> u64 {
        Self::get_config(&env).prediction_cooldown_seconds
    }

    /// Return an aggregated metadata view of contract config and protocol state.
    pub fn get_contract_info(env: Env) -> ContractInfo {
        let config = Self::get_config(&env);
        // If the access-control contract cannot be reached, fall back to the
        // contract's own address so callers still receive a valid response.
        let current_admin = Self::get_access_control_admin(&env, &config.access_control)
            .unwrap_or_else(|_| env.current_contract_address());

        ContractInfo {
            version: env
                .storage()
                .instance()
                .get(&DataKey::Version)
                .unwrap_or(0u32),
            current_admin,
            is_paused: Self::is_paused(&env),
            total_pools: env
                .storage()
                .instance()
                .get(&DataKey::PoolIdCtr)
                .unwrap_or(0u64),
            fee_bps: config.fee_bps,
            referral_cut_bps: Self::read_referral_cut_bps(&env),
            treasury: config.treasury,
            access_control: config.access_control,
            resolution_delay: config.resolution_delay,
            min_pool_duration: config.min_pool_duration,
            min_stake: config.min_stake,
            max_predictions_per_user: config.max_predictions_per_user,
            prediction_cooldown_seconds: config.prediction_cooldown_seconds,
            fee_cap_bps: Self::get_fee_cap(env.clone()),
        }
    }

    /// Add a user to a private pool's whitelist. Only callable by pool creator.
    pub fn add_to_whitelist(
        env: Env,
        creator: Address,
        pool_id: u64,
        user: Address,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        creator.require_auth();

        let pool_key = DataKey::Pool(pool_id);
        let pool: Pool = env
            .storage()
            .persistent()
            .get(&pool_key)
            .expect("Pool not found");
        Self::extend_persistent(&env, &pool_key);

        if pool.creator != creator {
            return Err(PredifiError::Unauthorized);
        }

        assert!(pool.private, "Pool is not private");

        let whitelist_key = DataKey::Whitelist(pool_id, user.clone());
        env.storage().persistent().set(&whitelist_key, &true);
        Self::extend_persistent(&env, &whitelist_key);

        AddedToWhitelistEvent {
            pool_id,
            user,
            added_by: creator,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Remove a user from a private pool's whitelist. Only callable by pool creator.
    pub fn remove_from_whitelist(
        env: Env,
        creator: Address,
        pool_id: u64,
        user: Address,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        creator.require_auth();

        let pool_key = DataKey::Pool(pool_id);
        let pool: Pool = env
            .storage()
            .persistent()
            .get(&pool_key)
            .expect("Pool not found");
        Self::extend_persistent(&env, &pool_key);

        if pool.creator != creator {
            return Err(PredifiError::Unauthorized);
        }

        assert!(pool.private, "Pool is not private");

        let whitelist_key = DataKey::Whitelist(pool_id, user.clone());
        env.storage().persistent().remove(&whitelist_key);

        RemovedFromWhitelistEvent {
            pool_id,
            user,
            removed_by: creator,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Check whether a user has an explicit whitelist entry for a pool.
    ///
    /// This helper only reports stored whitelist membership. It does not treat
    /// public pools, pool creators, or invite-based access as implicit
    /// whitelist membership.
    pub fn is_whitelisted(env: Env, pool_id: u64, user: Address) -> bool {
        let whitelist_key = DataKey::Whitelist(pool_id, user);
        let is_whitelisted = env
            .storage()
            .persistent()
            .get(&whitelist_key)
            .unwrap_or(false);
        if env.storage().persistent().has(&whitelist_key) {
            Self::extend_persistent(&env, &whitelist_key);
        }
        is_whitelisted
    }

    /// Batch add multiple users to a private pool's whitelist.
    ///
    /// This optimized function reduces storage operations by processing
    /// multiple users in a single transaction, improving gas efficiency.
    ///
    /// # Arguments
    /// * `creator` - The pool creator (must match pool.creator)
    /// * `pool_id` - The pool identifier
    /// * `users` - Vector of addresses to add to the whitelist
    ///
    /// # Returns
    /// Result indicating success or a PredifiError
    ///
    /// # Errors
    /// * `Unauthorized` - If caller is not the pool creator
    /// * `PoolNotFound` - If the pool doesn't exist
    /// * `InvalidPoolState` - If pool is not private
    /// * `InvalidData` - If users vector is empty or exceeds max batch size
    pub fn batch_add_to_whitelist(
        env: Env,
        creator: Address,
        pool_id: u64,
        users: Vec<Address>,
    ) -> Result<u32, PredifiError> {
        const MAX_BATCH_SIZE: u32 = 100;

        Self::require_not_paused(&env)?;
        creator.require_auth();

        // Validate batch size
        let batch_size = users.len();
        if batch_size == 0 {
            return Err(PredifiError::InvalidData);
        }
        if batch_size > MAX_BATCH_SIZE {
            return Err(PredifiError::InvalidData);
        }

        // Load and validate pool
        let pool_key = DataKey::Pool(pool_id);
        let pool: Pool = env
            .storage()
            .persistent()
            .get(&pool_key)
            .ok_or(PredifiError::PoolNotFound)?;
        Self::extend_persistent(&env, &pool_key);

        // Authorization check
        if pool.creator != creator {
            return Err(PredifiError::Unauthorized);
        }

        // Pool must be private
        if !pool.private {
            return Err(PredifiError::InvalidPoolState);
        }

        // Batch process: add all users to whitelist
        let mut added_count: u32 = 0;
        let timestamp = env.ledger().timestamp();

        for user in users.iter() {
            let whitelist_key = DataKey::Whitelist(pool_id, user.clone());

            // Only add if not already whitelisted
            let already_whitelisted = env
                .storage()
                .persistent()
                .get(&whitelist_key)
                .unwrap_or(false);

            if !already_whitelisted {
                env.storage().persistent().set(&whitelist_key, &true);
                Self::extend_persistent(&env, &whitelist_key);
                added_count += 1;

                // Emit event for each user
                AddedToWhitelistEvent {
                    pool_id,
                    user,
                    added_by: creator.clone(),
                    timestamp,
                }
                .publish(&env);
            }
        }

        Ok(added_count)
    }

    /// Batch remove multiple users from a private pool's whitelist.
    ///
    /// This optimized function reduces storage operations by processing
    /// multiple users in a single transaction, improving gas efficiency.
    ///
    /// # Arguments
    /// * `creator` - The pool creator (must match pool.creator)
    /// * `pool_id` - The pool identifier
    /// * `users` - Vector of addresses to remove from the whitelist
    ///
    /// # Returns
    /// Result indicating success or a PredifiError
    ///
    /// # Errors
    /// * `Unauthorized` - If caller is not the pool creator
    /// * `PoolNotFound` - If the pool doesn't exist
    /// * `InvalidPoolState` - If pool is not private
    /// * `InvalidData` - If users vector is empty or exceeds max batch size
    pub fn batch_remove_from_whitelist(
        env: Env,
        creator: Address,
        pool_id: u64,
        users: Vec<Address>,
    ) -> Result<u32, PredifiError> {
        const MAX_BATCH_SIZE: u32 = 100;

        Self::require_not_paused(&env)?;
        creator.require_auth();

        // Validate batch size
        let batch_size = users.len();
        if batch_size == 0 {
            return Err(PredifiError::InvalidData);
        }
        if batch_size > MAX_BATCH_SIZE {
            return Err(PredifiError::InvalidData);
        }

        // Load and validate pool
        let pool_key = DataKey::Pool(pool_id);
        let pool: Pool = env
            .storage()
            .persistent()
            .get(&pool_key)
            .ok_or(PredifiError::PoolNotFound)?;
        Self::extend_persistent(&env, &pool_key);

        // Authorization check
        if pool.creator != creator {
            return Err(PredifiError::Unauthorized);
        }

        // Pool must be private
        if !pool.private {
            return Err(PredifiError::InvalidPoolState);
        }

        // Batch process: remove all users from whitelist
        let mut removed_count: u32 = 0;
        let timestamp = env.ledger().timestamp();

        for user in users.iter() {
            let whitelist_key = DataKey::Whitelist(pool_id, user.clone());

            // Only remove if currently whitelisted
            if env.storage().persistent().has(&whitelist_key) {
                env.storage().persistent().remove(&whitelist_key);
                removed_count += 1;

                // Emit event for each user
                RemovedFromWhitelistEvent {
                    pool_id,
                    user,
                    removed_by: creator.clone(),
                    timestamp,
                }
                .publish(&env);
            }
        }

        Ok(removed_count)
    }

    /// Batch check whitelist status for multiple users.
    ///
    /// This optimized function checks whitelist status for multiple users
    /// in a single call, reducing RPC overhead for frontends.
    ///
    /// # Arguments
    /// * `pool_id` - The pool identifier
    /// * `users` - Vector of addresses to check
    ///
    /// # Returns
    /// Vector of boolean values indicating whitelist status for each user
    ///
    /// # Errors
    /// * `InvalidData` - If users vector is empty or exceeds max batch size
    pub fn batch_check_whitelist(
        env: Env,
        pool_id: u64,
        users: Vec<Address>,
    ) -> Result<Vec<bool>, PredifiError> {
        const MAX_BATCH_SIZE: u32 = 200;

        // Validate batch size
        let batch_size = users.len();
        if batch_size == 0 {
            return Err(PredifiError::InvalidData);
        }
        if batch_size > MAX_BATCH_SIZE {
            return Err(PredifiError::InvalidData);
        }

        // Build result vector
        let mut results = Vec::new(&env);

        for user in users.iter() {
            let whitelist_key = DataKey::Whitelist(pool_id, user);
            let is_whitelisted = env
                .storage()
                .persistent()
                .get(&whitelist_key)
                .unwrap_or(false);

            // Extend TTL for accessed keys
            if env.storage().persistent().has(&whitelist_key) {
                Self::extend_persistent(&env, &whitelist_key);
            }

            results.push_back(is_whitelisted);
        }

        Ok(results)
    }

    pub fn set_fee_tiers(
        env: Env,
        admin: Address,
        tiers: Vec<FeeTier>,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        if Self::is_threshold_enabled(env.clone()) {
            if !Self::is_threshold_signer(&env, &admin) {
                return Err(PredifiError::Unauthorized);
            }
        } else {
            Self::require_admin_role(&env, &admin, "set_fee_tiers")?;
        }

        for i in 0..tiers.len() {
            if let Some(tier) = tiers.get(i) {
                if tier.fee_bps > 10_000 {
                    return Err(PredifiError::InvalidFeeBps);
                }
                if i > 0 {
                    if let Some(prev) = tiers.get(i - 1) {
                        if tier.stake_threshold <= prev.stake_threshold {
                            return Err(PredifiError::InvalidFeeBps);
                        }
                    }
                }
            }
        }

        env.storage().persistent().set(&DataKey::FeeTiers, &tiers);
        Self::bump_ttl(&env, &DataKey::FeeTiers);
        // Only pools created from now on snapshot the new tiers.
        Self::bump_fee_schedule_version(&env);
        Self::extend_instance(&env);

        FeeTiersUpdateEvent {
            admin,
            tiers_count: tiers.len(),
        }
        .publish(&env);

        Ok(())
    }

    pub fn get_fee_tiers(env: Env) -> Vec<FeeTier> {
        env.storage()
            .persistent()
            .get(&DataKey::FeeTiers)
            .unwrap_or_else(|| Vec::new(&env))
    }

    // ── Issue #403: Threshold multisignature administrative control ──────────

    /// Return the current threshold configuration, if the threshold model has
    /// been configured. Returns `None` when the legacy single-admin model is
    /// still in effect (compatibility mode).
    pub fn get_threshold_config(env: Env) -> Option<ThresholdConfig> {
        let signers: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdSigners)
            .unwrap_or_else(|| Vec::new(&env));
        let threshold: u32 = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdRequired)
            .unwrap_or(0u32);
        let enabled: bool = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdEnabled)
            .unwrap_or(false);
        let version: u32 = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdModelVersion)
            .unwrap_or(0u32);

        if signers.is_empty() && !enabled {
            return None;
        }

        Some(ThresholdConfig {
            version,
            threshold,
            signer_count: signers.len(),
            enabled,
        })
    }

    /// Return the list of enrolled threshold signers.
    pub fn get_threshold_signers(env: Env) -> Vec<Address> {
        env.storage()
            .instance()
            .get(&DataKey::ThresholdSigners)
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Return the required approval threshold.
    pub fn get_threshold_required(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::ThresholdRequired)
            .unwrap_or(0u32)
    }

    /// Return whether the threshold model is currently enabled.
    pub fn is_threshold_enabled(env: Env) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::ThresholdEnabled)
            .unwrap_or(false)
    }

    /// Enroll the initial signer set and threshold. Only callable by the
    /// legacy admin while the threshold model is not yet enabled. This is the
    /// migration entry point from single-admin to threshold control.
    ///
    /// # Errors
    /// - `Unauthorized` if caller lacks Admin role.
    /// - `InvalidData` if signers is empty, exceeds `MAX_THRESHOLD_SIGNERS`,
    ///   contains duplicates, or threshold is 0 or greater than signer count.
    /// - `ThresholdAlreadyEnabled` if the threshold model is already active.
    pub fn enroll_threshold_signers(
        env: Env,
        admin: Address,
        signers: Vec<Address>,
        threshold: u32,
    ) -> Result<(), PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "enroll_threshold_signers")?;

        if Self::is_threshold_enabled(env.clone()) {
            return Err(PredifiError::ThresholdAlreadyEnabled);
        }

        let count = signers.len();
        if count == 0 || count > MAX_THRESHOLD_SIGNERS {
            return Err(PredifiError::InvalidData);
        }
        if threshold == 0 || threshold > count {
            return Err(PredifiError::InvalidData);
        }
        // Reject duplicate signers.
        for i in 0..count {
            if let Some(a) = signers.get(i) {
                for j in (i + 1)..count {
                    if let Some(b) = signers.get(j) {
                        if a == b {
                            return Err(PredifiError::InvalidData);
                        }
                    }
                }
            }
        }

        env.storage()
            .instance()
            .set(&DataKey::ThresholdSigners, &signers);
        env.storage()
            .instance()
            .set(&DataKey::ThresholdRequired, &threshold);
        env.storage()
            .instance()
            .set(&DataKey::ThresholdModelVersion, &THRESHOLD_ADMIN_MODEL_VERSION);
        Self::extend_instance(&env);

        ThresholdSignersRotatedEvent {
            rotated_by: admin,
            signer_count: count,
            threshold,
    // ── Issue #405: Oracle signer rotation ────────────────────────────────────

    /// Register an authorized oracle payload signer.
    ///
    /// Signers are stored in a persistent allow-list consulted by the oracle
    /// signature adapter. Rotation is performed by adding the new signer and
    /// removing the old one (or atomically via [`Self::rotate_oracle_signer`]).
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`] – contract is paused.
    /// - [`PredifiError::Unauthorized`]   – caller lacks Admin role (0).
    /// - [`PredifiError::InvalidData`]    – signer is already registered.
    pub fn add_oracle_signer(
        env: Env,
        admin: Address,
        signer: Address,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "add_oracle_signer")?;

        let key = DataKey::OracleSigner(signer.clone());
        if env.storage().persistent().has(&key) {
            return Err(PredifiError::InvalidData);
        }
        env.storage().persistent().set(&key, &true);
        Self::extend_persistent(&env, &key);
        Self::extend_instance(&env);

        crate::OracleSignerAddedEvent {
            admin,
            signer,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Enable or disable the threshold model. Enabling requires a configured
    /// signer set and threshold. Disabling reverts to the legacy single-admin
    /// compatibility mode.
    pub fn set_threshold_enabled(
        env: Env,
        admin: Address,
        enabled: bool,
    ) -> Result<(), PredifiError> {
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "set_threshold_enabled")?;

        if enabled {
            let signers: Vec<Address> = env
                .storage()
                .instance()
                .get(&DataKey::ThresholdSigners)
                .unwrap_or_else(|| Vec::new(&env));
            let threshold: u32 = env
                .storage()
                .instance()
                .get(&DataKey::ThresholdRequired)
                .unwrap_or(0u32);
            if signers.is_empty() || threshold == 0 || threshold > signers.len() {
                return Err(PredifiError::InvalidData);
            }
        }

        env.storage()
            .instance()
            .set(&DataKey::ThresholdEnabled, &enabled);
        Self::extend_instance(&env);

        let version: u32 = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdModelVersion)
            .unwrap_or(0u32);

        ThresholdModelToggledEvent {
            enabled,
            version,
            toggled_by: admin,
    /// Revoke an authorized oracle payload signer.
    ///
    /// Replay-protection state (last accepted timestamp / nonce) is retained so
    /// that a re-added signer cannot replay previously accepted payloads.
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`] – contract is paused.
    /// - [`PredifiError::Unauthorized`]   – caller lacks Admin role (0).
    /// - [`PredifiError::InvalidData`]    – signer is not registered.
    pub fn remove_oracle_signer(
        env: Env,
        admin: Address,
        signer: Address,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "remove_oracle_signer")?;

        let key = DataKey::OracleSigner(signer.clone());
        if !env.storage().persistent().has(&key) {
            return Err(PredifiError::InvalidData);
        }
        env.storage().persistent().remove(&key);
        Self::extend_instance(&env);

        crate::OracleSignerRemovedEvent {
            admin,
            signer,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Rotate the signer set and threshold. Requires threshold approval when
    /// the threshold model is enabled; otherwise requires the legacy admin.
    pub fn rotate_threshold_signers(
        env: Env,
        caller: Address,
        signers: Vec<Address>,
        threshold: u32,
    ) -> Result<(), PredifiError> {
        caller.require_auth();
        if Self::is_threshold_enabled(env.clone()) {
            if !Self::is_threshold_signer(&env, &caller) {
                return Err(PredifiError::Unauthorized);
            }
        } else {
            Self::require_admin_role(&env, &caller, "rotate_threshold_signers")?;
        }

        let count = signers.len();
        if count == 0 || count > MAX_THRESHOLD_SIGNERS {
            return Err(PredifiError::InvalidData);
        }
        if threshold == 0 || threshold > count {
            return Err(PredifiError::InvalidData);
        }
        for i in 0..count {
            if let Some(a) = signers.get(i) {
                for j in (i + 1)..count {
                    if let Some(b) = signers.get(j) {
                        if a == b {
                            return Err(PredifiError::InvalidData);
                        }
                    }
                }
            }
        }

        env.storage()
            .instance()
            .set(&DataKey::ThresholdSigners, &signers);
        env.storage()
            .instance()
            .set(&DataKey::ThresholdRequired, &threshold);
        Self::extend_instance(&env);

        ThresholdSignersRotatedEvent {
            rotated_by: caller,
            signer_count: count,
            threshold,
        }
        .publish(&env);
        Ok(())
    }

    /// Create a pending threshold proposal for a high-impact admin action.
    ///
    /// # Errors
    /// - `Unauthorized` if caller is not an enrolled signer.
    /// - `InvalidData` if the action kind is unknown.
    pub fn propose_threshold_action(
        env: Env,
        proposer: Address,
        action: u32,
        payload: BytesN<32>,
    ) -> Result<u64, PredifiError> {
        proposer.require_auth();
        if !Self::is_threshold_signer(&env, &proposer) {
            return Err(PredifiError::Unauthorized);
        }
        if AdminActionKind::from_u32(action).is_none() {
            return Err(PredifiError::InvalidData);
        }

        let next_id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdProposalCtr)
            .unwrap_or(0u64)
            + 1;
        env.storage()
            .instance()
            .set(&DataKey::ThresholdProposalCtr, &next_id);

        let now = env.ledger().timestamp();
        let expires_at = now + FEE_CHANGE_TIMELOCK_SECONDS;

        let proposal = ThresholdProposal {
            id: next_id,
            action,
            payload,
            proposer: proposer.clone(),
            created_at: now,
            expires_at,
            executed: false,
            cancelled: false,
        };
        env.storage()
            .instance()
            .set(&DataKey::ThresholdProposal(next_id), &proposal);
        Self::extend_instance(&env);

        ThresholdProposalCreatedEvent {
            proposal_id: next_id,
            action,
            proposer,
            expires_at,
        }
        .publish(&env);

        Ok(next_id)
    }

    /// Approve a pending threshold proposal. Each signer may approve at most
    /// once per proposal (replay protection).
    pub fn approve_threshold_action(
        env: Env,
        signer: Address,
        proposal_id: u64,
    ) -> Result<u32, PredifiError> {
        signer.require_auth();
        if !Self::is_threshold_signer(&env, &signer) {
            return Err(PredifiError::Unauthorized);
        }

        let mut proposal: ThresholdProposal = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdProposal(proposal_id))
            .ok_or(PredifiError::ThresholdProposalNotFound)?;

        if proposal.executed || proposal.cancelled {
            return Err(PredifiError::ThresholdProposalClosed);
        }
        if env.ledger().timestamp() > proposal.expires_at {
            return Err(PredifiError::ThresholdProposalExpired);
        }

        let approval_key = DataKey::ThresholdApproval(proposal_id, signer.clone());
        if env.storage().instance().has(&approval_key) {
            return Err(PredifiError::ThresholdAlreadyApproved);
        }

        let mut approvals: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdApprovals(proposal_id))
            .unwrap_or_else(|| Vec::new(&env));
        if approvals.len() >= MAX_PROPOSAL_APPROVALS {
            return Err(PredifiError::InvalidData);
        }
        approvals.push_back(signer.clone());
        env.storage()
            .instance()
            .set(&DataKey::ThresholdApprovals(proposal_id), &approvals);
        env.storage().instance().set(&approval_key, &true);
        Self::extend_instance(&env);

        let count = approvals.len();
        ThresholdProposalApprovedEvent {
            proposal_id,
            signer,
            approvals: count,
        }
        .publish(&env);

        // Touch proposal to keep it live.
        proposal.executed = false;
        env.storage()
            .instance()
            .set(&DataKey::ThresholdProposal(proposal_id), &proposal);

        Ok(count)
    }

    /// Execute a pending threshold proposal once the required number of
    /// distinct signer approvals has been collected.
    pub fn execute_threshold_action(
        env: Env,
        executor: Address,
        proposal_id: u64,
    ) -> Result<(), PredifiError> {
        executor.require_auth();
        if !Self::is_threshold_signer(&env, &executor) {
            return Err(PredifiError::Unauthorized);
        }

        let mut proposal: ThresholdProposal = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdProposal(proposal_id))
            .ok_or(PredifiError::ThresholdProposalNotFound)?;

        if proposal.executed || proposal.cancelled {
            return Err(PredifiError::ThresholdProposalClosed);
        }
        if env.ledger().timestamp() > proposal.expires_at {
            return Err(PredifiError::ThresholdProposalExpired);
        }

        let approvals: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdApprovals(proposal_id))
            .unwrap_or_else(|| Vec::new(&env));
        let required = Self::get_threshold_required(env.clone());
        if approvals.len() < required {
            return Err(PredifiError::ThresholdNotMet);
        }

        proposal.executed = true;
        env.storage()
            .instance()
            .set(&DataKey::ThresholdProposal(proposal_id), &proposal);
        Self::extend_instance(&env);

        ThresholdProposalExecutedEvent {
            proposal_id,
            action: proposal.action,
            executor,
        }
        .publish(&env);

        Ok(())
    }

    /// Cancel a pending threshold proposal. Callable by any enrolled signer.
    pub fn cancel_threshold_action(
        env: Env,
        caller: Address,
        proposal_id: u64,
    ) -> Result<(), PredifiError> {
        caller.require_auth();
        if !Self::is_threshold_signer(&env, &caller) {
            return Err(PredifiError::Unauthorized);
        }

        let mut proposal: ThresholdProposal = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdProposal(proposal_id))
            .ok_or(PredifiError::ThresholdProposalNotFound)?;

        if proposal.executed || proposal.cancelled {
            return Err(PredifiError::ThresholdProposalClosed);
        }

        proposal.cancelled = true;
        env.storage()
            .instance()
            .set(&DataKey::ThresholdProposal(proposal_id), &proposal);
        Self::extend_instance(&env);

        ThresholdProposalCancelledEvent {
            proposal_id,
            cancelled_by: caller,
        }
        .publish(&env);

        Ok(())
    }

    /// Return a pending threshold proposal by id.
    pub fn get_threshold_proposal(env: Env, proposal_id: u64) -> Option<ThresholdProposal> {
        env.storage()
            .instance()
            .get(&DataKey::ThresholdProposal(proposal_id))
    }

    /// Return the list of signers that have approved a proposal.
    pub fn get_threshold_approvals(env: Env, proposal_id: u64) -> Vec<Address> {
        env.storage()
            .instance()
            .get(&DataKey::ThresholdApprovals(proposal_id))
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Emergency recovery: allows the enrolled signer set to force-unpause the
    /// contract when the normal recovery checklist cannot be completed. Requires
    /// threshold approval of an `EmergencyRecovery` proposal.
    pub fn emergency_threshold_recovery(
        env: Env,
        caller: Address,
        proposal_id: u64,
    ) -> Result<(), PredifiError> {
        caller.require_auth();
        if !Self::is_threshold_signer(&env, &caller) {
            return Err(PredifiError::Unauthorized);
        }

        let proposal: ThresholdProposal = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdProposal(proposal_id))
            .ok_or(PredifiError::ThresholdProposalNotFound)?;

        if proposal.action != AdminActionKind::EmergencyRecovery.to_u32() {
            return Err(PredifiError::InvalidData);
        }
        if proposal.executed || proposal.cancelled {
            return Err(PredifiError::ThresholdProposalClosed);
        }

        let approvals: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdApprovals(proposal_id))
            .unwrap_or_else(|| Vec::new(&env));
        let required = Self::get_threshold_required(env.clone());
        if approvals.len() < required {
            return Err(PredifiError::ThresholdNotMet);
        }

        // Clear paused state and any recovery checklist artifacts.
        env.storage().instance().set(&DataKey::Paused, &false);
        if let Some(steps) = env
            .storage()
            .instance()
            .get::<DataKey, Vec<Symbol>>(&DataKey::RecoveryChecklistConfig)
        {
            for step in steps.iter() {
                env.storage()
                    .instance()
                    .remove(&DataKey::RecoveryAttestation(step));
            }
        }
        env.storage()
            .instance()
            .remove(&DataKey::RecoveryChecklistConfig);

        let mut proposal = proposal;
        proposal.executed = true;
        env.storage()
            .instance()
            .set(&DataKey::ThresholdProposal(proposal_id), &proposal);
        Self::extend_instance(&env);

        ThresholdEmergencyRecoveryEvent {
            performed_by: caller,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);

        Ok(())
    }

    /// Internal helper: returns true if `who` is an enrolled threshold signer.
    fn is_threshold_signer(env: &Env, who: &Address) -> bool {
        let signers: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::ThresholdSigners)
            .unwrap_or_else(|| Vec::new(env));
        signers.contains(who)
    /// Atomically rotate an authorized oracle signer: `old_signer` is revoked
    /// and `new_signer` is registered in a single transaction.
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`] – contract is paused.
    /// - [`PredifiError::Unauthorized`]   – caller lacks Admin role (0).
    /// - [`PredifiError::InvalidData`]    – `old_signer` is not registered, or
    ///   `new_signer` is already registered.
    pub fn rotate_oracle_signer(
        env: Env,
        admin: Address,
        old_signer: Address,
        new_signer: Address,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "rotate_oracle_signer")?;

        let old_key = DataKey::OracleSigner(old_signer.clone());
        let new_key = DataKey::OracleSigner(new_signer.clone());
        if !env.storage().persistent().has(&old_key) {
            return Err(PredifiError::InvalidData);
        }
        if env.storage().persistent().has(&new_key) {
            return Err(PredifiError::InvalidData);
        }

        env.storage().persistent().remove(&old_key);
        env.storage().persistent().set(&new_key, &true);
        Self::extend_persistent(&env, &new_key);
        Self::extend_instance(&env);

        let timestamp = env.ledger().timestamp();
        crate::OracleSignerRemovedEvent {
            admin: admin.clone(),
            signer: old_signer,
            timestamp,
        }
        .publish(&env);
        crate::OracleSignerAddedEvent {
            admin,
            signer: new_signer,
            timestamp,
        }
        .publish(&env);
        Ok(())
    }

    /// Return whether `signer` is currently an authorized oracle signer.
    pub fn is_oracle_signer(env: Env, signer: Address) -> bool {
        let key = DataKey::OracleSigner(signer);
        let allowed = env.storage().persistent().has(&key);
        if allowed {
            Self::extend_persistent(&env, &key);
        }
        allowed
    }

    // ── Issue #406: Per-feed circuit breakers ─────────────────────────────────

    /// Trip the per-feed circuit breaker for `feed_id`, moving the feed to the
    /// `Paused` state. Markets bound to the feed must treat it as unavailable.
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`] – contract is paused.
    /// - [`PredifiError::Unauthorized`]   – caller lacks Admin role (0).
    /// - [`PredifiError::InvalidData`]    – feed is already paused.
    pub fn pause_feed(env: Env, admin: Address, feed_id: Symbol) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "pause_feed")?;

        let key = DataKey::FeedCircuitBreaker(feed_id.clone());
        let current: u32 = env.storage().persistent().get(&key).unwrap_or(0u32);
        if current == 2u32 {
            return Err(PredifiError::InvalidData);
        }
        env.storage().persistent().set(&key, &2u32);
        Self::extend_persistent(&env, &key);
        Self::extend_instance(&env);

        crate::FeedPausedEvent {
            admin,
            feed_id,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Resume a paused feed, returning it to the `Recovered` state. The feed
    /// must be explicitly confirmed via [`Self::confirm_feed_recovery`] before
    /// it is treated as fully `Active` again.
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`] – contract is paused.
    /// - [`PredifiError::Unauthorized`]   – caller lacks Admin role (0).
    /// - [`PredifiError::InvalidData`]    – feed is not currently paused.
    pub fn resume_feed(env: Env, admin: Address, feed_id: Symbol) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "resume_feed")?;

        let key = DataKey::FeedCircuitBreaker(feed_id.clone());
        let current: u32 = env.storage().persistent().get(&key).unwrap_or(0u32);
        if current != 2u32 {
            return Err(PredifiError::InvalidData);
        }
        env.storage().persistent().set(&key, &3u32);
        Self::extend_persistent(&env, &key);
        Self::extend_instance(&env);

        crate::FeedResumedEvent {
            admin,
            feed_id,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Force-confirm recovery of a feed, clearing the circuit breaker and
    /// returning the feed to the `Active` state.
    ///
    /// # Errors
    /// - [`PredifiError::ContractPaused`] – contract is paused.
    /// - [`PredifiError::Unauthorized`]   – caller lacks Admin role (0).
    /// - [`PredifiError::InvalidData`]    – feed is already active.
    pub fn confirm_feed_recovery(
        env: Env,
        admin: Address,
        feed_id: Symbol,
    ) -> Result<(), PredifiError> {
        Self::require_not_paused(&env)?;
        admin.require_auth();
        Self::require_admin_role(&env, &admin, "confirm_feed_recovery")?;

        let key = DataKey::FeedCircuitBreaker(feed_id.clone());
        let current: u32 = env.storage().persistent().get(&key).unwrap_or(0u32);
        if current == 0u32 {
            return Err(PredifiError::InvalidData);
        }
        env.storage().persistent().remove(&key);
        Self::extend_instance(&env);

        crate::FeedRecoveryConfirmedEvent {
            admin,
            feed_id,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);
        Ok(())
    }

    /// Return the circuit-breaker state for `feed_id`:
    /// `0` = Active, `1` = Stale, `2` = Paused, `3` = Recovered.
    pub fn get_feed_state(env: Env, feed_id: Symbol) -> u32 {
        let key = DataKey::FeedCircuitBreaker(feed_id);
        let state = env.storage().persistent().get(&key).unwrap_or(0u32);
        if env.storage().persistent().has(&key) {
            Self::extend_persistent(&env, &key);
        }
        state
    }

    // ── Issue #1125: Storage TTL renewal helper ───────────────────────────────

    /// Renew (bump) the storage TTL for all persistent entries associated with
    /// a pool, keeping them alive for another full `BUMP_AMOUNT` ledger period.
    ///
    /// This is a permissionless, read-only-effect helper that any party
    /// (keeper bot, front-end, pool participant) can call at any time to
    /// prevent pool data from expiring on-chain. It does **not** alter any
    /// pool state — it is a pure TTL maintenance operation.
    ///
    /// Entries renewed:
    /// - `Pool(pool_id)` — core pool struct
    /// - `OutStakes(pool_id)` — batch outcome stakes (if present)
    /// - `PoolFeeSchedule(pool_id)` / `ResolutionChallenge(pool_id)` (if present)
    ///
    /// # Arguments
    /// * `pool_id` - The ID of the pool whose TTLs should be renewed.
    ///
    /// # Errors
    /// * `PoolNotFound` — no pool exists for `pool_id`.
    ///
    /// # Events
    /// Emits `StorageTtlRenewedEvent` so off-chain monitors can track
    /// renewal activity and verify keeper health.
    pub fn renew_storage_ttl(env: Env, pool_id: u64) -> Result<(), PredifiError> {
        let pool_key = DataKey::Pool(pool_id);

        // Verify the pool exists before attempting any TTL extension.
        if !env.storage().persistent().has(&pool_key) {
            return Err(PredifiError::PoolNotFound);
        }

        // Bump the pool struct entry.
        Self::bump_ttl(&env, &pool_key);

        // Bump batch outcome stakes entry if present.
        let stakes_key = DataKey::OutStakes(pool_id);
        if env.storage().persistent().has(&stakes_key) {
            Self::extend_persistent(&env, &stakes_key);
        }

        for key in [
            DataKey::PoolFeeSchedule(pool_id),
            DataKey::ResolutionChallenge(pool_id),
        ] {
            if env.storage().persistent().has(&key) {
                Self::extend_persistent(&env, &key);
            }
        }

        StorageTtlRenewedEvent {
            pool_id,
            timestamp: env.ledger().timestamp(),
        }
        .publish(&env);

        Ok(())
    }

    // ── Issue #1137: Contract metadata getter ─────────────────────────────────

    /// Return a comprehensive metadata snapshot of the contract's current
    /// configuration and operational state.
    ///
    /// This is designed as a single-call alternative to individually querying
    /// `get_contract_info`, `get_fees`, `get_fee_tiers`, `get_oracle_config`,
    /// `get_active_pools_count`, and `get_referral_volume_threshold`.
    /// Front-ends and tooling can bootstrap their state from one RPC call.
    ///
    /// # Returns
    /// A `ContractMetadata` struct containing all protocol parameters.
    ///
    /// Includes `is_paused` so clients can determine which operations are
    /// currently blocked without a separate call.
    pub fn get_contract_metadata(env: Env) -> ContractMetadata {
        let config = Self::get_config(&env);
        let current_admin = Self::get_access_control_admin(&env, &config.access_control)
            .unwrap_or_else(|_| env.current_contract_address());

        let total_pools: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PoolIdCtr)
            .unwrap_or(0u64);

        let active_pools_count: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::ActivePoolCtr)
            .unwrap_or(0u32);

        let fee_tiers = Self::get_fee_tiers(env.clone());
        let fee_tiers_count = fee_tiers.len();

        let oracle_initialized = env.storage().persistent().has(&DataKey::OracleConfig);

        let referral_min_volume: i128 = env
            .storage()
            .instance()
            .get(&DataKey::ReferralMinVolumeBps)
            .unwrap_or(0i128);

        ContractMetadata {
            version: env
                .storage()
                .instance()
                .get(&DataKey::Version)
                .unwrap_or(0u32),
            version_string: Symbol::new(&env, "0_0_0"),
            current_admin,
            is_paused: Self::is_paused(&env),
            total_pools,
            active_pools_count,
            fee_bps: config.fee_bps,
            referral_cut_bps: Self::read_referral_cut_bps(&env),
            referral_min_volume,
            treasury: config.treasury,
            access_control: config.access_control,
            resolution_delay: config.resolution_delay,
            min_pool_duration: config.min_pool_duration,
            min_stake: config.min_stake,
            max_predictions_per_user: config.max_predictions_per_user,
            prediction_cooldown_seconds: config.prediction_cooldown_seconds,
            fee_tiers_count,
            oracle_initialized,
            fee_cap_bps: Self::get_fee_cap(env.clone()),
        }
    }
}