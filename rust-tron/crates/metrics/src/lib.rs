use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

// Metrics and logging
pub fn init_logging() {
    // Use RUST_LOG if set, otherwise default to INFO
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .init();
}

/// Comprehensive metrics collector for P2P and sync operations
#[derive(Debug)]
pub struct MetricsCollector {
    p2p_metrics: Arc<RwLock<P2pMetrics>>,
    sync_metrics: Arc<RwLock<SyncMetrics>>,
    block_metrics: Arc<RwLock<BlockMetrics>>,
}

/// P2P network metrics
#[derive(Debug, Default)]
pub struct P2pMetrics {
    /// Total connections established
    pub total_connections: u64,
    /// Current active connections
    pub active_connections: usize,
    /// Total disconnections
    pub total_disconnections: u64,
    /// Connection failures
    pub connection_failures: u64,

    /// Total messages sent
    pub messages_sent: u64,
    /// Total messages received
    pub messages_received: u64,
    /// Total bytes sent
    pub bytes_sent: u64,
    /// Total bytes received
    pub bytes_received: u64,

    /// Messages by type (sent)
    pub messages_sent_by_type: HashMap<String, u64>,
    /// Messages by type (received)
    pub messages_received_by_type: HashMap<String, u64>,

    /// Average message latency
    pub avg_message_latency: Option<Duration>,
    /// Message processing errors
    pub message_errors: u64,

    /// Rate limit hits
    pub rate_limit_hits: u64,
    /// Backpressure events
    pub backpressure_events: u64,
}

/// Sync operation metrics
#[derive(Debug, Default)]
pub struct SyncMetrics {
    /// Total sync sessions started
    pub sync_sessions_started: u64,
    /// Total sync sessions completed
    pub sync_sessions_completed: u64,
    /// Total sync sessions failed
    pub sync_sessions_failed: u64,

    /// Blocks fetched
    pub blocks_fetched: u64,
    /// Fetch requests sent
    pub fetch_requests_sent: u64,
    /// Fetch timeouts
    pub fetch_timeouts: u64,
    /// Fetch retries
    pub fetch_retries: u64,

    /// Current sync state (blocks pending)
    pub blocks_pending: usize,
    /// Highest block number seen
    pub highest_block_seen: u64,

    /// Sync errors
    pub sync_errors: u64,
}

/// Block processing metrics
#[derive(Debug, Default)]
pub struct BlockMetrics {
    /// Total blocks processed
    pub blocks_processed: u64,
    /// Blocks rejected (invalid)
    pub blocks_rejected: u64,
    /// Blocks orphaned
    pub blocks_orphaned: u64,

    /// Current chain head
    pub chain_head: u64,
    /// Current solid block
    pub solid_block: u64,

    /// Average block processing time
    pub avg_block_processing_time: Option<Duration>,
    /// Block processing errors
    pub block_processing_errors: u64,

    /// Transaction count
    pub total_transactions: u64,
}

impl MetricsCollector {
    pub fn new() -> Self {
        Self {
            p2p_metrics: Arc::new(RwLock::new(P2pMetrics::default())),
            sync_metrics: Arc::new(RwLock::new(SyncMetrics::default())),
            block_metrics: Arc::new(RwLock::new(BlockMetrics::default())),
        }
    }

    /// Record connection event
    pub fn record_connection(&self, connected: bool) {
        let mut p2p = self.p2p_metrics.write();
        if connected {
            p2p.total_connections += 1;
            p2p.active_connections += 1;
        } else {
            p2p.total_disconnections += 1;
            p2p.active_connections = p2p.active_connections.saturating_sub(1);
        }
    }

    /// Record message sent
    pub fn record_message_sent(&self, message_type: &str, bytes: usize) {
        let mut p2p = self.p2p_metrics.write();
        p2p.messages_sent += 1;
        p2p.bytes_sent += bytes as u64;
        *p2p.messages_sent_by_type.entry(message_type.to_string()).or_insert(0) += 1;
    }

    /// Record message received
    pub fn record_message_received(&self, message_type: &str, bytes: usize) {
        let mut p2p = self.p2p_metrics.write();
        p2p.messages_received += 1;
        p2p.bytes_received += bytes as u64;
        *p2p.messages_received_by_type.entry(message_type.to_string()).or_insert(0) += 1;
    }

    /// Record sync session started
    pub fn record_sync_started(&self) {
        let mut sync = self.sync_metrics.write();
        sync.sync_sessions_started += 1;
    }

    /// Record sync session completed
    pub fn record_sync_completed(&self, success: bool) {
        let mut sync = self.sync_metrics.write();
        if success {
            sync.sync_sessions_completed += 1;
        } else {
            sync.sync_sessions_failed += 1;
        }
    }

    /// Record block fetch
    pub fn record_block_fetch(&self, count: usize) {
        let mut sync = self.sync_metrics.write();
        sync.blocks_fetched += count as u64;
        sync.fetch_requests_sent += 1;
    }

    /// Record fetch timeout
    pub fn record_fetch_timeout(&self) {
        let mut sync = self.sync_metrics.write();
        sync.fetch_timeouts += 1;
    }

    /// Record block processed
    pub fn record_block_processed(&self, block_num: u64, processing_time: Duration, success: bool) {
        let mut blocks = self.block_metrics.write();
        if success {
            blocks.blocks_processed += 1;
            blocks.chain_head = blocks.chain_head.max(block_num);

            // Update average processing time
            blocks.avg_block_processing_time = Some(
                blocks
                    .avg_block_processing_time
                    .map(|avg| (avg + processing_time) / 2)
                    .unwrap_or(processing_time),
            );
        } else {
            blocks.blocks_rejected += 1;
            blocks.block_processing_errors += 1;
        }
    }

    /// Get P2P metrics snapshot
    pub fn get_p2p_metrics(&self) -> P2pMetrics {
        P2pMetrics {
            total_connections: self.p2p_metrics.read().total_connections,
            active_connections: self.p2p_metrics.read().active_connections,
            total_disconnections: self.p2p_metrics.read().total_disconnections,
            connection_failures: self.p2p_metrics.read().connection_failures,
            messages_sent: self.p2p_metrics.read().messages_sent,
            messages_received: self.p2p_metrics.read().messages_received,
            bytes_sent: self.p2p_metrics.read().bytes_sent,
            bytes_received: self.p2p_metrics.read().bytes_received,
            messages_sent_by_type: self.p2p_metrics.read().messages_sent_by_type.clone(),
            messages_received_by_type: self.p2p_metrics.read().messages_received_by_type.clone(),
            avg_message_latency: self.p2p_metrics.read().avg_message_latency,
            message_errors: self.p2p_metrics.read().message_errors,
            rate_limit_hits: self.p2p_metrics.read().rate_limit_hits,
            backpressure_events: self.p2p_metrics.read().backpressure_events,
        }
    }

    /// Get sync metrics snapshot
    pub fn get_sync_metrics(&self) -> SyncMetrics {
        SyncMetrics {
            sync_sessions_started: self.sync_metrics.read().sync_sessions_started,
            sync_sessions_completed: self.sync_metrics.read().sync_sessions_completed,
            sync_sessions_failed: self.sync_metrics.read().sync_sessions_failed,
            blocks_fetched: self.sync_metrics.read().blocks_fetched,
            fetch_requests_sent: self.sync_metrics.read().fetch_requests_sent,
            fetch_timeouts: self.sync_metrics.read().fetch_timeouts,
            fetch_retries: self.sync_metrics.read().fetch_retries,
            blocks_pending: self.sync_metrics.read().blocks_pending,
            highest_block_seen: self.sync_metrics.read().highest_block_seen,
            sync_errors: self.sync_metrics.read().sync_errors,
        }
    }

    /// Get block metrics snapshot
    pub fn get_block_metrics(&self) -> BlockMetrics {
        BlockMetrics {
            blocks_processed: self.block_metrics.read().blocks_processed,
            blocks_rejected: self.block_metrics.read().blocks_rejected,
            blocks_orphaned: self.block_metrics.read().blocks_orphaned,
            chain_head: self.block_metrics.read().chain_head,
            solid_block: self.block_metrics.read().solid_block,
            avg_block_processing_time: self.block_metrics.read().avg_block_processing_time,
            block_processing_errors: self.block_metrics.read().block_processing_errors,
            total_transactions: self.block_metrics.read().total_transactions,
        }
    }

    /// Print summary metrics
    pub fn print_summary(&self) {
        let p2p = self.get_p2p_metrics();
        let sync = self.get_sync_metrics();
        let blocks = self.get_block_metrics();

        tracing::info!("=== Metrics Summary ===");
        tracing::info!("P2P:");
        tracing::info!("  Active Connections: {}", p2p.active_connections);
        tracing::info!("  Messages Sent: {}", p2p.messages_sent);
        tracing::info!("  Messages Received: {}", p2p.messages_received);
        tracing::info!("  Bytes Sent: {} MB", p2p.bytes_sent / 1_000_000);
        tracing::info!("  Bytes Received: {} MB", p2p.bytes_received / 1_000_000);

        tracing::info!("Sync:");
        tracing::info!("  Sessions Completed: {}", sync.sync_sessions_completed);
        tracing::info!("  Blocks Fetched: {}", sync.blocks_fetched);
        tracing::info!("  Fetch Timeouts: {}", sync.fetch_timeouts);
        tracing::info!("  Blocks Pending: {}", sync.blocks_pending);

        tracing::info!("Blocks:");
        tracing::info!("  Processed: {}", blocks.blocks_processed);
        tracing::info!("  Rejected: {}", blocks.blocks_rejected);
        tracing::info!("  Chain Head: {}", blocks.chain_head);
        if let Some(avg_time) = blocks.avg_block_processing_time {
            tracing::info!("  Avg Processing Time: {:?}", avg_time);
        }
    }
}

impl Default for MetricsCollector {
    fn default() -> Self {
        Self::new()
    }
}
