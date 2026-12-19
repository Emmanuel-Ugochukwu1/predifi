//! Authenticated per-client quotas for high-cost routes (#421).
//!
//! # Identity precedence
//!
//! 1. **Authenticated wallet** — supplied by the JWT middleware, never read
//!    from a client-controlled header.
//! 2. **Forwarded client IP** — only honoured when the direct peer is a
//!    configured trusted proxy. `X-Forwarded-For` is walked right-to-left and
//!    the first hop that is *not* a trusted proxy is the client.
//! 3. **Direct peer IP**.
//!
//! Forwarded headers from an untrusted peer are ignored, so a client cannot
//! pick its own bucket by spoofing them.
//!
//! # Headers
//!
//! Responses carry only numeric `x-ratelimit-limit`, `x-ratelimit-remaining`
//! and `x-ratelimit-reset` (plus `retry-after` on rejection). No header ever
//! contains a wallet address or IP.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, HeaderValue};

/// Who a request is attributed to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ClientId {
    Wallet(String),
    Ip(IpAddr),
}

/// Parse a comma-separated trusted-proxy list; invalid entries are skipped.
pub fn parse_trusted_proxies(raw: &str) -> Vec<IpAddr> {
    raw.split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect()
}

/// Resolve the client identity using the precedence documented above.
pub fn resolve_client(
    wallet: Option<&str>,
    peer: Option<IpAddr>,
    headers: &HeaderMap,
    trusted: &[IpAddr],
) -> Option<ClientId> {
    if let Some(w) = wallet.map(str::trim).filter(|w| !w.is_empty()) {
        return Some(ClientId::Wallet(w.to_ascii_uppercase()));
    }
    let peer = peer?;
    if !trusted.contains(&peer) {
        return Some(ClientId::Ip(peer));
    }
    let forwarded = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|s| s.trim().parse::<IpAddr>().ok())
        .collect::<Vec<_>>();
    let client = forwarded
        .iter()
        .rev()
        .find(|ip| !trusted.contains(ip))
        .copied()
        .unwrap_or(peer);
    Some(ClientId::Ip(client))
}

/// Outcome of a quota check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuotaDecision {
    pub allowed: bool,
    pub limit: u32,
    pub remaining: u32,
    pub reset_after_secs: u64,
}

impl QuotaDecision {
    /// Insert the consistent, label-free rate-limit headers.
    pub fn apply_headers(&self, headers: &mut HeaderMap) {
        for (name, value) in [
            ("x-ratelimit-limit", u64::from(self.limit)),
            ("x-ratelimit-remaining", u64::from(self.remaining)),
            ("x-ratelimit-reset", self.reset_after_secs),
        ] {
            if let Ok(v) = HeaderValue::from_str(&value.to_string()) {
                headers.insert(name, v);
            }
        }
        if !self.allowed {
            if let Ok(v) = HeaderValue::from_str(&self.reset_after_secs.max(1).to_string()) {
                headers.insert("retry-after", v);
            }
        }
    }
}

/// Fixed-window per-client quota for one route class.
pub struct ClientQuota {
    limit: u32,
    window: Duration,
    state: Mutex<HashMap<ClientId, (Instant, u32)>>,
}

impl ClientQuota {
    pub fn new(limit: u32, window: Duration) -> Self {
        Self {
            limit,
            window,
            state: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, client: &ClientId) -> QuotaDecision {
        self.check_at(client, Instant::now())
    }

    fn check_at(&self, client: &ClientId, now: Instant) -> QuotaDecision {
        let mut map = self.state.lock().unwrap_or_else(|e| e.into_inner());
        // Bound memory: drop expired windows once the map grows large.
        if map.len() > 10_000 {
            map.retain(|_, (start, _)| now.duration_since(*start) < self.window);
        }
        let entry = map.entry(client.clone()).or_insert((now, 0));
        if now.duration_since(entry.0) >= self.window {
            *entry = (now, 0);
        }
        let reset = self
            .window
            .saturating_sub(now.duration_since(entry.0))
            .as_secs()
            .max(1);
        if entry.1 >= self.limit {
            return QuotaDecision {
                allowed: false,
                limit: self.limit,
                remaining: 0,
                reset_after_secs: reset,
            };
        }
        entry.1 += 1;
        QuotaDecision {
            allowed: true,
            limit: self.limit,
            remaining: self.limit - entry.1,
            reset_after_secs: reset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn xff(v: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", HeaderValue::from_str(v).unwrap());
        h
    }

    #[test]
    fn wallet_wins_over_ip_and_is_case_normalised() {
        let id = resolve_client(Some(" gabc "), Some(ip("1.1.1.1")), &HeaderMap::new(), &[]);
        assert_eq!(id, Some(ClientId::Wallet("GABC".into())));
    }

    #[test]
    fn forwarded_header_ignored_from_untrusted_peer() {
        let id = resolve_client(None, Some(ip("9.9.9.9")), &xff("6.6.6.6"), &[ip("10.0.0.1")]);
        assert_eq!(id, Some(ClientId::Ip(ip("9.9.9.9"))));
    }

    #[test]
    fn forwarded_header_honoured_from_trusted_proxy_rightmost_untrusted() {
        let trusted = [ip("10.0.0.1"), ip("10.0.0.2")];
        // Client-injected leftmost hop must not be chosen.
        let h = xff("6.6.6.6, 7.7.7.7, 10.0.0.2");
        let id = resolve_client(None, Some(ip("10.0.0.1")), &h, &trusted);
        assert_eq!(id, Some(ClientId::Ip(ip("7.7.7.7"))));
    }

    #[test]
    fn trusted_peer_without_header_falls_back_to_peer() {
        let id = resolve_client(None, Some(ip("10.0.0.1")), &HeaderMap::new(), &[ip("10.0.0.1")]);
        assert_eq!(id, Some(ClientId::Ip(ip("10.0.0.1"))));
    }

    #[test]
    fn no_identity_without_peer_or_wallet() {
        assert_eq!(resolve_client(None, None, &HeaderMap::new(), &[]), None);
    }

    #[test]
    fn parse_trusted_skips_garbage() {
        assert_eq!(
            parse_trusted_proxies("10.0.0.1, nope, ::1"),
            vec![ip("10.0.0.1"), ip("::1")]
        );
    }

    #[test]
    fn quota_enforced_per_client_and_resets() {
        let q = ClientQuota::new(2, Duration::from_secs(60));
        let a = ClientId::Wallet("A".into());
        let b = ClientId::Wallet("B".into());
        let t0 = Instant::now();
        assert_eq!(q.check_at(&a, t0).remaining, 1);
        assert_eq!(q.check_at(&a, t0).remaining, 0);
        let denied = q.check_at(&a, t0);
        assert!(!denied.allowed && denied.remaining == 0);
        assert!(q.check_at(&b, t0).allowed, "other clients unaffected");
        assert!(q.check_at(&a, t0 + Duration::from_secs(61)).allowed);
    }

    #[test]
    fn headers_are_numeric_only_and_retry_after_on_deny() {
        let q = ClientQuota::new(1, Duration::from_secs(60));
        let a = ClientId::Wallet("GSECRETADDRESS".into());
        q.check(&a);
        let d = q.check(&a);
        let mut h = HeaderMap::new();
        d.apply_headers(&mut h);
        assert_eq!(h["x-ratelimit-limit"], "1");
        assert_eq!(h["x-ratelimit-remaining"], "0");
        assert!(h.contains_key("retry-after"));
        for (_, v) in h.iter() {
            assert!(v.to_str().unwrap().chars().all(|c| c.is_ascii_digit()));
        }
    }

    #[test]
    fn allowed_response_has_no_retry_after() {
        let q = ClientQuota::new(5, Duration::from_secs(60));
        let d = q.check(&ClientId::Ip(ip("1.2.3.4")));
        let mut h = HeaderMap::new();
        d.apply_headers(&mut h);
        assert!(!h.contains_key("retry-after"));
        assert_eq!(h["x-ratelimit-remaining"], "4");
    }
}
