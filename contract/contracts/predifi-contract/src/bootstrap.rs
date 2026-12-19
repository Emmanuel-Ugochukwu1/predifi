//! Pool bootstrap depth limits (issue #275).
//!
//! A freshly created pool is bootstrapped with an optional initial liquidity
//! amount.  Dust-level bootstrap values produce meaningless quotes, while an
//! unbounded amount can overflow share-mint arithmetic and breach the
//! per-pool aggregate stake ceiling.  This module holds the pure validation
//! rule so it can be exercised identically on native and WASM builds and
//! reused by every pool-creation entry point.

use crate::{MAX_POOL_BOOTSTRAP_DEPTH, MIN_POOL_BOOTSTRAP_DEPTH};
use soroban_sdk::{contracttype, BytesN, Env, String, Symbol, Vec};

/// Version of the capability registry schema. Bump on any breaking change to
/// the fields below so integrators can detect incompatible deployments.
pub const CAPABILITY_REGISTRY_VERSION: u32 = 1;

/// Build-time embedded hash of the exact release artifact (WASM) that was
/// compiled into this contract. Integrators compare this against the hash of
/// the artifact they expect to be deployed.
///
/// The value is injected at build time via the `PREDIFI_RELEASE_ARTIFACT_HASH`
/// environment variable (32-byte hex). When unset, a deterministic all-zero
/// placeholder is embedded so native/test builds remain reproducible.
const RELEASE_ARTIFACT_HASH_HEX: &str = match option_env!("PREDIFI_RELEASE_ARTIFACT_HASH") {
    Some(h) => h,
    None => "0000000000000000000000000000000000000000000000000000000000000000",
};

/// Typed failures for capability registry verification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapabilityRegistryError {
    /// The caller expected a different registry schema version.
    VersionMismatch,
    /// The deployed artifact hash does not match the expected release artifact.
    ArtifactHashMismatch,
}

/// Versioned, machine-readable description of this contract's public surface.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityRegistry {
    /// Schema version of this registry (see [`CAPABILITY_REGISTRY_VERSION`]).
    pub version: u32,
    /// Entry points exposed by this contract.
    pub entry_points: Vec<Symbol>,
    /// Maximum number of outcomes a pool may define.
    pub max_outcomes: u32,
    /// Maximum stake accepted per position (in base units).
    pub max_stake: i128,
    /// Minimum deadline window (ledger sequence delta) accepted by entry points.
    pub min_deadline_ledger: u32,
    /// Maximum deadline window (ledger sequence delta) accepted by entry points.
    pub max_deadline_ledger: u32,
    /// Optional feature flags supported by this deployment.
    pub features: Vec<Symbol>,
    /// Build-time embedded hash of the exact release artifact.
    pub artifact_hash: BytesN<32>,
    /// Human-readable contract identifier for diagnostics.
    pub contract_name: String,
}

/// Decode a 32-byte lowercase/uppercase hex string into a `BytesN<32>`.
///
/// Panics only on malformed build-time configuration, which is a compile-time
/// invariant enforced by CI.
fn decode_artifact_hash(env: &Env, hex: &str) -> BytesN<32> {
    let bytes = hex.as_bytes();
    assert!(
        bytes.len() == 64,
        "PREDIFI_RELEASE_ARTIFACT_HASH must be 64 hex characters"
    );
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        let hi = hex_nibble(bytes[i * 2]);
        let lo = hex_nibble(bytes[i * 2 + 1]);
        out[i] = (hi << 4) | lo;
        i += 1;
    }
    BytesN::from_array(env, &out)
}

fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => panic!("invalid hex character in PREDIFI_RELEASE_ARTIFACT_HASH"),
    }
}

/// Build the capability registry for this deployment.
///
/// The registry is derived from the exact release artifact: its version,
/// limits, feature flags and embedded artifact hash are all compile-time
/// constants, so a deployed contract can never report capabilities that do not
/// match the code actually running.
pub fn build_capability_registry(env: &Env) -> CapabilityRegistry {
    let mut entry_points = Vec::new(env);
    entry_points.push_back(Symbol::new(env, "getCapabilityRegistry"));
    entry_points.push_back(Symbol::new(env, "verifyCapabilityRegistry"));
    entry_points.push_back(Symbol::new(env, "createPool"));
    entry_points.push_back(Symbol::new(env, "placeBet"));
    entry_points.push_back(Symbol::new(env, "claimPayout"));

    let mut features = Vec::new(env);
    features.push_back(Symbol::new(env, "bootstrap_depth_limits"));
    features.push_back(Symbol::new(env, "capability_registry"));

    CapabilityRegistry {
        version: CAPABILITY_REGISTRY_VERSION,
        entry_points,
        max_outcomes: crate::MAX_OUTCOMES,
        max_stake: crate::MAX_STAKE,
        min_deadline_ledger: crate::MIN_DEADLINE_LEDGER,
        max_deadline_ledger: crate::MAX_DEADLINE_LEDGER,
        features,
        artifact_hash: decode_artifact_hash(env, RELEASE_ARTIFACT_HASH_HEX),
        contract_name: String::from_str(env, "predifi-contract"),
    }
}

/// Verify that the deployed contract matches the expected registry version and
/// release artifact hash.
///
/// Returns a typed error when either the schema version or the embedded
/// artifact hash differs from what the integrator expects, allowing callers to
/// reject mismatched deployed code before issuing further calls.
pub fn verify_capability_registry(
    env: &Env,
    expected_version: u32,
    expected_hash: BytesN<32>,
) -> Result<(), CapabilityRegistryError> {
    let registry = build_capability_registry(env);
    if registry.version != expected_version {
        return Err(CapabilityRegistryError::VersionMismatch);
    }
    if registry.artifact_hash != expected_hash {
        return Err(CapabilityRegistryError::ArtifactHashMismatch);
    }
    Ok(())
}

/// Initialize the capability registry during bootstrap.
///
/// Called from the contract constructor so the registry is always populated
/// with the exact release artifact metadata for this deployment.
pub fn init_capability_registry(env: &Env) -> CapabilityRegistry {
    build_capability_registry(env)
}

/// Stable, typed failures for an invalid bootstrap amount.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BootstrapError {
    /// Amount is negative (or below the configured positive minimum).
    DepthTooLow,
    /// Amount exceeds the protocol's maximum bootstrap depth.
    DepthTooHigh,
}

/// Validate an `initial_liquidity` value at pool creation.
///
/// `0` is intentionally accepted: it means "create the pool without seeded
/// liquidity", a supported state where the first LP deposit bootstraps the
/// share price.  Any positive amount must be at least
/// [`MIN_POOL_BOOTSTRAP_DEPTH`], and no amount may exceed
/// [`MAX_POOL_BOOTSTRAP_DEPTH`].
///
/// The rule is a `const fn` with no host dependencies, so native and optimised
/// WASM builds evaluate exactly the same comparisons and produce the same
/// typed error for every input.
pub const fn validate_bootstrap_depth(amount: i128) -> Result<(), BootstrapError> {
    if amount < 0 || (amount > 0 && amount < MIN_POOL_BOOTSTRAP_DEPTH) {
        Err(BootstrapError::DepthTooLow)
    } else if amount > MAX_POOL_BOOTSTRAP_DEPTH {
        Err(BootstrapError::DepthTooHigh)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_zero_and_the_smallest_representable_depth() {
        assert_eq!(validate_bootstrap_depth(0), Ok(()));
        assert_eq!(validate_bootstrap_depth(MIN_POOL_BOOTSTRAP_DEPTH), Ok(()));
    }

    #[test]
    fn rejects_just_below_the_boundary() {
        assert_eq!(
            validate_bootstrap_depth(MIN_POOL_BOOTSTRAP_DEPTH - 1),
            Err(BootstrapError::DepthTooLow)
        );
        assert_eq!(validate_bootstrap_depth(-1), Err(BootstrapError::DepthTooLow));
    }

    #[test]
    fn accepts_the_maximum_and_rejects_one_above() {
        assert_eq!(validate_bootstrap_depth(MAX_POOL_BOOTSTRAP_DEPTH), Ok(()));
        assert_eq!(
            validate_bootstrap_depth(MAX_POOL_BOOTSTRAP_DEPTH + 1),
            Err(BootstrapError::DepthTooHigh)
        );
    }

    #[test]
    fn registry_is_versioned_and_embeds_artifact_hash() {
        let env = Env::default();
        let registry = build_capability_registry(&env);
        assert_eq!(registry.version, CAPABILITY_REGISTRY_VERSION);
        assert_eq!(registry.artifact_hash.len(), 32);
        assert!(registry.entry_points.len() >= 2);
    }

    #[test]
    fn verify_accepts_matching_version_and_hash() {
        let env = Env::default();
        let registry = build_capability_registry(&env);
        assert_eq!(
            verify_capability_registry(&env, registry.version, registry.artifact_hash.clone()),
            Ok(())
        );
    }

    #[test]
    fn verify_rejects_mismatched_version() {
        let env = Env::default();
        let registry = build_capability_registry(&env);
        assert_eq!(
            verify_capability_registry(&env, registry.version + 1, registry.artifact_hash.clone()),
            Err(CapabilityRegistryError::VersionMismatch)
        );
    }

    #[test]
    fn verify_rejects_mismatched_artifact_hash() {
        let env = Env::default();
        let registry = build_capability_registry(&env);
        let wrong = BytesN::from_array(&env, &[0xAAu8; 32]);
        assert_eq!(
            verify_capability_registry(&env, registry.version, wrong),
            Err(CapabilityRegistryError::ArtifactHashMismatch)
        );
    }

    #[test]
    fn init_returns_registry_matching_build() {
        let env = Env::default();
        assert_eq!(
            init_capability_registry(&env),
            build_capability_registry(&env)
        );
    }
}
