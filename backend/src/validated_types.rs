//! # Validated Request Types
//!
//! Newtype wrappers that enforce domain invariants at deserialization time.
//! Any payload or query parameter using these types is validated before the
//! handler runs — invalid input returns HTTP 400 automatically via Axum's
//! rejection handling.

use crate::constants::{
    MAX_INTERESTS_PER_USER, MAX_INTEREST_LEN, MAX_NOTIFICATION_IDS, MAX_PORTFOLIO_WALLETS,
    MAX_TAGS_PER_POOL, MAX_TAG_LEN,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

/// Error returned when a validated type fails its invariant check.
#[derive(Debug, PartialEq)]
pub struct ValidationError(pub String);

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

// ── NonEmptyString ────────────────────────────────────────────────────────────

/// A `String` that must contain at least one non-whitespace character.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NonEmptyString(String);

impl NonEmptyString {
    pub fn new(s: impl Into<String>) -> Result<Self, ValidationError> {
        let s = s.into();
        if s.trim().is_empty() {
            Err(ValidationError("must not be empty".to_string()))
        } else {
            Ok(Self(s))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NonEmptyString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl From<NonEmptyString> for String {
    fn from(v: NonEmptyString) -> Self {
        v.0
    }
}

impl<'de> Deserialize<'de> for NonEmptyString {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        NonEmptyString::new(s).map_err(serde::de::Error::custom)
    }
}

// ── BoundedI64 ────────────────────────────────────────────────────────────────

/// An `i64` clamped to `[min, max]` at deserialization time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BoundedI64<const MIN: i64, const MAX: i64>(i64);

impl<const MIN: i64, const MAX: i64> BoundedI64<MIN, MAX> {
    pub fn new(n: i64) -> Result<Self, ValidationError> {
        if n < MIN || n > MAX {
            Err(ValidationError(format!("must be between {MIN} and {MAX}")))
        } else {
            Ok(Self(n))
        }
    }

    pub fn get(self) -> i64 {
        self.0
    }
}

impl<'de, const MIN: i64, const MAX: i64> Deserialize<'de> for BoundedI64<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let n = i64::deserialize(de)?;
        BoundedI64::<MIN, MAX>::new(n).map_err(serde::de::Error::custom)
    }
}
/// Zero-based pagination offset, capped at [`crate::constants::MAX_PAGE_OFFSET`].
pub type PageOffset = BoundedI64<0, { crate::constants::MAX_PAGE_OFFSET }>;
/// A pool template duration or recurrence interval: 1 second up to
/// [`crate::constants::MAX_TEMPLATE_SECONDS`].
pub type TemplateSeconds = BoundedI64<1, { crate::constants::MAX_TEMPLATE_SECONDS }>;

// ── QuoteAmount ───────────────────────────────────────────────────────────────

/// A strictly positive, bounded input amount (in the pool's smallest unit)
/// for a market quote. Rejects zero, negatives, and values above
/// [`crate::constants::MAX_QUOTE_INPUT_AMOUNT`] at deserialization time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct QuoteAmount(i64);

impl QuoteAmount {
    pub fn new(n: i64) -> Result<Self, ValidationError> {
        if n <= 0 {
            Err(ValidationError("amount must be greater than zero".to_string()))
        } else if n > crate::constants::MAX_QUOTE_INPUT_AMOUNT {
            Err(ValidationError(format!(
                "amount must be at most {}",
                crate::constants::MAX_QUOTE_INPUT_AMOUNT
            )))
        } else {
            Ok(Self(n))
        }
    }

    pub fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for QuoteAmount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<'de> Deserialize<'de> for QuoteAmount {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let n = i64::deserialize(de)?;
        QuoteAmount::new(n).map_err(serde::de::Error::custom)
    }
}

// ── Market quote request / response ──────────────────────────────────────────

/// Query parameters for the read-only market quote endpoint.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct QuoteRequest {
    /// Input amount in the pool's smallest unit; must be positive and bounded.
    pub amount: QuoteAmount,
    /// Optional client-supplied quote timestamp (Unix seconds). When present,
    /// the handler rejects the request if the pool state is older than this.
    #[serde(default)]
    pub quote_timestamp: Option<i64>,
}

/// Deterministic quote returned by the read-only quote endpoint.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QuoteResponse {
    /// Echo of the validated input amount, in the pool's smallest unit.
    pub input_amount: i64,
    /// Estimated output shares, in the pool's smallest unit.
    pub output_estimate: i64,
    /// Price impact in basis points (0 = no impact).
    pub price_impact_bps: i64,
    /// Fee charged for the swap, in the pool's smallest unit.
    pub fee: i64,
    /// Unix timestamp (seconds) of the pool state the quote was computed from.
    pub quote_timestamp: i64,
}

// ── StellarAddress ────────────────────────────────────────────────────────────

/// RFC4648 base32 alphabet (no padding), as used by Stellar's strkey encoding.
const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Strkey version byte for an ED25519 account ID (`G…` address).
///
/// `pub(crate)` so other test modules (e.g. `tests.rs`) can build
/// checksum-valid fixture addresses to exercise routes using
/// `Path<StellarAddress>`, without duplicating the strkey encoding logic.
pub(crate) const STRKEY_VERSION_ACCOUNT_ID: u8 = 6 << 3;
/// Strkey version byte for a contract address (`C…` address).
const STRKEY_VERSION_CONTRACT: u8 = 2 << 3;

/// Decode an unpadded RFC4648 base32 string into raw bytes.
///
/// Returns `None` if any character falls outside [`BASE32_ALPHABET`], or if
/// the leftover bits after the last full byte are non-zero (i.e. the input
/// encodes a fractional, invalid byte at the end).
fn base32_decode(input: &str) -> Option<Vec<u8>> {
    let mut bits: u32 = 0;
    let mut bit_count: u32 = 0;
    let mut out = Vec::with_capacity(input.len() * 5 / 8);
    for c in input.bytes() {
        let value = BASE32_ALPHABET.iter().position(|&b| b == c)? as u32;
        bits = (bits << 5) | value;
        bit_count += 5;
        if bit_count >= 8 {
            bit_count -= 8;
            out.push(((bits >> bit_count) & 0xFF) as u8);
        }
    }
    if bit_count > 0 && (bits & ((1 << bit_count) - 1)) != 0 {
        return None;
    }
    Some(out)
}

/// Encode raw bytes as an unpadded RFC4648 base32 string (used only by tests
/// to build known-valid strkey fixtures — production code only decodes).
#[cfg(test)]
pub(crate) fn base32_encode(data: &[u8]) -> String {
    let mut bits: u32 = 0;
    let mut bit_count: u32 = 0;
    let mut out = String::with_capacity((data.len() * 8 + 4) / 5);
    for &byte in data {
        bits = (bits << 8) | byte as u32;
        bit_count += 8;
        while bit_count >= 5 {
            bit_count -= 5;
            out.push(BASE32_ALPHABET[((bits >> bit_count) & 0x1F) as usize] as char);
        }
    }
    if bit_count > 0 {
        out.push(BASE32_ALPHABET[((bits << (5 - bit_count)) & 0x1F) as usize] as char);
    }
    out
}

/// CRC16/XMODEM checksum (poly `0x1021`, init `0x0000`), as used for the
/// trailing 2-byte checksum in Stellar's strkey format.
pub(crate) fn crc16_xmodem(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Verify the strkey format of a decoded Stellar address: version byte,
/// payload length, and trailing CRC16/XMODEM checksum. Catches typos and
/// bit-flips (e.g. a single swapped character) that a prefix+length+
/// alphanumeric check alone would let through.
fn verify_strkey(s: &str) -> bool {
    let Some(decoded) = base32_decode(s) else {
        return false;
    };
    // version byte (1) + ED25519 public key or contract ID (32) + checksum (2).
    if decoded.len() != 35 {
        return false;
    }
    let version = decoded[0];
    if version != STRKEY_VERSION_ACCOUNT_ID && version != STRKEY_VERSION_CONTRACT {
        return false;
    }
    let payload = &decoded[..33];
    let expected = crc16_xmodem(payload);
    let actual = u16::from_le_bytes([decoded[33], decoded[34]]);
    expected == actual
}

/// A Stellar account address (`G…`) or contract address (`C…`): 56 chars,
/// valid strkey base32 encoding, correct version byte, and correct trailing
/// CRC16/XMODEM checksum.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StellarAddress(String);

impl StellarAddress {
    pub fn new(s: impl Into<String>) -> Result<Self, ValidationError> {
        Ok(Self(normalize_wallet_address(&s.into())?))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Normalize and validate a wallet address to canonical uppercase StrKey form.
pub fn normalize_wallet_address(value: &str) -> Result<String, ValidationError> {
    let canonical = value.trim().to_ascii_uppercase();
    let shape_valid = (canonical.starts_with('G') || canonical.starts_with('C'))
        && canonical.len() == 56
        && canonical.chars().all(|c| c.is_ascii_alphanumeric());
    if shape_valid && verify_strkey(&canonical) {
        Ok(canonical)
    } else {
        Err(ValidationError(
            "must be a valid Stellar address (G/C prefix, 56 chars, valid strkey checksum)"
                .to_string(),
        ))
    }
}

impl fmt::Display for StellarAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl From<StellarAddress> for String {
    fn from(v: StellarAddress) -> Self {
        v.0
    }
}

impl<'de> Deserialize<'de> for StellarAddress {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        StellarAddress::new(s).map_err(serde::de::Error::custom)
    }
}

// ── PortfolioWalletList ───────────────────────────────────────────────────────

/// A bounded, normalized, de-duplicated list of read-only wallet addresses
/// selected for a consolidated portfolio view.
///
/// Addresses are normalized to canonical uppercase StrKey form and duplicates
/// (including case/whitespace variants of the same address) are collapsed,
/// preserving first-seen order. These wallets are read-only: they are never
/// used to authorize mutations, which always require the active signing wallet.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PortfolioWalletList(Vec<StellarAddress>);

impl PortfolioWalletList {
    /// Build a validated wallet list from raw address strings.
    pub fn new<I, S>(addresses: I) -> Result<Self, ValidationError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut wallets: Vec<StellarAddress> = Vec::new();
        for raw in addresses {
            let normalized = normalize_wallet_address(raw.as_ref())?;
            if wallets.iter().any(|w| w.as_str() == normalized) {
                continue;
            }
            if wallets.len() >= MAX_PORTFOLIO_WALLETS {
                return Err(ValidationError(format!(
                    "too many wallets: at most {MAX_PORTFOLIO_WALLETS} allowed"
                )));
            }
            wallets.push(StellarAddress(normalized));
        }
        Ok(Self(wallets))
    }

    /// The normalized, de-duplicated addresses in first-seen order.
    pub fn as_slice(&self) -> &[StellarAddress] {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `address` (any case/whitespace variant) is part of this view.
    pub fn contains(&self, address: &str) -> bool {
        match normalize_wallet_address(address) {
            Ok(normalized) => self.0.iter().any(|w| w.as_str() == normalized),
            Err(_) => false,
        }
    }
}

impl<'de> Deserialize<'de> for PortfolioWalletList {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let raw = Vec::<String>::deserialize(de)?;
        PortfolioWalletList::new(raw).map_err(serde::de::Error::custom)
    }
}

/// Per-wallet attribution entry in a consolidated portfolio response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortfolioWalletSummary {
    /// The wallet this entry's figures belong to (canonical StrKey form).
    pub address: StellarAddress,
    /// Number of pools this wallet participates in.
    pub pool_count: i64,
    /// Total contributed amount attributed to this wallet, in stroops.
    pub contributed_stroops: i64,
    /// Total amount this wallet has received back, in stroops.
    pub received_stroops: i64,
}

/// Aggregated multi-wallet portfolio response with per-wallet attribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortfolioAggregateResponse {
    /// The active signing wallet; the only account permitted to authorize
    /// mutations. May or may not be part of `wallets`.
    pub active_wallet: StellarAddress,
    /// Per-wallet attribution, in the order the wallets were selected.
    pub wallets: Vec<PortfolioWalletSummary>,
    /// Sum of `pool_count` across all wallets.
    pub total_pool_count: i64,
    /// Sum of `contributed_stroops` across all wallets.
    pub total_contributed_stroops: i64,
    /// Sum of `received_stroops` across all wallets.
    pub total_received_stroops: i64,
}

// ── Account data export / deletion ───────────────────────────────────────────

/// Scope of an account data export or deletion request.
///
/// Only off-chain private records are eligible; on-chain history is immutable
/// and is never exported or deleted by these flows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountDataScope {
    /// Off-chain profile fields (display name, bio, interests, …).
    Profile,
    /// Off-chain notification records and preferences.
    Notifications,
    /// All eligible off-chain private records.
    All,
}

impl AccountDataScope {
    pub fn as_str(self) -> &'static str {
        match self {
            AccountDataScope::Profile => "profile",
            AccountDataScope::Notifications => "notifications",
            AccountDataScope::All => "all",
        }
    }

    /// Whether this scope includes off-chain profile fields.
    pub fn includes_profile(self) -> bool {
        matches!(self, AccountDataScope::Profile | AccountDataScope::All)
    }

    /// Whether this scope includes off-chain notification records.
    pub fn includes_notifications(self) -> bool {
        matches!(self, AccountDataScope::Notifications | AccountDataScope::All)
    }
}

impl<'de> Deserialize<'de> for AccountDataScope {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        match s.as_str() {
            "profile" => Ok(AccountDataScope::Profile),
            "notifications" => Ok(AccountDataScope::Notifications),
            "all" => Ok(AccountDataScope::All),
            other => Err(serde::de::Error::custom(format!(
                "invalid scope '{other}': must be one of profile, notifications, all"
            ))),
        }
    }
}

/// Request body for exporting a user's off-chain account data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountDataExportRequest {
    /// Which off-chain records to include in the export.
    pub scope: AccountDataScope,
}

/// Request body for deleting a user's off-chain account data.
///
/// Deletion is destructive, so the caller must echo back the exact
/// confirmation token issued for the request; a mismatch is rejected before
/// any record is touched.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountDataDeletionRequest {
    /// Which off-chain records to delete.
    pub scope: AccountDataScope,
    /// Confirmation token that must match the issued token exactly.
    pub confirmation_token: NonEmptyString,
}

impl AccountDataDeletionRequest {
    /// Verify that the supplied confirmation token matches the expected one.
    pub fn verify_confirmation(&self, expected: &str) -> Result<(), ValidationError> {
        if self.confirmation_token.as_str() == expected {
            Ok(())
        } else {
            Err(ValidationError(
                "confirmation token does not match".to_string(),
            ))
        }
    }
}

// ── PoolSortBy ────────────────────────────────────────────────────────────────

/// Allowed sort values for the pools listing endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolSortBy {
    Popular,
    EndingSoon,
    New,
}

impl PoolSortBy {
    pub fn as_str(self) -> &'static str {
        match self {
            PoolSortBy::Popular => "popular",
            PoolSortBy::EndingSoon => "ending_soon",
            PoolSortBy::New => "new",
        }
    }
}

impl<'de> Deserialize<'de> for PoolSortBy {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        match s.as_str() {
            "popular" => Ok(PoolSortBy::Popular),
            "ending_soon" => Ok(PoolSortBy::EndingSoon),
            "new" => Ok(PoolSortBy::New),
            other => Err(serde::de::Error::custom(format!(
                "invalid sort_by value '{other}': must be one of popular, ending_soon, new"
            ))),
        }
    }
}

// ── PoolStatus ────────────────────────────────────────────────────────────────

/// Allowed status values for the pools listing / stats endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolStatus {
    Active,
    Closed,
    Settled,
}

impl PoolStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            PoolStatus::Active => "active",
            PoolStatus::Closed => "closed",
            PoolStatus::Settled => "settled",
        }
    }
}

impl<'de> Deserialize<'de> for PoolStatus {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        match s.as_str() {
            "active" => Ok(PoolStatus::Active),
            "closed" => Ok(PoolStatus::Closed),
            "settled" => Ok(PoolStatus::Settled),
            other => Err(serde::de::Error::custom(format!(
                "invalid status '{other}': must be one of active, closed, settled"
            ))),
        }
    }
}

// ── OutcomeId ─────────────────────────────────────────────────────────────────

/// Maximum length (in characters) of a canonical outcome identifier.
pub const MAX_OUTCOME_ID_LEN: usize = 128;

/// A stable, canonical semantic identifier for a market outcome.
///
/// Outcome identity is decoupled from positional indexes: the identifier is a
/// lowercase, hyphen-separated slug (e.g. `"yes"`, `"team-a-wins"`) that is
/// normalized at deserialization time. Leading/trailing whitespace is trimmed,
/// ASCII letters are lowercased, and internal whitespace runs are collapsed to
/// a single `-`. Empty identifiers, identifiers containing characters outside
/// `[a-z0-9-]`, identifiers with leading/trailing/consecutive hyphens, and
/// identifiers longer than [`MAX_OUTCOME_ID_LEN`] are rejected.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct OutcomeId(String);

impl OutcomeId {
    /// Normalize and validate a raw outcome identifier.
    pub fn new(raw: impl AsRef<str>) -> Result<Self, ValidationError> {
        let trimmed = raw.as_ref().trim();
        if trimmed.is_empty() {
            return Err(ValidationError("outcome id must not be empty".to_string()));
        }
        let mut normalized = String::with_capacity(trimmed.len());
        let mut last_was_sep = false;
        for c in trimmed.chars() {
            if c.is_ascii_alphanumeric() {
                normalized.push(c.to_ascii_lowercase());
                last_was_sep = false;
            } else if c == '-' || c.is_whitespace() || c == '_' {
                if !last_was_sep && !normalized.is_empty() {
                    normalized.push('-');
                    last_was_sep = true;
                }
            } else {
                return Err(ValidationError(format!(
                    "outcome id contains invalid character '{c}'"
                )));
            }
        }
        while normalized.ends_with('-') {
            normalized.pop();
        }
        if normalized.is_empty() {
            return Err(ValidationError("outcome id must not be empty".to_string()));
        }
        if normalized.chars().count() > MAX_OUTCOME_ID_LEN {
            return Err(ValidationError(format!(
                "outcome id must be at most {MAX_OUTCOME_ID_LEN} characters"
            )));
        }
        Ok(Self(normalized))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OutcomeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl From<OutcomeId> for String {
    fn from(v: OutcomeId) -> Self {
        v.0
    }
}

impl<'de> Deserialize<'de> for OutcomeId {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        OutcomeId::new(s).map_err(serde::de::Error::custom)
    }
}

// ── Claim expiry & unclaimed-funds disposition ───────────────────────────────

/// Maximum number of outage extensions that may be applied to a claim window.
pub const MAX_OUTAGE_EXTENSIONS: usize = 16;
/// Maximum length (seconds) of a single outage extension.
pub const MAX_OUTAGE_EXTENSION_SECONDS: i64 = 30 * 24 * 60 * 60;

/// A claim deadline expressed as a Unix timestamp (seconds).
///
/// Must be strictly positive; zero and negative timestamps are rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ClaimDeadline(i64);

impl ClaimDeadline {
    pub fn new(unix_seconds: i64) -> Result<Self, ValidationError> {
        if unix_seconds <= 0 {
            Err(ValidationError(
                "claim deadline must be a positive Unix timestamp".to_string(),
            ))
        } else {
            Ok(Self(unix_seconds))
        }
    }

    pub fn get(self) -> i64 {
        self.0
    }

    /// Whether `now` (Unix seconds) is at or past the deadline.
    pub fn is_expired_at(self, now: i64) -> bool {
        now >= self.0
    }
}

impl<'de> Deserialize<'de> for ClaimDeadline {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let n = i64::deserialize(de)?;
        ClaimDeadline::new(n).map_err(serde::de::Error::custom)
    }
}

/// A single outage extension applied to a claim window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutageExtension {
    /// Unix timestamp (seconds) at which the outage began.
    pub started_at: i64,
    /// Length of the extension in seconds; must be in
    /// `1..=MAX_OUTAGE_EXTENSION_SECONDS`.
    pub duration_seconds: i64,
}

impl OutageExtension {
    pub fn new(started_at: i64, duration_seconds: i64) -> Result<Self, ValidationError> {
        if started_at <= 0 {
            return Err(ValidationError(
                "outage start must be a positive Unix timestamp".to_string(),
            ));
        }
        if duration_seconds <= 0 || duration_seconds > MAX_OUTAGE_EXTENSION_SECONDS {
            return Err(ValidationError(format!(
                "outage extension must be between 1 and {MAX_OUTAGE_EXTENSION_SECONDS} seconds"
            )));
        }
        Ok(Self {
            started_at,
            duration_seconds,
        })
    }
}

/// Ordered list of outage extensions applied to a claim window.
///
/// Extensions must be strictly increasing by `started_at` and bounded in
/// count by [`MAX_OUTAGE_EXTENSIONS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutageExtensionList(Vec<OutageExtension>);

impl OutageExtensionList {
    pub fn new(extensions: Vec<OutageExtension>) -> Result<Self, ValidationError> {
        if extensions.len() > MAX_OUTAGE_EXTENSIONS {
            return Err(ValidationError(format!(
                "too many outage extensions: at most {MAX_OUTAGE_EXTENSIONS} allowed"
            )));
        }
        for pair in extensions.windows(2) {
            if pair[1].started_at <= pair[0].started_at {
                return Err(ValidationError(
                    "outage extensions must be strictly increasing by started_at".to_string(),
                ));
            }
        }
        Ok(Self(extensions))
    }

    pub fn as_slice(&self) -> &[OutageExtension] {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Total extension seconds across all recorded outages.
    pub fn total_seconds(&self) -> i64 {
        self.0.iter().map(|e| e.duration_seconds).sum()
    }

    /// Effective deadline after applying all extensions to `base`.
    pub fn effective_deadline(&self, base: ClaimDeadline) -> Result<ClaimDeadline, ValidationError> {
        let total = self.total_seconds();
        let extended = base
            .get()
            .checked_add(total)
            .ok_or_else(|| ValidationError("claim deadline overflow".to_string()))?;
        ClaimDeadline::new(extended)
    }
}

impl<'de> Deserialize<'de> for OutageExtensionList {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let raw = Vec::<OutageExtension>::deserialize(de)?;
        OutageExtensionList::new(raw).map_err(serde::de::Error::custom)
    }
}

/// Disposition of funds that remain unclaimed after the claim deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResidualFundsDisposition {
    /// Return residual funds to the pool creator.
    ReturnToCreator,
    /// Sweep residual funds into a governance-designated treasury.
    SweepToTreasury,
    /// Roll residual funds into a successor pool.
    RollToSuccessor,
}

impl ResidualFundsDisposition {
    pub fn as_str(self) -> &'static str {
        match self {
            ResidualFundsDisposition::ReturnToCreator => "return_to_creator",
            ResidualFundsDisposition::SweepToTreasury => "sweep_to_treasury",
            ResidualFundsDisposition::RollToSuccessor => "roll_to_successor",
        }
    }
}

impl<'de> Deserialize<'de> for ResidualFundsDisposition {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        match s.as_str() {
            "return_to_creator" => Ok(ResidualFundsDisposition::ReturnToCreator),
            "sweep_to_treasury" => Ok(ResidualFundsDisposition::SweepToTreasury),
            "roll_to_successor" => Ok(ResidualFundsDisposition::RollToSuccessor),
            other => Err(serde::de::Error::custom(format!(
                "invalid residual funds disposition '{other}': must be one of \
                 return_to_creator, sweep_to_treasury, roll_to_successor"
            ))),
        }
    }
}

/// Request to sweep residual unclaimed funds after the claim deadline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResidualSweepRequest {
    /// The deadline that must have elapsed before a sweep is permitted.
    pub claim_deadline: ClaimDeadline,
    /// Governance-approved disposition for the residual funds.
    pub disposition: ResidualFundsDisposition,
    /// Amount to sweep, in the pool's smallest unit; must be positive.
    pub amount: QuoteAmount,
}

impl ResidualSweepRequest {
    /// Verify the sweep is permitted at `now` (Unix seconds).
    pub fn verify_not_before(&self, now: i64) -> Result<(), ValidationError> {
        if self.claim_deadline.is_expired_at(now) {
            Ok(())
        } else {
            Err(ValidationError(
                "residual sweep is not permitted before the claim deadline".to_string(),
            ))
        }
    }
}

// ── Emergency cancellation compensation ──────────────────────────────────────

/// Compensation breakdown for an emergency cancellation.
///
/// All amounts are in the pool's smallest unit and must be non-negative. The
/// conservation invariant is that `refund + fee + referral == escrow_total`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmergencyCancellationCompensation {
    /// Total escrowed amount being unwound.
    pub escrow_total: i64,
    /// Amount refunded to participants.
    pub refund: i64,
    /// Fee retained by the protocol.
    pub fee: i64,
    /// Referral payout, if any.
    pub referral: i64,
}

impl EmergencyCancellationCompensation {
    /// Build a compensation breakdown and enforce the conservation invariant.
    pub fn new(
        escrow_total: i64,
        refund: i64,
        fee: i64,
        referral: i64,
    ) -> Result<Self, ValidationError> {
        for (name, value) in [
            ("escrow_total", escrow_total),
            ("refund", refund),
            ("fee", fee),
            ("referral", referral),
        ] {
            if value < 0 {
                return Err(ValidationError(format!("{name} must not be negative")));
            }
        }
        let sum = refund
            .checked_add(fee)
            .and_then(|v| v.checked_add(referral))
            .ok_or_else(|| ValidationError("compensation overflow".to_string()))?;
        if sum != escrow_total {
            return Err(ValidationError(format!(
                "compensation does not conserve escrow: refund+fee+referral ({sum}) != escrow_total ({escrow_total})"
            )));
        }
        Ok(Self {
            escrow_total,
            refund,
            fee,
            referral,
        })
    }

    /// Verify the conservation invariant holds for this breakdown.
    pub fn is_conserved(&self) -> bool {
        self.refund
            .checked_add(self.fee)
            .and_then(|v| v.checked_add(self.referral))
            == Some(self.escrow_total)
    }
}

// ── Contract capability registry ─────────────────────────────────────────────

/// A single versioned entry point advertised by the capability registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityEntryPoint {
    /// Stable entry point name (e.g. `"create_pool"`).
    pub name: NonEmptyString,
    /// Semantic version of the entry point.
    pub version: NonEmptyString,
    /// Whether the entry point is currently enabled.
    pub enabled: bool,
}

/// A numeric limit advertised by the capability registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityLimit {
    /// Limit name (e.g. `"max_participants"`).
    pub name: NonEmptyString,
    /// Limit value; must be non-negative.
    pub value: i64,
}

impl CapabilityLimit {
    pub fn new(name: impl Into<String>, value: i64) -> Result<Self, ValidationError> {
        if value < 0 {
            return Err(ValidationError("limit value must not be negative".to_string()));
        }
        Ok(Self {
            name: NonEmptyString::new(name)?,
            value,
        })
    }
}

/// Versioned capability registry response derived from the exact release
/// artifact. Integrations use this to discover entry points, limits, and
/// optional features, and to reject mismatched deployed code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityRegistryResponse {
    /// Registry schema version.
    pub registry_version: NonEmptyString,
    /// Contract release version (semver) the registry was derived from.
    pub contract_version: NonEmptyString,
    /// Digest of the exact release artifact (e.g. sha256 hex).
    pub artifact_digest: NonEmptyString,
    /// Versioned entry points exposed by the contract.
    pub entry_points: Vec<CapabilityEntryPoint>,
    /// Numeric limits enforced by the contract.
    pub limits: Vec<CapabilityLimit>,
    /// Optional feature flags supported by this release.
    pub optional_features: Vec<NonEmptyString>,
}

impl CapabilityRegistryResponse {
    /// Verify that the registry matches an expected artifact digest and
    /// contract version, rejecting mismatched deployed code.
    pub fn verify_matches(
        &self,
        expected_contract_version: &str,
        expected_artifact_digest: &str,
    ) -> Result<(), ValidationError> {
        if self.contract_version.as_str() != expected_contract_version {
            return Err(ValidationError(format!(
                "contract version mismatch: registry has '{}', expected '{expected_contract_version}'",
                self.contract_version.as_str()
            )));
        }
        if self.artifact_digest.as_str() != expected_artifact_digest {
            return Err(ValidationError(
                "artifact digest mismatch: deployed code does not match registry".to_string(),
            ));
        }
        Ok(())
    }

    /// Whether an optional feature is advertised by this release.
    pub fn supports_feature(&self, feature: &str) -> bool {
        self.optional_features
            .iter()
            .any(|f| f.as_str() == feature)
    }
}

// ── Payload size validation ──────────────────────────────────────────────────

/// Check a list of free-form labels against a count cap and a per-item length cap.
fn validate_labels(
    kind: &str,
    items: &[String],
    max_items: usize,
    max_len: usize,
) -> Result<(), ValidationError> {
    if items.len() > max_items {
        return Err(ValidationError(format!(
            "too many {kind}: at most {max_items} allowed"
        )));
    }
    if items.iter().any(|item| item.chars().count() > max_len) {
        return Err(ValidationError(format!(
            "each of the {kind} must be at most {max_len} characters"
        )));
    }
    Ok(())
}

/// Validate the tag list on a pool update.
pub fn validate_tags(tags: &[String]) -> Result<(), ValidationError> {
    validate_labels("tags", tags, MAX_TAGS_PER_POOL, MAX_TAG_LEN)
}

/// Validate a user's interest list.
pub fn validate_interests(interests: &[String]) -> Result<(), ValidationError> {
    validate_labels(
        "interests",
        interests,
        MAX_INTERESTS_PER_USER,
        MAX_INTEREST_LEN,
    )
}

/// Validate the id list of a mark-notifications-read request.
pub fn validate_notification_ids(ids: &[i64]) -> Result<(), ValidationError> {
    if ids.len() > MAX_NOTIFICATION_IDS {
        return Err(ValidationError(format!(
            "too many ids: at most {MAX_NOTIFICATION_IDS} allowed"
        )));
    }
    Ok(())
}

/// Parse the comma-separated `?tags=` filter, dropping blanks and enforcing the
/// same caps as [`validate_tags`]. The raw string is length-checked first so an
/// enormous value is never split or allocated.
pub fn parse_tag_filter(raw: &str) -> Result<Vec<String>, ValidationError> {
    let max_raw = MAX_TAGS_PER_POOL * (MAX_TAG_LEN + 1);
    if raw.chars().take(max_raw + 1).count() > max_raw {
        return Err(ValidationError("tags filter is too long".to_string()));
    }
    let tags: Vec<String> = raw
        .split(',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    validate_tags(&tags)?;
    Ok(tags)
}

/// Check that `value` is at most `max_len` characters long.
pub fn validate_max_len(field: &str, value: &str, max_len: usize) -> Result<(), ValidationError> {
    if value.chars().count() > max_len {
        return Err(ValidationError(format!(
            "{field} must be at most {max_len} characters"
        )));
    }
    Ok(())
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_empty_string_rejects_blank() {
        assert!(NonEmptyString::new("").is_err());
        assert!(NonEmptyString::new("   ").is_err());
    }

    #[test]
    fn non_empty_string_accepts_valid() {
        let s = NonEmptyString::new("hello").unwrap();
        assert_eq!(s.as_str(), "hello");
    }

    #[test]
    fn non_empty_string_deserialize_rejects_blank() {
        let result: Result<NonEmptyString, _> = serde_json::from_str("\"\"");
        assert!(result.is_err());
    }

    #[test]
    fn bounded_i64_rejects_out_of_range() {
        assert!(BoundedI64::<1, 100>::new(0).is_err());
        assert!(BoundedI64::<1, 100>::new(101).is_err());
    }

    #[test]
    fn bounded_i64_accepts_in_range() {
        assert_eq!(BoundedI64::<1, 100>::new(50).unwrap().get(), 50);
        assert_eq!(BoundedI64::<1, 100>::new(1).unwrap().get(), 1);
        assert_eq!(BoundedI64::<1, 100>::new(100).unwrap().get(), 100);
    }

    #[test]
    fn bounded_i64_deserialize_rejects_out_of_range() {
        let result: Result<BoundedI64<1, 100>, _> = serde_json::from_str("0");
        assert!(result.is_err());
    }

    /// Build a syntactically- and checksum-valid strkey address for the given
    /// version byte, so tests don't rely on a hand-typed address that would
    /// only pass the old, weaker prefix+length check.
    fn valid_strkey(version: u8, payload_byte: u8) -> String {
        let mut bytes = vec![version];
        bytes.extend(std::iter::repeat(payload_byte).take(32));
        let checksum = crc16_xmodem(&bytes);
        bytes.extend_from_slice(&checksum.to_le_bytes());
        base32_encode(&bytes)
    }

    #[test]
    fn stellar_address_rejects_invalid() {
        assert!(StellarAddress::new("").is_err());
        assert!(StellarAddress::new("GABC").is_err()); // too short
        assert!(StellarAddress::new("X".repeat(56)).is_err()); // wrong prefix
    }

    #[test]
    fn stellar_address_rejects_wrong_length() {
        let mut addr = valid_strkey(STRKEY_VERSION_ACCOUNT_ID, 0xAB);
        addr.push('A'); // now 57 chars
        assert!(StellarAddress::new(addr).is_err());

        let short: String = valid_strkey(STRKEY_VERSION_ACCOUNT_ID, 0xAB)
            .chars()
            .take(55)
            .collect();
        assert!(StellarAddress::new(short).is_err());
    }

    #[test]
    fn stellar_address_rejects_bad_checksum() {
        let mut addr = valid_strkey(STRKEY_VERSION_ACCOUNT_ID, 0xAB);
        // Flip the last character: same length and prefix, invalid checksum.
        let last = addr.pop().unwrap();
        let flipped = if last == 'A' { 'B' } else { 'A' };
        addr.push(flipped);
        assert!(
            StellarAddress::new(addr).is_err(),
            "a single flipped trailing character must fail the checksum check"
        );
    }

    #[test]
    fn stellar_address_accepts_valid_g_address() {
        let addr = valid_strkey(STRKEY_VERSION_ACCOUNT_ID, 0x01);
        assert!(addr.starts_with('G'));
        assert_eq!(addr.len(), 56);
        assert!(StellarAddress::new(addr).is_ok());
    }

    #[test]
    fn stellar_wallet_addresses_normalize_to_canonical_case() {
        let addr = valid_strkey(STRKEY_VERSION_ACCOUNT_ID, 0x01);
        let normalized = normalize_wallet_address(&format!("  {}  ", addr.to_ascii_lowercase()))
            .expect("valid wallet address");
        assert_eq!(normalized, addr);
        assert_eq!(
            StellarAddress::new(addr.to_ascii_lowercase())
                .unwrap()
                .as_str(),
            addr
        );
    }

    #[test]
    fn stellar_address_accepts_valid_c_address() {
        let addr = valid_strkey(STRKEY_VERSION_CONTRACT, 0x02);
        assert!(addr.starts_with('C'));
        assert_eq!(addr.len(), 56);
        assert!(StellarAddress::new(addr).is_ok());
    }

    #[test]
    fn pool_sort_by_rejects_invalid() {
        let result: Result<PoolSortBy, _> = serde_json::from_str("\"invalid\"");
        assert!(result.is_err());
    }

    #[test]
    fn pool_sort_by_accepts_valid() {
        let v: PoolSortBy = serde_json::from_str("\"popular\"").unwrap();
        assert_eq!(v, PoolSortBy::Popular);
        let v: PoolSortBy = serde_json::from_str("\"ending_soon\"").unwrap();
        assert_eq!(v, PoolSortBy::EndingSoon);
        let v: PoolSortBy = serde_json::from_str("\"new\"").unwrap();
        assert_eq!(v, PoolSortBy::New);
    }

    #[test]
    fn pool_status_rejects_invalid() {
        let result: Result<PoolStatus, _> = serde_json::from_str("\"pending\"");
        assert!(result.is_err());
    }

    #[test]
    fn pool_status_accepts_valid() {
        let v: PoolStatus = serde_json::from_str("\"active\"").unwrap();
        assert_eq!(v, PoolStatus::Active);
        let v: PoolStatus = serde_json::from_str("\"closed\"").unwrap();
        assert_eq!(v, PoolStatus::Closed);
        let v: PoolStatus = serde_json::from_str("\"settled\"").unwrap();
        assert_eq!(v, PoolStatus::Settled);
    }

    #[test]
    fn tag_count_just_under_exact_and_over_limit() {
        let tags = |n: usize| vec!["a".to_string(); n];
        assert!(validate_tags(&tags(MAX_TAGS_PER_POOL - 1)).is_ok());
        assert!(validate_tags(&tags(MAX_TAGS_PER_POOL)).is_ok());
        assert!(validate_tags(&tags(MAX_TAGS_PER_POOL + 1)).is_err());
    }

    #[test]
    fn tag_length_just_under_exact_and_over_limit() {
        for (len, ok) in [
            (MAX_TAG_LEN - 1, true),
            (MAX_TAG_LEN, true),
            (MAX_TAG_LEN + 1, false),
        ] {
            assert_eq!(validate_tags(&["x".repeat(len)]).is_ok(), ok);
        }
    }

    #[test]
    fn tag_filter_drops_blanks_and_rejects_oversized_input() {
        assert_eq!(parse_tag_filter("btc, ,eth,").unwrap(), vec!["btc", "eth"]);
        assert!(parse_tag_filter(&"a,".repeat(500)).is_err());
    }

    #[test]
    fn notification_ids_just_under_exact_and_over_limit() {
        let accepts = |n: usize| validate_notification_ids(&vec![1; n]).is_ok();
        assert!(accepts(MAX_NOTIFICATION_IDS - 1));
        assert!(accepts(MAX_NOTIFICATION_IDS));
        assert!(!accepts(MAX_NOTIFICATION_IDS + 1));
    }
    #[test]
    fn max_len_just_under_exact_and_over_limit() {
        for (len, ok) in [(9, true), (10, true), (11, false)] {
            assert_eq!(validate_max_len("name", &"x".repeat(len), 10).is_ok(), ok);
        }
    }

    #[test]
    fn template_seconds_rejects_zero_and_overflowing_values() {
        let max = crate::constants::MAX_TEMPLATE_SECONDS;
        assert!(TemplateSeconds::new(0).is_err());
        assert!(TemplateSeconds::new(1).is_ok());
        assert!(TemplateSeconds::new(max).is_ok());
        assert!(TemplateSeconds::new(max + 1).is_err());
        assert!(TemplateSeconds::new(i64::MAX).is_err());
    }

    #[test]
    fn quote_amount_rejects_non_positive_and_oversized() {
        let max = crate::constants::MAX_QUOTE_INPUT_AMOUNT;
        assert!(QuoteAmount::new(0).is_err());
        assert!(QuoteAmount::new(-1).is_err());
        assert!(QuoteAmount::new(1).is_ok());
        assert!(QuoteAmount::new(max).is_ok());
        assert!(QuoteAmount::new(max + 1).is_err());
        assert!(QuoteAmount::new(i64::MAX).is_err());
    }

    #[test]
    fn quote_amount_deserialize_rejects_invalid() {
        let result: Result<QuoteAmount, _> = serde_json::from_str("0");
        assert!(result.is_err());
        let result: Result<QuoteAmount, _> = serde_json::from_str("-5");
        assert!(result.is_err());
        let ok: QuoteAmount = serde_json::from_str("42").unwrap();
        assert_eq!(ok.get(), 42);
    }

    #[test]
    fn quote_request_deserializes_with_optional_timestamp() {
        let req: QuoteRequest = serde_json::from_str(r#"{"amount":100}"#).unwrap();
        assert_eq!(req.amount.get(), 100);
        assert_eq!(req.quote_timestamp, None);

        let req: QuoteRequest =
            serde_json::from_str(r#"{"amount":100,"quote_timestamp":1700000000}"#).unwrap();
        assert_eq!(req.quote_timestamp, Some(1_700_000_000));
    }

    #[test]
    fn quote_request_rejects_invalid_amount() {
        let result: Result<QuoteRequest, _> = serde_json::from_str(r#"{"amount":0}"#);
        assert!(result.is_err());
    }

    #[test]
    fn portfolio_wallet_list_normalizes_and_dedupes() {
        let a = valid_strkey(STRKEY_VERSION_ACCOUNT_ID, 0x11);
        let b = valid_strkey(STRKEY_VERSION_ACCOUNT_ID, 0x22);
        let list = PortfolioWalletList::new([
            format!("  {}  ", a.to_ascii_lowercase()),
            a.clone(),
            b.clone(),
        ])
        .unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list.as_slice()[0].as_str(), a);
        assert_eq!(list.as_slice()[1].as_str(), b);
        assert!(list.contains(&a.to_ascii_lowercase()));
        assert!(!list.contains(&valid_strkey(STRKEY_VERSION_ACCOUNT_ID, 0x33)));
    }

    #[test]
    fn portfolio_wallet_list_rejects_invalid_and_oversized() {
        assert!(PortfolioWalletList::new(["not-an-address"]).is_err());
        let addrs: Vec<String> = (0..=MAX_PORTFOLIO_WALLETS)
            .map(|i| valid_strkey(STRKEY_VERSION_ACCOUNT_ID, i as u8))
            .collect();
        assert!(PortfolioWalletList::new(addrs).is_err());
    }

    #[test]
    fn portfolio_wallet_list_deserializes_from_json() {
        let a = valid_strkey(STRKEY_VERSION_ACCOUNT_ID, 0x44);
        let json = format!("[\"{}\",\"{}\"]", a, a.to_ascii_lowercase());
        let list: PortfolioWalletList = serde_json::from_str(&json).unwrap();
        assert_eq!(list.len(), 1);
        let bad: Result<PortfolioWalletList, _> = serde_json::from_str("[\"nope\"]");
        assert!(bad.is_err());
    }

    #[test]
    fn account_data_scope_parses_and_reports_inclusions() {
        let v: AccountDataScope = serde_json::from_str("\"all\"").unwrap();
        assert_eq!(v, AccountDataScope::All);
        assert!(v.includes_profile() && v.includes_notifications());
        let p: AccountDataScope = serde_json::from_str("\"profile\"").unwrap();
        assert!(p.includes_profile() && !p.includes_notifications());
        assert!(serde_json::from_str::<AccountDataScope>("\"chain\"").is_err());
    }

    #[test]
    fn account_data_deletion_requires_matching_confirmation() {
        let req: AccountDataDeletionRequest = serde_json::from_str(
            "{\"scope\":\"profile\",\"confirmation_token\":\"tok-123\"}",
        )
        .unwrap();
        assert!(req.verify_confirmation("tok-123").is_ok());
        assert!(req.verify_confirmation("tok-999").is_err());
        let blank: Result<AccountDataDeletionRequest, _> =
            serde_json::from_str("{\"scope\":\"profile\",\"confirmation_token\":\"  \"}");
        assert!(blank.is_err());
    }

    #[test]
    fn outcome_id_normalizes_and_is_stable() {
        let a = OutcomeId::new("  Team A Wins  ").unwrap();
        let b = OutcomeId::new("team-a-wins").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.as_str(), "team-a-wins");
        assert_eq!(OutcomeId::new("YES").unwrap().as_str(), "yes");
        assert_eq!(OutcomeId::new("a__b").unwrap().as_str(), "a-b");
    }

    #[test]
    fn outcome_id_rejects_invalid() {
        assert!(OutcomeId::new("").is_err());
        assert!(OutcomeId::new("   ").is_err());
        assert!(OutcomeId::new("---").is_err());
        assert!(OutcomeId::new("bad/id").is_err());
        assert!(OutcomeId::new("x".repeat(MAX_OUTCOME_ID_LEN + 1)).is_err());
        let bad: Result<OutcomeId, _> = serde_json::from_str("\"\"");
        assert!(bad.is_err());
    }

    #[test]
    fn claim_deadline_validation_and_expiry() {
        assert!(ClaimDeadline::new(0).is_err());
        assert!(ClaimDeadline::new(-1).is_err());
        let d = ClaimDeadline::new(100).unwrap();
        assert!(!d.is_expired_at(99));
        assert!(d.is_expired_at(100));
        assert!(d.is_expired_at(101));
    }

    #[test]
    fn outage_extensions_validate_and_extend_deadline() {
        assert!(OutageExtension::new(0, 10).is_err());
        assert!(OutageExtension::new(10, 0).is_err());
        assert!(OutageExtension::new(10, MAX_OUTAGE_EXTENSION_SECONDS + 1).is_err());

        let list = OutageExtensionList::new(vec![
            OutageExtension::new(10, 60).unwrap(),
            OutageExtension::new(20, 120).unwrap(),
        ])
        .unwrap();
        assert_eq!(list.total_seconds(), 180);
        let base = ClaimDeadline::new(1_000).unwrap();
        assert_eq!(list.effective_deadline(base).unwrap().get(), 1_180);

        // Non-increasing order is rejected.
        let bad = OutageExtensionList::new(vec![
            OutageExtension::new(20, 60).unwrap(),
            OutageExtension::new(20, 60).unwrap(),
        ]);
        assert!(bad.is_err());

        // Too many extensions rejected.
        let many: Vec<OutageExtension> = (0..=MAX_OUTAGE_EXTENSIONS)
            .map(|i| OutageExtension::new(1 + i as i64, 1).unwrap())
            .collect();
        assert!(OutageExtensionList::new(many).is_err());
    }

    #[test]
    fn residual_sweep_requires_elapsed_deadline() {
        let req = ResidualSweepRequest {
            claim_deadline: ClaimDeadline::new(500).unwrap(),
            disposition: ResidualFundsDisposition::SweepToTreasury,
            amount: QuoteAmount::new(10).unwrap(),
        };
        assert!(req.verify_not_before(499).is_err());
        assert!(req.verify_not_before(500).is_ok());
        let parsed: ResidualFundsDisposition =
            serde_json::from_str("\"return_to_creator\"").unwrap();
        assert_eq!(parsed, ResidualFundsDisposition::ReturnToCreator);
        assert!(serde_json::from_str::<ResidualFundsDisposition>("\"burn\"").is_err());
    }

    #[test]
    fn emergency_cancellation_compensation_conserves_escrow() {
        let ok = EmergencyCancellationCompensation::new(1000, 800, 150, 50).unwrap();
        assert!(ok.is_conserved());
        // Conservation violations rejected.
        assert!(EmergencyCancellationCompensation::new(1000, 800, 150, 0).is_err());
        assert!(EmergencyCancellationCompensation::new(1000, 1200, 0, 0).is_err());
        // Negative components rejected.
        assert!(EmergencyCancellationCompensation::new(1000, -1, 1001, 0).is_err());
    }

    #[test]
    fn capability_registry_verifies_artifact_and_features() {
        let registry = CapabilityRegistryResponse {
            registry_version: NonEmptyString::new("1").unwrap(),
            contract_version: NonEmptyString::new("2.3.0").unwrap(),
            artifact_digest: NonEmptyString::new("sha256:abc").unwrap(),
            entry_points: vec![CapabilityEntryPoint {
                name: NonEmptyString::new("create_pool").unwrap(),
                version: NonEmptyString::new("1.0.0").unwrap(),
                enabled: true,
            }],
            limits: vec![CapabilityLimit::new("max_participants", 100).unwrap()],
            optional_features: vec![NonEmptyString::new("emergency_cancel").unwrap()],
        };
        assert!(registry.verify_matches("2.3.0", "sha256:abc").is_ok());
        assert!(registry.verify_matches("2.4.0", "sha256:abc").is_err());
        assert!(registry.verify_matches("2.3.0", "sha256:def").is_err());
        assert!(registry.supports_feature("emergency_cancel"));
        assert!(!registry.supports_feature("unknown"));
        assert!(CapabilityLimit::new("x", -1).is_err());
    }
}
