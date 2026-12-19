//! Ledger-range event-stream digests (#437).
//!
//! Each event is canonically encoded (length-prefixed fields, fixed order), the
//! stream is sorted by `(ledger, tx_hash, event_index)`, and folded into a
//! SHA-256 digest. Two independent reads of the same range must produce the same
//! digest regardless of arrival order. Mismatch reports contain only ledger
//! numbers, counts and truncated digests — never payload bytes.

use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub ledger: u64,
    pub tx_hash: String,
    pub event_index: u32,
    pub topic: String,
    pub payload: Vec<u8>,
}

fn put(h: &mut Sha256, bytes: &[u8]) {
    h.update((bytes.len() as u64).to_be_bytes());
    h.update(bytes);
}

fn event_digest(e: &Event) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(e.ledger.to_be_bytes());
    put(&mut h, e.tx_hash.as_bytes());
    h.update(e.event_index.to_be_bytes());
    put(&mut h, e.topic.as_bytes());
    put(&mut h, &e.payload);
    h.finalize().into()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Digest of a ledger-range slice. Order-independent; duplicates are *not*
/// collapsed (a duplicated event changes the digest, which is the point).
pub fn range_digest(events: &[Event]) -> String {
    let mut ds: Vec<((u64, &str, u32), [u8; 32])> = events
        .iter()
        .map(|e| ((e.ledger, e.tx_hash.as_str(), e.event_index), event_digest(e)))
        .collect();
    ds.sort();
    let mut h = Sha256::new();
    h.update((ds.len() as u64).to_be_bytes());
    for (_, d) in &ds {
        h.update(d);
    }
    hex(&h.finalize())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub from_ledger: u64,
    pub to_ledger: u64,
    pub count_a: usize,
    pub count_b: usize,
    /// First 12 hex chars only.
    pub digest_a: String,
    pub digest_b: String,
    /// Narrowest ledger known to differ, for targeted replay.
    pub first_divergent_ledger: Option<u64>,
}

fn in_range(events: &[Event], from: u64, to: u64) -> Vec<Event> {
    events.iter().filter(|e| e.ledger >= from && e.ledger <= to).cloned().collect()
}

/// Compare two independent reads of `[from, to]`. `Ok(digest)` on agreement.
pub fn verify_range(a: &[Event], b: &[Event], from: u64, to: u64) -> Result<String, Mismatch> {
    let (ra, rb) = (in_range(a, from, to), in_range(b, from, to));
    let (da, db) = (range_digest(&ra), range_digest(&rb));
    if da == db {
        return Ok(da);
    }
    let first = (from..=to).find(|l| {
        let la: Vec<_> = ra.iter().filter(|e| e.ledger == *l).cloned().collect();
        let lb: Vec<_> = rb.iter().filter(|e| e.ledger == *l).cloned().collect();
        range_digest(&la) != range_digest(&lb)
    });
    Err(Mismatch {
        from_ledger: from,
        to_ledger: to,
        count_a: ra.len(),
        count_b: rb.len(),
        digest_a: da[..12].to_string(),
        digest_b: db[..12].to_string(),
        first_divergent_ledger: first,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(ledger: u64, idx: u32, payload: &[u8]) -> Event {
        Event { ledger, tx_hash: format!("tx{ledger}"), event_index: idx, topic: "t".into(), payload: payload.to_vec() }
    }

    fn sample() -> Vec<Event> {
        vec![ev(1, 0, b"a"), ev(1, 1, b"b"), ev(2, 0, b"c"), ev(3, 0, b"d")]
    }

    #[test]
    fn digest_is_order_independent_and_reproducible() {
        let mut r = sample();
        r.reverse();
        assert_eq!(range_digest(&sample()), range_digest(&r));
        assert_eq!(range_digest(&sample()), range_digest(&sample()));
        assert_eq!(range_digest(&sample()).len(), 64);
    }

    #[test]
    fn any_field_change_alters_digest() {
        let base = range_digest(&sample());
        let mut p = sample();
        p[0].payload = b"x".to_vec();
        let mut t = sample();
        t[0].topic = "u".into();
        let mut i = sample();
        i[0].event_index = 9;
        for v in [p, t, i, sample()[..3].to_vec()] {
            assert_ne!(range_digest(&v), base);
        }
    }

    #[test]
    fn duplicates_are_detected() {
        let mut d = sample();
        d.push(ev(2, 0, b"c"));
        assert_ne!(range_digest(&d), range_digest(&sample()));
    }

    #[test]
    fn length_prefix_prevents_field_boundary_ambiguity() {
        let a = Event { ledger: 1, tx_hash: "ab".into(), event_index: 0, topic: "c".into(), payload: vec![] };
        let b = Event { ledger: 1, tx_hash: "a".into(), event_index: 0, topic: "bc".into(), payload: vec![] };
        assert_ne!(range_digest(&[a]), range_digest(&[b]));
    }

    #[test]
    fn agreeing_reads_verify_and_range_filters() {
        let mut b = sample();
        b.push(ev(99, 0, b"outside"));
        assert!(verify_range(&sample(), &b, 1, 3).is_ok());
    }

    #[test]
    fn mismatch_reports_safe_context_only() {
        let mut b = sample();
        b[2].payload = b"SECRET-PAYLOAD".to_vec();
        let m = verify_range(&sample(), &b, 1, 3).unwrap_err();
        assert_eq!(m.first_divergent_ledger, Some(2));
        assert_eq!((m.count_a, m.count_b), (4, 4));
        assert_eq!(m.digest_a.len(), 12);
        assert!(!format!("{m:?}").contains("SECRET"));
    }

    #[test]
    fn missing_event_and_empty_ranges() {
        let m = verify_range(&sample(), &sample()[..3], 1, 3).unwrap_err();
        assert_eq!(m.first_divergent_ledger, Some(3));
        assert!(verify_range(&[], &[], 5, 6).is_ok());
    }
}
