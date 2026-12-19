//! Typed configuration registry and documentation generator (#422).
//!
//! [`CONFIG_VARS`] is the single source of truth for environment variable
//! names, types, defaults, sensitivity and production requirements. The
//! operator reference `docs/CONFIGURATION.md` is rendered from it with
//! `cargo run --bin config_docs`, and the tests in this module fail CI when
//! the registry, `config.rs`, `.env.example` or the generated document drift.
//!
//! Sensitive variables never carry a default or example value: the registry
//! and the rendered output contain names only, so no secret can leak.

/// One documented environment variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigVar {
    pub name: &'static str,
    pub ty: &'static str,
    /// `None` when there is no safe public default (required or sensitive).
    pub default: Option<&'static str>,
    pub sensitive: bool,
    pub required_in_production: bool,
}

pub const CONFIG_VARS: &[ConfigVar] = &[
    ConfigVar { name: "PREDIFI_APP_HOST", ty: "string", default: Some("0.0.0.0"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_APP_PORT", ty: "u16", default: Some("3000"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DATABASE_URL", ty: "string", default: None, sensitive: true, required_in_production: true },
    ConfigVar { name: "PREDIFI_DB_MAX_CONNECTIONS", ty: "u32", default: Some("10"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_MIN_CONNECTIONS", ty: "u32", default: Some("1"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_ACQUIRE_TIMEOUT_SECS", ty: "u64", default: Some("30"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_CONNECT_MAX_ATTEMPTS", ty: "u32", default: Some("5"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_CONNECT_BASE_DELAY_MS", ty: "u64", default: Some("200"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_CONNECT_MAX_DELAY_MS", ty: "u64", default: Some("5000"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_CONNECT_TIMEOUT_SECS", ty: "u64", default: Some("10"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_HEALTH_TIMEOUT_SECS", ty: "u64", default: Some("2"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_HEALTH_RETRY_COUNT", ty: "u8", default: Some("3"), sensitive: false, required_in_production: false },
    ConfigVar { name: "RPC_TIMEOUT_SECS", ty: "u64", default: Some("30"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_SHUTDOWN_TIMEOUT_SECS", ty: "u64", default: Some("30"), sensitive: false, required_in_production: false },
    ConfigVar { name: "RUST_LOG", ty: "string", default: Some("info"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_TREASURY_FEE_BPS", ty: "u32", default: Some("300"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_REFERRAL_FEE_BPS", ty: "u32", default: Some("5000"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_STELLAR_RPC_URL", ty: "string", default: Some("https://soroban-testnet.stellar.org"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_REDIS_URL", ty: "string", default: None, sensitive: true, required_in_production: true },
    ConfigVar { name: "PREDIFI_REDIS_REQUIRED", ty: "bool", default: Some("false"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_POOL_NEGATIVE_CACHE_TTL_SECS", ty: "u64", default: Some("5"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_SECRET_KEY", ty: "string", default: None, sensitive: true, required_in_production: true },
    ConfigVar { name: "PREDIFI_JWT_KEY_VERSION", ty: "u64", default: Some("0"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_INDEXER_MAX_BATCH_SIZE", ty: "usize", default: Some("500"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_APP_ENV", ty: "string", default: Some("development"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_QUOTA_MARKET_CREATE_PER_WINDOW", ty: "u32", default: Some("5"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_QUOTA_WALLET_ACTION_PER_WINDOW", ty: "u32", default: Some("30"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_QUOTA_WINDOW_SECS", ty: "u64", default: Some("60"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_QUOTA_NETWORK_MARKET_CREATE_PER_WINDOW", ty: "u32", default: Some("500"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_QUOTA_NETWORK_WALLET_ACTION_PER_WINDOW", ty: "u32", default: Some("3000"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_MIN_VALIDATION_COST", ty: "u32", default: Some("1"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_QUOTA_COMMENT_PER_WINDOW", ty: "u32", default: Some("20"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_QUOTA_NETWORK_COMMENT_PER_WINDOW", ty: "u32", default: Some("500"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_QUOTA_REPORT_PER_WINDOW", ty: "u32", default: Some("10"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_ABUSE_QUOTA_NETWORK_REPORT_PER_WINDOW", ty: "u32", default: Some("200"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_PER_NETWORK_BUDGET", ty: "u32", default: Some("1000"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_BUDGET_WINDOW_SECS", ty: "u64", default: Some("60"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_MAX_RETRIES", ty: "u8", default: Some("2"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_PROVIDER_UNHEALTHY_THRESHOLD", ty: "u8", default: Some("3"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_PROVIDER_HEALTHY_THRESHOLD", ty: "u8", default: Some("2"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_DISAGREEMENT_POLICY", ty: "string", default: Some("quorum"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_CONTRACT_MANIFEST_PATH", ty: "string", default: Some("deployments/contract-manifest.json"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_CONTRACT_ID", ty: "string", default: None, sensitive: false, required_in_production: true },
    ConfigVar { name: "PREDIFI_NETWORK_PASSPHRASE", ty: "string", default: Some("Test SDF Network"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_CONTRACT_INTERFACE_VERSION", ty: "u32", default: Some("1"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_CONTRACT_MANIFEST_MAX_AGE_SECS", ty: "u64", default: Some("86400"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_SERVER_MAX_CONNECTIONS", ty: "u32", default: Some("100"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_ADMIN_HEADROOM_CONNECTIONS", ty: "u32", default: Some("10"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_MAX_REPLICAS", ty: "u32", default: Some("1"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_POOL_SIZE_PER_REPLICA", ty: "u32", default: Some("10"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_AUXILIARY_SERVICES", ty: "u32", default: Some("0"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_DB_AUXILIARY_POOL_SIZE", ty: "u32", default: Some("10"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_NOTIFICATION_PROVIDER_URL", ty: "string", default: None, sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_NOTIFICATION_PROVIDER_KEY", ty: "string", default: None, sensitive: true, required_in_production: false },
    ConfigVar { name: "PREDIFI_NOTIFICATION_DUAL_KEY_ENABLED", ty: "bool", default: Some("false"), sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_CORS_ALLOWED_ORIGINS", ty: "csv", default: None, sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_WS_ALLOWED_ORIGINS", ty: "csv", default: None, sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_SENTRY_DSN", ty: "string", default: None, sensitive: true, required_in_production: false },
    ConfigVar { name: "PREDIFI_SEED_ALLOW_PRODUCTION", ty: "bool", default: None, sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_SEED_CONFIRM_DESTRUCTIVE", ty: "bool", default: None, sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_SEED_FIXTURE_NAMESPACE", ty: "string", default: None, sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_PRIORITY_CLASSES", ty: "csv", default: None, sensitive: false, required_in_production: false },
    ConfigVar { name: "PREDIFI_RPC_PROVIDER_FALLBACK_ORDER", ty: "csv", default: None, sensitive: false, required_in_production: false },
];

/// Render the registry as the `docs/CONFIGURATION.md` markdown document.
pub fn render_markdown() -> String {
    let mut out = String::from(
        "# Backend configuration\n\n\
         <!-- GENERATED by `cargo run --bin config_docs` from backend/src/config_docs.rs. Do not edit. -->\n\n\
         Sensitive variables are listed by name only; their values are never documented.\n\n\
         | Variable | Type | Default | Sensitive | Required in production |\n\
         |---|---|---|---|---|\n",
    );
    for v in CONFIG_VARS {
        let default = match (v.sensitive, v.default) {
            (true, _) => "_redacted_".to_string(),
            (false, Some(d)) => format!("`{d}`"),
            (false, None) => "_none_".to_string(),
        };
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} |\n",
            v.name,
            v.ty,
            default,
            if v.sensitive { "yes" } else { "no" },
            if v.required_in_production { "yes" } else { "no" },
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique() {
        let mut seen = HashSet::new();
        for v in CONFIG_VARS {
            assert!(seen.insert(v.name), "duplicate config var {}", v.name);
        }
    }

    #[test]
    fn sensitive_vars_have_no_default() {
        for v in CONFIG_VARS.iter().filter(|v| v.sensitive) {
            assert!(v.default.is_none(), "{} is sensitive but has a default", v.name);
        }
    }

    #[test]
    fn rendered_docs_never_contain_sensitive_defaults() {
        let doc = render_markdown();
        assert!(doc.contains("`PREDIFI_SECRET_KEY` | string | _redacted_"));
        assert!(!doc.contains("postgres://"));
        assert!(!doc.contains("do-not-use"));
    }

    /// Every variable `config.rs` reads by literal name must be registered.
    #[test]
    fn registry_covers_every_variable_read_by_config_rs() {
        let src = include_str!("config.rs");
        let registered: HashSet<_> = CONFIG_VARS.iter().map(|v| v.name).collect();
        let mut missing = Vec::new();
        for line in src.lines().flat_map(|l| l.split("vars,")).skip(1) {
            let t = line.trim_start();
            if let Some(rest) = t.strip_prefix('"') {
                if let Some(end) = rest.find('"') {
                    let name = &rest[..end];
                    let looks_like_env = name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                        && (name.starts_with("PREDIFI_") || name == "RPC_TIMEOUT_SECS" || name == "RUST_LOG");
                    if looks_like_env && !registered.contains(name) {
                        missing.push(name.to_string());
                    }
                }
            }
        }
        assert!(missing.is_empty(), "unregistered config vars: {missing:?}");
    }

    /// Stale-example detection: every `.env.example` variable is registered.
    /// Only names are compared; values are never read or printed.
    #[test]
    fn env_example_only_names_registered_variables() {
        let example = include_str!("../.env.example");
        let registered: HashSet<_> = CONFIG_VARS.iter().map(|v| v.name).collect();
        let stale: Vec<_> = example
            .lines()
            .map(|l| l.trim().trim_start_matches('#').trim())
            .filter_map(|l| l.split_once('='))
            .map(|(k, _)| k.trim())
            .filter(|k| (k.starts_with("PREDIFI_") || *k == "RPC_TIMEOUT_SECS" || *k == "RUST_LOG")
                && k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
            .filter(|k| !registered.contains(k))
            .map(str::to_string)
            .collect();
        assert!(stale.is_empty(), ".env.example has unregistered variables: {stale:?}");
    }

    /// Production-required variables must be present in `.env.example`.
    #[test]
    fn env_example_lists_production_required_variables() {
        let example = include_str!("../.env.example");
        for v in CONFIG_VARS.iter().filter(|v| v.required_in_production) {
            assert!(example.contains(v.name), "{} missing from .env.example", v.name);
        }
    }

    #[test]
    fn generated_doc_is_up_to_date() {
        let on_disk = include_str!("../../docs/CONFIGURATION.md");
        assert_eq!(
            on_disk,
            render_markdown(),
            "docs/CONFIGURATION.md is stale; run `cargo run --bin config_docs > ../docs/CONFIGURATION.md`"
        );
    }
}
