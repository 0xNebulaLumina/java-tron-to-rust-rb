use tron_config::Config;
use tron_metrics::init_logging;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_logging();

    let _config = Config::default();

    tracing::info!("Tron Rust Node starting...");
    tracing::info!("Phase 1: P2P block sync implementation");

    // TODO: Wire up transport, sync engine, and chain adapter

    Ok(())
}
