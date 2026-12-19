use predifi_backend::{config::Config, server::run};

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    let config = Config::from_env().unwrap_or_else(|error| {
        eprintln!("failed to load configuration: {error}");
        std::process::exit(1);
    });

    let manifest = config.runtime_manifest();

    if let Err(error) = manifest.validate() {
        eprintln!("invalid runtime configuration: {error}");
        std::process::exit(1);
    }

    println!(
        "runtime configuration manifest: profile={} required_integrations={:?} feature_gates={:?} degraded_optional_services={:?}",
        manifest.profile,
        manifest.required_integrations,
        manifest.feature_gates,
        manifest.degraded_optional_services,
    );

    run(config).await;
}