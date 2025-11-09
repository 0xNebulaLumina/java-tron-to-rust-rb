use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::time::interval;
use tokio::sync::mpsc;
use tron_chain_adapter::ChainAdapter;
use tron_config::SyncConfig;
use tron_metrics::MetricsCollector;
use tron_p2p_core::{
    BackpressureController, Message, Peer, PeerManager, PeerState, RateLimiter, RetryPolicy,
    TimeoutTracker,
};
use tron_types::{BlockId, PeerId};
use tracing::{debug, info, warn};

use crate::{
    build_fetch_request, build_sync_request, BlockChainInventoryHandler, BlockHandler,
    FetchInvDataHandler, SummaryBuilder, SyncBlockChainHandler,
};

/// Message to send to a peer
#[derive(Debug, Clone)]
pub struct OutgoingMessage {
    pub peer_id: PeerId,
    pub message: Message,
}

/// Main synchronization engine
/// Reference: java-tron SyncService.java
pub struct SyncEngine {
    config: Arc<SyncConfig>,
    peer_manager: Arc<PeerManager>,
    summary_builder: Arc<SummaryBuilder>,
    sync_handler: SyncBlockChainHandler,
    inventory_handler: BlockChainInventoryHandler,
    fetch_handler: FetchInvDataHandler,
    block_handler: BlockHandler,

    // Robustness components
    sync_timeout_tracker: TimeoutTracker,
    fetch_timeout_tracker: TimeoutTracker,
    retry_policy: RetryPolicy,

    // Metrics
    metrics: Arc<MetricsCollector>,

    // Channel to send outgoing messages
    outgoing_tx: Arc<Mutex<Option<mpsc::UnboundedSender<OutgoingMessage>>>>,
}

impl SyncEngine {
    pub fn new(config: SyncConfig, peer_manager: Arc<PeerManager>) -> Self {
        let sync_timeout = config.sync_timeout_secs;
        let fetch_timeout = config.block_fetch_timeout_secs;
        let max_retries = config.max_sync_retries;

        let config = Arc::new(config);
        let summary_builder = Arc::new(SummaryBuilder::new(config.clone()));
        let metrics = Arc::new(MetricsCollector::new());

        Self {
            config,
            peer_manager,
            summary_builder: summary_builder.clone(),
            sync_handler: SyncBlockChainHandler::new(summary_builder.clone()),
            inventory_handler: BlockChainInventoryHandler::new(summary_builder),
            fetch_handler: FetchInvDataHandler::new(),
            block_handler: BlockHandler::with_metrics(metrics.clone()),

            sync_timeout_tracker: TimeoutTracker::new(sync_timeout),
            fetch_timeout_tracker: TimeoutTracker::new(fetch_timeout),
            retry_policy: RetryPolicy::new(max_retries, 2),
            metrics,
            outgoing_tx: Arc::new(Mutex::new(None)),
        }
    }

    /// Get metrics collector reference
    pub fn metrics(&self) -> &Arc<MetricsCollector> {
        &self.metrics
    }

    /// Set the outgoing message sender
    pub fn set_outgoing_sender(&self, tx: mpsc::UnboundedSender<OutgoingMessage>) {
        *self.outgoing_tx.lock() = Some(tx);
    }

    /// Send a message to a peer (internal helper)
    fn send_message(&self, peer_id: &PeerId, message: Message) {
        let tx_opt = self.outgoing_tx.lock().clone();
        if let Some(tx) = tx_opt {
            let outgoing = OutgoingMessage {
                peer_id: peer_id.clone(),
                message,
            };
            if let Err(e) = tx.send(outgoing) {
                warn!("Failed to send outgoing message: {}", e);
            }
        } else {
            debug!("No outgoing sender configured, message not sent");
        }
    }

    /// Disconnect from a peer with a given reason
    /// Sends a Disconnect message and marks the peer as disconnected
    pub fn disconnect(&self, peer_id: &PeerId, reason: tron_proto::ReasonCode) {
        info!("Disconnecting peer {} with reason {:?}", peer_id, reason);

        // Send disconnect message
        let disconnect_msg = tron_proto::DisconnectMessage {
            reason: reason as i32,
        };
        self.send_message(peer_id, Message::Disconnect(disconnect_msg));

        // Mark peer as disconnected if it exists
        if let Some(peer) = self.peer_manager.get_peer(peer_id) {
            peer.set_state(PeerState::Disconnected);
        }
    }

    /// Handle incoming sync-related message
    pub async fn handle_message<C: ChainAdapter>(
        &self,
        chain: &Arc<C>,
        peer_id: &PeerId,
        message: Message,
    ) -> Vec<Message> {
        let peer = match self.peer_manager.get_peer(peer_id) {
            Some(p) => p,
            None => {
                warn!("Received message from unknown peer: {}", peer_id);
                return Vec::new();
            }
        };

        let mut responses = Vec::new();

        match message {
            Message::SyncBlockChain(sync_msg) => {
                match self.sync_handler.handle(chain.as_ref(), &peer, sync_msg).await {
                    Ok(Some(response)) => responses.push(response),
                    Ok(None) => {}
                    Err(e) => warn!("Error handling SYNC_BLOCK_CHAIN: {}", e),
                }
            }
            Message::BlockChainInventory(inventory) => {
                match self
                    .inventory_handler
                    .handle(chain.as_ref(), &peer, inventory)
                    .await
                {
                    Ok(Some(response)) => responses.push(response),
                    Ok(None) => {}
                    Err(e) => {
                        warn!("Invalid inventory from peer {}: {}", peer_id, e);
                        self.disconnect(peer_id, tron_proto::ReasonCode::BadProtocol);
                        return Vec::new();
                    }
                }
            }
            Message::FetchInvData(fetch_request) => {
                match self
                    .fetch_handler
                    .handle(chain.as_ref(), &peer, fetch_request)
                    .await
                {
                    Ok(msgs) => responses.extend(msgs),
                    Err(e) => warn!("Error handling FETCH_INV_DATA: {}", e),
                }
            }
            Message::Block(block) => {
                if let Err(e) = self.block_handler.handle(chain.as_ref(), &peer, block).await {
                    warn!("Error handling BLOCK: {}", e);
                }
            }
            _ => {
                let msg_type = message.message_type()
                    .map(|t| format!("{:?}", t))
                    .unwrap_or_else(|| "Unknown".to_string());
                debug!("Unhandled message type: {}", msg_type);
            }
        }

        responses
    }

    /// Main sync loop - runs periodically
    pub async fn sync_loop<C: ChainAdapter>(&self, chain: Arc<C>) {
        let mut ticker = interval(Duration::from_secs(5)); // Sync every 5 seconds

        loop {
            ticker.tick().await;

            // Get all peers
            let peers = self.peer_manager.get_all_peers();

            if peers.is_empty() {
                debug!("No peers connected, skipping sync");
                continue;
            }

            // Trigger sync with peers
            self.trigger_sync(&chain, &peers).await;

            // Fetch blocks from syncing peers
            self.fetch_blocks(&peers).await;

            // Process received blocks
            self.process_received_blocks(&chain, &peers).await;
        }
    }

    /// Trigger sync with connected peers
    async fn trigger_sync<C: ChainAdapter>(&self, chain: &Arc<C>, peers: &[Arc<Peer>]) {
        let our_head_num = match chain.get_head_block_num().await {
            Ok(num) => num,
            Err(_) => return,
        };

        for peer in peers {
            let state = peer.get_state();

            // Only sync with idle or synced peers
            if state != PeerState::Idle && state != PeerState::Synced {
                continue;
            }

            // Check if we need to sync from this peer
            let need_sync = {
                let sync_state = peer.sync_state.read();
                sync_state
                    .head_block_num
                    .saturating_sub(our_head_num)
                    > 10
            };

            if need_sync {
                info!("Triggering sync with peer {}", peer.id);

                // Build sync summary and send SYNC_BLOCK_CHAIN request
                match build_sync_request(chain).await {
                    Ok(sync_msg) => {
                        debug!("Sending SYNC_BLOCK_CHAIN to peer {}", peer.id);
                        self.send_message(&peer.id, sync_msg);

                        // Update sync state
                        let mut sync_state = peer.sync_state.write();
                        sync_state.last_sync_request_time = Some(Instant::now());

                        // Record sync started
                        self.metrics.record_sync_started();
                    }
                    Err(e) => {
                        warn!("Failed to build SYNC_BLOCK_CHAIN request: {}", e);
                    }
                }
            }
        }
    }

    /// Fetch blocks from peers that are ready
    async fn fetch_blocks(&self, peers: &[Arc<Peer>]) {
        for peer in peers {
            if peer.get_state() != PeerState::SyncingBlocks {
                continue;
            }

            // Check for fetch timeout
            let timed_out = {
                let sync_state = peer.sync_state.read();
                self.fetch_timeout_tracker
                    .is_timed_out(sync_state.last_fetch_request_time)
            };

            if timed_out {
                warn!("Fetch timeout for peer {}", peer.id);
                self.metrics.record_fetch_timeout();
                let mut sync_state = peer.sync_state.write();
                sync_state.fetch_failure_count += 1;

                // Check if should retry
                if !self.retry_policy.should_retry(sync_state.fetch_failure_count) {
                    warn!(
                        "Max fetch retries exceeded for peer {}, disconnecting",
                        peer.id
                    );
                    peer.set_state(PeerState::Disconnected);
                    continue;
                }

                // Return requested blocks to fetch queue for retry
                while let Some(block_id) = sync_state.sync_block_requested.pop_front() {
                    sync_state.sync_block_to_fetch.push_front(block_id);
                }
                sync_state.last_fetch_request_time = None;
            }

            let (can_fetch, blocks_to_fetch) = {
                let sync_state = peer.sync_state.read();

                if !sync_state.fetch_flag {
                    continue;
                }

                // Check retry backoff
                if sync_state.fetch_failure_count > 0 {
                    if !self
                        .retry_policy
                        .can_retry_now(sync_state.fetch_failure_count, sync_state.last_fetch_request_time)
                    {
                        continue; // Still in backoff period
                    }
                }

                // Calculate how many blocks we can request
                let in_flight = sync_state.sync_block_requested.len();
                let max_in_flight = self.config.max_blocks_per_fetch;

                if in_flight >= max_in_flight {
                    continue; // Already have enough in flight
                }

                let available = max_in_flight - in_flight;
                let to_fetch: Vec<BlockId> = sync_state
                    .sync_block_to_fetch
                    .iter()
                    .take(available)
                    .copied()
                    .collect();

                (!to_fetch.is_empty(), to_fetch)
            };

            if can_fetch {
                if peer.sync_state.read().fetch_failure_count > 0 {
                    self.retry_policy
                        .log_retry(&peer.id, peer.sync_state.read().fetch_failure_count, "block fetch");
                }

                info!(
                    "Fetching {} blocks from peer {}",
                    blocks_to_fetch.len(),
                    peer.id
                );

                // Record block fetch request
                self.metrics.record_block_fetch(blocks_to_fetch.len());

                // Mark as requested and set timestamp
                {
                    let mut sync_state = peer.sync_state.write();
                    for block_id in &blocks_to_fetch {
                        sync_state.sync_block_to_fetch.retain(|id| id != block_id);
                        sync_state.sync_block_requested.push_back(*block_id);
                    }
                    sync_state.last_fetch_request_time = Some(Instant::now());
                }

                // Build and send FETCH_INV_DATA
                let fetch_msg = build_fetch_request(&blocks_to_fetch);
                debug!(
                    "Sending FETCH_INV_DATA to peer {} for {} blocks",
                    peer.id,
                    blocks_to_fetch.len()
                );
                self.send_message(&peer.id, fetch_msg);
            }
        }
    }

    /// Process blocks that have been received
    async fn process_received_blocks<C: ChainAdapter>(
        &self,
        _chain: &Arc<C>,
        peers: &[Arc<Peer>],
    ) {
        for peer in peers {
            let received_blocks = {
                let mut sync_state = peer.sync_state.write();
                let blocks: Vec<BlockId> = sync_state.block_just_received.drain(..).collect();
                blocks
            };

            if !received_blocks.is_empty() {
                debug!(
                    "Processing {} received blocks from peer {}",
                    received_blocks.len(),
                    peer.id
                );

                // Reset failure counters on successful receive
                {
                    let mut sync_state = peer.sync_state.write();
                    sync_state.fetch_failure_count = 0;
                    sync_state.last_fetch_request_time = None;
                }

                // Check if sync is complete
                let sync_complete = {
                    let sync_state = peer.sync_state.read();
                    sync_state.sync_block_to_fetch.is_empty()
                        && sync_state.sync_block_requested.is_empty()
                };

                if sync_complete {
                    info!("Sync complete with peer {}", peer.id);
                    self.metrics.record_sync_completed(true);
                    peer.set_state(PeerState::Synced);

                    {
                        let mut sync_state = peer.sync_state.write();
                        sync_state.need_sync_from_peer = false;
                        sync_state.fetch_flag = false;
                        sync_state.sync_failure_count = 0;
                    }
                }
            }
        }
    }

    /// Get sync status for monitoring
    pub async fn get_sync_status<C: ChainAdapter>(&self, chain: &Arc<C>) -> SyncStatus {
        let our_head = chain.get_head_block_num().await.unwrap_or(0);
        let peers = self.peer_manager.get_all_peers();

        let mut peer_statuses = HashMap::new();

        for peer in peers {
            let sync_state = peer.sync_state.read();
            let status = PeerSyncStatus {
                state: peer.get_state(),
                head_block_num: sync_state.head_block_num,
                blocks_to_fetch: sync_state.sync_block_to_fetch.len(),
                blocks_requested: sync_state.sync_block_requested.len(),
                blocks_received: sync_state.block_just_received.len(),
            };
            peer_statuses.insert(peer.id.clone(), status);
        }

        SyncStatus {
            our_head_block_num: our_head,
            peer_count: self.peer_manager.count(),
            peer_statuses,
        }
    }
}

/// Sync status for monitoring
#[derive(Debug, Clone)]
pub struct SyncStatus {
    pub our_head_block_num: u64,
    pub peer_count: usize,
    pub peer_statuses: HashMap<PeerId, PeerSyncStatus>,
}

#[derive(Debug, Clone)]
pub struct PeerSyncStatus {
    pub state: PeerState,
    pub head_block_num: u64,
    pub blocks_to_fetch: usize,
    pub blocks_requested: usize,
    pub blocks_received: usize,
}

impl SyncStatus {
    pub fn is_syncing(&self) -> bool {
        self.peer_statuses
            .values()
            .any(|s| s.state == PeerState::SyncingBlocks)
    }

    pub fn total_blocks_pending(&self) -> usize {
        self.peer_statuses
            .values()
            .map(|s| s.blocks_to_fetch + s.blocks_requested)
            .sum()
    }
}
