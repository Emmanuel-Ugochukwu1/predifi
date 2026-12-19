//! Query-cost budgets for public API handlers (#429).
//!
//! Handlers record their cost in a [`CostMeter`]; each bounded route template
//! has an approved [`Budget`] in [`BUDGETS`]. [`check`] returns the violated
//! dimensions so regression tests (and optionally a debug-only middleware) can
//! fail when a change adds round trips, fetches more rows or fans out further.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CostMeter {
    pub db_round_trips: u32,
    pub rows: u32,
    pub downstream_calls: u32,
}

impl CostMeter {
    pub fn query(&mut self, rows: u32) {
        self.db_round_trips += 1;
        self.rows = self.rows.saturating_add(rows);
    }
    pub fn downstream(&mut self) {
        self.downstream_calls += 1;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub route: &'static str,
    pub max_round_trips: u32,
    pub max_rows: u32,
    pub max_downstream: u32,
}

/// Approved budgets, keyed by route *template* (bounded set).
pub const BUDGETS: &[Budget] = &[
    Budget { route: "GET /api/v1/pools", max_round_trips: 2, max_rows: 200, max_downstream: 0 },
    Budget { route: "GET /api/v1/pools/{id}", max_round_trips: 3, max_rows: 50, max_downstream: 0 },
    Budget { route: "GET /api/v1/stats", max_round_trips: 2, max_rows: 10, max_downstream: 0 },
    Budget { route: "GET /api/v1/quote", max_round_trips: 1, max_rows: 5, max_downstream: 1 },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Violation {
    RoundTrips { used: u32, max: u32 },
    Rows { used: u32, max: u32 },
    Downstream { used: u32, max: u32 },
}

#[derive(Debug, PartialEq, Eq)]
pub enum BudgetError {
    /// Unknown routes fail closed so new handlers must register a budget.
    NoBudget,
    Exceeded(Vec<Violation>),
}

pub fn budget_for(route: &str) -> Option<&'static Budget> {
    BUDGETS.iter().find(|b| b.route == route)
}

pub fn check(route: &str, m: &CostMeter) -> Result<(), BudgetError> {
    let b = budget_for(route).ok_or(BudgetError::NoBudget)?;
    let mut v = Vec::new();
    if m.db_round_trips > b.max_round_trips {
        v.push(Violation::RoundTrips { used: m.db_round_trips, max: b.max_round_trips });
    }
    if m.rows > b.max_rows {
        v.push(Violation::Rows { used: m.rows, max: b.max_rows });
    }
    if m.downstream_calls > b.max_downstream {
        v.push(Violation::Downstream { used: m.downstream_calls, max: b.max_downstream });
    }
    if v.is_empty() { Ok(()) } else { Err(BudgetError::Exceeded(v)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn within_budget_passes_including_exact_limits() {
        let mut m = CostMeter::default();
        m.query(100);
        m.query(100);
        assert_eq!(check("GET /api/v1/pools", &m), Ok(()));
    }

    #[test]
    fn n_plus_one_regression_is_caught() {
        let mut m = CostMeter::default();
        for _ in 0..21 {
            m.query(1);
        }
        assert_eq!(
            check("GET /api/v1/pools", &m),
            Err(BudgetError::Exceeded(vec![Violation::RoundTrips { used: 21, max: 2 }]))
        );
    }

    #[test]
    fn reports_every_violated_dimension() {
        let mut m = CostMeter::default();
        m.query(1_000);
        m.downstream();
        let Err(BudgetError::Exceeded(v)) = check("GET /api/v1/stats", &m) else { panic!() };
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn downstream_budget_enforced() {
        let mut m = CostMeter::default();
        m.query(1);
        m.downstream();
        assert!(check("GET /api/v1/quote", &m).is_ok());
        m.downstream();
        assert!(check("GET /api/v1/quote", &m).is_err());
    }

    #[test]
    fn unknown_route_fails_closed_and_routes_are_unique() {
        assert_eq!(check("GET /nope", &CostMeter::default()), Err(BudgetError::NoBudget));
        for (i, a) in BUDGETS.iter().enumerate() {
            assert!(BUDGETS[i + 1..].iter().all(|b| b.route != a.route));
        }
    }

    #[test]
    fn row_counter_saturates() {
        let mut m = CostMeter::default();
        m.query(u32::MAX);
        m.query(5);
        assert_eq!(m.rows, u32::MAX);
    }
}
