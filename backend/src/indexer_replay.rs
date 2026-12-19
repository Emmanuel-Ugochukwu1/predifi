//! Bounded full-range event replay (#435).
//!
//! A replay re-projects a selected ledger range into an *isolated* projection
//! (never the live one), in rate-limited batches, with a checkpoint after each
//! batch so an interrupted run resumes instead of restarting. `dry_run`
//! computes the summary without touching any projection. Promotion is
//! idempotent: promoting the same completed run twice is a no-op.

pub const MAX_RANGE_LEDGERS: u64 = 1_000_000;
pub const MAX_BATCH: u64 = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayPlan {
    pub from: u64,
    pub to: u64, // inclusive
    pub batch: u64,
    /// Max batches started per second window (rate limit).
    pub batches_per_sec: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayError {
    EmptyRange,
    RangeTooLarge,
    InvalidBatch,
    InvalidRate,
    NotComplete,
    CheckpointOutOfRange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DryRunSummary {
    pub ledgers: u64,
    pub batches: u64,
    /// Lower bound on wall-clock seconds implied by the rate limit.
    pub min_duration_secs: u64,
}

impl ReplayPlan {
    pub fn validate(&self) -> Result<(), ReplayError> {
        if self.from > self.to {
            return Err(ReplayError::EmptyRange);
        }
        if self.to - self.from + 1 > MAX_RANGE_LEDGERS {
            return Err(ReplayError::RangeTooLarge);
        }
        if self.batch == 0 || self.batch > MAX_BATCH {
            return Err(ReplayError::InvalidBatch);
        }
        if self.batches_per_sec == 0 {
            return Err(ReplayError::InvalidRate);
        }
        Ok(())
    }

    /// Dry run: no state is created or modified.
    pub fn dry_run(&self) -> Result<DryRunSummary, ReplayError> {
        self.validate()?;
        let ledgers = self.to - self.from + 1;
        let batches = ledgers.div_ceil(self.batch);
        Ok(DryRunSummary {
            ledgers,
            batches,
            min_duration_secs: batches.div_ceil(u64::from(self.batches_per_sec)),
        })
    }
}

/// Mutable replay state: only the checkpoint and promotion flag persist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayRun {
    plan: ReplayPlan,
    /// Next ledger to process (everything below is projected).
    next: u64,
    promoted: bool,
}

impl ReplayRun {
    pub fn start(plan: ReplayPlan) -> Result<Self, ReplayError> {
        plan.validate()?;
        let next = plan.from;
        Ok(Self { plan, next, promoted: false })
    }

    /// Resume from a persisted checkpoint (next ledger to process).
    pub fn resume(plan: ReplayPlan, checkpoint: u64) -> Result<Self, ReplayError> {
        plan.validate()?;
        if checkpoint < plan.from || checkpoint > plan.to + 1 {
            return Err(ReplayError::CheckpointOutOfRange);
        }
        Ok(Self { plan, next: checkpoint, promoted: false })
    }

    pub fn checkpoint(&self) -> u64 {
        self.next
    }

    pub fn is_complete(&self) -> bool {
        self.next > self.plan.to
    }

    /// Next batch `(start, end_inclusive)`, or `None` when complete.
    pub fn next_batch(&self) -> Option<(u64, u64)> {
        if self.is_complete() {
            return None;
        }
        Some((self.next, (self.next + self.plan.batch - 1).min(self.plan.to)))
    }

    /// Record a batch as durably projected, advancing the checkpoint.
    /// Re-acknowledging an old batch never moves the checkpoint backwards.
    pub fn ack(&mut self, end_inclusive: u64) {
        self.next = self.next.max(end_inclusive.saturating_add(1)).min(self.plan.to + 1);
    }

    /// Promote the isolated projection. Returns `true` only on the first call.
    pub fn promote(&mut self) -> Result<bool, ReplayError> {
        if !self.is_complete() {
            return Err(ReplayError::NotComplete);
        }
        let first = !self.promoted;
        self.promoted = true;
        Ok(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> ReplayPlan {
        ReplayPlan { from: 100, to: 124, batch: 10, batches_per_sec: 2 }
    }

    #[test]
    fn dry_run_summarises_without_state() {
        let s = plan().dry_run().unwrap();
        assert_eq!((s.ledgers, s.batches, s.min_duration_secs), (25, 3, 2));
    }

    #[test]
    fn validation_bounds() {
        let p = |f: fn(&mut ReplayPlan)| {
            let mut x = plan();
            f(&mut x);
            x.validate().unwrap_err()
        };
        assert_eq!(p(|x| x.from = 200), ReplayError::EmptyRange);
        assert_eq!(p(|x| x.to = x.from + MAX_RANGE_LEDGERS), ReplayError::RangeTooLarge);
        assert_eq!(p(|x| x.batch = 0), ReplayError::InvalidBatch);
        assert_eq!(p(|x| x.batch = MAX_BATCH + 1), ReplayError::InvalidBatch);
        assert_eq!(p(|x| x.batches_per_sec = 0), ReplayError::InvalidRate);
    }

    #[test]
    fn batches_cover_range_exactly_once() {
        let mut r = ReplayRun::start(plan()).unwrap();
        let mut seen = vec![];
        while let Some((a, b)) = r.next_batch() {
            seen.push((a, b));
            r.ack(b);
        }
        assert_eq!(seen, vec![(100, 109), (110, 119), (120, 124)]);
        assert!(r.is_complete());
    }

    #[test]
    fn resume_continues_from_checkpoint() {
        let mut r = ReplayRun::start(plan()).unwrap();
        r.ack(109);
        let cp = r.checkpoint();
        let r2 = ReplayRun::resume(plan(), cp).unwrap();
        assert_eq!(r2.next_batch(), Some((110, 119)));
        assert_eq!(ReplayRun::resume(plan(), 99), Err(ReplayError::CheckpointOutOfRange));
        assert_eq!(ReplayRun::resume(plan(), 126), Err(ReplayError::CheckpointOutOfRange));
        assert!(ReplayRun::resume(plan(), 125).unwrap().is_complete());
    }

    #[test]
    fn stale_ack_never_rewinds() {
        let mut r = ReplayRun::start(plan()).unwrap();
        r.ack(119);
        r.ack(109);
        assert_eq!(r.checkpoint(), 120);
        r.ack(u64::MAX);
        assert_eq!(r.checkpoint(), 125);
    }

    #[test]
    fn promotion_requires_completion_and_is_idempotent() {
        let mut r = ReplayRun::start(plan()).unwrap();
        assert_eq!(r.promote(), Err(ReplayError::NotComplete));
        r.ack(124);
        assert_eq!(r.promote(), Ok(true));
        assert_eq!(r.promote(), Ok(false));
    }

    #[test]
    fn single_ledger_range() {
        let r = ReplayRun::start(ReplayPlan { from: 5, to: 5, batch: 1000, batches_per_sec: 1 }).unwrap();
        assert_eq!(r.next_batch(), Some((5, 5)));
    }
}
