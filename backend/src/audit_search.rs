//! Restricted audit search for privileged actions (#425).
//!
//! * **Least privilege:** only [`Role::Auditor`] and [`Role::Admin`] may search;
//!   everyone else gets `Forbidden` before any record is touched. Non-admin
//!   auditors see actor/target redacted.
//! * **Filters:** time range, actor, action, target — all optional, all bounded.
//! * **Pagination:** keyset cursor on `(ts, id)`, page size capped.
//! * **Immutability:** the search API is read-only over `&[AuditEntry]`; there
//!   is no update/delete path, and returned entries are owned copies.

pub const MAX_PAGE: usize = 100;
pub const DEFAULT_PAGE: usize = 25;
pub const MAX_RANGE_SECS: u64 = 90 * 86_400;
pub const REDACTED: &str = "[redacted]";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Anonymous,
    User,
    Auditor,
    Admin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub id: u64,
    pub ts: u64,
    pub actor: String,
    pub action: String,
    pub target: String,
    /// Free-form detail; never returned by search (may contain sensitive data).
    pub detail: String,
}

/// What search returns: `detail` is intentionally absent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditView {
    pub id: u64,
    pub ts: u64,
    pub actor: String,
    pub action: String,
    pub target: String,
}

#[derive(Clone, Debug, Default)]
pub struct AuditQuery {
    pub from_ts: Option<u64>,
    pub to_ts: Option<u64>,
    pub actor: Option<String>,
    pub action: Option<String>,
    pub target: Option<String>,
    pub limit: Option<usize>,
    /// Exclusive cursor: `(ts, id)` of the last entry of the previous page.
    pub after: Option<(u64, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuditError {
    Forbidden,
    InvalidRange,
    RangeTooWide,
    InvalidLimit,
    FilterTooLong,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    pub items: Vec<AuditView>,
    pub next: Option<(u64, u64)>,
}

fn redact(role: Role, v: &str) -> String {
    if role == Role::Admin {
        v.to_string()
    } else {
        REDACTED.to_string()
    }
}

/// Search `entries` (must be ordered by `(ts, id)` ascending, as stored).
pub fn search(role: Role, entries: &[AuditEntry], q: &AuditQuery) -> Result<Page, AuditError> {
    if !matches!(role, Role::Auditor | Role::Admin) {
        return Err(AuditError::Forbidden);
    }
    if let (Some(a), Some(b)) = (q.from_ts, q.to_ts) {
        if a > b {
            return Err(AuditError::InvalidRange);
        }
        if b - a > MAX_RANGE_SECS {
            return Err(AuditError::RangeTooWide);
        }
    } else if q.from_ts.is_none() && q.to_ts.is_none() && q.actor.is_none() && q.action.is_none() && q.target.is_none() {
        // Unfiltered scans are allowed but still bounded by page size below.
    }
    let limit = match q.limit {
        None => DEFAULT_PAGE,
        Some(0) => return Err(AuditError::InvalidLimit),
        Some(n) if n > MAX_PAGE => return Err(AuditError::InvalidLimit),
        Some(n) => n,
    };
    for f in [&q.actor, &q.action, &q.target].into_iter().flatten() {
        if f.len() > 128 {
            return Err(AuditError::FilterTooLong);
        }
    }
    // Auditors may not filter on redacted fields: it would leak them by oracle.
    if role == Role::Auditor && (q.actor.is_some() || q.target.is_some()) {
        return Err(AuditError::Forbidden);
    }

    let mut items = Vec::new();
    let mut next = None;
    for e in entries {
        if let Some(c) = q.after {
            if (e.ts, e.id) <= c {
                continue;
            }
        }
        if q.from_ts.is_some_and(|t| e.ts < t) || q.to_ts.is_some_and(|t| e.ts > t) {
            continue;
        }
        if q.actor.as_ref().is_some_and(|a| &e.actor != a)
            || q.action.as_ref().is_some_and(|a| &e.action != a)
            || q.target.as_ref().is_some_and(|a| &e.target != a)
        {
            continue;
        }
        if items.len() == limit {
            let last: &AuditView = items.last().unwrap();
            next = Some((last.ts, last.id));
            break;
        }
        items.push(AuditView {
            id: e.id,
            ts: e.ts,
            actor: redact(role, &e.actor),
            action: e.action.clone(),
            target: redact(role, &e.target),
        });
    }
    Ok(Page { items, next })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(n: u64) -> Vec<AuditEntry> {
        (0..n)
            .map(|i| AuditEntry {
                id: i,
                ts: 1000 + i * 10,
                actor: if i % 2 == 0 { "alice".into() } else { "bob".into() },
                action: if i % 3 == 0 { "pause".into() } else { "upgrade".into() },
                target: format!("pool-{i}"),
                detail: "secret-detail".into(),
            })
            .collect()
    }

    #[test]
    fn non_privileged_roles_are_forbidden() {
        for r in [Role::Anonymous, Role::User] {
            assert_eq!(search(r, &data(3), &AuditQuery::default()), Err(AuditError::Forbidden));
        }
    }

    #[test]
    fn auditor_sees_redacted_actor_and_target_and_never_detail() {
        let p = search(Role::Auditor, &data(3), &AuditQuery::default()).unwrap();
        assert!(p.items.iter().all(|v| v.actor == REDACTED && v.target == REDACTED));
        let a = search(Role::Admin, &data(3), &AuditQuery::default()).unwrap();
        assert_eq!(a.items[0].actor, "alice");
    }

    #[test]
    fn auditor_cannot_filter_on_redacted_fields() {
        let q = AuditQuery { actor: Some("alice".into()), ..Default::default() };
        assert_eq!(search(Role::Auditor, &data(3), &q), Err(AuditError::Forbidden));
        let q = AuditQuery { action: Some("pause".into()), ..Default::default() };
        assert!(search(Role::Auditor, &data(3), &q).is_ok());
    }

    #[test]
    fn filters_combine() {
        let q = AuditQuery { actor: Some("alice".into()), action: Some("pause".into()), ..Default::default() };
        let p = search(Role::Admin, &data(12), &q).unwrap();
        assert_eq!(p.items.iter().map(|v| v.id).collect::<Vec<_>>(), vec![0, 6]);
        let q = AuditQuery { from_ts: Some(1030), to_ts: Some(1050), ..Default::default() };
        let p = search(Role::Admin, &data(12), &q).unwrap();
        assert_eq!(p.items.iter().map(|v| v.id).collect::<Vec<_>>(), vec![3, 4, 5]);
    }

    #[test]
    fn keyset_pagination_walks_everything_exactly_once() {
        let d = data(23);
        let mut q = AuditQuery { limit: Some(10), ..Default::default() };
        let mut ids = vec![];
        loop {
            let p = search(Role::Admin, &d, &q).unwrap();
            ids.extend(p.items.iter().map(|v| v.id));
            match p.next {
                Some(c) => q.after = Some(c),
                None => break,
            }
        }
        assert_eq!(ids, (0..23).collect::<Vec<_>>());
    }

    #[test]
    fn exact_page_boundary_has_no_next() {
        let q = AuditQuery { limit: Some(5), ..Default::default() };
        assert_eq!(search(Role::Admin, &data(5), &q).unwrap().next, None);
    }

    #[test]
    fn validates_bounds() {
        let d = data(1);
        let bad = |q: AuditQuery| search(Role::Admin, &d, &q).unwrap_err();
        assert_eq!(bad(AuditQuery { from_ts: Some(5), to_ts: Some(1), ..Default::default() }), AuditError::InvalidRange);
        assert_eq!(bad(AuditQuery { from_ts: Some(0), to_ts: Some(MAX_RANGE_SECS + 1), ..Default::default() }), AuditError::RangeTooWide);
        assert_eq!(bad(AuditQuery { limit: Some(0), ..Default::default() }), AuditError::InvalidLimit);
        assert_eq!(bad(AuditQuery { limit: Some(MAX_PAGE + 1), ..Default::default() }), AuditError::InvalidLimit);
        assert_eq!(bad(AuditQuery { action: Some("x".repeat(129)), ..Default::default() }), AuditError::FilterTooLong);
    }

    #[test]
    fn search_does_not_mutate_source() {
        let d = data(4);
        let before = d.clone();
        let _ = search(Role::Admin, &d, &AuditQuery::default());
        assert_eq!(d, before);
    }
}
