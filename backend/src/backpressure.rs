//! Fairness and backpressure for background work (#426).
//!
//! Work is split into classes. `Live` (live indexing) owns a reserved share of
//! the global concurrency budget that `Bulk` work can never take, so a noisy
//! backlog cannot starve live indexing. Each class has a bounded pending queue;
//! a full queue rejects new work instead of growing memory. [`Saturation`]
//! snapshots expose depth/in-flight/rejected counts for metrics and `/health`.

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkClass {
    Live,
    Bulk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Total concurrent jobs across classes.
    pub max_in_flight: usize,
    /// Slots only `Live` may use (must be < `max_in_flight`).
    pub live_reserved: usize,
    /// Max queued (not yet running) jobs per class.
    pub max_pending: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejected {
    QueueFull,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saturation {
    pub live_pending: usize,
    pub bulk_pending: usize,
    pub live_in_flight: usize,
    pub bulk_in_flight: usize,
    pub rejected_total: u64,
    /// True when either queue is at capacity.
    pub saturated: bool,
}

pub struct FairScheduler<T> {
    limits: Limits,
    live: VecDeque<T>,
    bulk: VecDeque<T>,
    live_running: usize,
    bulk_running: usize,
    rejected: u64,
}

impl<T> FairScheduler<T> {
    pub fn new(mut limits: Limits) -> Self {
        limits.max_in_flight = limits.max_in_flight.max(1);
        limits.live_reserved = limits.live_reserved.min(limits.max_in_flight - 1);
        limits.max_pending = limits.max_pending.max(1);
        Self {
            limits,
            live: VecDeque::new(),
            bulk: VecDeque::new(),
            live_running: 0,
            bulk_running: 0,
            rejected: 0,
        }
    }

    /// Enqueue a job; rejects (never grows) when the class queue is full.
    pub fn submit(&mut self, class: WorkClass, job: T) -> Result<(), Rejected> {
        let q = match class {
            WorkClass::Live => &mut self.live,
            WorkClass::Bulk => &mut self.bulk,
        };
        if q.len() >= self.limits.max_pending {
            self.rejected += 1;
            return Err(Rejected::QueueFull);
        }
        q.push_back(job);
        Ok(())
    }

    /// Start the next job if a slot is free. Live goes first; bulk may only
    /// use slots beyond the live reservation.
    pub fn next(&mut self) -> Option<(WorkClass, T)> {
        let running = self.live_running + self.bulk_running;
        if running >= self.limits.max_in_flight {
            return None;
        }
        if let Some(job) = self.live.pop_front() {
            self.live_running += 1;
            return Some((WorkClass::Live, job));
        }
        let bulk_cap = self.limits.max_in_flight - self.limits.live_reserved;
        if self.bulk_running < bulk_cap {
            if let Some(job) = self.bulk.pop_front() {
                self.bulk_running += 1;
                return Some((WorkClass::Bulk, job));
            }
        }
        None
    }

    pub fn finish(&mut self, class: WorkClass) {
        match class {
            WorkClass::Live => self.live_running = self.live_running.saturating_sub(1),
            WorkClass::Bulk => self.bulk_running = self.bulk_running.saturating_sub(1),
        }
    }

    pub fn saturation(&self) -> Saturation {
        Saturation {
            live_pending: self.live.len(),
            bulk_pending: self.bulk.len(),
            live_in_flight: self.live_running,
            bulk_in_flight: self.bulk_running,
            rejected_total: self.rejected,
            saturated: self.live.len() >= self.limits.max_pending
                || self.bulk.len() >= self.limits.max_pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sched() -> FairScheduler<u32> {
        FairScheduler::new(Limits { max_in_flight: 4, live_reserved: 2, max_pending: 3 })
    }

    #[test]
    fn bulk_cannot_take_live_reserved_slots() {
        let mut s = sched();
        for i in 0..3 {
            s.submit(WorkClass::Bulk, i).unwrap();
        }
        assert!(s.next().is_some());
        assert!(s.next().is_some());
        assert!(s.next().is_none(), "bulk capped at max_in_flight - live_reserved");
        s.submit(WorkClass::Live, 99).unwrap();
        assert_eq!(s.next().map(|(c, j)| (c, j)), Some((WorkClass::Live, 99)));
    }

    #[test]
    fn live_runs_before_queued_bulk() {
        let mut s = sched();
        s.submit(WorkClass::Bulk, 1).unwrap();
        s.submit(WorkClass::Live, 2).unwrap();
        assert_eq!(s.next().unwrap().0, WorkClass::Live);
    }

    #[test]
    fn full_queue_rejects_and_counts() {
        let mut s = sched();
        for i in 0..3 {
            s.submit(WorkClass::Bulk, i).unwrap();
        }
        assert_eq!(s.submit(WorkClass::Bulk, 9), Err(Rejected::QueueFull));
        let sat = s.saturation();
        assert!(sat.saturated);
        assert_eq!((sat.bulk_pending, sat.rejected_total), (3, 1));
        s.submit(WorkClass::Live, 1).unwrap(); // other class unaffected
    }

    #[test]
    fn sustained_backlog_stays_bounded() {
        let mut s = sched();
        let mut max_depth = 0;
        for i in 0..100_000u32 {
            let _ = s.submit(WorkClass::Bulk, i);
            if i % 7 == 0 {
                if let Some((c, _)) = s.next() {
                    s.finish(c);
                }
            }
            let sat = s.saturation();
            max_depth = max_depth.max(sat.bulk_pending + sat.live_pending);
        }
        assert!(max_depth <= 3);
        assert!(s.saturation().rejected_total > 0);
    }

    #[test]
    fn finish_frees_slot_and_never_underflows() {
        let mut s = sched();
        s.finish(WorkClass::Live);
        s.submit(WorkClass::Live, 1).unwrap();
        let (c, _) = s.next().unwrap();
        s.finish(c);
        assert_eq!(s.saturation().live_in_flight, 0);
    }

    #[test]
    fn degenerate_limits_are_clamped() {
        let mut s: FairScheduler<u8> =
            FairScheduler::new(Limits { max_in_flight: 0, live_reserved: 5, max_pending: 0 });
        s.submit(WorkClass::Bulk, 1).unwrap();
        assert!(s.next().is_none() || s.saturation().bulk_in_flight <= 1);
    }
}
