//! Price Feed Integration Module
//!
//! This module provides a robust adapter for integrating external oracles (e.g., Pyth Network)
//! with PrediFi prediction pools. It enables automated, price-based market resolution
//! without requiring manual intervention from operators or oracles.
//!
//! # Oracle Integration Pattern
//!
//! The module follows a **pull-based oracle integration pattern** where:
//!
//! 1. **Oracle Configuration**: An admin initializes the oracle with the Pyth contract address
//!    and validation parameters (max price age, minimum confidence ratio). This is a one-time setup.
//!
//! 2. **Data Ingestion**: Off-chain keepers or authorized oracle roles periodically call
//!    `update_price_feed` to push fresh price data into the contract's persistent storage.
//!    The contract validates the data before accepting it.
//!
//! 3. **Pool Binding**: During pool creation or setup, a `PriceCondition` is configured that
//!    links the pool to a specific price feed pair (e.g., "BTC/USD") and defines the
//!    resolution criteria (target price, operator, tolerance).
//!
//! 4. **Automated Resolution**: When the pool's end time is reached, `resolve_pool_from_price`
//!    is called. It retrieves the latest valid price data, evaluates the condition, and
//!    returns the winning outcome (0 or 1 for binary conditions).
//!
//! # Price Normalization
//!
//! Price data from oracles is stored and processed in a **normalized format** to ensure
//! consistency across different asset pairs and oracle providers:
//!
//! - **Decimal Places**: Prices are stored as `i128` in the oracle's native decimal format.
//!    Pyth Network typically uses 8 decimal places for most assets. The contract does NOT
//!    perform decimal conversion; it assumes all prices in a condition use the same decimal
//!    precision as the oracle feed.
//!
//! - **Target Price Alignment**: When setting a `PriceCondition`, the `target_price` must
//!    be specified in the same decimal format as the oracle feed. For example, if Pyth reports
//!    BTC at $60,000 as `6000000000000` (8 decimals), the condition's target_price must also
//!    use 8 decimals.
//!
//! - **Confidence Normalization**: The `confidence` field represents the uncertainty range
//!    (± value) in the same decimal format as the price. The confidence ratio is calculated
//!    as `(confidence * 10000) / price` to express uncertainty as a percentage in basis points.
//!
//! # Staleness Checks
//!
//! The contract implements multi-layer staleness validation to ensure only fresh, reliable
//! price data is used for resolution:
//!
//! ## 1. Oracle-Level Staleness (`max_price_age`)
//!
//! - Configured in `OracleConfig::max_price_age` (e.g., 60 seconds)
//! - Rejects price data older than this threshold from the current ledger time
//! - Prevents resolution based on outdated market data
//! - Checked in `is_price_valid` via: `current_time > feed.timestamp + config.max_price_age`
//!
//! ## 2. Feed-Level Expiration (`expires_at`)
//!
//! - Each `PriceFeed` has an `expires_at` timestamp set by the oracle provider
//! - Rejects price data after the oracle's declared expiration time
//! - Provides oracle-specific freshness guarantees
//! - Checked in `is_price_valid` via: `current_time > feed.expires_at`
//!
//! ## 3. Confidence Ratio Validation (`min_confidence_ratio`)
//!
//! - Configured in `OracleConfig::min_confidence_ratio` (e.g., 100 bps = 1%)
//! - Rejects price data with high uncertainty (low confidence)
//! - Calculated as: `confidence_ratio = (confidence * 10000) / price`
//! - If `confidence_ratio > min_confidence_ratio`, the price is rejected
//! - Ensures resolution uses only high-confidence price data
//!
//! # Per-Feed Circuit Breakers
//!
//! Each feed pair carries an explicit, bounded circuit-breaker state machine
//! (`FeedBreakerState`) so that stale, discontinuous, paused, and recovered feeds are
//! modelled deterministically and markets bound to a feed are gated consistently:
//!
//! - **Healthy**: feed is fresh, continuous, and not paused. Placement and resolution
//!   are allowed. This is the default state for any feed without a stored breaker record,
//!   preserving legacy behavior.
//! - **Stale**: feed data is missing, expired, or older than `max_price_age`.
//!   Placement and resolution are blocked.
//! - **Discontinuous**: a fresh update deviated from the previous price by more than the
//!   configured deviation threshold (bps). Placement and resolution are blocked.
//! - **Paused**: an admin explicitly paused the feed. Placement and resolution are blocked.
//! - **Recovered**: the feed produced a fresh, continuous update after being `Stale` or
//!   `Discontinuous`. Placement is allowed, but resolution requires
//!   `recovery_confirmations` consecutive healthy updates before the feed returns to
//!   `Healthy`.
//!
//! Transitions are bounded: `Paused` is only entered/exited by admin action, and
//! `Recovered` can only advance to `Healthy` (never directly to `Stale`/`Discontinuous`
//! without passing through the corresponding failure state). Every state change emits a
//! `feed_breaker_changed` event.
//!
//! # Fallback Mechanisms
//!
//! The module provides several fallback mechanisms to handle oracle failures or invalid data:
//!
//! ## 1. Manual Resolution Fallback
//!
//! If automated price-based resolution fails (e.g., stale data, oracle offline), pools can
//! still be resolved via the manual `resolve_pool` function called by operators. This provides
//! a critical fallback to ensure markets can always be settled.
//!
//! ## 2. Multi-Oracle Consensus (Future)
//!
//! The current implementation uses a single oracle (Pyth). Future versions may support
//! multi-oracle consensus where prices from multiple sources are aggregated, providing
//! redundancy and resilience against single-point failures.
//!
//! ## 3. Cleanup Mechanism
//!
//! The `cleanup_expired_feeds` function allows periodic removal of expired price feeds from
//! storage, preventing storage bloat and ensuring only valid data is retained. This is a
//! maintenance fallback to keep the system clean.
//!
//! # Consumption During Pool Resolution
//!
//! Price feeds are consumed during pool resolution through the following flow:
//!
//! ## Resolution Flow
//!
//! 1. **Trigger**: When a pool's `end_time` is reached and the `resolution_delay` has elapsed,
//!    an authorized caller (operator, oracle, or automated system) invokes
//!    `resolve_pool_from_price(pool_id)`.
//!
//! 2. **Condition Retrieval**: The function retrieves the pool's `PriceCondition` from storage
//!    via `DataKey::PriceCondition(pool_id)`. If no condition is set, resolution fails.
//!
//! 3. **Price Data Retrieval**: The function retrieves the latest `PriceFeed` for the
//!    condition's `feed_pair` via `DataKey::PriceFeed(feed_pair)`. If no feed exists,
//!    resolution fails with `PoolNotResolved`.
//!
//! 4. **Staleness Validation**: `is_price_valid` checks:
//!    - Current time <= `feed.expires_at`
//!    - Current time <= `feed.timestamp + config.max_price_age`
//!    - `confidence_ratio <= config.min_confidence_ratio`
//!    If any check fails, resolution fails with `ResolutionDelayNotMet`.
//!
//! 5. **Condition Evaluation**: `evaluate_price_condition` calculates the tolerance amount
//!    and evaluates the condition based on the operator:
//!    - **Equal (0)**: `price` is within `target_price ± tolerance`
//!    - **Greater (1)**: `price > target_price + tolerance`
//!    - **Less (2)**: `price < target_price - tolerance`
//!
//! 6. **Outcome Determination**: The result is mapped to a binary outcome:
//!    - Condition met → Outcome `1` (Yes/Target Met)
//!    - Condition not met → Outcome `0` (No/Target Missed)
//!
//! 7. **Pool Resolution**: The returned outcome is passed to the main resolution logic,
//!    which updates the pool's state, calculates payouts, and allows users to claim winnings.
//!
//! # Integration Flow
//! 1. **Initialize Oracle**: Call `init_oracle` with the Pyth contract address and validation parameters.
//! 2. **Update Feeds**: Oracle keepers call `update_price_feed` periodically to push fresh data.
//! 3. **Set Pool Condition**: During pool creation or setup, call `set_price_condition` to link
//!    a pool to a specific price feed and target outcome.
//! 4. **Resolve Pool**: Once the market ends, call `resolve_pool_from_price` to automatically
//!    determine the winning outcome based on the latest valid price data.

use crate::{DataKey, PredifiError, MAX_TOLERANCE};
use soroban_sdk::{contracttype, Address, Env, Symbol, Vec};

/// Maximum number of decimal places supported for display-only token metadata.
///
/// Token decimals are used **only** for human-readable display formatting. All
/// settlement, accounting, and payout math is performed in integer base units
/// and never depends on this value.
pub const MAX_TOKEN_DECIMALS: u32 = 18;

/// Fallback decimal precision used when token metadata is missing, malformed,
/// or otherwise unusable for display.
pub const DEFAULT_DISPLAY_DECIMALS: u32 = 7;

/// Bounded, display-only token metadata.
///
/// This struct captures the decimal precision of a token for display purposes
/// only. It is deliberately decoupled from settlement logic: changing or
/// removing this metadata can never alter amounts held or transferred by the
/// contract, which are always expressed in integer base units.
///
/// # Bounds
/// - `decimals` is clamped to `[0, MAX_TOKEN_DECIMALS]`.
/// - `is_fallback` is `true` when the stored metadata was missing, malformed,
///   or out of bounds and `DEFAULT_DISPLAY_DECIMALS` was substituted.
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub struct TokenMetadata {
    /// Display-only decimal precision for the token.
    pub decimals: u32,
    /// True when the value is a fallback rather than stored metadata.
    pub is_fallback: bool,
}

/// Bounded token-metadata handling for display purposes.
///
/// All functions in this adapter are display-only. They never participate in
/// settlement, accounting, or payout calculations, which remain in integer
/// base units.
#[allow(dead_code)]
pub struct TokenMetadataAdapter;

#[allow(dead_code)]
impl TokenMetadataAdapter {
    /// Store bounded token metadata for display.
    ///
    /// # Validation
    /// - `decimals` must be `<= MAX_TOKEN_DECIMALS`; otherwise `InvalidData`
    ///   is returned and no metadata is stored.
    ///
    /// # Storage
    /// Stores `TokenMetadata` at `DataKey::TokenMetadata(token)` in persistent
    /// storage. This value is display-only and never affects settlement.
    pub fn set_token_metadata(
        env: &Env,
        token: &Address,
        decimals: u32,
    ) -> Result<(), PredifiError> {
        if decimals > MAX_TOKEN_DECIMALS {
            return Err(PredifiError::InvalidData);
        }

        let metadata = TokenMetadata {
            decimals,
            is_fallback: false,
        };

        env.storage()
            .persistent()
            .set(&DataKey::TokenMetadata(token.clone()), &metadata);

        Ok(())
    }

    /// Look up bounded token decimals for display.
    ///
    /// Returns the stored decimals when present and within bounds. When the
    /// metadata is missing, malformed (out of bounds), or otherwise unusable,
    /// returns `DEFAULT_DISPLAY_DECIMALS` with `is_fallback = true`.
    ///
    /// This lookup is display-only and must never be used to scale settlement
    /// amounts, which are always integer base units.
    pub fn get_token_decimals(env: &Env, token: &Address) -> TokenMetadata {
        let stored: Option<TokenMetadata> = env
            .storage()
            .persistent()
            .get(&DataKey::TokenMetadata(token.clone()));

        match stored {
            Some(metadata) if metadata.decimals <= MAX_TOKEN_DECIMALS => metadata,
            _ => TokenMetadata {
                decimals: DEFAULT_DISPLAY_DECIMALS,
                is_fallback: true,
            },
        }
    }

    /// Remove stored token metadata for display.
    ///
    /// After removal, `get_token_decimals` returns the fallback value. This
    /// never affects settlement amounts.
    pub fn clear_token_metadata(env: &Env, token: &Address) {
        env.storage()
            .persistent()
            .remove(&DataKey::TokenMetadata(token.clone()));
    }

    /// Format an integer base-unit amount for display using bounded decimals.
    ///
    /// This is a display-only helper. It returns the integer part and the
    /// fractional part (zero-padded to `decimals` digits) as a pair of `u128`
    /// values, without ever mutating or scaling stored settlement amounts.
    ///
    /// The base-unit amount is preserved exactly: `integer * 10^decimals +
    /// fractional == amount` for all in-bounds decimals.
    pub fn format_base_units_for_display(
        env: &Env,
        token: &Address,
        amount: i128,
    ) -> (i128, u128) {
        let metadata = Self::get_token_decimals(env, token);
        let decimals = metadata.decimals;

        if amount < 0 {
            return (amount, 0);
        }

        let mut scale: i128 = 1;
        let mut i: u32 = 0;
        while i < decimals {
            scale = scale.saturating_mul(10);
            i += 1;
        }

        let integer = amount / scale;
        let fractional = (amount % scale) as u128;
        (integer, fractional)
    }
}
/// Circuit-breaker state for a single price feed.
///
/// The state machine is bounded and deterministic:
///
/// ```text
/// Healthy ──(stale)──────────▶ Stale ──(fresh update)──▶ Recovered ──(N updates)──▶ Healthy
/// Healthy ──(deviation)──────▶ Discontinuous ──(fresh update)──▶ Recovered ──(N updates)──▶ Healthy
/// Recovered ──(stale)────────▶ Stale
/// Recovered ──(deviation)────▶ Discontinuous
/// any ──(admin pause)────────▶ Paused ──(admin resume)──▶ Healthy
/// ```
///
/// `Paused` is only entered and exited through explicit admin action. `Recovered` is the
/// only state that requires confirmation updates before resolution is re-enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[contracttype]
pub enum FeedBreakerState {
    /// Feed is fresh, continuous, and not paused. Placement and resolution allowed.
    Healthy,
    /// Feed data is missing, expired, or older than `max_price_age`.
    Stale,
    /// A fresh update deviated from the previous price beyond the deviation threshold.
    Discontinuous,
    /// An admin explicitly paused the feed.
    Paused,
    /// Feed produced a fresh, continuous update after `Stale`/`Discontinuous` and is
    /// awaiting `recovery_confirmations` healthy updates before returning to `Healthy`.
    Recovered,
}

/// Per-feed circuit-breaker configuration.
///
/// Controls the freshness window, discontinuity threshold, and the number of
/// consecutive healthy updates required to confirm recovery.
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub struct FeedBreakerConfig {
    /// Maximum age (seconds) of the last accepted update before the feed is considered
    /// `Stale`. Must be > 0.
    pub max_age: u64,
    /// Maximum allowed absolute price deviation between consecutive updates, in basis
    /// points (1 bp = 0.01%). Must be <= 10,000. A deviation strictly greater than this
    /// threshold marks the feed `Discontinuous`.
    pub max_deviation_bps: u32,
    /// Number of consecutive healthy updates required to move from `Recovered` to
    /// `Healthy`. Must be >= 1.
    pub recovery_confirmations: u32,
}

/// Per-feed circuit-breaker record persisted in storage.
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub struct FeedBreaker {
    /// Current breaker state.
    pub state: FeedBreakerState,
    /// Timestamp of the last accepted update (used for freshness checks).
    pub last_update: u64,
    /// Last accepted price (used for deviation checks).
    pub last_price: i128,
    /// Number of consecutive healthy updates observed while in `Recovered`.
    pub recovery_count: u32,
    /// Ledger timestamp of the most recent state change.
    pub changed_at: u64,
}

/// Price feed data structure for external oracle integration.
///
/// This struct contains real-time price data from an oracle (e.g., Pyth Network).
/// It is used for automated market resolution based on price conditions.
///
/// # Price Data Validity
/// - `price` must be positive (strictly > 0)
/// - `confidence` must be non-negative (>= 0)
/// - `timestamp` must be in the past (strictly < current ledger time)
/// - `expires_at` must be greater than `timestamp`
/// - Current time must be <= `expires_at` for the price to be considered valid
///
/// # Price Normalization
/// Prices are stored in the oracle's native decimal format (typically 8 decimals for Pyth).
/// The contract does not perform decimal conversion; all price comparisons assume
/// consistent decimal precision between the feed and the condition's target_price.
///
/// # Staleness Checks
/// This struct is validated against staleness checks in `is_price_valid`:
/// - Expiration check: `current_time > expires_at` → invalid
/// - Age check: `current_time > timestamp + max_price_age` → invalid
/// - Confidence check: `confidence_ratio > min_confidence_ratio` → invalid
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub struct PriceFeed {
    /// The asset pair identifier (e.g., "ETH/USD", "BTC/USD").
    pub pair: Symbol,
    /// Current price of the asset pair in base token units.
    pub price: i128,
    /// Confidence interval representing the uncertainty of the price (± value).
    /// Lower confidence values indicate more reliable price data.
    pub confidence: i128,
    /// Unix timestamp when the price was last updated.
    pub timestamp: u64,
    /// Unix timestamp when this price data expires.
    /// Price data is considered invalid after this time.
    pub expires_at: u64,
}

/// Price condition for automated market resolution.
///
/// This struct defines a price-based condition that can be used to
/// automatically resolve a prediction pool. The condition specifies an
/// asset pair, a target price level, and a comparison operator.
///
/// # Technical Requirements
/// - `feed_pair`: Must match a symbol registered via `update_price_feed` (e.g., `symbol!("ETH/USD")`).
/// - `target_price`: Specified in the same decimal format as the oracle feed (typically 8 decimals).
/// - `operator`: Defines the winning criteria (0: Equal, 1: Greater, 2: Less).
/// - `tolerance_bps`: Defines a "buffer" around the target price to prevent resolution
///   flips due to minor noise. 100 bps = 1.0%.
///
/// # Example Usage
/// For a pool predicting "Will BTC exceed $60,000 at expiry?":
/// - `feed_pair`: "BTC/USD"
/// - `target_price`: 6000000000000 (8 decimals: $60,000.00)
/// - `operator`: 1 (Greater Than)
/// - `tolerance_bps`: 50 (0.5% tolerance)
///
/// # Tolerance Calculation
/// The tolerance amount is calculated as:
/// ```text
/// tolerance_amount = (target_price * tolerance_bps) / 10_000
/// ```
/// This creates a symmetric buffer around the target price:
/// - Lower bound: `target_price - tolerance_amount`
/// - Upper bound: `target_price + tolerance_amount`
///
/// # Operator Behavior
/// - **Equal (0)**: Condition met if `price` is within `[lower_bound, upper_bound]`
/// - **Greater (1)**: Condition met if `price > upper_bound`
/// - **Less (2)**: Condition met if `price < lower_bound`
///
/// # Resolution Mapping
/// When `resolve_pool_from_price` evaluates this condition:
/// - Condition met → Outcome `1` (Yes/Target Met)
/// - Condition not met → Outcome `0` (No/Target Missed)
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub struct PriceCondition {
    /// The price feed pair to monitor (e.g., "ETH/USD").
    pub feed_pair: Symbol,
    /// Target price to compare against for resolution (e.g., 3000 * 10^8).
    pub target_price: i128,
    /// Comparison operator for the price condition:
    /// - `0`: Equal (price is within `target_price ± tolerance`)
    /// - `1`: Greater than (price > `target_price + tolerance`)
    /// - `2`: Less than (price < `target_price - tolerance`)
    pub operator: u32,
    /// Tolerance for price comparison in basis points (1 bp = 0.01%).
    /// Prevents resolution issues if the price is exactly at the boundary.
    pub tolerance_bps: u32,
}

/// Oracle configuration for price feeds.
///
/// This struct contains global settings for oracle integration,
/// controlling how price data is validated and consumed.
///
/// # Configuration Parameters
///
/// ## `pyth_contract`
/// The address of the Pyth Network oracle contract on Stellar. This contract
/// provides decentralized price feeds for various asset pairs. The contract
/// interacts with this address to validate oracle authority when updating feeds.
///
/// ## `max_price_age`
/// Maximum allowable age of price data in seconds. Price data older than
/// this threshold is considered stale and rejected during resolution.
///
/// **Rationale for values:**
/// - **60 seconds**: Suitable for high-frequency markets (e.g., crypto)
/// - **300 seconds (5 min)**: Suitable for slower-moving markets (e.g., commodities)
/// - **3600 seconds (1 hour)**: Suitable for long-term predictions
///
/// **Impact:** Too low may cause resolution failures during oracle delays;
/// too high may use outdated data for resolution.
///
/// ## `min_confidence_ratio`
/// Minimum acceptable confidence ratio in basis points (1 bp = 0.01%).
/// The confidence ratio is calculated as `(confidence * 10000) / price`.
/// If the actual confidence ratio exceeds this threshold, the price is rejected.
///
/// **Rationale for values:**
/// - **100 bps (1%)**: High confidence requirement, suitable for liquid assets
/// - **500 bps (5%)**: Moderate confidence, suitable for less liquid assets
/// - **1000 bps (10%)**: Low confidence, suitable for volatile or illiquid assets
///
/// **Impact:** Too low may accept unreliable prices; too high may reject
/// valid prices during periods of market volatility.
///
/// # Staleness Check Integration
/// These parameters are used in `is_price_valid` to enforce multi-layer
/// staleness validation before allowing price-based resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub struct OracleConfig {
    /// Pyth Network oracle contract address on Stellar.
    /// This contract provides decentralized price feeds.
    pub pyth_contract: Address,
    /// Maximum age of price data in seconds.
    /// Price data older than this is considered stale and invalid.
    pub max_price_age: u64,
    /// Minimum confidence ratio in basis points (1 bp = 0.01%).
    /// Lower values indicate higher confidence. If the actual confidence
    /// ratio exceeds this threshold, the price data is rejected.
    /// For example, 100 bps = 1% maximum confidence ratio.
    pub min_confidence_ratio: u32,
}

/// Storage keys for price feed data.
///
/// Deprecated: use `DataKey` from `lib.rs` directly. This type alias is kept
/// for documentation purposes only and will be removed in a future version.
///
/// All price-feed storage now uses the canonical `DataKey` variants:
/// - `DataKey::OracleConfig` — oracle configuration
/// - `DataKey::PriceFeed(feed_pair)` — price feed data
/// - `DataKey::PriceCondition(pool_id)` — per-pool price conditions
///
/// Price feed adapter for external oracle integration
#[allow(dead_code)]
pub struct PriceFeedAdapter;

#[allow(dead_code)]
impl PriceFeedAdapter {
    /// Initialize global oracle configuration.
    ///
    /// This function sets up the oracle integration by registering the Pyth contract
    /// address and configuring validation parameters. This is a one-time setup operation
    /// that should be called by the contract admin during protocol initialization.
    ///
    /// # Parameters
    ///
    /// - `env` - The Soroban environment
    /// - `admin` - The admin address (must authenticate via `require_auth`)
    /// - `pyth_contract` - The Pyth Network oracle contract address on Stellar
    /// - `max_price_age` - Maximum age of price data in seconds (must be > 0)
    /// - `min_confidence_ratio` - Minimum confidence ratio in basis points (must be <= 10,000)
    ///
    /// # Oracle Integration Pattern
    ///
    /// This is the **first step** in the oracle integration flow:
    /// 1. Call `init_oracle` (this function) to configure the oracle
    /// 2. Call `update_price_feed` to ingest price data
    /// 3. Call `set_price_condition` to bind pools to feeds
    /// 4. Call `resolve_pool_from_price` to resolve pools automatically
    ///
    /// # Validation
    ///
    /// - `max_price_age` must be > 0 (zero would reject all prices)
    /// - `min_confidence_ratio` must be <= 10,000 (100%)
    /// - Admin must authenticate via `require_auth`
    ///
    /// # Errors
    ///
    /// - `InvalidData` - `max_price_age` is zero
    /// - `InvalidFeeBps` - `min_confidence_ratio` exceeds 10,000
    /// - `Unauthorized` - Caller is not the admin
    ///
    /// # Storage
    ///
    /// Stores the `OracleConfig` at `DataKey::OracleConfig` in persistent storage.
    /// This configuration is used by all subsequent price validation operations.
    pub fn init_oracle(
        env: &Env,
        admin: &Address,
        pyth_contract: Address,
        max_price_age: u64,
        min_confidence_ratio: u32,
    ) -> Result<(), PredifiError> {
        admin.require_auth();

        if max_price_age == 0 {
            return Err(PredifiError::InvalidData);
        }
        if min_confidence_ratio > 10_000 {
            return Err(PredifiError::InvalidFeeBps);
        }

        let config = OracleConfig {
            pyth_contract: pyth_contract.clone(),
            max_price_age,
            min_confidence_ratio,
        };

        env.storage()
            .persistent()
            .set(&DataKey::OracleConfig, &config);

        Ok(())
    }

    /// Get the current oracle configuration.
    ///
    /// This function retrieves the global oracle configuration from persistent storage.
    /// The configuration contains the Pyth contract address and validation parameters
    /// used for price staleness checks.
    ///
    /// # Oracle Integration Pattern
    ///
    /// This function is used by:
    /// - `is_price_valid` to retrieve staleness validation parameters
    /// - Admin interfaces to display current oracle settings
    /// - Testing and debugging to verify configuration state
    ///
    /// # Parameters
    ///
    /// - `env` - The Soroban environment
    ///
    /// # Returns
    ///
    /// The `OracleConfig` struct containing:
    /// - `pyth_contract` - Pyth Network oracle contract address
    /// - `max_price_age` - Maximum age of price data in seconds
    /// - `min_confidence_ratio` - Minimum confidence ratio in basis points
    ///
    /// # Panics
    ///
    /// This function panics if the oracle configuration has not been initialized
    /// via `init_oracle`. This is intentional to fail fast if the oracle is not
    /// properly configured before attempting price validation.
    ///
    /// # Storage
    ///
    /// Reads from `DataKey::OracleConfig` in persistent storage.
    pub fn get_oracle_config(env: &Env) -> OracleConfig {
        env.storage()
            .persistent()
            .get(&DataKey::OracleConfig)
            .expect("Oracle config not initialized")
    }

    /// Update price feed data for a specific asset pair.
    ///
    /// This function ingests fresh price data from an oracle provider into the
    /// contract's persistent storage. It is typically called by off-chain keepers
    /// or authorized oracle roles on a periodic basis (e.g., every 30 seconds).
    ///
    /// # Oracle Integration Pattern
    ///
    /// This is the **second step** in the oracle integration flow:
    /// 1. Call `init_oracle` to configure the oracle
    /// 2. Call `update_price_feed` (this function) to ingest price data
    /// 3. Call `set_price_condition` to bind pools to feeds
    /// 4. Call `resolve_pool_from_price` to resolve pools automatically
    ///
    /// # Parameters
    ///
    /// - `env` - The Soroban environment
    /// - `oracle` - The oracle address (must authenticate via `require_auth`)
    /// - `feed_pair` - The asset pair symbol (e.g., `symbol!("BTC/USD")`)
    /// - `price` - Current price in oracle's native decimal format (must be > 0)
    /// - `confidence` - Confidence interval (uncertainty) in same format (must be >= 0)
    /// - `timestamp` - Unix timestamp when price was last updated (must be < current time)
    /// - `expires_at` - Unix timestamp when this price data expires (must be > timestamp)
    ///
    /// # Price Normalization
    ///
    /// Prices are stored in the oracle's native decimal format without conversion.
    /// The contract assumes all prices for a given `feed_pair` use consistent
    /// decimal precision. For Pyth Network, this is typically 8 decimals.
    ///
    /// # Validation
    ///
    /// - `price` must be > 0 (positive prices only)
    /// - `confidence` must be >= 0 (non-negative uncertainty)
    /// - `timestamp` must be < current ledger time (strictly in the past)
    /// - `expires_at` must be > `timestamp` (expiration after update time)
    /// - Oracle must authenticate via `require_auth`
    ///
    /// # Errors
    ///
    /// - `InvalidAmount` - `price` <= 0 or `confidence` < 0
    /// - `InvalidData` - `timestamp` >= current time or `expires_at` <= `timestamp`
    /// - `Unauthorized` - Caller is not the oracle
    ///
    /// # Storage
    ///
    /// Stores the `PriceFeed` at `DataKey::PriceFeed(feed_pair)` in persistent storage.
    /// The timestamp is embedded in the feed; no separate `LastUpdate` key is needed.
    ///
    /// # Circuit Breaker
    ///
    /// When a breaker configuration exists for the feed pair, this function also drives
    /// the per-feed circuit-breaker state machine (see `apply_update_to_breaker`). When
    /// no breaker configuration exists, the breaker record is left untouched and the
    /// feed is treated as `Healthy`, preserving legacy behavior.
    ///
    /// # Staleness Checks
    ///
    /// This function does NOT perform staleness checks; it accepts valid-looking data.
    /// Staleness validation occurs later in `is_price_valid` during resolution.
    /// This separation allows keepers to batch-update feeds even if some are slightly stale,
    /// with the staleness check applied at resolution time.
    pub fn update_price_feed(
        env: &Env,
        oracle: &Address,
        feed_pair: Symbol,
        price: i128,
        confidence: i128,
        timestamp: u64,
        expires_at: u64,
    ) -> Result<(), PredifiError> {
        oracle.require_auth();

        // Validate price data
        if price <= 0 || confidence < 0 {
            return Err(PredifiError::InvalidAmount);
        }

        // Require timestamp to be strictly in the past (at least 1 second old)
        if timestamp >= env.ledger().timestamp() || expires_at <= timestamp {
            return Err(PredifiError::InvalidData);
        }

        let feed = PriceFeed {
            pair: feed_pair.clone(),
            price,
            confidence,
            timestamp,
            expires_at,
        };

        // Store price feed data
        env.storage()
            .persistent()
            .set(&DataKey::PriceFeed(feed_pair.clone()), &feed);

        // Note: last-update timestamp is embedded in PriceFeed.timestamp;
        // no separate LastUpdate key is needed.

        // Drive the per-feed circuit breaker if it has been configured.
        if let Some(cfg) = Self::get_feed_breaker_config(env, &feed_pair) {
            Self::apply_update_to_breaker(env, &feed_pair, &cfg, price, timestamp)?;
        }

        Ok(())
    }

    /// Get the current price feed data for a specific asset pair.
    ///
    /// This function retrieves the latest price feed data from persistent storage
    /// for the specified asset pair. It returns `None` if no feed data exists for
    /// the pair.
    ///
    /// # Oracle Integration Pattern
    ///
    /// This function is used by:
    /// - `evaluate_price_condition` to retrieve price data for resolution
    /// - Admin interfaces to display current oracle prices
    /// - Off-chain systems to query contract state
    ///
    /// # Parameters
    ///
    /// - `env` - The Soroban environment
    /// - `feed_pair` - The asset pair symbol (e.g., `symbol!("BTC/USD")`)
    ///
    /// # Returns
    ///
    /// - `Some(PriceFeed)` - The latest price feed data for the pair
    /// - `None` - No price feed data exists for the pair
    ///
    /// # Price Data Validity
    ///
    /// This function does NOT perform staleness validation. It returns the stored
    /// price feed regardless of whether it is fresh or expired. Staleness checks
    /// are performed separately by `is_price_valid` during resolution.
    ///
    /// # Storage
    ///
    /// Reads from `DataKey::PriceFeed(feed_pair)` in persistent storage.
    pub fn get_price_feed(env: &Env, feed_pair: &Symbol) -> Option<PriceFeed> {
        let feed: Option<PriceFeed> = env
            .storage()
            .persistent()
            .get(&DataKey::PriceFeed(feed_pair.clone()));

        feed
    }

    /// Check if price feed data is valid and fresh.
    ///
    /// This function performs multi-layer staleness validation to ensure only
    /// reliable, fresh price data is used for pool resolution. It is called during
    /// resolution before evaluating price conditions.
    ///
    /// # Staleness Checks
    ///
    /// The function performs three independent staleness checks:
    ///
    /// ## 1. Expiration Check
    /// ```text
    /// if current_time > feed.expires_at → invalid
    /// ```
    /// Ensures the price data has not passed the oracle's declared expiration time.
    /// This provides oracle-specific freshness guarantees.
    ///
    /// ## 2. Age Check
    /// ```text
    /// if current_time > feed.timestamp + config.max_price_age → invalid
    /// ```
    /// Ensures the price data is not older than the configured maximum age.
    /// This prevents resolution based on outdated market data.
    ///
    /// ## 3. Confidence Ratio Check
    /// ```text
    /// confidence_ratio = (confidence * 10000) / price
    /// if confidence_ratio > config.min_confidence_ratio → invalid
    /// ```
    /// Ensures the price data has sufficient confidence (low uncertainty).
    /// High confidence ratios indicate unreliable or volatile price data.
    ///
    /// # Parameters
    ///
    /// - `env` - The Soroban environment
    /// - `feed` - The price feed data to validate
    ///
    /// # Returns
    ///
    /// - `true` if the price data passes all staleness checks
    /// - `false` if any staleness check fails
    ///
    /// # Fallback Mechanism
    ///
    /// If this function returns `false`, automated price-based resolution will fail.
    /// The fallback is to use manual resolution via `resolve_pool` called by operators.
    /// This ensures pools can always be settled even if oracle data is stale or invalid.
    ///
    /// # Configuration
    ///
    /// This function uses the global `OracleConfig` stored at `DataKey::OracleConfig`,
    /// which must be initialized via `init_oracle` before any price validation can occur.
    pub fn is_price_valid(env: &Env, feed: &PriceFeed) -> bool {
        let current_time = env.ledger().timestamp();
        let config = Self::get_oracle_config(env);

        // Check if price data is expired
        if current_time > feed.expires_at {
            return false;
        }

        // Check if price data is too old
        if current_time > feed.timestamp + config.max_price_age {
            return false;
        }

        // Check confidence ratio
        let confidence_ratio = (feed.confidence * 10000) / feed.price;
        if confidence_ratio > config.min_confidence_ratio as i128 {
            return false;
        }

        true
    }

    // ---------------------------------------------------------------------
    // Per-feed circuit breaker: configuration, storage, and transitions
    // ---------------------------------------------------------------------

    /// Configure the circuit breaker for a specific feed pair.
    ///
    /// # Validation
    ///
    /// - `max_age` must be > 0
    /// - `max_deviation_bps` must be <= 10,000
    /// - `recovery_confirmations` must be >= 1
    ///
    /// # Storage
    ///
    /// Stores the `FeedBreakerConfig` at `DataKey::FeedBreakerConfig(feed_pair)`.
    /// If no breaker record exists yet for the pair, a `Healthy` record is created
    /// seeded from the current feed (if any) so that subsequent updates are evaluated
    /// against a well-defined baseline.
    pub fn set_feed_breaker_config(
        env: &Env,
        feed_pair: Symbol,
        config: FeedBreakerConfig,
    ) -> Result<(), PredifiError> {
        if config.max_age == 0 {
            return Err(PredifiError::InvalidData);
        }
        if config.max_deviation_bps > 10_000 {
            return Err(PredifiError::InvalidFeeBps);
        }
        if config.recovery_confirmations == 0 {
            return Err(PredifiError::InvalidData);
        }

        env.storage()
            .persistent()
            .set(&DataKey::FeedBreakerConfig(feed_pair.clone()), &config);

        // Seed a breaker record if none exists so the state machine has a baseline.
        if env
            .storage()
            .persistent()
            .get::<DataKey, FeedBreaker>(&DataKey::FeedBreaker(feed_pair.clone()))
            .is_none()
        {
            let now = env.ledger().timestamp();
            let (last_update, last_price) = match Self::get_price_feed(env, &feed_pair) {
                Some(feed) => (feed.timestamp, feed.price),
                None => (0, 0),
            };
            let breaker = FeedBreaker {
                state: FeedBreakerState::Healthy,
                last_update,
                last_price,
                recovery_count: 0,
                changed_at: now,
            };
            env.storage()
                .persistent()
                .set(&DataKey::FeedBreaker(feed_pair), &breaker);
        }

        Ok(())
    }

    #[test]
    fn token_metadata_bounds_are_enforced() {
        let env = Env::default();
        let token = Address::generate(&env);

        // In-bounds decimals are stored and returned without fallback.
        TokenMetadataAdapter::set_token_metadata(&env, &token, 6).unwrap();
        let meta = TokenMetadataAdapter::get_token_decimals(&env, &token);
        assert_eq!(meta.decimals, 6);
        assert!(!meta.is_fallback);

        // Boundary values are accepted.
        TokenMetadataAdapter::set_token_metadata(&env, &token, 0).unwrap();
        assert_eq!(TokenMetadataAdapter::get_token_decimals(&env, &token).decimals, 0);
        TokenMetadataAdapter::set_token_metadata(&env, &token, MAX_TOKEN_DECIMALS).unwrap();
        assert_eq!(
            TokenMetadataAdapter::get_token_decimals(&env, &token).decimals,
            MAX_TOKEN_DECIMALS
        );

        // Out-of-bounds decimals are rejected and do not overwrite stored metadata.
        let err = TokenMetadataAdapter::set_token_metadata(&env, &token, MAX_TOKEN_DECIMALS + 1);
        assert_eq!(err, Err(PredifiError::InvalidData));
        assert_eq!(
            TokenMetadataAdapter::get_token_decimals(&env, &token).decimals,
            MAX_TOKEN_DECIMALS
        );
    }

    #[test]
    fn missing_token_metadata_uses_fallback() {
        let env = Env::default();
        let token = Address::generate(&env);

        let meta = TokenMetadataAdapter::get_token_decimals(&env, &token);
        assert_eq!(meta.decimals, DEFAULT_DISPLAY_DECIMALS);
        assert!(meta.is_fallback);
    }

    #[test]
    fn malformed_token_metadata_uses_fallback() {
        let env = Env::default();
        let token = Address::generate(&env);

        // Simulate malformed/out-of-bounds stored metadata.
        env.storage().persistent().set(
            &DataKey::TokenMetadata(token.clone()),
            &TokenMetadata {
                decimals: MAX_TOKEN_DECIMALS + 5,
                is_fallback: false,
            },
        );

        let meta = TokenMetadataAdapter::get_token_decimals(&env, &token);
        assert_eq!(meta.decimals, DEFAULT_DISPLAY_DECIMALS);
        assert!(meta.is_fallback);
    }

    #[test]
    fn changed_token_decimals_do_not_alter_settlement_amounts() {
        let env = Env::default();
        let token = Address::generate(&env);

        // Settlement amount is an integer base-unit value.
        let settlement_amount: i128 = 1_234_567_890;

        TokenMetadataAdapter::set_token_metadata(&env, &token, 6).unwrap();
        let (int_a, frac_a) =
            TokenMetadataAdapter::format_base_units_for_display(&env, &token, settlement_amount);
        assert_eq!(int_a * 1_000_000 + frac_a as i128, settlement_amount);

        // Changing display metadata must not change the base-unit amount.
        TokenMetadataAdapter::set_token_metadata(&env, &token, 2).unwrap();
        let (int_b, frac_b) =
            TokenMetadataAdapter::format_base_units_for_display(&env, &token, settlement_amount);
        assert_eq!(int_b * 100 + frac_b as i128, settlement_amount);

        // Clearing metadata falls back to default decimals but preserves amount.
        TokenMetadataAdapter::clear_token_metadata(&env, &token);
        let meta = TokenMetadataAdapter::get_token_decimals(&env, &token);
        assert!(meta.is_fallback);
        let (int_c, frac_c) =
            TokenMetadataAdapter::format_base_units_for_display(&env, &token, settlement_amount);
        let mut scale: i128 = 1;
        for _ in 0..DEFAULT_DISPLAY_DECIMALS {
            scale *= 10;
        }
        assert_eq!(int_c * scale + frac_c as i128, settlement_amount);
    }

    #[test]
    fn oracle_vectors_match_normalized_values() {
        let env = Env::default();
        setup(&env);
        env.ledger().set_timestamp(1_100);

        for v in vectors().iter() {
            let feed = PriceFeed {
                pair: Symbol::new(&env, v.pair),
                price: v.price,
                confidence: v.confidence,
                timestamp: v.timestamp,
                expires_at: v.expires_at,
            };

            let ratio = (feed.confidence * 10_000) / feed.price;
            assert_eq!(ratio, v.expected_confidence_ratio_bps, "ratio drift: {}", v.provenance);
            assert_eq!(
                PriceFeedAdapter::is_price_valid(&env, &feed),
                v.expected_valid,
                "validity drift: {}",
                v.provenance
            );
        }
    }
}
// #[cfg(test)]
// mod tests;
    /// Get the circuit-breaker configuration for a feed pair, if configured.
    pub fn get_feed_breaker_config(env: &Env, feed_pair: &Symbol) -> Option<FeedBreakerConfig> {
        env
