//! # Multi-source oracle quorum resolution (issue #22)
//!
//! An adapter strategy that compares independent price-feed observations and
//! produces a resolution value **only** when the configured agreement
//! requirements are met. It is a pure `no_std` function with no storage, so the
//! contract can adopt it per market without touching the existing single-source
//! path.
//!
//! ## Specification
//!
//! | Concern          | Rule                                                                 |
//! |------------------|----------------------------------------------------------------------|
//! | Source identity  | Every observation names a source from the configured allowlist. An unknown source or a second observation from the same source rejects the whole batch (`UnknownSource` / `DuplicateSource`), so one provider can never be counted twice. |
//! | Freshness        | An observation is fresh when `now - observed_at <= max_age_secs`. Observations from the future (`observed_at > now`) are treated as stale. Stale observations are discarded, never averaged in. |
//! | Quorum           | `min_agreeing` must be a strict majority of the configured sources and at least 2 (`InvalidConfig` otherwise). Fewer fresh observations than `min_agreeing` fails with `InsufficientFreshSources`. |
//! | Disagreement     | The reference point is the lower median of fresh values. A fresh value agrees when `|v - median| * 10_000 <= max_deviation_bps * median`; others are outliers. Fewer agreeing values than `min_agreeing` fails with `InsufficientAgreement` — the market stays unresolved. |
//! | Result           | The lower median of the agreeing values.                            |
//!
//! Because the quorum is a strict majority, a single stale or outlier source can
//! neither satisfy the quorum on its own nor move the median outside the range
//! spanned by agreeing honest sources.
//!
//! ## Bonded participation and slashing economics (issue #404)
//!
//! Bonding is **opt-in** and lives beside the pure resolution path; unbonded
//! configurations behave exactly as before. The model is:
//!
//! | Concern          | Rule                                                                 |
//! |------------------|----------------------------------------------------------------------|
//! | Bond             | A source may post a bond via [`BondLedger::post_bond`]. Bonds are additive, must be `> 0`, and are capped at [`MAX_BOND`]. A source with an active bond is *bonded*; a source with zero bond is *unbonded*. |
//! | Participation    | [`BondLedger::record_participation`] records that a bonded source submitted an observation for a round. Only bonded sources can be slashed; unbonded sources are never penalized. |
//! | Objective faults | A fault is only recorded when it is objectively provable from the resolution inputs: [`FaultKind::Stale`] (observation outside `max_age_secs` or from the future), [`FaultKind::Outlier`] (fresh observation outside `max_deviation_bps` of the median), or [`FaultKind::InvalidValue`] (non-positive or above [`MAX_VALUE`]). Subjective faults are out of scope. |
//! | Evidence         | Every fault carries an [`Evidence`] record (round, source, observed value, observation time, resolution time, and the fault kind) so it can be re-verified off-chain. |
//! | Slashing         | [`BondLedger::slash`] applies a basis-point penalty to the bonded source's bond, capped at the remaining bond. Slashing is idempotent per `(round, source)`: a second slash for the same fault is rejected with [`BondError::AlreadySlashed`]. |
//! | Appeals          | A slashed source may open an appeal via [`BondLedger::open_appeal`] within [`APPEAL_WINDOW_SECS`] of the slash. While an appeal is open the slash is *pending*; [`BondLedger::resolve_appeal`] either upholds it (slash stands) or overturns it (bond is restored). Appeals cannot be reopened once resolved. |
//! | Accounting       | Invariant: `total_bonded == sum(bonds)` and `total_slashed == sum(slashed per source)` at all times. Slashing never drives a bond below zero and never mints value. |
//! ## Commit-reveal voting (issue #408)
//!
//! Multi-oracle resolution can additionally be driven by a two-phase
//! commit-reveal vote so that no oracle can copy another oracle's answer:
//!
//! | Concern            | Rule                                                               |
//! |--------------------|--------------------------------------------------------------------|
//! | Commit phase       | Each allowlisted source submits `commit = H(domain, market, source, outcome, salt)` before `commit_deadline`. A second commit from the same source, an unknown source, or a commit after the deadline is rejected (`DuplicateCommit` / `UnknownSource` / `CommitPhaseClosed`). |
//! | Reveal phase       | Each source reveals `(outcome, salt)` before `reveal_deadline`. The reveal must hash back to the stored commitment (`CommitmentMismatch`) and carry a valid outcome (`InvalidOutcome`). A source may only reveal once (`DuplicateReveal`). |
//! | Quorum accounting  | Quorum is measured over *revealed* votes only. A source that commits but never reveals counts as committed-but-unrevealed and never contributes to quorum. |
//! | Invalid reveals    | A reveal that fails validation is rejected and does not count; the source's commitment stays recorded so it cannot be re-used. |
//! | Missed quorum      | If the reveal deadline passes with fewer than `min_agreeing` valid reveals, the vote resolves deterministically to [`VoteOutcome::Escalate`] (recovery path) rather than silently resolving. |
//!
//! ## Backward compatibility
//!
//! The existing single-source flow (`resolve_pool_from_price` with one
//! whitelisted oracle) is unchanged; this crate is not wired into it. Switching a
//! market to quorum resolution requires an explicitly approved migration that
//! stores a [`QuorumConfig`] per market and routes resolution through
//! [`resolve`]. Bonding is layered on top via [`BondLedger`] and is entirely
//! opt-in: markets that never post bonds keep the original behavior.
//!
//! ## Migration plan (reviewed)
//!
//! 1. Deploy the crate with bonding disabled (no bonds posted); resolution is
//!    byte-for-byte identical to the unbonded path.
//! 2. Operators post bonds for allowlisted sources; `BondLedger` tracks them
//!    without affecting resolution.
//! 3. Enable fault recording per market; slashes are applied only to bonded
//!    sources and are appealable within [`APPEAL_WINDOW_SECS`].
//! 4. After the appeal window, upheld slashes are final and reflected in
//!    `total_slashed`.
======

#![no_std]

/// Upper bound on configured sources (keeps the sort on a fixed stack array).
pub const MAX_SOURCES: usize = 16;

/// Basis-point denominator.
pub const BPS_DENOMINATOR: u32 = 10_000;

/// Largest accepted observation value; keeps `value * 10_000` within `i128`.
pub const MAX_VALUE: i128 = i128::MAX / BPS_DENOMINATOR as i128;

/// Largest bond a single source may post.
pub const MAX_BOND: i128 = i128::MAX / 2;

/// Seconds after a slash during which an appeal may be opened.
pub const APPEAL_WINDOW_SECS: u64 = 86_400;

/// Maximum slashing penalty in basis points (100%).
pub const MAX_SLASH_BPS: u32 = BPS_DENOMINATOR;
//! [`resolve`]. The pure [`resolve`] function is untouched by the commit-reveal
//! addition; commit-reveal is an additive, opt-in API.

#![no_std]

/// Upper bound on configured sources (keeps the sort on a fixed stack array).
pub const MAX_SOURCES: usize = 16;

/// Basis-point denominator.
pub const BPS_DENOMINATOR: u32 = 10_000;

/// Largest accepted observation value; keeps `value * 10_000` within `i128`.
pub const MAX_VALUE: i128 = i128::MAX / BPS_DENOMINATOR as i128;

/// One reading from one feed provider, already normalized to the market's
/// fixed-point price units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation<S> {
    pub source: S,
    pub value: i128,
    pub observed_at: u64,
}

/// Per-market agreement requirements.
#[derive(Clone, Copy, Debug)]
pub struct QuorumConfig<'a, S> {
    /// Allowlist of independent feed providers.
    pub sources: &'a [S],
    /// Minimum number of fresh, mutually agreeing sources.
    pub min_agreeing: u32,
    /// Maximum observation age in seconds.
    pub max_age_secs: u64,
    /// Maximum deviation from the median, in basis points, to count as agreeing.
    pub max_deviation_bps: u32,
}

/// Successful quorum resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuorumOutcome {
    /// Resolved value (lower median of the agreeing set).
    pub value: i128,
    /// Number of sources that agreed.
    pub agreeing: u32,
    /// Observations discarded as stale (or from the future).
    pub stale: u32,
    /// Fresh observations discarded as outliers.
    pub outliers: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuorumError {
    /// Allowlist empty, too large, duplicated, or `min_agreeing` not a strict
    /// majority of at least 2.
    InvalidConfig,
    /// Observation from a source not in the allowlist.
    UnknownSource,
    /// More than one observation from the same source.
    DuplicateSource,
    /// Observation value is `<= 0` or above [`MAX_VALUE`].
    InvalidValue,
    /// Not enough fresh observations to reach quorum.
    InsufficientFreshSources { fresh: u32, required: u32 },
    /// Fresh observations disagree; not enough of them agree to reach quorum.
    InsufficientAgreement { agreeing: u32, required: u32 },
}

/// Objective, provable fault categories eligible for slashing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    /// Observation was stale or from the future.
    Stale,
    /// Fresh observation deviated beyond `max_deviation_bps` from the median.
    Outlier,
    /// Observation value was non-positive or above [`MAX_VALUE`].
    InvalidValue,
}

/// Re-verifiable evidence for a single fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence<S> {
    /// Resolution round identifier.
    pub round: u64,
    /// Faulting source.
    pub source: S,
    /// Observed value (may be invalid).
    pub value: i128,
    /// Observation timestamp.
    pub observed_at: u64,
    /// Resolution timestamp.
    pub resolved_at: u64,
    /// Objective fault category.
    pub kind: FaultKind,
}

/// State of a slash after appeal handling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlashStatus {
    /// Slash applied and not appealed.
    Final,
    /// Appeal opened; slash is pending review.
    PendingAppeal,
    /// Appeal upheld; slash stands.
    Upheld,
    /// Appeal overturned; bond restored.
    Overturned,
}

/// Record of a slash against a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlashRecord {
    pub round: u64,
    pub amount: i128,
    pub status: SlashStatus,
    pub slashed_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BondError {
    /// Bond amount must be `> 0` and `<= MAX_BOND` (and not overflow total).
    InvalidBond,
    /// Slash basis points must be `<= MAX_SLASH_BPS`.
    InvalidSlashBps,
    /// Source has no bond to slash.
    NoBond,
    /// Source was already slashed for this round.
    AlreadySlashed,
    /// No slash record exists for this source/round.
    NoSlash,
    /// Appeal window has elapsed.
    AppealWindowClosed,
    /// An appeal is already open or already resolved for this slash.
    AppealNotAllowed,
    /// Appeal resolution is not a valid transition.
    InvalidAppealResolution,
}

/// Opt-in bond ledger for quorum sources.
///
/// Tracks per-source bonds, slashes, and appeals. It is a pure data structure
/// with no storage; callers persist it. Unbonded sources (no entry) are never
/// slashed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BondLedger<S, const N: usize> {
    sources: [Option<S>; N],
    bonds: [i128; N],
    slashes: [Option<SlashRecord>; N],
    len: usize,
    total_bonded: i128,
    total_slashed: i128,
}

impl<S: PartialEq + Copy, const N: usize> BondLedger<S, N> {
    /// Create an empty ledger.
    pub const fn new() -> Self {
        Self {
            sources: [None; N],
            bonds: [0; N],
            slashes: [None; N],
            len: 0,
            total_bonded: 0,
            total_slashed: 0,
        }
    }

    fn index_of(&self, source: &S) -> Option<usize> {
        let mut i = 0;
        while i < self.len {
            if let Some(s) = &self.sources[i] {
                if s == source {
                    return Some(i);
                }
            }
            i += 1;
        }
        None
    }

    /// Post (add to) a bond for `source`. Returns the new bond amount.
    pub fn post_bond(&mut self, source: S, amount: i128) -> Result<i128, BondError> {
        if amount <= 0 || amount > MAX_BOND {
            return Err(BondError::InvalidBond);
        }
        let idx = match self.index_of(&source) {
            Some(i) => i,
            None => {
                if self.len >= N {
                    return Err(BondError::InvalidBond);
                }
                let i = self.len;
                self.sources[i] = Some(source);
                self.bonds[i] = 0;
                self.len += 1;
                i
            }
        };
        let new_bond = self.bonds[idx]
            .checked_add(amount)
            .ok_or(BondError::InvalidBond)?;
        if new_bond > MAX_BOND {
            return Err(BondError::InvalidBond);
        }
        let new_total = self
            .total_bonded
            .checked_add(amount)
            .ok_or(BondError::InvalidBond)?;
        self.bonds[idx] = new_bond;
        self.total_bonded = new_total;
        Ok(new_bond)
    }

    /// Current bond for `source` (0 if unbonded).
    pub fn bond_of(&self, source: &S) -> i128 {
        self.index_of(source).map(|i| self.bonds[i]).unwrap_or(0)
    }

    /// Whether `source` has an active (non-zero) bond.
    pub fn is_bonded(&self, source: &S) -> bool {
        self.bond_of(source) > 0
    }

    /// Total bonded across all sources.
    pub fn total_bonded(&self) -> i128 {
        self.total_bonded
    }

    /// Total slashed (final or pending) across all sources.
    pub fn total_slashed(&self) -> i128 {
        self.total_slashed
    }

    /// Apply a slash of `slash_bps` basis points to `source` for `round`.
    ///
    /// Only bonded sources can be slashed. Slashing is idempotent per
    /// `(round, source)`: a second slash for the same round is rejected.
    pub fn slash(
        &mut self,
        source: &S,
        round: u64,
        slash_bps: u32,
        now: u64,
    ) -> Result<i128, BondError> {
        if slash_bps > MAX_SLASH_BPS {
            return Err(BondError::InvalidSlashBps);
        }
        let idx = self.index_of(source).ok_or(BondError::NoBond)?;
        if self.bonds[idx] <= 0 {
            return Err(BondError::NoBond);
        }
        if let Some(rec) = &self.slashes[idx] {
            if rec.round == round {
                return Err(BondError::AlreadySlashed);
            }
        }
        let bond = self.bonds[idx];
        let raw = bond
            .checked_mul(slash_bps as i128)
            .ok_or(BondError::InvalidSlashBps)?
            / BPS_DENOMINATOR as i128;
        let amount = if raw > bond { bond } else { raw };
        self.bonds[idx] = bond - amount;
        self.total_bonded -= amount;
        self.total_slashed += amount;
        self.slashes[idx] = Some(SlashRecord {
            round,
            amount,
            status: SlashStatus::Final,
            slashed_at: now,
        });
        Ok(amount)
    }

    /// Open an appeal for a slash on `source` for `round`.
    pub fn open_appeal(&mut self, source: &S, round: u64, now: u64) -> Result<(), BondError> {
        let idx = self.index_of(source).ok_or(BondError::NoSlash)?;
        let rec = self.slashes[idx].as_mut().ok_or(BondError::NoSlash)?;
        if rec.round != round {
            return Err(BondError::NoSlash);
        }
        if rec.status != SlashStatus::Final {
            return Err(BondError::AppealNotAllowed);
        }
        if now.saturating_sub(rec.slashed_at) > APPEAL_WINDOW_SECS {
            return Err(BondError::AppealWindowClosed);
        }
        rec.status = SlashStatus::PendingAppeal;
        Ok(())
    }

    /// Resolve an open appeal. `uphold == true` keeps the slash; `false`
    /// overturns it and restores the bond.
    pub fn resolve_appeal(
        &mut self,
        source: &S,
        round: u64,
        uphold: bool,
    ) -> Result<(), BondError> {
        let idx = self.index_of(source).ok_or(BondError::NoSlash)?;
        let rec = self.slashes[idx].as_mut().ok_or(BondError::NoSlash)?;
        if rec.round != round {
            return Err(BondError::NoSlash);
        }
        if rec.status != SlashStatus::PendingAppeal {
            return Err(BondError::InvalidAppealResolution);
        }
        if uphold {
            rec.status = SlashStatus::Upheld;
        } else {
            let amount = rec.amount;
            rec.status = SlashStatus::Overturned;
            self.bonds[idx] += amount;
            self.total_bonded += amount;
            self.total_slashed -= amount;
        }
        Ok(())
    }

    /// Slash record for `source`, if any.
    pub fn slash_record(&self, source: &S) -> Option<SlashRecord> {
        self.index_of(source).and_then(|i| self.slashes[i])
    }
}

impl<S: PartialEq + Copy, const N: usize> Default for BondLedger<S, N> {
    fn default() -> Self {
        Self::new()
    }
}

/// Classify objective faults from a resolution attempt and return evidence.
///
/// Only faults provable from the inputs are reported; unbonded sources are
/// still reported as evidence but callers decide whether to slash them.
pub fn collect_faults<S: PartialEq + Copy>(
    config: &QuorumConfig<'_, S>,
    observations: &[Observation<S>],
    now: u64,
    round: u64,
) -> Result<([Option<Evidence<S>>; MAX_SOURCES], usize), QuorumError> {
    config.validate()?;
    let mut evidence: [Option<Evidence<S>>; MAX_SOURCES] = [None; MAX_SOURCES];
    let mut count = 0usize;

    let mut fresh = [0i128; MAX_SOURCES];
    let mut fresh_len = 0usize;

    for (i, obs) in observations.iter().enumerate() {
        if !config.sources.contains(&obs.source) {
            return Err(QuorumError::UnknownSource);
        }
        if observations[..i].iter().any(|o| o.source == obs.source) {
            return Err(QuorumError::DuplicateSource);
        }
        if obs.value <= 0 || obs.value > MAX_VALUE {
            evidence[count] = Some(Evidence {
                round,
                source: obs.source,
                value: obs.value,
                observed_at: obs.observed_at,
                resolved_at: now,
                kind: FaultKind::InvalidValue,
            });
            count += 1;
            continue;
        }
        let is_fresh = obs.observed_at <= now && now - obs.observed_at <= config.max_age_secs;
        if is_fresh {
            fresh[fresh_len] = obs.value;
            fresh_len += 1;
        } else {
            evidence[count] = Some(Evidence {
                round,
                source: obs.source,
                value: obs.value,
                observed_at: obs.observed_at,
                resolved_at: now,
                kind: FaultKind::Stale,
            });
            count += 1;
        }
    }

    if fresh_len > 0 {
        let fresh_slice = &mut fresh[..fresh_len];
        fresh_slice.sort_unstable();
        let median = lower_median(fresh_slice);
        for obs in observations.iter() {
            if obs.value <= 0 || obs.value > MAX_VALUE {
                continue;
            }
            let is_fresh = obs.observed_at <= now && now - obs.observed_at <= config.max_age_secs;
            if !is_fresh {
                continue;
            }
            let deviation = (obs.value - median).abs() * BPS_DENOMINATOR as i128;
            if deviation > config.max_deviation_bps as i128 * median {
                evidence[count] = Some(Evidence {
                    round,
                    source: obs.source,
                    value: obs.value,
                    observed_at: obs.observed_at,
                    resolved_at: now,
                    kind: FaultKind::Outlier,
                });
                count += 1;
            }
        }
    }

    Ok((evidence, count))
}

impl<S: PartialEq> QuorumConfig<'_, S> {
    /// Validate the configuration on its own (used at configuration time and
    /// again on every resolution).
    pub fn validate(&self) -> Result<(), QuorumError> {
        let n = self.sources.len();
        if n == 0 || n > MAX_SOURCES || self.max_deviation_bps > BPS_DENOMINATOR {
            return Err(QuorumError::InvalidConfig);
        }
        let min = self.min_agreeing as usize;
        if min < 2 || min > n || min * 2 <= n {
            return Err(QuorumError::InvalidConfig);
        }
        for (i, s) in self.sources.iter().enumerate() {
            if self.sources[..i].contains(s) {
                return Err(QuorumError::InvalidConfig);
            }
        }
        Ok(())
    }
}

/// Resolve a market value from independent observations at ledger time `now`.
pub fn resolve<S: PartialEq>(
    config: &QuorumConfig<'_, S>,
    observations: &[Observation<S>],
    now: u64,
) -> Result<QuorumOutcome, QuorumError> {
    config.validate()?;
    let required = config.min_agreeing;

    let mut fresh = [0i128; MAX_SOURCES];
    let mut fresh_len = 0usize;
    let mut stale = 0u32;

    for (i, obs) in observations.iter().enumerate() {
        if !config.sources.contains(&obs.source) {
            return Err(QuorumError::UnknownSource);
        }
        if observations[..i].iter().any(|o| o.source == obs.source) {
            return Err(QuorumError::DuplicateSource);
        }
        if obs.value <= 0 || obs.value > MAX_VALUE {
            return Err(QuorumError::InvalidValue);
        }
        let is_fresh = obs.observed_at <= now && now - obs.observed_at <= config.max_age_secs;
        if is_fresh {
            // Bounded: sources are unique and allowlisted, allowlist <= MAX_SOURCES.
            fresh[fresh_len] = obs.value;
            fresh_len += 1;
        } else {
            stale += 1;
        }
    }

    if (fresh_len as u32) < required {
        return Err(QuorumError::InsufficientFreshSources {
            fresh: fresh_len as u32,
            required,
        });
    }

    let fresh = &mut fresh[..fresh_len];
    fresh.sort_unstable();
    let median = lower_median(fresh);

    let mut agreeing = [0i128; MAX_SOURCES];
    let mut agreeing_len = 0usize;
    for &v in fresh.iter() {
        // Both sides fit in i128: values are capped at MAX_VALUE.
        let deviation = (v - median).abs() * BPS_DENOMINATOR as i128;
        if deviation <= config.max_deviation_bps as i128 * median {
            agreeing[agreeing_len] = v;
            agreeing_len += 1;
        }
    }

    if (agreeing_len as u32) < required {
        return Err(QuorumError::InsufficientAgreement {
            agreeing: agreeing_len as u32,
            required,
        });
    }

    // `fresh` was sorted, so `agreeing` is sorted too.
    Ok(QuorumOutcome {
        value: lower_median(&agreeing[..agreeing_len]),
        agreeing: agreeing_len as u32,
        stale,
        outliers: (fresh_len - agreeing_len) as u32,
    })
}

fn lower_median(sorted: &[i128]) -> i128 {
    sorted[(sorted.len() - 1) / 2]
}

/// Domain separator mixed into every commitment hash so commitments cannot be
/// replayed across markets or protocols.
pub const COMMIT_DOMAIN: &[u8] = b"oracle-quorum/commit-reveal/v1";

/// A single oracle's committed vote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Commitment {
    pub source: u32,
    /// `H(COMMIT_DOMAIN, market, source, outcome, salt)`.
    pub hash: [u8; 32],
}

/// A single oracle's revealed vote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reveal {
    pub source: u32,
    pub outcome: i128,
    pub salt: [u8; 32],
}

/// Deadlines for a commit-reveal vote, expressed in ledger time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoteSchedule {
    /// Commits are accepted while `now <= commit_deadline`.
    pub commit_deadline: u64,
    /// Reveals are accepted while `commit_deadline < now <= reveal_deadline`.
    pub reveal_deadline: u64,
}

impl VoteSchedule {
    /// Validate that the schedule is well formed (`commit_deadline < reveal_deadline`).
    pub fn validate(&self) -> Result<(), VoteError> {
        if self.commit_deadline >= self.reveal_deadline {
            return Err(VoteError::InvalidSchedule);
        }
        Ok(())
    }
}

/// Deterministic outcome of a commit-reveal vote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoteOutcome {
    /// Quorum of valid reveals was reached; `value` is the lower median of the
    /// revealed outcomes.
    Resolved { value: i128, revealed: u32 },
    /// Reveal deadline passed without reaching quorum; the market must escalate
    /// (e.g. to governance or a fallback oracle) instead of resolving.
    Escalate { revealed: u32, required: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoteError {
    /// `commit_deadline >= reveal_deadline`.
    InvalidSchedule,
    /// Commit submitted after `commit_deadline`.
    CommitPhaseClosed,
    /// Reveal submitted before the commit deadline (commit phase still open) or
    /// after `reveal_deadline`.
    RevealPhaseClosed,
    /// Source is not in the configured allowlist.
    UnknownSource,
    /// Source already committed.
    DuplicateCommit,
    /// Source already revealed.
    DuplicateReveal,
    /// Reveal does not hash back to the recorded commitment.
    CommitmentMismatch,
    /// Revealed outcome is `<= 0` or above [`MAX_VALUE`].
    InvalidOutcome,
    /// Reveal submitted for a source that never committed.
    NoCommitment,
}

/// Compute the commitment hash for `(market, source, outcome, salt)`.
///
/// Uses a simple, deterministic, dependency-free hash (FNV-1a 64-bit expanded
/// to 32 bytes via a fixed mixing schedule) so the crate stays `no_std` with no
/// external crypto dependency. Production deployments should swap this for a
/// collision-resistant hash (e.g. Keccak-256) behind the same signature.
pub fn commitment_hash(market: u64, source: u32, outcome: i128, salt: &[u8; 32]) -> [u8; 32] {
    let mut state: [u64; 4] = [
        0xcbf2_9ce4_8422_2325,
        0x9e37_79b9_7f4a_7c15,
        0xbf58_476d_1ce4_e5b9,
        0x94d0_49bb_1331_11eb,
    ];
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            for s in state.iter_mut() {
                *s ^= b as u64;
                *s = s.wrapping_mul(0x0000_0100_0000_01b3);
                *s = s.rotate_left(13);
            }
        }
    };
    mix(COMMIT_DOMAIN);
    mix(&market.to_le_bytes());
    mix(&source.to_le_bytes());
    mix(&outcome.to_le_bytes());
    mix(salt);
    let mut out = [0u8; 32];
    for (i, s) in state.iter().enumerate() {
        out[i * 8..(i + 1) * 8].copy_from_slice(&s.to_le_bytes());
    }
    out
}

/// Commit-reveal vote state for one market.
///
/// The state is intentionally a plain value type (no storage) so it can be
/// embedded in a contract's storage or driven by a test harness.
#[derive(Clone, Debug)]
pub struct CommitRevealVote<'a> {
    pub market: u64,
    pub config: QuorumConfig<'a, u32>,
    pub schedule: VoteSchedule,
    commitments: [Option<Commitment>; MAX_SOURCES],
    commitment_len: usize,
    reveals: [Option<Reveal>; MAX_SOURCES],
    reveal_len: usize,
}

impl<'a> CommitRevealVote<'a> {
    /// Create a new vote, validating the config and schedule.
    pub fn new(
        market: u64,
        config: QuorumConfig<'a, u32>,
        schedule: VoteSchedule,
    ) -> Result<Self, VoteError> {
        config.validate().map_err(|_| VoteError::InvalidSchedule)?;
        schedule.validate()?;
        Ok(Self {
            market,
            config,
            schedule,
            commitments: [None; MAX_SOURCES],
            commitment_len: 0,
            reveals: [None; MAX_SOURCES],
            reveal_len: 0,
        })
    }

    /// Number of commitments recorded so far.
    pub fn committed(&self) -> u32 {
        self.commitment_len as u32
    }

    /// Number of valid reveals recorded so far.
    pub fn revealed(&self) -> u32 {
        self.reveal_len as u32
    }

    /// Record a commitment. Rejects unknown sources, duplicates, and commits
    /// after `commit_deadline`.
    pub fn commit(&mut self, source: u32, hash: [u8; 32], now: u64) -> Result<(), VoteError> {
        if now > self.schedule.commit_deadline {
            return Err(VoteError::CommitPhaseClosed);
        }
        if !self.config.sources.contains(&source) {
            return Err(VoteError::UnknownSource);
        }
        if self.commitments[..self.commitment_len]
            .iter()
            .any(|c| c.map(|c| c.source) == Some(source))
        {
            return Err(VoteError::DuplicateCommit);
        }
        if self.commitment_len >= MAX_SOURCES {
            return Err(VoteError::DuplicateCommit);
        }
        self.commitments[self.commitment_len] = Some(Commitment { source, hash });
        self.commitment_len += 1;
        Ok(())
    }

    /// Record a reveal. Rejects reveals outside the reveal window, reveals for
    /// sources that never committed, duplicate reveals, mismatched commitments,
    /// and invalid outcomes.
    pub fn reveal(&mut self, reveal: Reveal, now: u64) -> Result<(), VoteError> {
        if now <= self.schedule.commit_deadline || now > self.schedule.reveal_deadline {
            return Err(VoteError::RevealPhaseClosed);
        }
        if !self.config.sources.contains(&reveal.source) {
            return Err(VoteError::UnknownSource);
        }
        let commitment = self.commitments[..self.commitment_len]
            .iter()
            .filter_map(|c| *c)
            .find(|c| c.source == reveal.source)
            .ok_or(VoteError::NoCommitment)?;
        if self.reveals[..self.reveal_len]
            .iter()
            .any(|r| r.map(|r| r.source) == Some(reveal.source))
        {
            return Err(VoteError::DuplicateReveal);
        }
        if reveal.outcome <= 0 || reveal.outcome > MAX_VALUE {
            return Err(VoteError::InvalidOutcome);
        }
        let expected = commitment_hash(
            self.market,
            reveal.source,
            reveal.outcome,
            &reveal.salt,
        );
        if expected != commitment.hash {
            return Err(VoteError::CommitmentMismatch);
        }
        if self.reveal_len >= MAX_SOURCES {
            return Err(VoteError::DuplicateReveal);
        }
        self.reveals[self.reveal_len] = Some(reveal);
        self.reveal_len += 1;
        Ok(())
    }

    /// Finalize the vote at `now`. Before `reveal_deadline` this returns
    /// `Err(VoteError::RevealPhaseClosed)` because the vote is still open.
    /// After the deadline it returns either `Resolved` (quorum reached) or
    /// `Escalate` (quorum missed — deterministic recovery path).
    pub fn finalize(&self, now: u64) -> Result<VoteOutcome, VoteError> {
        if now <= self.schedule.reveal_deadline {
            return Err(VoteError::RevealPhaseClosed);
        }
        let required = self.config.min_agreeing;
        let revealed = self.reveal_len as u32;
        if revealed < required {
            return Ok(VoteOutcome::Escalate {
                revealed,
                required,
            });
        }
        let mut values = [0i128; MAX_SOURCES];
        let mut len = 0usize;
        for r in self.reveals[..self.reveal_len].iter().flatten() {
            values[len] = r.outcome;
            len += 1;
        }
        let values = &mut values[..len];
        values.sort_unstable();
        let median = lower_median(values);
        // Count agreeing reveals within the configured deviation.
        let mut agreeing = 0u32;
        for &v in values.iter() {
            let deviation = (v - median).abs() * BPS_DENOMINATOR as i128;
            if deviation <= self.config.max_deviation_bps as i128 * median {
                agreeing += 1;
            }
        }
        if agreeing < required {
            return Ok(VoteOutcome::Escalate {
                revealed: agreeing,
                required,
            });
        }
        Ok(VoteOutcome::Resolved {
            value: median,
            revealed: agreeing,
        })
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    const NOW: u64 = 1_000_000;
    const PRICE: i128 = 500_000_000_000; // 50_000 with 7 decimals

    /// A mock feed provider: reports a fixed price observed `lag` seconds ago.
    #[derive(Clone, Copy)]
    struct MockFeed {
        id: u32,
        price: i128,
        lag: u64,
    }

    impl MockFeed {
        fn honest(id: u32) -> Self {
            Self {
                id,
                price: PRICE,
                lag: 10,
            }
        }
        fn priced(id: u32, price: i128) -> Self {
            Self {
                price,
                ..Self::honest(id)
            }
        }
        fn lagging(id: u32, lag: u64) -> Self {
            Self {
                lag,
                ..Self::honest(id)
            }
        }
        fn observe(&self, now: u64) -> Observation<u32> {
            Observation {
                source: self.id,
                value: self.price,
                observed_at: now - self.lag,
            }
        }
    }

    fn observe_all(feeds: &[MockFeed]) -> Vec<Observation<u32>> {
        feeds.iter().map(|f| f.observe(NOW)).collect()
    }

    fn config(sources: &[u32], min_agreeing: u32) -> QuorumConfig<'_, u32> {
        QuorumConfig {
            sources,
            min_agreeing,
            max_age_secs: 60,
            max_deviation_bps: 100, // 1%
        }
    }

    const SOURCES: [u32; 3] = [1, 2, 3];

    #[test]
    fn all_sources_agree_resolves_to_median() {
        let feeds = [
            MockFeed::priced(1, PRICE - 10),
            MockFeed::honest(2),
            MockFeed::priced(3, PRICE + 10),
        ];
        let out = resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW).unwrap();
        assert_eq!(out.value, PRICE);
        assert_eq!((out.agreeing, out.stale, out.outliers), (3, 0, 0));
    }

    #[test]
    fn single_outlier_cannot_determine_result() {
        for outlier_price in [1, PRICE / 2, PRICE * 2, MAX_VALUE] {
            let feeds = [
                MockFeed::honest(1),
                MockFeed::priced(2, PRICE + 5),
                MockFeed::priced(3, outlier_price),
            ];
            let out = resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW).unwrap();
            assert_eq!(out.value, PRICE, "outlier {outlier_price} moved the result");
            assert_eq!((out.agreeing, out.outliers), (2, 1));
        }
    }

    #[test]
    fn single_stale_source_is_ignored() {
        let feeds = [
            MockFeed::honest(1),
            MockFeed::honest(2),
            MockFeed {
                lag: 61,
                ..MockFeed::priced(3, PRICE * 3)
            },
        ];
        let out = resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW).unwrap();
        assert_eq!(out.value, PRICE);
        assert_eq!((out.agreeing, out.stale), (2, 1));
    }

    #[test]
    fn freshness_boundary_is_inclusive() {
        let feeds = [MockFeed::lagging(1, 60), MockFeed::lagging(2, 60)];
        let out = resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW).unwrap();
        assert_eq!(out.agreeing, 2);
    }

    #[test]
    fn future_observation_is_treated_as_stale() {
        let mut obs = observe_all(&[MockFeed::honest(1), MockFeed::honest(2)]);
        obs[1].observed_at = NOW + 1;
        assert_eq!(
            resolve(&config(&SOURCES, 2), &obs, NOW),
            Err(QuorumError::InsufficientFreshSources {
                fresh: 1,
                required: 2
            })
        );
    }

    #[test]
    fn lone_fresh_source_cannot_resolve() {
        let feeds = [
            MockFeed::honest(1),
            MockFeed::lagging(2, 600),
            MockFeed::lagging(3, 600),
        ];
        assert_eq!(
            resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW),
            Err(QuorumError::InsufficientFreshSources {
                fresh: 1,
                required: 2
            })
        );
    }

    #[test]
    fn insufficient_quorum_when_sources_missing() {
        assert_eq!(
            resolve(&config(&SOURCES, 2), &[], NOW),
            Err(QuorumError::InsufficientFreshSources {
                fresh: 0,
                required: 2
            })
        );
        let five = [1, 2, 3, 4, 5];
        let feeds = [MockFeed::honest(1), MockFeed::honest(2)];
        assert_eq!(
            resolve(&config(&five, 3), &observe_all(&feeds), NOW),
            Err(QuorumError::InsufficientFreshSources {
                fresh: 2,
                required: 3
            })
        );
    }

    #[test]
    fn total_disagreement_does_not_resolve() {
        let feeds = [
            MockFeed::priced(1, PRICE),
            MockFeed::priced(2, PRICE * 2),
            MockFeed::priced(3, PRICE * 4),
        ];
        assert_eq!(
            resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW),
            Err(QuorumError::InsufficientAgreement {
                agreeing: 1,
                required: 2
            })
        );
    }

    #[test]
    fn split_clusters_below_quorum_do_not_resolve() {
        // 5 sources, quorum 3: a 2-vs-2 split plus one stale source.
        let five = [1, 2, 3, 4, 5];
        let feeds = [
            MockFeed::honest(1),
            MockFeed::honest(2),
            MockFeed::priced(3, PRICE * 2),
            MockFeed::priced(4, PRICE * 2),
            MockFeed::lagging(5, 3600),
        ];
        assert_eq!(
            resolve(&config(&five, 3), &observe_all(&feeds), NOW),
            Err(QuorumError::InsufficientAgreement {
                agreeing: 2,
                required: 3
            })
        );
    }

    #[test]
    fn deviation_boundary_is_inclusive() {
        // 1% of PRICE is exactly on the boundary; one unit beyond is an outlier.
        let on_edge = PRICE + PRICE / 100;
        let feeds = [
            MockFeed::priced(1, on_edge),
            MockFeed::honest(2),
            MockFeed::priced(3, on_edge + 1),
        ];
        // Sorted: [PRICE, on_edge, on_edge + 1] → median on_edge; all within 1%.
        let out = resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW).unwrap();
        assert_eq!(out.agreeing, 3);

        let feeds = [
            MockFeed::honest(1),
            MockFeed::honest(2),
            MockFeed::priced(3, on_edge + 1),
        ];
        let out = resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW).unwrap();
        assert_eq!((out.value, out.outliers), (PRICE, 1));
    }

    #[test]
    fn source_identity_is_enforced() {
        let unknown = [MockFeed::honest(1), MockFeed::honest(9)];
        assert_eq!(
            resolve(&config(&SOURCES, 2), &observe_all(&unknown), NOW),
            Err(QuorumError::UnknownSource)
        );
        // One provider submitting twice must not count as two votes.
        let dup = [MockFeed::honest(1), MockFeed::honest(1)];
        assert_eq!(
            resolve(&config(&SOURCES, 2), &observe_all(&dup), NOW),
            Err(QuorumError::DuplicateSource)
        );
    }

    #[test]
    fn invalid_values_are_rejected() {
        for bad in [0, -1, MAX_VALUE + 1] {
            let feeds = [MockFeed::honest(1), MockFeed::priced(2, bad)];
            assert_eq!(
                resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW),
                Err(QuorumError::InvalidValue)
            );
        }
    }

    #[test]
    fn config_requires_strict_majority_of_at_least_two() {
        assert_eq!(
            config(&SOURCES, 1).validate(),
            Err(QuorumError::InvalidConfig)
        );
        assert_eq!(
            config(&SOURCES, 4).validate(),
            Err(QuorumError::InvalidConfig)
        );
        assert_eq!(
            config(&[1, 2, 3, 4], 2).validate(),
            Err(QuorumError::InvalidConfig)
        );
        assert_eq!(
            config(&[1, 1, 2], 2).validate(),
            Err(QuorumError::InvalidConfig)
        );
        assert_eq!(config(&[], 0).validate(), Err(QuorumError::InvalidConfig));
        let too_many = [0u32; MAX_SOURCES + 1];
        assert_eq!(
            config(&too_many, 9).validate(),
            Err(QuorumError::InvalidConfig)
        );
        assert_eq!(config(&SOURCES, 2).validate(), Ok(()));
        assert_eq!(config(&[1, 2, 3, 4], 3).validate(), Ok(()));
    }

    #[test]
    fn resolution_is_independent_of_observation_order() {
        let feeds = [
            MockFeed::priced(1, PRICE + 3),
            MockFeed::priced(2, PRICE - 7),
            MockFeed::priced(3, PRICE * 9),
        ];
        let mut obs = observe_all(&feeds);
        let expected = resolve(&config(&SOURCES, 2), &obs, NOW).unwrap();
        obs.reverse();
        assert_eq!(resolve(&config(&SOURCES, 2), &obs, NOW).unwrap(), expected);
        obs.swap(0, 1);
        assert_eq!(resolve(&config(&SOURCES, 2), &obs, NOW).unwrap(), expected);
    }

    // ---- Bonded participation and slashing economics (#404) ----

    #[test]
    fn unbonded_configuration_is_unaffected() {
        // No bonds posted: resolution behaves exactly as before.
        let ledger: BondLedger<u32, 4> = BondLedger::new();
        assert!(!ledger.is_bonded(&1));
        assert_eq!(ledger.total_bonded(), 0);
        assert_eq!(ledger.total_slashed(), 0);
        let feeds = [MockFeed::honest(1), MockFeed::honest(2)];
        let out = resolve(&config(&SOURCES, 2), &observe_all(&feeds), NOW).unwrap();
        assert_eq!(out.value, PRICE);
    }

    #[test]
    fn bond_posting_is_additive_and_bounded() {
        let mut ledger: BondLedger<u32, 4> = BondLedger::new();
        assert_eq!(ledger.post_bond(1, 100), Ok(100));
        assert_eq!(ledger.post_bond(1, 50), Ok(150));
        assert_eq!(ledger.bond_of(&1), 150);
        assert_eq!(ledger.total_bonded(), 150);
        assert_eq!(ledger.post_bond(2, 0), Err(BondError::InvalidBond));
        assert_eq!(ledger.post_bond(2, -5), Err(BondError::InvalidBond));
        assert_eq!(
            ledger.post_bond(2, MAX_BOND + 1),
            Err(BondError::InvalidBond)
        );
        // Overflowing the per-source cap is rejected.
        assert_eq!(ledger.post_bond(1, MAX_BOND), Err(BondError::InvalidBond));
    }

    #[test]
    fn slashing_reduces_bond_and_preserves_accounting() {
        let mut ledger: BondLedger<u32, 4> = BondLedger::new();
        ledger.post_bond(1, 1_000).unwrap();
        ledger.post_bond(2, 2_000).unwrap();
        let slashed = ledger.slash(&1, 1, 500, NOW).unwrap(); // 5%
        assert_eq!(slashed, 50);
        assert_eq!(ledger.bond_of(&1), 950);
        assert_eq!(ledger.total_bonded(), 2_950);
        assert_eq!(ledger.total_slashed(), 50);
        // Invariant: total_bonded + total_slashed == initial total.
        assert_eq!(ledger.total_bonded() + ledger.total_slashed(), 3_000);
    }

    #[test]
    fn slash_is_idempotent_per_round() {
        let mut ledger: BondLedger<u32, 4> = BondLedger::new();
        ledger.post_bond(1, 1_000).unwrap();
        ledger.slash(&1, 7, 100, NOW).unwrap();
        assert_eq!(ledger.slash(&1, 7, 100, NOW), Err(BondError::AlreadySlashed));
        // A different round is allowed.
        assert!(ledger.slash(&1, 8, 100, NOW).is_ok());
    }

    #[test]
    fn unbonded_source_cannot_be_slashed() {
        let mut ledger: BondLedger<u32, 4> = BondLedger::new();
        assert_eq!(ledger.slash(&1, 1, 100, NOW), Err(BondError::NoBond));
        assert_eq!(ledger.total_slashed(), 0);
    }

    #[test]
    fn slash_is_capped_at_remaining_bond() {
        let mut ledger: BondLedger<u32, 4> = BondLedger::new();
        ledger.post_bond(1, 100).unwrap();
        let slashed = ledger.slash(&1, 1, MAX_SLASH_BPS, NOW).unwrap();
        assert_eq!(slashed, 100);
        assert_eq!(ledger.bond_of(&1), 0);
        assert_eq!(ledger.total_bonded(), 0);
        assert_eq!(ledger.total_slashed(), 100);
        assert_eq!(ledger.slash(&1, 2, 100, NOW), Err(BondError::NoBond));
    }

    #[test]
    fn invalid_slash_bps_rejected() {
        let mut ledger: BondLedger<u32, 4> = BondLedger::new();
        ledger.post_bond(1, 1_000).unwrap();
        assert_eq!(
            ledger.slash(&1, 1, MAX_SLASH_BPS + 1, NOW),
            Err(BondError::InvalidSlashBps)
        );
    }

    #[test]
    fn appeal_uphold_keeps_slash() {
        let mut ledger: BondLedger<u32, 4> = BondLedger::new();
        ledger.post_bond(1, 1_000).unwrap();
        ledger.slash(&1, 1, 100, NOW).unwrap();
        ledger.open_appeal(&1, 1, NOW + 10).unwrap();
        assert_eq!(
            ledger.slash_record(&1).unwrap().status,
            SlashStatus::PendingAppeal
        );
        ledger.resolve_appeal(&1, 1, true).unwrap();
        assert_eq!(ledger.slash_record(&1).unwrap().status, SlashStatus::Upheld);
        assert_eq!(ledger.bond_of(&1), 990);
        assert_eq!(ledger.total_slashed(), 10);
    }

    #[test]
    fn appeal_overturn_restores_bond() {
        let mut ledger: BondLedger<u32, 4> = BondLedger::new();
        ledger.post_bond(1, 1_000).unwrap();
        ledger.slash(&1, 1, 100, NOW).unwrap();
        ledger.open_appeal(&1, 1, NOW + 10).unwrap();
        ledger.resolve_appeal(&1, 1, false).unwrap();
        assert_eq!(
            ledger.slash_record(&1).unwrap().status,
            SlashStatus::Overturned
        );
        assert_eq!(ledger.bond_of(&1), 1_000);
        assert_eq!(ledger.total_bonded(), 1_000);
        assert_eq!(ledger.total_slashed(), 0);
    }

    #[test]
    fn appeal_window_and_state_transitions_enforced() {
        let mut ledger: BondLedger<u32, 4> = BondLedger::new();
        ledger.post_bond(1, 1_000).unwrap();
        ledger.slash(&1, 1, 100, NOW).unwrap();
        // Outside the window.
        assert_eq!(
            ledger.open_appeal(&1, 1, NOW + APPEAL_WINDOW_SECS + 1),
            Err(BondError::AppealWindowClosed)
        );
        ledger.open_appeal(&1, 1, NOW + APPEAL_WINDOW_SECS).unwrap();
        // Cannot open twice.
        assert_eq!(
            ledger.open_appeal(&1, 1, NOW + 1),
            Err(BondError::AppealNotAllowed)
        );
        ledger.resolve_appeal(&1, 1, true).unwrap();
        // Cannot resolve twice.
        assert_eq!(
            ledger.resolve_appeal(&1, 1, true),
            Err(BondError::InvalidAppealResolution)
    // ---- Commit-reveal voting tests (issue #408) ----

    const MARKET: u64 = 42;
    const COMMIT_DEADLINE: u64 = 1_000;
    const REVEAL_DEADLINE: u64 = 2_000;

    fn schedule() -> VoteSchedule {
        VoteSchedule {
            commit_deadline: COMMIT_DEADLINE,
            reveal_deadline: REVEAL_DEADLINE,
        }
    }

    fn salt(n: u8) -> [u8; 32] {
        [n; 32]
    }

    fn make_vote() -> CommitRevealVote<'static> {
        CommitRevealVote::new(MARKET, config(&SOURCES, 2), schedule()).unwrap()
    }

    fn commit_for(vote: &mut CommitRevealVote<'_>, source: u32, outcome: i128, s: u8, now: u64) {
        let hash = commitment_hash(MARKET, source, outcome, &salt(s));
        vote.commit(source, hash, now).unwrap();
    }

    #[test]
    fn commit_reveal_happy_path_resolves() {
        let mut vote = make_vote();
        commit_for(&mut vote, 1, PRICE, 1, 100);
        commit_for(&mut vote, 2, PRICE + 5, 2, 200);
        commit_for(&mut vote, 3, PRICE - 5, 3, 300);
        assert_eq!(vote.committed(), 3);
        assert_eq!(vote.revealed(), 0);

        vote.reveal(
            Reveal {
                source: 1,
                outcome: PRICE,
                salt: salt(1),
            },
            1_500,
        )
        .unwrap();
        vote.reveal(
            Reveal {
                source: 2,
                outcome: PRICE + 5,
                salt: salt(2),
            },
            1_600,
        )
        .unwrap();
        vote.reveal(
            Reveal {
                source: 3,
                outcome: PRICE - 5,
                salt: salt(3),
            },
            1_700,
        )
        .unwrap();
        assert_eq!(vote.revealed(), 3);

        let out = vote.finalize(REVEAL_DEADLINE + 1).unwrap();
        assert_eq!(
            out,
            VoteOutcome::Resolved {
                value: PRICE,
                revealed: 3
            }
        );
    }

    #[test]
    fn commit_after_deadline_is_rejected() {
        let mut vote = make_vote();
        let hash = commitment_hash(MARKET, 1, PRICE, &salt(1));
        assert_eq!(
            vote.commit(1, hash, COMMIT_DEADLINE + 1),
            Err(VoteError::CommitPhaseClosed)
        );
        // Exactly on the deadline is still accepted.
        assert_eq!(vote.commit(1, hash, COMMIT_DEADLINE), Ok(()));
    }

    #[test]
    fn reveal_outside_window_is_rejected() {
        let mut vote = make_vote();
        commit_for(&mut vote, 1, PRICE, 1, 100);
        let r = Reveal {
            source: 1,
            outcome: PRICE,
            salt: salt(1),
        };
        // Still in commit phase.
        assert_eq!(
            vote.reveal(r, COMMIT_DEADLINE),
            Err(VoteError::RevealPhaseClosed)
        );
        // After reveal deadline.
        assert_eq!(
            vote.reveal(r, REVEAL_DEADLINE + 1),
            Err(VoteError::RevealPhaseClosed)
        );
        // Exactly on reveal deadline is accepted.
        assert_eq!(vote.reveal(r, REVEAL_DEADLINE), Ok(()));
    }

    #[test]
    fn duplicate_commit_and_reveal_are_rejected() {
        let mut vote = make_vote();
        commit_for(&mut vote, 1, PRICE, 1, 100);
        let hash = commitment_hash(MARKET, 1, PRICE, &salt(1));
        assert_eq!(
            vote.commit(1, hash, 200),
            Err(VoteError::DuplicateCommit)
        );
        vote.reveal(
            Reveal {
                source: 1,
                outcome: PRICE,
                salt: salt(1),
            },
            1_500,
        )
        .unwrap();
        assert_eq!(
            vote.reveal(
                Reveal {
                    source: 1,
                    outcome: PRICE,
                    salt: salt(1),
                },
                1_600
            ),
            Err(VoteError::DuplicateReveal)
        );
    }

    #[test]
    fn unknown_source_and_uncommitted_reveal_are_rejected() {
        let mut vote = make_vote();
        let hash = commitment_hash(MARKET, 9, PRICE, &salt(1));
        assert_eq!(vote.commit(9, hash, 100), Err(VoteError::UnknownSource));
        assert_eq!(
            vote.reveal(
                Reveal {
                    source: 2,
                    outcome: PRICE,
                    salt: salt(2),
                },
                1_500
            ),
            Err(VoteError::NoCommitment)
        );
    }

    #[test]
    fn mismatched_commitment_is_rejected() {
        let mut vote = make_vote();
        commit_for(&mut vote, 1, PRICE, 1, 100);
        // Wrong outcome.
        assert_eq!(
            vote.reveal(
                Reveal {
                    source: 1,
                    outcome: PRICE + 1,
                    salt: salt(1),
                },
                1_500
            ),
            Err(VoteError::CommitmentMismatch)
        );
        // Wrong salt.
        assert_eq!(
            vote.reveal(
                Reveal {
                    source: 1,
                    outcome: PRICE,
                    salt: salt(2),
                },
                1_500
            ),
            Err(VoteError::CommitmentMismatch)
        );
        // Correct reveal still works after rejected attempts.
        assert_eq!(
            vote.reveal(
                Reveal {
                    source: 1,
                    outcome: PRICE,
                    salt: salt(1),
                },
                1_500
            ),
            Ok(())
        );
    }

    #[test]
    fn fault_evidence_is_objective() {
        let feeds = [
            MockFeed::honest(1),
            MockFeed::honest(2),
            MockFeed::priced(3, PRICE * 5), // outlier
            MockFeed::lagging(4, 600),      // stale
        ];
        let four = [1, 2, 3, 4];
        let (evidence, count) =
            collect_faults(&config(&four, 2), &observe_all(&feeds), NOW, 42).unwrap();
        assert_eq!(count, 2);
        let mut kinds = Vec::new();
        for e in evidence.iter().take(count) {
            let e = e.unwrap();
            assert_eq!(e.round, 42);
            assert_eq!(e.resolved_at, NOW);
            kinds.push((e.source, e.kind));
        }
        assert!(kinds.contains(&(3, FaultKind::Outlier)));
        assert!(kinds.contains(&(4, FaultKind::Stale)));
    }

    #[test]
    fn invalid_value_fault_is_recorded() {
        let feeds = [MockFeed::honest(1), MockFeed::priced(2, -1)];
        let (evidence, count) =
            collect_faults(&config(&SOURCES, 2), &observe_all(&feeds), NOW, 1).unwrap();
        assert_eq!(count, 1);
        let e = evidence[0].unwrap();
        assert_eq!(e.source, 2);
        assert_eq!(e.kind, FaultKind::InvalidValue);
    }

    #[test]
    fn honest_sources_produce_no_faults() {
        let feeds = [MockFeed::honest(1), MockFeed::honest(2), MockFeed::honest(3)];
        let (_, count) = collect_faults(&config(&SOURCES, 2), &observe_all(&feeds), NOW, 1).unwrap();
        assert_eq!(count, 0);
    fn invalid_outcome_is_rejected() {
        let mut vote = make_vote();
        for bad in [0i128, -1, MAX_VALUE + 1] {
            let hash = commitment_hash(MARKET, 1, bad, &salt(1));
            // Commit accepts any hash; validation happens at reveal.
            let mut v = make_vote();
            v.commit(1, hash, 100).unwrap();
            assert_eq!(
                v.reveal(
                    Reveal {
                        source: 1,
                        outcome: bad,
                        salt: salt(1),
                    },
                    1_500
                ),
                Err(VoteError::InvalidOutcome)
            );
        }
        // Sanity: the shared vote is untouched.
        commit_for(&mut vote, 1, PRICE, 1, 100);
        assert_eq!(vote.committed(), 1);
    }

    #[test]
    fn missed_reveal_quorum_escalates() {
        let mut vote = make_vote();
        // All three commit, only one reveals.
        commit_for(&mut vote, 1, PRICE, 1, 100);
        commit_for(&mut vote, 2, PRICE, 2, 200);
        commit_for(&mut vote, 3, PRICE, 3, 300);
        vote.reveal(
            Reveal {
                source: 1,
                outcome: PRICE,
                salt: salt(1),
            },
            1_500,
        )
        .unwrap();
        // Before deadline, finalize is not allowed.
        assert_eq!(
            vote.finalize(REVEAL_DEADLINE),
            Err(VoteError::RevealPhaseClosed)
        );
        // After deadline, quorum missed -> deterministic escalation.
        assert_eq!(
            vote.finalize(REVEAL_DEADLINE + 1),
            Ok(VoteOutcome::Escalate {
                revealed: 1,
                required: 2
            })
        );
    }

    #[test]
    fn disagreeing_reveals_escalate() {
        let mut vote = make_vote();
        commit_for(&mut vote, 1, PRICE, 1, 100);
        commit_for(&mut vote, 2, PRICE * 2, 2, 200);
        commit_for(&mut vote, 3, PRICE * 4, 3, 300);
        vote.reveal(
            Reveal {
                source: 1,
                outcome: PRICE,
                salt: salt(1),
            },
            1_500,
        )
        .unwrap();
        vote.reveal(
            Reveal {
                source: 2,
                outcome: PRICE * 2,
                salt: salt(2),
            },
            1_600,
        )
        .unwrap();
        vote.reveal(
            Reveal {
                source: 3,
                outcome: PRICE * 4,
                salt: salt(3),
            },
            1_700,
        )
        .unwrap();
        assert_eq!(
            vote.finalize(REVEAL_DEADLINE + 1),
            Ok(VoteOutcome::Escalate {
                revealed: 1,
                required: 2
            })
        );
    }

    #[test]
    fn invalid_schedule_is_rejected() {
        let bad = VoteSchedule {
            commit_deadline: 2_000,
            reveal_deadline: 1_000,
        };
        assert_eq!(bad.validate(), Err(VoteError::InvalidSchedule));
        let equal = VoteSchedule {
            commit_deadline: 1_000,
            reveal_deadline: 1_000,
        };
        assert_eq!(equal.validate(), Err(VoteError::InvalidSchedule));
        assert_eq!(
            CommitRevealVote::new(MARKET, config(&SOURCES, 2), bad).err(),
            Some(VoteError::InvalidSchedule)
        );
    }

    #[test]
    fn commitment_hash_is_deterministic_and_domain_separated() {
        let a = commitment_hash(MARKET, 1, PRICE, &salt(1));
        let b = commitment_hash(MARKET, 1, PRICE, &salt(1));
        assert_eq!(a, b);
        // Different market, source, outcome, or salt all produce different hashes.
        assert_ne!(a, commitment_hash(MARKET + 1, 1, PRICE, &salt(1)));
        assert_ne!(a, commitment_hash(MARKET, 2, PRICE, &salt(1)));
        assert_ne!(a, commitment_hash(MARKET, 1, PRICE + 1, &salt(1)));
        assert_ne!(a, commitment_hash(MARKET, 1, PRICE, &salt(2)));
    }
}
