//! Controlled dead-letter replay (#427).
//!
//! Replay is bounded (batch cap), idempotent (a replay key is recorded per
//! entry, so repeating a request never re-enqueues), audited (every decision
//! yields an [`AuditRecord`]) and previewable. Jobs flagged `externally_visible`
//! or `destructive` are never replayed without an explicit confirmation, and
//! the dry run shows exactly what a confirmed run would do.

use std::collections::HashSet;

pub const MAX_REPLAY_BATCH: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeadLetter {
    pub id: u64,
    pub kind: String,
    pub externally_visible: bool,
    pub destructive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Would be / was re-enqueued.
    Replay,
    /// Already replayed under this request's idempotency key space.
    AlreadyReplayed,
    /// Needs `confirm_risky` to proceed.
    NeedsConfirmation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRecord {
    pub actor: String,
    pub job_id: u64,
    pub decision: Decision,
    pub dry_run: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayError {
    BatchTooLarge,
    EmptyBatch,
    ActorRequired,
}

#[derive(Debug, Default)]
pub struct ReplayLedger {
    replayed: HashSet<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Ids to re-enqueue (empty for dry runs).
    pub enqueue: Vec<u64>,
    pub audit: Vec<AuditRecord>,
}

impl ReplayLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn replay(
        &mut self,
        actor: &str,
        entries: &[DeadLetter],
        dry_run: bool,
        confirm_risky: bool,
    ) -> Result<Outcome, ReplayError> {
        if actor.trim().is_empty() {
            return Err(ReplayError::ActorRequired);
        }
        if entries.is_empty() {
            return Err(ReplayError::EmptyBatch);
        }
        if entries.len() > MAX_REPLAY_BATCH {
            return Err(ReplayError::BatchTooLarge);
        }
        let mut enqueue = Vec::new();
        let mut audit = Vec::new();
        let mut seen_in_batch = HashSet::new();
        for e in entries {
            let risky = e.externally_visible || e.destructive;
            let decision = if self.replayed.contains(&e.id) || !seen_in_batch.insert(e.id) {
                Decision::AlreadyReplayed
            } else if risky && !confirm_risky {
                Decision::NeedsConfirmation
            } else {
                Decision::Replay
            };
            if decision == Decision::Replay && !dry_run {
                self.replayed.insert(e.id);
                enqueue.push(e.id);
            }
            audit.push(AuditRecord { actor: actor.to_string(), job_id: e.id, decision, dry_run });
        }
        Ok(Outcome { enqueue, audit })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dl(id: u64, ext: bool, destructive: bool) -> DeadLetter {
        DeadLetter { id, kind: "k".into(), externally_visible: ext, destructive }
    }

    #[test]
    fn dry_run_previews_without_state_change() {
        let mut l = ReplayLedger::new();
        let e = [dl(1, false, false)];
        let o = l.replay("ops", &e, true, false).unwrap();
        assert!(o.enqueue.is_empty());
        assert_eq!(o.audit[0].decision, Decision::Replay);
        // A real run afterwards still replays.
        assert_eq!(l.replay("ops", &e, false, false).unwrap().enqueue, vec![1]);
    }

    #[test]
    fn replay_is_idempotent() {
        let mut l = ReplayLedger::new();
        let e = [dl(1, false, false)];
        assert_eq!(l.replay("ops", &e, false, false).unwrap().enqueue, vec![1]);
        let again = l.replay("ops", &e, false, false).unwrap();
        assert!(again.enqueue.is_empty());
        assert_eq!(again.audit[0].decision, Decision::AlreadyReplayed);
    }

    #[test]
    fn risky_jobs_need_confirmation_and_dry_run_shows_it() {
        let mut l = ReplayLedger::new();
        let e = [dl(1, true, false), dl(2, false, true), dl(3, false, false)];
        let o = l.replay("ops", &e, false, false).unwrap();
        assert_eq!(o.enqueue, vec![3]);
        assert_eq!(o.audit[0].decision, Decision::NeedsConfirmation);
        assert_eq!(o.audit[1].decision, Decision::NeedsConfirmation);
        let o = l.replay("ops", &e, false, true).unwrap();
        assert_eq!(o.enqueue, vec![1, 2]); // 3 already replayed
    }

    #[test]
    fn duplicates_within_one_batch_replay_once() {
        let mut l = ReplayLedger::new();
        let e = [dl(5, false, false), dl(5, false, false)];
        let o = l.replay("ops", &e, false, false).unwrap();
        assert_eq!(o.enqueue, vec![5]);
        assert_eq!(o.audit[1].decision, Decision::AlreadyReplayed);
    }

    #[test]
    fn bounds_and_actor_enforced() {
        let mut l = ReplayLedger::new();
        let big: Vec<_> = (0..=MAX_REPLAY_BATCH as u64).map(|i| dl(i, false, false)).collect();
        assert_eq!(l.replay("ops", &big, false, false), Err(ReplayError::BatchTooLarge));
        assert_eq!(l.replay("ops", &[], false, false), Err(ReplayError::EmptyBatch));
        assert_eq!(l.replay(" ", &big[..1], false, false), Err(ReplayError::ActorRequired));
        assert_eq!(l.replay("ops", &big[..MAX_REPLAY_BATCH], false, false).unwrap().enqueue.len(), MAX_REPLAY_BATCH);
    }

    #[test]
    fn every_entry_is_audited_with_actor() {
        let mut l = ReplayLedger::new();
        let o = l.replay("alice", &[dl(1, true, false), dl(2, false, false)], true, false).unwrap();
        assert_eq!(o.audit.len(), 2);
        assert!(o.audit.iter().all(|a| a.actor == "alice" && a.dry_run));
    }
}
