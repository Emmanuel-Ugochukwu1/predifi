//! Field-level freshness metadata for API read models (#428).
//!
//! Every indexed field reports the source checkpoint (ledger) it was derived
//! from and its age, judged against a per-field bound. Missing checkpoints and
//! an unavailable chain are explicit states, never silently "fresh".

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    /// Within its bound.
    Fresh,
    /// Older than its bound but the chain tip is known (indexer lag).
    Stale,
    /// No checkpoint recorded for this field.
    Unknown,
    /// Chain tip unavailable; age cannot be established.
    ChainUnavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldMeta {
    pub checkpoint_ledger: Option<u64>,
    /// Ledgers behind the chain tip (`None` when not computable).
    pub age_ledgers: Option<u64>,
    pub max_age_ledgers: u64,
    pub status: Freshness,
}

/// Evaluate one field. `tip` is `None` when the chain is unreachable.
pub fn evaluate(checkpoint: Option<u64>, tip: Option<u64>, max_age_ledgers: u64) -> FieldMeta {
    let (age, status) = match (checkpoint, tip) {
        (None, _) => (None, Freshness::Unknown),
        (Some(_), None) => (None, Freshness::ChainUnavailable),
        (Some(c), Some(t)) => {
            // A checkpoint ahead of the tip (clock/reorg skew) counts as age 0.
            let age = t.saturating_sub(c);
            let s = if age <= max_age_ledgers { Freshness::Fresh } else { Freshness::Stale };
            (Some(age), s)
        }
    };
    FieldMeta { checkpoint_ledger: checkpoint, age_ledgers: age, max_age_ledgers, status }
}

/// Per-field bounds for pool read models.
pub const FIELD_BOUNDS: &[(&str, u64)] = &[
    ("total_stake", 5),
    ("state", 5),
    ("odds", 10),
    ("participant_count", 30),
    ("result", 5),
];

pub fn bound_for(field: &str) -> Option<u64> {
    FIELD_BOUNDS.iter().find(|(f, _)| *f == field).map(|(_, b)| *b)
}

/// Worst status across fields (Fresh < Stale < Unknown < ChainUnavailable).
pub fn overall(metas: &[FieldMeta]) -> Freshness {
    let rank = |f: Freshness| match f {
        Freshness::Fresh => 0,
        Freshness::Stale => 1,
        Freshness::Unknown => 2,
        Freshness::ChainUnavailable => 3,
    };
    metas
        .iter()
        .map(|m| m.status)
        .max_by_key(|s| rank(*s))
        .unwrap_or(Freshness::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_within_bound_inclusive() {
        let m = evaluate(Some(95), Some(100), 5);
        assert_eq!((m.age_ledgers, m.status), (Some(5), Freshness::Fresh));
    }

    #[test]
    fn lag_beyond_bound_is_stale() {
        let m = evaluate(Some(90), Some(100), 5);
        assert_eq!((m.age_ledgers, m.status), (Some(10), Freshness::Stale));
    }

    #[test]
    fn missing_checkpoint_is_unknown_even_if_chain_down() {
        assert_eq!(evaluate(None, Some(100), 5).status, Freshness::Unknown);
        assert_eq!(evaluate(None, None, 5).status, Freshness::Unknown);
    }

    #[test]
    fn chain_unavailable_is_explicit_not_fresh() {
        let m = evaluate(Some(100), None, 5);
        assert_eq!((m.age_ledgers, m.status, m.checkpoint_ledger), (None, Freshness::ChainUnavailable, Some(100)));
    }

    #[test]
    fn checkpoint_ahead_of_tip_does_not_underflow() {
        assert_eq!(evaluate(Some(105), Some(100), 5).age_ledgers, Some(0));
    }

    #[test]
    fn per_field_bounds_differ() {
        assert_eq!(bound_for("odds"), Some(10));
        assert_eq!(bound_for("nope"), None);
        let a = evaluate(Some(90), Some(100), bound_for("odds").unwrap());
        let b = evaluate(Some(90), Some(100), bound_for("total_stake").unwrap());
        assert_eq!((a.status, b.status), (Freshness::Fresh, Freshness::Stale));
    }

    #[test]
    fn overall_is_worst_field() {
        let f = evaluate(Some(100), Some(100), 5);
        let s = evaluate(Some(1), Some(100), 5);
        let u = evaluate(None, Some(100), 5);
        assert_eq!(overall(&[f, s]), Freshness::Stale);
        assert_eq!(overall(&[f, s, u]), Freshness::Unknown);
        assert_eq!(overall(&[f]), Freshness::Fresh);
        assert_eq!(overall(&[]), Freshness::Unknown);
    }
}
