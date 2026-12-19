//! Privacy-safe telemetry for deprecated API usage (#431).
//!
//! Counts hits per `(route template, field)` with bounded cardinality: only
//! registered deprecations are tracked, so arbitrary client paths or values
//! can't create series. No client identity is stored — only a coarse
//! per-client-bucket count (hash modulo `BUCKETS`) to estimate spread without
//! identifying anyone. [`Sunset`] drives the documented sunset window.

use std::collections::HashMap;

pub const BUCKETS: u64 = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deprecation {
    pub route: &'static str,
    pub field: Option<&'static str>,
    pub sunset_unix: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sunset {
    Announced,
    /// Within 30 days of removal.
    Imminent,
    Past,
}

pub struct DeprecationTelemetry {
    registry: Vec<Deprecation>,
    hits: HashMap<(usize, u64), u64>,
    unregistered: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct UsageRow {
    pub route: &'static str,
    pub field: Option<&'static str>,
    pub total: u64,
    pub distinct_buckets: usize,
}

impl DeprecationTelemetry {
    pub fn new(registry: Vec<Deprecation>) -> Self {
        Self { registry, hits: HashMap::new(), unregistered: 0 }
    }

    /// Record a hit. `client_hash` must already be a hash, never a raw id; it is
    /// reduced to one of `BUCKETS` buckets before storage.
    pub fn record(&mut self, route: &str, field: Option<&str>, client_hash: u64) -> bool {
        match self.registry.iter().position(|d| d.route == route && d.field == field) {
            Some(i) => {
                *self.hits.entry((i, client_hash % BUCKETS)).or_insert(0) += 1;
                true
            }
            None => {
                self.unregistered += 1; // single counter: no new series
                false
            }
        }
    }

    pub fn unregistered_hits(&self) -> u64 {
        self.unregistered
    }

    pub fn usage(&self) -> Vec<UsageRow> {
        self.registry
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let (mut total, mut n) = (0, 0);
                for ((idx, _), c) in &self.hits {
                    if *idx == i {
                        total += c;
                        n += 1;
                    }
                }
                UsageRow { route: d.route, field: d.field, total, distinct_buckets: n }
            })
            .collect()
    }

    pub fn sunset_status(&self, route: &str, field: Option<&str>, now: u64) -> Option<Sunset> {
        let d = self.registry.iter().find(|d| d.route == route && d.field == field)?;
        Some(if now >= d.sunset_unix {
            Sunset::Past
        } else if d.sunset_unix - now <= 30 * 86_400 {
            Sunset::Imminent
        } else {
            Sunset::Announced
        })
    }

    /// Safe to remove only when past sunset and no recent hits remain.
    pub fn safe_to_remove(&self, route: &str, field: Option<&str>, now: u64) -> bool {
        self.sunset_status(route, field, now) == Some(Sunset::Past)
            && self.usage().iter().filter(|u| u.route == route && u.field == field).all(|u| u.total == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> DeprecationTelemetry {
        DeprecationTelemetry::new(vec![
            Deprecation { route: "/api/v1/pools", field: Some("tag"), sunset_unix: 100_000_000 },
            Deprecation { route: "/api/v0/stats", field: None, sunset_unix: 500 },
        ])
    }

    #[test]
    fn counts_registered_usage_per_route_and_field() {
        let mut x = t();
        assert!(x.record("/api/v1/pools", Some("tag"), 1));
        assert!(x.record("/api/v1/pools", Some("tag"), 2));
        assert!(!x.record("/api/v1/pools", None, 2));
        let u = x.usage();
        assert_eq!((u[0].total, u[0].distinct_buckets), (2, 2));
        assert_eq!(u[1].total, 0);
    }

    #[test]
    fn cardinality_is_bounded() {
        let mut x = t();
        for i in 0..10_000u64 {
            x.record(&format!("/random/{i}"), None, i);
            x.record("/api/v1/pools", Some("tag"), i.wrapping_mul(0x9E37_79B9));
        }
        assert_eq!(x.unregistered_hits(), 10_000);
        assert!(x.usage()[0].distinct_buckets <= BUCKETS as usize);
        assert!(x.hits.len() <= BUCKETS as usize);
    }

    #[test]
    fn sunset_windows() {
        let x = t();
        let r = "/api/v1/pools";
        assert_eq!(x.sunset_status(r, Some("tag"), 0), Some(Sunset::Announced));
        assert_eq!(x.sunset_status(r, Some("tag"), 100_000_000 - 86_400), Some(Sunset::Imminent));
        assert_eq!(x.sunset_status(r, Some("tag"), 100_000_000), Some(Sunset::Past));
        assert_eq!(x.sunset_status("/unknown", None, 0), None);
    }

    #[test]
    fn removal_requires_past_sunset_and_zero_usage() {
        let mut x = t();
        assert!(x.safe_to_remove("/api/v0/stats", None, 600));
        assert!(!x.safe_to_remove("/api/v0/stats", None, 100));
        x.record("/api/v0/stats", None, 7);
        assert!(!x.safe_to_remove("/api/v0/stats", None, 600));
    }
}
