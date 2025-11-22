use std::sync::Arc;
use futures::StreamExt;
use clap::Parser;
use tron_chain_adapter::{ChainAdapter, MemoryChainAdapter};
use tron_config::Config;
use tron_metrics::init_logging;
use tron_p2p_core::{NodeIdentity, PeerManager, Transport};
use tron_p2p_tron_compat::{Discovery, TcpTransport};
use tron_sync::SyncEngine;
use tron_types::Hash;

/// Tron Rust Node - P2P Block Sync Implementation (Phase 1)
#[derive(Parser, Debug)]
#[command(name = "tron-node")]
#[command(about = "Tron Rust P2P Node", long_about = None)]
struct Cli {
    /// Config file path
    #[arg(short, long, value_name = "FILE")]
    config: Option<String>,

    /// Listen address (overrides config)
    #[arg(short, long, value_name = "ADDR")]
    listen: Option<String>,

    /// Seed nodes (overrides config, can be specified multiple times)
    #[arg(short, long, value_name = "ADDR")]
    seed: Vec<String>,

    /// Frame codec (Varint, U32BE, U32LE)
    #[arg(long, value_name = "CODEC")]
    frame_codec: Option<String>,

    /// Maximum connections (overrides config)
    #[arg(long, value_name = "NUM")]
    max_connections: Option<usize>,

    /// Log level (trace, debug, info, warn, error)
    #[arg(long, value_name = "LEVEL", default_value = "info")]
    log_level: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Parse CLI arguments
    let cli = Cli::parse();

    // Set log level from CLI
    std::env::set_var("RUST_LOG", &cli.log_level);
    init_logging();

    tracing::info!("=== Tron Rust Node ===");
    tracing::info!("Phase 1: P2P Block Sync Implementation");
    tracing::info!("");

    // Load configuration from file and environment
    let mut config = Config::load_with_env(cli.config.as_deref())?;

    // Apply CLI overrides
    if let Some(listen) = &cli.listen {
        config.p2p.listen_addr = listen.parse()
            .map_err(|_| anyhow::anyhow!("Invalid listen address: {}", listen))?;
    }
    if !cli.seed.is_empty() {
        config.p2p.seed_nodes = cli.seed;
    }
    if let Some(codec) = &cli.frame_codec {
        config.p2p.frame_codec = codec.clone();
    }
    if let Some(max_conn) = cli.max_connections {
        config.p2p.max_connections = max_conn;
    }

    // Validate final config
    config.validate()?;

    // Log effective configuration
    tracing::info!("Configuration:");
    tracing::info!("  Network ID: {}", config.network.network_id);
    tracing::info!("  P2P Version: {}", config.network.p2p_version);
    tracing::info!("  Node Type: {}", config.network.node_type);
    tracing::info!("  Listen address: {}", config.p2p.listen_addr);
    tracing::info!("  Frame codec: {}", config.p2p.frame_codec);
    tracing::info!("  Max connections: {}", config.p2p.max_connections);
    tracing::info!("  Max frame size: {} bytes", config.p2p.max_frame_size);
    tracing::info!("  Rate limit: {} msg/sec", config.p2p.max_messages_per_sec);
    tracing::info!("  Max pending: {} msgs", config.p2p.max_pending_messages);
    tracing::info!("  Drop TRX when busy: {}", config.p2p.drop_trx_when_busy);
    tracing::info!("  Seed nodes: {}", config.p2p.seed_nodes.len());
    tracing::info!("  DNS discovery: {}", if config.p2p.dns_tree_urls.is_empty() { "disabled" } else { "enabled (experimental)" });
    tracing::info!("  Sync batch size: {}", config.sync.sync_batch_size);
    tracing::info!("  Fetch threshold: {}", config.sync.fetch_threshold);
    tracing::info!("");

    // Load or create node identity
    let node_identity = NodeIdentity::load_or_create(&config.storage.data_dir)?;
    tracing::info!("Node ID: {}", node_identity.node_id());
    tracing::info!("");

    // Initialize chain adapter (in-memory for phase 1)
    // If a genesis_block_id is configured, use it to match mainnet/testnet exactly.
    let chain_adapter: Arc<MemoryChainAdapter> = if let Some(ref hex) = config.network.genesis_block_id {
        let h = hex.trim_start_matches("0x");
        let bytes = hex::decode(h)
            .map_err(|_| anyhow::anyhow!("Invalid network.genesis_block_id hex"))?;
        if bytes.len() != 32 { anyhow::bail!("genesis_block_id must be 32 bytes"); }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&bytes);
        let id = tron_types::Hash::from(arr);
        Arc::new(MemoryChainAdapter::with_genesis_id(id)?)
    } else {
        let genesis_block = create_genesis_block();
        Arc::new(MemoryChainAdapter::with_genesis(genesis_block)?)
    };

    let genesis_id = chain_adapter.get_genesis_block_id().await?;
    let solid_id = chain_adapter.get_solid_block_id().await?;
    let head_id = chain_adapter.get_head_block_id().await?;

    tracing::info!("Chain initialized:");
    tracing::info!("  Genesis: {} (num={})", genesis_id, genesis_id.tron_block_num());
    tracing::info!("  Solid:   {}", solid_id);
    tracing::info!("  Head:    {}", head_id);
    tracing::info!("");

    // Create shared peer manager
    let peer_manager = Arc::new(PeerManager::new());

    // Create TCP transport with shared peer manager and dependencies
    let mut transport = TcpTransport::with_peer_manager(
        config.p2p.clone(),
        config.network.clone(),
        peer_manager.clone(),
        chain_adapter.clone(),
        Arc::new(node_identity),
    );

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

    // Create sync engine with shared peer manager
    let sync_engine = Arc::new(SyncEngine::new(config.sync.clone(), peer_manager.clone()));

    // Create channel for sync engine outgoing messages
    let (sync_outgoing_tx, mut sync_outgoing_rx) = tokio::sync::mpsc::unbounded_channel();
    sync_engine.set_outgoing_sender(sync_outgoing_tx);

    tracing::info!("Sync engine initialized");
    tracing::info!("");
    tracing::info!("Node is running. Press Ctrl+C to stop.");
    tracing::info!("");

    // Spawn sync loop task
    let sync_chain = chain_adapter.clone();
    let sync_engine_clone = sync_engine.clone();
    let sync_loop_handle = tokio::spawn(async move {
        sync_engine_clone.sync_loop(sync_chain).await;
    });

    // Spawn task to handle outgoing sync messages
    let transport_sender = transport.create_sender();
    let outgoing_handle = tokio::spawn(async move {
        while let Some(outgoing) = sync_outgoing_rx.recv().await {
            tracing::debug!("Sending sync message to peer {}", outgoing.peer_id);
            if let Err(e) = transport_sender.send(&outgoing.peer_id, outgoing.message) {
                tracing::warn!("Failed to send sync message to {}: {}", outgoing.peer_id, e);
            }
        }
    });

    // Main event loop - handle transport events and route to sync engine
    let event_chain = chain_adapter.clone();
    let event_sync_engine = sync_engine.clone();
    let event_peer_manager = peer_manager.clone();
    let event_transport_sender = transport.create_sender();
    let event_loop_handle = tokio::spawn(async move {
        let mut events = transport.events();

        loop {
            tokio::select! {
                Some(event) = events.next() => {
                    use tron_p2p_core::TransportEvent;

                    match event {
                        TransportEvent::Message { peer_id, message } => {
                            let msg_type = message.message_type()
                                .map(|t| format!("{:?}", t))
                                .unwrap_or_else(|| "Unknown".to_string());
                            tracing::debug!("Received message from {}: {}", peer_id, msg_type);

                            // Route message to sync engine
                            let responses = event_sync_engine
                                .handle_message(&event_chain, &peer_id, message)
                                .await;

                            // Send any response messages
                            for response in responses {
                                if let Err(e) = event_transport_sender.send(&peer_id, response) {
                                    tracing::warn!("Failed to send response to {}: {}", peer_id, e);
                                }
                            }
                        }
                        TransportEvent::NewConnection { peer_id, addr } => {
                            tracing::info!("New connection from peer {} at {}", peer_id, addr);
                            // Peer is already created by transport, just log
                        }
                        TransportEvent::Disconnected { peer_id } => {
                            tracing::info!("Peer disconnected: {}", peer_id);
                            event_peer_manager.remove_peer(&peer_id);
                        }
                    }
                }
                else => break,
            }
        }
    });

    // Wait for shutdown signal
    tokio::signal::ctrl_c().await?;

    tracing::info!("Shutting down...");

    // Cancel background tasks
    sync_loop_handle.abort();
    outgoing_handle.abort();
    event_loop_handle.abort();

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
