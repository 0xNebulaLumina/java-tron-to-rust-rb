use std::sync::Arc;
use tron_chain_adapter::{ChainAdapter, MemoryChainAdapter};
use tron_config::Config;
use tron_metrics::init_logging;
use tron_p2p_core::Transport;
use tron_p2p_tron_compat::{Discovery, TcpTransport};
use tron_types::Hash;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_logging();

    tracing::info!("=== Tron Rust Node ===");
    tracing::info!("Phase 1: P2P Block Sync Implementation");
    tracing::info!("");

    // Load configuration
    let config = Config::default();
    tracing::info!("Network ID: {}", config.network.network_id);
    tracing::info!("Listen address: {}", config.p2p.listen_addr);
    tracing::info!("Max connections: {}", config.p2p.max_connections);
    tracing::info!("");

    // Initialize chain adapter (in-memory for phase 1)
    let genesis_block = create_genesis_block();
    let chain_adapter = Arc::new(MemoryChainAdapter::with_genesis(genesis_block)?);

    let genesis_id = chain_adapter.get_genesis_block_id().await?;
    let solid_id = chain_adapter.get_solid_block_id().await?;
    let head_id = chain_adapter.get_head_block_id().await?;

    tracing::info!("Chain initialized:");
    tracing::info!("  Genesis: {}", genesis_id);
    tracing::info!("  Solid:   {}", solid_id);
    tracing::info!("  Head:    {}", head_id);
    tracing::info!("");

    // Create TCP transport
    let mut transport = TcpTransport::new(config.p2p.clone(), config.network.clone());

    // Start listening for inbound connections
    tracing::info!("Starting P2P listener on {}", config.p2p.listen_addr);
    transport.listen(config.p2p.listen_addr).await?;

    // Bootstrap from seeds if configured
    if !config.p2p.seed_nodes.is_empty() {
        tracing::info!("Bootstrapping from {} seed nodes", config.p2p.seed_nodes.len());

        let discovery = Discovery::new(Arc::new(config.p2p.clone()));
        let connected = discovery
            .bootstrap_from_seeds(&mut transport, &genesis_id, &solid_id, &head_id)
            .await;

        tracing::info!("Bootstrap complete: {}/{} seeds connected", connected.len(), config.p2p.seed_nodes.len());
    } else {
        tracing::warn!("No seed nodes configured - running in isolated mode");
        tracing::info!("Add seed nodes to config.p2p.seed_nodes to connect to the network");
    }

    tracing::info!("");
    tracing::info!("Node is running. Press Ctrl+C to stop.");
    tracing::info!("");

    // Main event loop
    // In production, this would:
    // 1. Handle incoming messages from transport.events()
    // 2. Run sync engine
    // 3. Process blocks
    // 4. Handle graceful shutdown

    tracing::info!("TODO: Implement main event loop for M3 (Sync Engine)");
    tracing::info!("      - Handle transport events");
    tracing::info!("      - SYNC_BLOCK_CHAIN request/response");
    tracing::info!("      - BLOCK_CHAIN_INVENTORY processing");
    tracing::info!("      - FETCH_INV_DATA and BLOCK handlers");

    // For now, just keep running
    tokio::signal::ctrl_c().await?;

    tracing::info!("Shutting down...");
    Ok(())
}

/// Create a simple genesis block for testing
fn create_genesis_block() -> tron_proto::Block {
    use tron_proto::*;

    let genesis_hash = Hash::sha256(b"tron-rust-genesis");

    Block {
        block_header: Some(BlockHeader {
            raw_data: Some(block_header::Raw {
                timestamp: 0,
                tx_trie_root: genesis_hash.to_vec().into(),
                parent_hash: vec![0u8; 32].into(),
                number: 0,
                witness_id: 0,
                witness_address: vec![].into(),
                version: 0,
                account_state_root: vec![].into(),
            }),
            witness_signature: vec![].into(),
        }),
        transactions: vec![],
    }
}
