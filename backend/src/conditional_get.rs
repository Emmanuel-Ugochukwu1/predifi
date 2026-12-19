//! Conditional GET (`ETag` / `If-None-Match`) for stable read endpoints (#424).
//!
//! Validators are derived from an authoritative version (e.g. the indexed
//! ledger or a row version) plus a freshness bucket, never from response
//! bytes alone. Authorization is decided *before* validators are compared, so a
//! caller who may not see a resource never gets a `304`, and the ETag is
//! scoped to the caller's visibility class so one audience's validator cannot
//! confirm another's representation.

use axum::http::{header, HeaderMap, HeaderValue, StatusCode};

/// Who may see the representation; part of the validator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Public,
    Private,
}

/// Build a weak ETag: `W/"<audience>-<version>-<fresh_bucket>"`.
///
/// `fresh_bucket` is `now / max_age`, so a validator also expires with the
/// freshness window even if the version did not change.
pub fn make_etag(audience: Audience, version: u64, now_secs: u64, max_age_secs: u64) -> String {
    let a = match audience {
        Audience::Public => "pub",
        Audience::Private => "prv",
    };
    format!("W/\"{a}-{version:x}-{:x}\"", now_secs / max_age_secs.max(1))
}

/// Does `If-None-Match` match `etag`? Weak comparison; `*` matches anything.
pub fn if_none_match_matches(headers: &HeaderMap, etag: &str) -> bool {
    let strip = |s: &str| s.trim().trim_start_matches("W/").to_string();
    let ours = strip(etag);
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|c| c.trim() == "*" || strip(c) == ours)
}

pub enum Conditional {
    /// Send the full body with these validator headers.
    Fresh(HeaderMap),
    /// Send an empty 304 with these headers.
    NotModified(HeaderMap),
    /// Caller not authorised: respond with the normal error, no validators.
    Denied(StatusCode),
}

/// Decide the response. `authorized` must come from the normal auth check and
/// is evaluated first so `304` can never reveal a resource the caller can't read.
pub fn evaluate(
    request: &HeaderMap,
    authorized: Result<(), StatusCode>,
    audience: Audience,
    version: u64,
    now_secs: u64,
    max_age_secs: u64,
) -> Conditional {
    if let Err(status) = authorized {
        return Conditional::Denied(status);
    }
    let etag = make_etag(audience, version, now_secs, max_age_secs);
    let mut h = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    let cc = match audience {
        Audience::Public => format!("public, max-age={max_age_secs}"),
        Audience::Private => format!("private, max-age={max_age_secs}"),
    };
    if let Ok(v) = HeaderValue::from_str(&cc) {
        h.insert(header::CACHE_CONTROL, v);
    }
    h.insert(header::VARY, HeaderValue::from_static("Authorization, Accept-Encoding"));
    if if_none_match_matches(request, &etag) {
        Conditional::NotModified(h)
    } else {
        Conditional::Fresh(h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inm(v: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::IF_NONE_MATCH, HeaderValue::from_str(v).unwrap());
        h
    }

    #[test]
    fn matching_etag_yields_304_with_validators() {
        let e = make_etag(Audience::Public, 7, 100, 60);
        match evaluate(&inm(&e), Ok(()), Audience::Public, 7, 100, 60) {
            Conditional::NotModified(h) => {
                assert_eq!(h[header::ETAG], e.as_str());
                assert!(h.contains_key(header::VARY));
            }
            _ => panic!("expected 304"),
        }
    }

    #[test]
    fn version_change_or_expired_freshness_invalidates() {
        let e = make_etag(Audience::Public, 7, 100, 60);
        assert!(matches!(evaluate(&inm(&e), Ok(()), Audience::Public, 8, 100, 60), Conditional::Fresh(_)));
        assert!(matches!(evaluate(&inm(&e), Ok(()), Audience::Public, 7, 400, 60), Conditional::Fresh(_)));
    }

    #[test]
    fn unauthorized_never_gets_304_even_with_matching_etag() {
        let e = make_etag(Audience::Private, 1, 0, 60);
        let r = evaluate(&inm(&e), Err(StatusCode::FORBIDDEN), Audience::Private, 1, 0, 60);
        assert!(matches!(r, Conditional::Denied(StatusCode::FORBIDDEN)));
    }

    #[test]
    fn audiences_do_not_share_validators() {
        let e = make_etag(Audience::Public, 1, 0, 60);
        assert!(matches!(evaluate(&inm(&e), Ok(()), Audience::Private, 1, 0, 60), Conditional::Fresh(_)));
    }

    #[test]
    fn private_audience_is_not_publicly_cacheable() {
        if let Conditional::Fresh(h) = evaluate(&HeaderMap::new(), Ok(()), Audience::Private, 1, 0, 60) {
            assert!(h[header::CACHE_CONTROL].to_str().unwrap().starts_with("private"));
        } else {
            panic!()
        }
    }

    #[test]
    fn list_star_and_strong_forms_match() {
        let e = make_etag(Audience::Public, 3, 0, 60);
        assert!(if_none_match_matches(&inm("*"), &e));
        assert!(if_none_match_matches(&inm(&format!("\"x\", {}", e.trim_start_matches("W/"))), &e));
        assert!(!if_none_match_matches(&inm("\"nope\""), &e));
        assert!(!if_none_match_matches(&HeaderMap::new(), &e));
    }

    #[test]
    fn zero_max_age_does_not_panic() {
        let _ = make_etag(Audience::Public, 1, 10, 0);
    }
}
