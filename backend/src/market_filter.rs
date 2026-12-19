//! Typed, composable market-filter contract (#423).
//!
//! Parses raw query pairs into a validated [`MarketFilterSpec`]. The existing
//! single-value parameters of `GET /api/v1/pools` (`status`, `category`,
//! `creator`, `outcome`, `end_time_min|max`, aliases `from_time|to_time`) keep
//! their meaning; each of `status`, `category`, `creator` and `outcome`
//! additionally accepts a comma-separated list (OR within a field, AND across
//! fields). Complexity is capped so a request cannot fan out into an
//! unbounded query plan.

pub const MAX_VALUES_PER_FILTER: usize = 5;
pub const MAX_COMPLEXITY: usize = 12;
pub const MAX_VALUE_LEN: usize = 64;
const MIN_TS: i64 = 1_577_836_800; // 2020-01-01
const MAX_TS: i64 = 4_102_444_800; // 2100-01-01

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    Closed,
    Settled,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarketFilterSpec {
    pub states: Vec<State>,
    pub categories: Vec<String>,
    pub creators: Vec<String>,
    pub outcomes: Vec<String>,
    pub end_time_min: Option<i64>,
    pub end_time_max: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterError {
    UnknownParameter(String),
    DuplicateParameter(String),
    InvalidValue { field: &'static str, reason: &'static str },
    TooManyValues(&'static str),
    TooComplex,
    Contradictory(&'static str),
}

fn split(field: &'static str, raw: &str) -> Result<Vec<String>, FilterError> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split(',').map(str::trim) {
        if part.is_empty() || part.len() > MAX_VALUE_LEN || part.chars().any(char::is_control) {
            return Err(FilterError::InvalidValue { field, reason: "empty, oversized or control characters" });
        }
        if !out.iter().any(|p| p == part) {
            out.push(part.to_string());
        }
    }
    if out.len() > MAX_VALUES_PER_FILTER {
        return Err(FilterError::TooManyValues(field));
    }
    Ok(out)
}

fn ts(field: &'static str, raw: &str) -> Result<i64, FilterError> {
    let v: i64 = raw
        .trim()
        .parse()
        .map_err(|_| FilterError::InvalidValue { field, reason: "expected unix seconds" })?;
    if !(MIN_TS..=MAX_TS).contains(&v) {
        return Err(FilterError::InvalidValue { field, reason: "timestamp outside 2020..2100" });
    }
    Ok(v)
}

impl MarketFilterSpec {
    pub fn parse(pairs: &[(&str, &str)]) -> Result<Self, FilterError> {
        let mut spec = Self::default();
        let mut seen: Vec<&str> = Vec::new();
        for (k, v) in pairs {
            // Paging/sorting are handled by the pagination contract.
            if matches!(*k, "limit" | "offset" | "sort_by") {
                continue;
            }
            let canonical = match *k {
                "from_time" => "end_time_min",
                "to_time" => "end_time_max",
                other => other,
            };
            if seen.contains(&canonical) {
                return Err(FilterError::DuplicateParameter(canonical.to_string()));
            }
            seen.push(canonical);
            match canonical {
                "status" => {
                    for s in split("status", v)? {
                        spec.states.push(match s.as_str() {
                            "active" => State::Active,
                            "closed" => State::Closed,
                            "settled" => State::Settled,
                            _ => return Err(FilterError::InvalidValue { field: "status", reason: "unknown state" }),
                        });
                    }
                }
                "category" => spec.categories = split("category", v)?,
                "creator" => {
                    spec.creators = split("creator", v)?;
                    if spec.creators.iter().any(|c| c.len() != 56 || !(c.starts_with('G') || c.starts_with('C'))) {
                        return Err(FilterError::InvalidValue { field: "creator", reason: "expected 56-char Stellar address" });
                    }
                }
                "outcome" => spec.outcomes = split("outcome", v)?,
                "end_time_min" => spec.end_time_min = Some(ts("end_time_min", v)?),
                "end_time_max" => spec.end_time_max = Some(ts("end_time_max", v)?),
                other => return Err(FilterError::UnknownParameter(other.to_string())),
            }
        }
        spec.validate()?;
        Ok(spec)
    }

    /// Number of predicate terms the query planner would have to evaluate.
    pub fn complexity(&self) -> usize {
        self.states.len()
            + self.categories.len()
            + self.creators.len()
            + self.outcomes.len()
            + usize::from(self.end_time_min.is_some())
            + usize::from(self.end_time_max.is_some())
    }

    fn validate(&mut self) -> Result<(), FilterError> {
        if self.complexity() > MAX_COMPLEXITY {
            return Err(FilterError::TooComplex);
        }
        if let (Some(a), Some(b)) = (self.end_time_min, self.end_time_max) {
            if a > b {
                return Err(FilterError::Contradictory("end_time_min > end_time_max"));
            }
        }
        if !self.outcomes.is_empty() {
            // Existing rule: outcome only applies to settled markets; default to settled.
            if self.states.is_empty() {
                self.states.push(State::Settled);
            } else if self.states.iter().any(|s| *s != State::Settled) {
                return Err(FilterError::Contradictory("outcome requires status=settled"));
            }
        }
        if self.states.is_empty() {
            self.states.push(State::Active); // existing default
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: &str = "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    #[test]
    fn defaults_preserve_existing_behaviour() {
        let s = MarketFilterSpec::parse(&[("limit", "20")]).unwrap();
        assert_eq!(s.states, vec![State::Active]);
        let s = MarketFilterSpec::parse(&[("outcome", "1")]).unwrap();
        assert_eq!(s.states, vec![State::Settled]);
    }

    #[test]
    fn composes_lists_and_aliases() {
        let s = MarketFilterSpec::parse(&[
            ("status", "active,closed"),
            ("category", "Sports, Crypto,Sports"),
            ("from_time", "1700000000"),
            ("to_time", "1800000000"),
        ])
        .unwrap();
        assert_eq!(s.states, vec![State::Active, State::Closed]);
        assert_eq!(s.categories, vec!["Sports", "Crypto"]);
        assert_eq!((s.end_time_min, s.end_time_max), (Some(1_700_000_000), Some(1_800_000_000)));
    }

    #[test]
    fn rejects_contradictions() {
        assert!(matches!(
            MarketFilterSpec::parse(&[("status", "active"), ("outcome", "1")]),
            Err(FilterError::Contradictory(_))
        ));
        assert!(matches!(
            MarketFilterSpec::parse(&[("end_time_min", "1800000000"), ("end_time_max", "1700000000")]),
            Err(FilterError::Contradictory(_))
        ));
    }

    #[test]
    fn caps_values_and_complexity() {
        assert_eq!(
            MarketFilterSpec::parse(&[("category", "a,b,c,d,e,f")]),
            Err(FilterError::TooManyValues("category"))
        );
        let five = "a,b,c,d,e";
        let r = MarketFilterSpec::parse(&[
            ("category", five),
            ("outcome", five),
            ("status", "settled"),
            ("end_time_min", "1700000000"),
            ("end_time_max", "1800000000"),
            ("creator", &format!("{G},{G}x")),
        ]);
        assert!(r.is_err());
        let max = MarketFilterSpec::parse(&[("category", five), ("outcome", five), ("status", "settled")]).unwrap();
        assert!(max.complexity() <= MAX_COMPLEXITY);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(matches!(MarketFilterSpec::parse(&[("bogus", "1")]), Err(FilterError::UnknownParameter(_))));
        assert!(matches!(
            MarketFilterSpec::parse(&[("status", "active"), ("status", "closed")]),
            Err(FilterError::DuplicateParameter(_))
        ));
        assert!(MarketFilterSpec::parse(&[("status", "weird")]).is_err());
        assert!(MarketFilterSpec::parse(&[("category", "a,,b")]).is_err());
        assert!(MarketFilterSpec::parse(&[("category", "a\nb")]).is_err());
        assert!(MarketFilterSpec::parse(&[("creator", "short")]).is_err());
        assert!(MarketFilterSpec::parse(&[("end_time_min", "5")]).is_err());
        assert!(MarketFilterSpec::parse(&[("end_time_min", "abc")]).is_err());
    }

    #[test]
    fn valid_creator_accepted() {
        let s = MarketFilterSpec::parse(&[("creator", G)]).unwrap();
        assert_eq!(s.creators.len(), 1);
    }
}
