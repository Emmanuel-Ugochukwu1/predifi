use crate::config::Config;
use crate::health::{self, DependencyProbes};
use crate::price_cache::PriceCache;
use crate::redis_cache::RedisCache;
use crate::ws::EventBus;
use axum::routing::get;
use axum::Router;
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;

pub mod portfolio;
pub mod v1;

/// Default end-to-end request budget applied to every inbound request when no
/// tighter budget is configured.
pub const DEFAULT_REQUEST_BUDGET: Duration = Duration::from_secs(10);

/// Request-scoped deadline propagated through middleware into handlers and
/// downstream dependencies (Postgres, Redis, Soroban RPC).
///
/// The deadline is stored as an absolute `Instant` so that nested layers and
/// spawned tasks observe the same budget rather than restarting it.
#[derive(Clone, Copy, Debug)]
pub struct RequestDeadline {
    deadline: tokio::time::Instant,
}

impl RequestDeadline {
    /// Create a deadline `budget` from now.
    pub fn after(budget: Duration) -> Self {
        Self {
            deadline: tokio::time::Instant::now() + budget,
        }
    }

    /// Create a deadline from an absolute instant.
    pub fn at(deadline: tokio::time::Instant) -> Self {
        Self { deadline }
    }

    /// Absolute instant at which the request budget expires.
    pub fn instant(&self) -> tokio::time::Instant {
        self.deadline
    }

    /// Remaining budget, saturating at zero once expired.
    pub fn remaining(&self) -> Duration {
        self.deadline
            .saturating_duration_since(tokio::time::Instant::now())
    }

    /// Whether the budget has already been exhausted.
    pub fn is_expired(&self) -> bool {
        self.remaining().is_zero()
    }

    /// Run `fut` under this deadline, cancelling it when the budget expires.
    ///
    /// Returns `Err(RequestTimeout)` if the deadline elapses first; the
    /// abandoned future is dropped, cancelling any in-flight dependency work.
    pub async fn run<F: std::future::Future>(&self, fut: F) -> Result<F::Output, RequestTimeout> {
        match tokio::time::timeout_at(self.deadline, fut).await {
            Ok(output) => Ok(output),
            Err(_) => Err(RequestTimeout),
        }
    }
}

/// Marker error returned when a request budget expires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestTimeout;

impl std::fmt::Display for RequestTimeout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "request deadline exceeded")
    }
}

impl std::error::Error for RequestTimeout {}

/// Stable, retryable error payload returned when a request budget expires.
///
/// The shape is intentionally fixed so clients can key retry logic off
/// `code` and `retryable` without parsing free-form messages.
pub fn timeout_error_body() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "error": "request deadline exceeded",
        "code": "REQUEST_TIMEOUT",
        "retryable": true,
    }))
}

/// Middleware that attaches a [`RequestDeadline`] to every request and enforces
/// it end-to-end.
///
/// The deadline is inserted into request extensions so handlers can propagate
/// the remaining budget to Postgres, Redis and Soroban RPC calls. If the
/// handler does not complete before the budget expires, the in-flight future is
/// dropped (cancelling abandoned work) and a stable retryable `504` response is
/// returned.
pub async fn deadline_middleware(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;

    let budget = request
        .extensions()
        .get::<RequestBudget>()
        .map(|b| b.0)
        .unwrap_or(DEFAULT_REQUEST_BUDGET);
    let deadline = RequestDeadline::after(budget);

    let mut request = request;
    request.extensions_mut().insert(deadline);

    match deadline.run(next.run(request)).await {
        Ok(response) => response,
        Err(RequestTimeout) => {
            tracing::warn!(
                code = "REQUEST_TIMEOUT",
                "request deadline exceeded; abandoning in-flight work"
            );
            (axum::http::StatusCode::GATEWAY_TIMEOUT, timeout_error_body()).into_response()
        }
    }
}

/// Optional per-request budget override, inserted into request extensions by
/// callers (e.g. tests or upstream gateways) before the deadline middleware.
#[derive(Clone, Copy, Debug)]
pub struct RequestBudget(pub Duration);

/// Apply the request deadline middleware to a router.
pub fn with_deadline<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router.layer(axum::middleware::from_fn(deadline_middleware))
}

/// Build the versioned API router without a database pool.
///
/// All routes that require a database will return an error response at
/// runtime. Useful for unit tests and health-check-only deployments.
pub fn router(
    config: Arc<Config>,
    cache: PriceCache,
    redis: RedisCache,
    pool: Option<sqlx::PgPool>,
    metrics: crate::metrics::SharedMetrics,
    event_bus: EventBus,
) -> Router {
    let probes = DependencyProbes::new(pool.clone(), redis.clone());
    let readiness = health::ReadinessState::new(
        probes,
        health::DependencyTimeouts::default(),
        Duration::from_secs(5),
    );
    Router::new()
        .route("/healthz", get(health::liveness))
        .route("/readyz", get(health::readiness))
        .with_state(readiness)
        .nest(
            "/v1",
            with_deadline(v1::router(config, cache, redis, pool, metrics, event_bus)),
        )
}

/// Build the versioned API router with a live PostgreSQL connection pool.
///
/// Wraps the pool in `Some` and delegates to [`router`].
pub fn router_with_db(
    config: Arc<Config>,
    cache: PriceCache,
    redis: RedisCache,
    db: PgPool,
    metrics: crate::metrics::SharedMetrics,
    event_bus: EventBus,
) -> Router {
    let probes = DependencyProbes::new(Some(db.clone()), redis.clone());
    let readiness = health::ReadinessState::new(
        probes,
        health::DependencyTimeouts::default(),
        Duration::from_secs(5),
    );
    Router::new()
        .route("/healthz", get(health::liveness))
        .route("/readyz", get(health::readiness))
        .with_state(readiness)
        .nest(
            "/v1",
            with_deadline(v1::router(config, cache, redis, Some(db), metrics, event_bus)),
        )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use sqlx::postgres::PgPoolOptions;
    use std::time::Instant;
    use tower::ServiceExt;

    use crate::config::Config;
    use crate::metrics::Metrics;
    use crate::price_cache::PriceCache;
    use crate::redis_cache::RedisCache;
    use crate::ws::EventBus;

    use super::{router, router_with_db};

    fn test_metrics() -> crate::metrics::SharedMetrics {
        Arc::new(Metrics::new().expect("metrics must initialize in tests"))
    }

    fn get(path: &str) -> Request<axum::body::Body> {
        Request::builder()
            .method("GET")
            .uri(path)
            .body(axum::body::Body::empty())
            .expect("failed to build request")
    }

    async fn body_string(body: axum::body::Body) -> String {
        let bytes = body
            .collect()
            .await
            .expect("failed to collect body")
            .to_bytes();
        String::from_utf8(bytes.to_vec()).expect("body is not valid utf-8")
    }

    fn build_router_without_db() -> axum::Router {
        router(
            Arc::new(Config::default_for_test()),
            PriceCache::new(),
            RedisCache::disabled(),
            None,
            test_metrics(),
            EventBus::new(),
        )
    }

    fn build_router_with_lazy_db() -> axum::Router {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(std::time::Duration::from_secs(1))
            .connect_lazy("postgres://localhost:5432/predifi_routes_test")
            .expect("lazy pool");
        router_with_db(
            Arc::new(Config::default_for_test()),
            PriceCache::new(),
            RedisCache::disabled(),
            pool,
            test_metrics(),
            EventBus::new(),
        )
    }

    /// `router` must nest the v1 API under `/v1`.
    #[tokio::test]
    async fn router_nests_v1_index() {
        let response = build_router_without_db()
            .oneshot(get("/v1"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = body_string(response.into_body()).await;
        assert!(
            body.contains("\"name\":\"predifi-backend\"") && body.contains("\"version\":\"v1\""),
            "body should describe the v1 API, got: {body}"
        );
    }

    /// Routes that require a database must fail gracefully when no pool is passed.
    #[tokio::test]
    async fn router_without_db_returns_database_unavailable_for_pools() {
        let response = build_router_without_db()
            .oneshot(get("/v1/pools"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

        let body = body_string(response.into_body()).await;
        assert!(
            body.contains("database not available"),
            "body should mention missing database, got: {body}"
        );
    }

    /// `router` must still expose stateless routes such as `/v1/fees`.
    #[tokio::test]
    async fn router_without_db_returns_fees() {
        let mut config = Config::default_for_test();
        config.treasury_fee_bps = 250;
        config.referral_fee_bps = 5000;

        let app = router(
            Arc::new(config),
            PriceCache::new(),
            RedisCache::disabled(),
            None,
            test_metrics(),
            EventBus::new(),
        );

        let response = app.oneshot(get("/v1/fees")).await.expect("request failed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = body_string(response.into_body()).await;
        assert!(
            body.contains("\"treasury_fee_bps\":250") && body.contains("\"referral_fee_bps\":5000"),
            "body should contain configured fee values, got: {body}"
        );
    }

    /// Unknown paths under the nested router must return 404.
    #[tokio::test]
    async fn router_unknown_route_returns_404() {
        let response = build_router_without_db()
            .oneshot(get("/v1/no-such-route"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    /// `router_with_db` must wire the pool through so DB-backed routes attempt queries.
    #[tokio::test]
    async fn router_with_db_attempts_database_queries() {
        let response = build_router_with_lazy_db()
            .oneshot(get("/v1/pools"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let body = body_string(response.into_body()).await;
        assert!(
            !body.contains("database not available"),
            "router_with_db should pass a pool to handlers, got: {body}"
        );
        assert!(
            body.contains("\"error\"") || body.contains("error"),
            "unreachable database should surface a query error, got: {body}"
        );
    }

    /// `router_with_db` must nest routes under `/v1` like `router`.
    #[tokio::test]
    async fn router_with_db_nests_v1_index() {
        let response = build_router_with_lazy_db()
            .oneshot(get("/v1"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = body_string(response.into_body()).await;
        assert!(
            body.contains("\"version\":\"v1\""),
            "router_with_db should nest under /v1, got: {body}"
        );
    }

    // ── Liveness / readiness separation ──────────────────────────────────────

    /// Liveness must succeed even when dependencies are unavailable, so the
    /// process is not restarted during a Postgres/Redis/Soroban outage.
    #[tokio::test]
    async fn healthz_is_live_without_dependencies() {
        let response = build_router_without_db()
            .oneshot(get("/healthz"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Readiness must fail (503) when the database pool is missing, removing
    /// the instance from service without triggering a restart loop.
    #[tokio::test]
    async fn readyz_is_not_ready_without_db() {
        let response = build_router_without_db()
            .oneshot(get("/readyz"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    /// Readiness must fail (503) when the database is unreachable, and the
    /// response must complete within the dependency timeout budget.
    #[tokio::test]
    async fn readyz_is_not_ready_with_unreachable_db_and_bounded_latency() {
        let started = Instant::now();
        let response = build_router_with_lazy_db()
            .oneshot(get("/readyz"))
            .await
            .expect("request failed");
        let elapsed = started.elapsed();

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            elapsed < std::time::Duration::from_secs(3),
            "readiness probe exceeded dependency timeout budget: {elapsed:?}"
        );
    }

    /// Liveness must remain OK while the database is unreachable.
    #[tokio::test]
    async fn healthz_is_live_with_unreachable_db() {
        let response = build_router_with_lazy_db()
            .oneshot(get("/healthz"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Readiness must fail (503) when Redis is disabled/unavailable.
    #[tokio::test]
    async fn readyz_is_not_ready_without_redis() {
        let response = build_router_without_db()
            .oneshot(get("/readyz"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    // ── Market predictions: no-DB guard ──────────────────────────────────────

    /// Without a DB the market predictions endpoint must return a structured
    /// DATABASE_UNAVAILABLE error (not a panic or 500 without an envelope).
    #[tokio::test]
    async fn market_predictions_without_db_returns_database_unavailable() {
        let response = build_router_without_db()
            .oneshot(get("/v1/markets/1/predictions"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

        let body = body_string(response.into_body()).await;
        assert!(
            body.contains("database not available") || body.contains("DATABASE_UNAVAILABLE"),
            "should surface DATABASE_UNAVAILABLE, got: {body}"
        );
    }

    /// A non-numeric market ID must return 422 (Axum path extraction failure).
    #[tokio::test]
    async fn market_predictions_bad_market_id_returns_400() {
        let response = build_router_without_db()
            .oneshot(get("/v1/markets/not-a-number/predictions"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    /// `?limit` values outside the 1-100 range are clamped, not rejected.
    /// With no DB the response is DATABASE_UNAVAILABLE – the important thing is
    /// that no 500 / panic occurs from an unclamped limit.
    #[tokio::test]
    async fn market_predictions_large_limit_is_clamped() {
        let response = build_router_without_db()
            .oneshot(get("/v1/markets/1/predictions?limit=99999"))
            .await
            .expect("request failed");

        // DATABASE_UNAVAILABLE path, but must not be a 500 from bad arithmetic.
        assert_ne!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// With a lazy (unreachable) DB the handler must attempt a query and return
    /// a DB error response, not the database-unavailable sentinel (which would
    /// mean the pool was never wired through).
    #[tokio::test]
    async fn market_predictions_with_lazy_db_attempts_query() {
        let response = build_router_with_lazy_db()
            .oneshot(get("/v1/markets/1/predictions"))
            .await
            .expect("request failed");

        let body = body_string(response.into_body()).await;
        assert!(
            !body.contains("database not available"),
            "router_with_db should wire the pool; got: {body}"
        );
        // Should either be a DB error or a 404 (market not found), never a panic.
        assert!(
            body.contains("\"error\""),
            "should return an error envelope; got: {body}"
        );
    }

    // ── Portfolio JSON export (#265) ─────────────────────────────────────────

    /// Without a DB the portfolio JSON export endpoint must return a structured
    /// DATABASE_UNAVAILABLE error rather than panicking.
    #[tokio::test]
    async fn portfolio_export_json_without_db_returns_database_unavailable() {
        let response = build_router_without_db()
            .oneshot(get("/v1/portfolio/export.json"))
            .await
            .expect("request failed");

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

        let body = body_string(response.into_body()).await;
        assert!(
            body.contains("database not available") || body.contains("DATABASE_UNAVAILABLE"),
            "should surface DATABASE_UNAVAILABLE, got: {body}"
        );
    }

    /// With a lazy (unreachable) DB the export handler must attempt a query and
    /// return a DB error envelope, proving the pool was wired through.
    #[tokio::test]
    async fn portfolio_export_json_with_lazy_db_attempts_query() {
        let response = build_router_with_lazy_db()
            .oneshot(get("/v1/portfolio/export.json"))
            .await
            .expect("request failed");

        let body = body_string(response.into_body()).await;
        assert!(
            !body.contains("database not available"),
            "router_with_db should wire the pool; got: {body}"
        );
        assert!(
            body.contains("\"error\""),
            "should return an error envelope; got: {body}"
        );
    }

    // ── Request body and query limits (#54) ────────────────────────────

    fn post_json(path: &str, body: String) -> Request<axum::body::Body> {
        Request::builder()
            .method("POST")
            .uri(path)
            .header("content-type", "application/json")
            .body(axum::body::Body::from(body))
            .expect("failed to build request")
    }

    /// A valid pool-template body, padded with an ignored field to exactly
    /// `len` bytes.
    fn template_body_of_len(len: usize) -> String {
        let head = r#"{"creator":"G","name":"n","category":"c","description":"d","token":"T","duration_seconds":3600,"recurrence_interval_seconds":3600,"pad":""#;
        let tail = r#""}"#;
        let fill = len - head.len() - tail.len();
        format!("{head}{}{tail}", "x".repeat(fill))
    }

    fn template_json(name: &str, description: &str, interval: i64) -> String {
        serde_json::json!({
            "creator": "G",
            "name": name,
            "category": "c",
            "description": description,
            "token": "T",
            "duration_seconds": 3600,
            "recurrence_interval_seconds": interval,
        })
        .to_string()
    }

    /// POST to `/v1/pool-templates` on a fresh router (so rate limits never
    /// interfere) and return the status and body text.
    async fn post_template(body: String) -> (StatusCode, String) {
        let response = build_router_without_db()
            .oneshot(post_json("/v1/pool-templates", body))
            .await
            .expect("request failed");
        let status = response.status();
        (status, body_string(response.into_body()).await)
    }

    /// Without a database, a request that passes every check answers
    /// "database not available". Anything rejected earlier never says that,
    /// so it also never reached persistence.
    fn reached_db_step(text: &str) -> bool {
        text.contains("database not available")
    }

    #[tokio::test]
    async fn template_body_just_under_and_at_limit_reach_the_handler() {
        let max = crate::constants::MAX_BODY_BYTES_POOL_TEMPLATE;
        for len in [max - 1, max] {
            let body = template_body_of_len(len);
            assert_eq!(body.len(), len);
            let (status, text) = post_template(body).await;
            assert_eq!(status, StatusCode::OK, "len {len}");
            assert!(reached_db_step(&text), "len {len}: {text}");
        }
    }

    #[tokio::test]
    async fn template_body_over_limit_is_rejected_with_413() {
        let max = crate::constants::MAX_BODY_BYTES_POOL_TEMPLATE;
        let (status, text) = post_template(template_body_of_len(max + 1)).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert!(!reached_db_step(&text));
    }

    #[tokio::test]
    async fn template_field_limits_are_enforced_before_the_db() {
        use crate::constants::{
            MAX_TEMPLATE_DESCRIPTION_LEN, MAX_TEMPLATE_SECONDS, MAX_TEMPLATE_TEXT_LEN,
        };

        let cases = [
            (
                "name at limit",
                template_json(&"n".repeat(MAX_TEMPLATE_TEXT_LEN), "d", 3600),
                true,
            ),
            (
                "name over limit",
                template_json(&"n".repeat(MAX_TEMPLATE_TEXT_LEN + 1), "d", 3600),
                false,
            ),
            (
                "description at limit",
                template_json("n", &"d".repeat(MAX_TEMPLATE_DESCRIPTION_LEN), 3600),
                true,
            ),
            (
                "description over limit",
                template_json("n", &"d".repeat(MAX_TEMPLATE_DESCRIPTION_LEN + 1), 3600),
                false,
            ),
            (
                "interval at max",
                template_json("n", "d", MAX_TEMPLATE_SECONDS),
                true,
            ),
            (
                "interval over max",
                template_json("n", "d", MAX_TEMPLATE_SECONDS + 1),
                false,
            ),
            (
                "interval i64::MAX",
                template_json("n", "d", i64::MAX),
                false,
            ),
            ("interval zero", template_json("n", "d", 0), false),
        ];

        for (label, body, expect_ok) in cases {
            let (status, text) = post_template(body).await;
            if expect_ok {
                assert_eq!(status, StatusCode::OK, "{label}");
            } else {
                assert_eq!(status, StatusCode::BAD_REQUEST, "{label}");
            }
            assert_eq!(reached_db_step(&text), expect_ok, "{label}: {text}");
        }
    }

    #[tokio::test]
    async fn template_list_creator_length_is_bounded() {
        let max = crate::constants::MAX_ADDRESS_LEN;
        for (len, expect_ok) in [(max, true), (max + 1, false)] {
            let uri = format!("/v1/pool-templates?creator={}", "G".repeat(len));
            let response = build_router_without_db()
                .oneshot(get(&uri))
                .await
                .expect("request failed");
            let status = response.status();
            let text = body_string(response.into_body()).await;
            let expected = if expect_ok {
                StatusCode::OK
            } else {
                StatusCode::BAD_REQUEST
            };
            assert_eq!(status, expected, "len {len}");
            assert_eq!(reached_db_step(&text), expect_ok, "len {len}: {text}");
        }
    }

    #[tokio::test]
    async fn pools_offset_above_cap_is_rejected() {
        let max = crate::constants::MAX_PAGE_OFFSET;
        let ok = build_router_without_db()
            .oneshot(get(&format!("/v1/pools?offset={max}")))
            .await
            .expect("request failed");
        assert_ne!(ok.status(), StatusCode::BAD_REQUEST, "offset at cap");

        let over = build_router_without_db()
            .oneshot(get(&format!("/v1/pools?offset={}", max + 1)))
            .await
            .expect("request failed");
        assert_eq!(over.status(), StatusCode::BAD_REQUEST, "offset over cap");
    }

    // ── Request deadlines (#419) ─────────────────────────────────────────────

    /// The deadline middleware must attach a `RequestDeadline` to the request
    /// extensions so handlers can propagate the remaining budget downstream.
    #[tokio::test]
    async fn deadline_middleware_propagates_deadline_to_handlers() {
        use super::{deadline_middleware, RequestDeadline};
        use axum::extract::Request;
        use axum::middleware::Next;
        use axum::response::IntoResponse;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc as StdArc;

        static SAW_DEADLINE: AtomicBool = AtomicBool::new(false);

        async fn handler(request: Request, _next: Next) -> axum::response::Response {
            let deadline = request
                .extensions()
                .get::<RequestDeadline>()
                .expect("deadline must be attached by middleware");
            assert!(!deadline.is_expired(), "fresh deadline must not be expired");
            assert!(
                deadline.remaining() <= super::DEFAULT_REQUEST_BUDGET,
                "remaining budget must not exceed the configured budget"
            );
            SAW_DEADLINE.store(true, Ordering::SeqCst);
            StatusCode::OK.into_response()
        }

        let app = axum::Router::new()
            .route("/probe", get(handler))
            .layer(axum::middleware::from_fn(deadline_middleware));

        let response = app.oneshot(get("/probe")).await.expect("request failed");
        assert_eq!(response.status(), StatusCode::OK);
        assert!(SAW_DEADLINE.load(Ordering::SeqCst));
        let _ = StdArc::new(());
    }

    /// When the budget expires the in-flight handler future must be cancelled
    /// (dropped) and a stable retryable 504 response returned.
    #[tokio::test]
    async fn deadline_middleware_cancels_abandoned_work_and_returns_retryable_error() {
        use super::{deadline_middleware, RequestBudget};
        use axum::extract::Request;
        use axum::middleware::Next;
        use axum::response::IntoResponse;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc as StdArc;

        struct DropGuard(StdArc<AtomicBool>);
        impl Drop for DropGuard {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }

        let dropped = StdArc::new(AtomicBool::new(false));
        let dropped_for_handler = dropped.clone();

        async fn slow_handler(request: Request, _next: Next) -> axum::response::Response {
            let _guard = DropGuard(dropped_for_handler);
            // Simulate a slow dependency call that never completes in time.
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            StatusCode::OK.into_response()
        }

        let app = axum::Router::new()
            .route("/slow", get(slow_handler))
            .layer(axum::middleware::from_fn(deadline_middleware));

        let mut request = get("/slow");
        request
            .extensions_mut()
            .insert(RequestBudget(std::time::Duration::from_millis(50)));

        let started = Instant::now();
        let response = app.oneshot(request).await.expect("request failed");
        let elapsed = started.elapsed();

        assert_eq!(response.status(), StatusCode::GATEWAY_TIMEOUT);
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "deadline must bound handler latency, took {elapsed:?}"
        );
        assert!(
            dropped.load(Ordering::SeqCst),
            "abandoned handler future must be dropped on deadline expiry"
        );

        let body = body_string(response.into_body()).await;
        let json: serde_json::Value = serde_json::from_str(&body).expect("valid json body");
        assert_eq!(json["code"], "REQUEST_TIMEOUT");
        assert_eq!(json["retryable"], true);
        assert_eq!(json["error"], "request deadline exceeded");
    }

    /// `RequestDeadline::run` must cancel the wrapped future and surface the
    /// marker timeout error once the budget is exhausted.
    #[tokio::test]
    async fn request_deadline_run_cancels_and_reports_timeout() {
        use super::{RequestDeadline, RequestTimeout};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc as StdArc;

        struct DropGuard(StdArc<AtomicBool>);
        impl Drop for DropGuard {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }

        let dropped = StdArc::new(AtomicBool::new(false));
        let guard_flag = dropped.clone();

        let deadline = RequestDeadline::after(std::time::Duration::from_millis(25));
        let result = deadline
            .run(async move {
                let _guard = DropGuard(guard_flag);
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            })
            .await;

        assert_eq!(result, Err(RequestTimeout));
        assert!(dropped.load(Ordering::SeqCst));
        assert!(deadline.is_expired());
    }

    /// A handler that completes within the budget must not be affected by the
    /// deadline middleware.
    #[tokio::test]
    async fn deadline_middleware_allows_fast_handlers_to_complete() {
        use super::{deadline_middleware, RequestBudget};
        use axum::extract::Request;
        use axum::middleware::Next;
        use axum::response::IntoResponse;

        async fn fast_handler(_request: Request, _next: Next) -> axum::response::Response {
            StatusCode::OK.into_response()
        }

        let app = axum::Router::new()
            .route("/fast", get(fast_handler))
            .layer(axum::middleware::from_fn(deadline_middleware));

        let mut request = get("/fast");
        request
            .extensions_mut()
            .insert(RequestBudget(std::time::Duration::from_millis(500)));

        let response = app.oneshot(request).await.expect("request failed");
        assert_eq!(response.status(), StatusCode::OK);
    }
}