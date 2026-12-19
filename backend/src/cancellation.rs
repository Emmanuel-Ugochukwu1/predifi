//! Client-cancellation propagation (#430).
//!
//! When the client disconnects, the handler future is dropped; work that must
//! stop with it is wrapped in [`run_cancellable`], which races it against a
//! cancellation signal and drops it (rolling back any open transaction, since
//! sqlx transactions roll back on drop). Writes that must not be interrupted
//! mid-flight are [`Consistency::MustComplete`] and run to completion.
//!
//! # Consistency exceptions (never cancelled)
//! * Idempotent-key claims and outbox inserts (a half-recorded key would allow
//!   a duplicate side effect on retry).
//! * Event-projection transactions (checkpoint and rows commit atomically).
//! * Audit-log appends.
//!
//! Everything else (reads, searches, exports, RPC fan-out) is `Cancellable`.

use std::future::Future;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consistency {
    Cancellable,
    MustComplete,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Cancelled;

/// Run `work`; if `cancel` resolves first and the work is `Cancellable`, drop it.
pub async fn run_cancellable<C, F, T>(
    class: Consistency,
    cancel: C,
    work: F,
) -> Result<T, Cancelled>
where
    C: Future<Output = ()>,
    F: Future<Output = T>,
{
    match class {
        Consistency::MustComplete => Ok(work.await),
        Consistency::Cancellable => {
            tokio::pin!(work);
            tokio::select! {
                biased;
                out = &mut work => Ok(out),
                _ = cancel => Err(Cancelled),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::sync::oneshot;

    /// Stand-in for a DB transaction: writes are staged and only become
    /// visible on `commit`; dropping without commit rolls back.
    struct Tx {
        staged: Vec<u32>,
        store: Arc<Mutex<Vec<u32>>>,
    }
    impl Tx {
        fn commit(self) {
            self.store.lock().unwrap().extend(self.staged.iter());
        }
    }

    async fn write_two(store: Arc<Mutex<Vec<u32>>>, pause: Duration) {
        let mut tx = Tx { staged: vec![], store };
        tx.staged.push(1);
        tokio::time::sleep(pause).await; // cancellation point between writes
        tx.staged.push(2);
        tx.commit();
    }

    #[tokio::test]
    async fn cancel_mid_transaction_leaves_no_partial_writes() {
        let store = Arc::new(Mutex::new(vec![]));
        let (tx, rx) = oneshot::channel::<()>();
        let work = write_two(store.clone(), Duration::from_secs(30));
        let h = tokio::spawn(run_cancellable(Consistency::Cancellable, async { let _ = rx.await; }, work));
        tokio::time::sleep(Duration::from_millis(20)).await;
        tx.send(()).unwrap();
        assert_eq!(h.await.unwrap(), Err(Cancelled));
        assert!(store.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn completed_work_commits_normally() {
        let store = Arc::new(Mutex::new(vec![]));
        let r = run_cancellable(
            Consistency::Cancellable,
            std::future::pending::<()>(),
            write_two(store.clone(), Duration::from_millis(1)),
        )
        .await;
        assert!(r.is_ok());
        assert_eq!(*store.lock().unwrap(), vec![1, 2]);
    }

    #[tokio::test]
    async fn must_complete_ignores_cancellation() {
        let store = Arc::new(Mutex::new(vec![]));
        let r = run_cancellable(
            Consistency::MustComplete,
            std::future::ready(()), // already cancelled
            write_two(store.clone(), Duration::from_millis(10)),
        )
        .await;
        assert!(r.is_ok());
        assert_eq!(*store.lock().unwrap(), vec![1, 2]);
    }

    #[tokio::test]
    async fn already_cancelled_cancellable_work_that_is_ready_still_returns_result() {
        // `biased` polls the work first, so instantly-ready work is not discarded.
        let r = run_cancellable(Consistency::Cancellable, std::future::ready(()), async { 7 }).await;
        assert_eq!(r, Ok(7));
    }
}
