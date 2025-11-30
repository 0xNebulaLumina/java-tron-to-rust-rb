use std::sync::Arc;
use std::time::Instant;
use tron_chain_adapter::{ChainAdapter, ChainResult};
use tron_metrics::MetricsCollector;
use tron_p2p_core::{Message, Peer, PeerState};
use tron_proto::{Block, ChainInventory, Inventory};
use tron_types::BlockId;
use tracing::{debug, error, info, warn};
use anyhow::Context;

use crate::SummaryBuilder;

/// Handles SYNC_BLOCK_CHAIN messages
/// Reference: java-tron SyncBlockChainMsgHandler.java
pub struct SyncBlockChainHandler {
    summary_builder: Arc<SummaryBuilder>,
}

impl SyncBlockChainHandler {
    pub fn new(summary_builder: Arc<SummaryBuilder>) -> Self {
        Self { summary_builder }
    }

    /// Handle incoming SYNC_BLOCK_CHAIN message from peer
    /// Peer is asking for our chain summary
    pub async fn handle<C: ChainAdapter>(
        &self,
        chain: &C,
        peer: &Arc<Peer>,
        _sync_msg: ChainInventory,
    ) -> ChainResult<Option<Message>> {
        info!("Handling SYNC_BLOCK_CHAIN from peer {}", peer.id());

        // Build our chain summary
        let our_summary = self.summary_builder.build_summary(chain).await?;

        debug!(
            "Sending BLOCK_CHAIN_INVENTORY to peer {}: {} blocks",
            peer.id(),
            our_summary.ids.len()
        );

        Ok(Some(Message::BlockChainInventory(our_summary)))
    }
}

/// Handles BLOCK_CHAIN_INVENTORY messages
/// Reference: java-tron ChainInventoryMsgHandler.java
pub struct BlockChainInventoryHandler {
    summary_builder: Arc<SummaryBuilder>,
}

impl BlockChainInventoryHandler {
    pub fn new(summary_builder: Arc<SummaryBuilder>) -> Self {
        Self { summary_builder }
    }

    /// Validate inventory invariants
    /// Returns error if validation fails (should trigger disconnect)
    fn validate_inventory(&self, inventory: &ChainInventory, sync_batch_size: usize) -> ChainResult<()> {
        use tron_chain_adapter::ChainError;

        // 1. Must be non-empty
        if inventory.ids.is_empty() {
            return Err(ChainError::InvalidBlock("Empty inventory".to_string()));
        }

        // 2. Length must not exceed sync_batch_size + 1 (java-tron allows +1)
        //    Reference: ChainInventoryMsgHandler.java (checks > SYNC_FETCH_BATCH_NUM + 1)
        if inventory.ids.len() > sync_batch_size + 1 {
            return Err(ChainError::InvalidBlock(format!(
                "Inventory size {} exceeds batch limit {}",
                inventory.ids.len(),
                sync_batch_size
            )));
        }

        // 2b. If there are more to come (remain_num != 0), the current batch
        //     must be at least sync_batch_size (mirror java-tron rule)
        if inventory.remain_num != 0 && inventory.ids.len() < sync_batch_size {
            return Err(ChainError::InvalidBlock(format!(
                "Remaining {} but batch smaller than {} (got {})",
                inventory.remain_num,
                sync_batch_size,
                inventory.ids.len()
            )));
        }

        // 3. Check for duplicate IDs
        // Note: Full contiguity check (strictly increasing block numbers) would require
        // looking up block numbers from chain. For now, we just check for duplicates.
        let mut seen_ids = std::collections::HashSet::new();
        for id in &inventory.ids {
            // Convert Vec<u8> to a comparable form
            if !seen_ids.insert(id.hash.clone()) {
                return Err(ChainError::InvalidBlock("Duplicate block ID in inventory".to_string()));
            }
        }

        Ok(())
    }

    /// Handle incoming BLOCK_CHAIN_INVENTORY from peer
    /// Peer is telling us about their chain
    pub async fn handle<C: ChainAdapter>(
        &self,
        chain: &C,
        peer: &Arc<Peer>,
        inventory: ChainInventory,
    ) -> ChainResult<Option<Message>> {
        info!(
            "Handling BLOCK_CHAIN_INVENTORY from peer {}: {} blocks, remain={}",
            peer.id(),
            inventory.ids.len(),
            inventory.remain_num
        );

        // Validate inventory invariants
        // Get sync_batch_size from summary_builder's config
        let sync_batch_size = self.summary_builder.config().sync_batch_size;
        if let Err(e) = self.validate_inventory(&inventory, sync_batch_size) {
            error!("Invalid inventory from peer {}: {}", peer.id(), e);
            return Err(e);
        }

        // Find common block
        let common_block = self
            .summary_builder
            .find_common_block(chain, &inventory)
            .await;

        if common_block.is_none() {
            warn!(
                "No common block with peer {} - possible fork or incompatible chain",
                peer.id()
            );
            return Ok(None);
        }

        let common_block = common_block.unwrap();

        // Determine which blocks we need to fetch
        let blocks_to_fetch = self
            .summary_builder
            .determine_blocks_to_fetch(chain, &inventory, &common_block)
            .await;

        if blocks_to_fetch.is_empty() {
            info!(
                "No blocks to fetch from peer {} - we are in sync",
                peer.id()
            );
            peer.set_state(PeerState::Synced);
            return Ok(None);
        }

        info!(
            "Need to fetch {} blocks from peer {}",
            blocks_to_fetch.len(),
            peer.id()
        );

        // Update peer sync state and determine next action
        let should_request_more_inventory = {
            let mut sync_state = peer.sync_state.write();
            sync_state.block_both_have = Some(common_block);
            sync_state.need_sync_from_peer = true;
            sync_state.remain_num = inventory.remain_num;

            // Queue blocks to fetch
            for block_id in &blocks_to_fetch {
                sync_state.sync_block_to_fetch.push_back(block_id.clone());
            }

            // Determine if we should request more inventory or start fetching
            let window_inflight = sync_state.sync_block_requested.len();
            let window_queued = sync_state.sync_block_to_fetch.len();
            let fetch_threshold = self.summary_builder.config().fetch_threshold;

            debug!(
                "Peer {} sync state: inflight={}, queued={}, threshold={}, remain={}",
                peer.id(), window_inflight, window_queued, fetch_threshold, inventory.remain_num
            );

            // If window is not full and peer has more blocks, request more inventory
            if window_inflight + window_queued < fetch_threshold && inventory.remain_num > 0 {
                info!(
                    "Requesting more inventory from peer {} (window: {}/{}, remain: {})",
                    peer.id(),
                    window_inflight + window_queued,
                    fetch_threshold,
                    inventory.remain_num
                );
                true
            } else {
                // Window is full or peer has no more blocks, enable fetching
                info!(
                    "Enabling fetch for peer {} (window: {}/{}, remain: {})",
                    peer.id(),
                    window_inflight + window_queued,
                    fetch_threshold,
                    inventory.remain_num
                );
                sync_state.fetch_flag = true;
                false
            }
        };

        peer.set_state(PeerState::SyncingBlocks);

        // If we should request more inventory, build and return a new sync request
        if should_request_more_inventory {
            // Build a new SYNC_BLOCK_CHAIN request to get more inventory
            let sync_request = self.summary_builder.build_summary(chain).await?;
            Ok(Some(Message::SyncBlockChain(sync_request)))
        } else {
            Ok(None) // Fetch will be triggered by sync engine
        }
    }
}

/// Handles FETCH_INV_DATA requests
/// Reference: java-tron FetchInvDataMsgHandler.java
pub struct FetchInvDataHandler;

impl FetchInvDataHandler {
    pub fn new() -> Self {
        Self
    }

    /// Handle FETCH_INV_DATA request - peer wants specific blocks/txs
    pub async fn handle<C: ChainAdapter>(
        &self,
        chain: &C,
        peer: &Arc<Peer>,
        fetch_request: Inventory,
    ) -> ChainResult<Vec<Message>> {
        debug!(
            "Handling FETCH_INV_DATA from peer {}: {} items",
            peer.id(),
            fetch_request.ids.len()
        );

        let mut responses = Vec::new();

        for id_bytes in fetch_request.ids.iter().take(100) {
            // Limit to prevent abuse
            if let Ok(block_id) = BlockId::from_slice(id_bytes.as_ref()) {
                // Try to get the block
                match chain.get_block_by_id(&block_id).await {
                    Ok(block) => {
                        debug!("Serving block {} to peer {}", block_id, peer.id());
                        responses.push(Message::Block(block));
                    }
                    Err(_) => {
                        // Block not found - send ITEM_NOT_FOUND
                        debug!("Block {} not found for peer {}", block_id, peer.id());
                        let not_found = Inventory {
                            r#type: fetch_request.r#type,
                            ids: vec![id_bytes.clone()],
                        };
                        responses.push(Message::ItemNotFound(not_found));
                    }
                }
            }
        }

        debug!(
            "Sending {} responses to FETCH_INV_DATA from peer {}",
            responses.len(),
            peer.id()
        );

        Ok(responses)
    }
}

/// Handles incoming BLOCK messages
/// Reference: java-tron BlockMsgHandler.java
pub struct BlockHandler {
    metrics: Option<Arc<MetricsCollector>>,
}

impl BlockHandler {
    pub fn new() -> Self {
        Self { metrics: None }
    }

    pub fn with_metrics(metrics: Arc<MetricsCollector>) -> Self {
        Self {
            metrics: Some(metrics),
        }
    }

    /// Handle incoming BLOCK from peer
    pub async fn handle<C: ChainAdapter>(
        &self,
        chain: &C,
        peer: &Arc<Peer>,
        block: Block,
    ) -> ChainResult<()> {
        let start_time = Instant::now();

        let block_num = block
            .block_header
            .as_ref()
            .and_then(|h| h.raw_data.as_ref())
            .map(|r| r.number as u64)
            .unwrap_or(0);

        debug!("Handling BLOCK #{} from peer {}", block_num, peer.id());

        // Compute block ID
        let block_id = compute_block_id(&block)?;

        // Check if we're syncing from this peer
        let is_syncing = {
            let sync_state = peer.sync_state.read();
            sync_state.need_sync_from_peer
        };

        if is_syncing {
            // Store full block in pending_blocks for ordered processing
            {
                let mut sync_state = peer.sync_state.write();

                // Store the block
                sync_state.pending_blocks.insert(block_id.clone(), block.clone());
                debug!("Stored block #{} in pending_blocks for peer {} (total pending: {})",
                       block_num, peer.id(), sync_state.pending_blocks.len());

                // Remove from requested queue
                if let Some(pos) = sync_state
                    .sync_block_requested
                    .iter()
                    .position(|id| id == &block_id)
                {
                    sync_state.sync_block_requested.remove(pos);
                }

                // Add to received queue for tracking
                sync_state.block_just_received.push_back(block_id);
            }

            // Don't process immediately - ordered apply loop will handle it
            info!("Buffered block #{} from peer {} for ordered processing", block_num, peer.id());

            if let Some(metrics) = &self.metrics {
                metrics.record_block_processed(block_num, start_time.elapsed(), true);
            }

            return Ok(());
        }

        // For non-syncing blocks, process immediately
        let result = chain.process_block(block, is_syncing).await;

        // Record metrics
        let processing_time = start_time.elapsed();
        if let Some(metrics) = &self.metrics {
            metrics.record_block_processed(block_num, processing_time, result.is_ok());
        }

        match result {
            Ok(_) => {
                info!("Successfully processed block #{} from peer {}", block_num, peer.id());
                Ok(())
            }
            Err(e) => {
                error!(
                    "Failed to process block #{} from peer {}: {}",
                    block_num, peer.id(), e
                );
                Err(e)
            }
        }
    }
}

/// Compute block ID from block (SHA256 of header)
fn compute_block_id(block: &Block) -> ChainResult<BlockId> {
    use prost::Message;
    use tron_chain_adapter::ChainError;
    use tron_types::Hash;

    let header = block
        .block_header
        .as_ref()
        .ok_or_else(|| ChainError::InvalidBlock("Missing block header".to_string()))?;

    let raw_data = header
        .raw_data
        .as_ref()
        .ok_or_else(|| ChainError::InvalidBlock("Missing raw data".to_string()))?;

    let mut buf = Vec::new();
    raw_data
        .encode(&mut buf)
        .map_err(|e| ChainError::InvalidBlock(format!("Encode error: {}", e)))?;

    Ok(Hash::sha256(&buf))
}

/// Build SYNC_BLOCK_CHAIN request with our chain summary
pub async fn build_sync_request<C: ChainAdapter>(
    chain: &Arc<C>,
) -> Result<Message, tron_chain_adapter::ChainError> {
    use tron_proto::chain_inventory::BlockId as ProtoBlockId;

    const MAX_SUMMARY_SIZE: usize = 100; // Maximum summary size

    // Get our chain state
    let head_id = chain.get_head_block_id().await?;
    let head_num = chain.get_head_block_num().await?;

    // Build summary: head + exponential backoff to genesis
    let mut ids = vec![];
    ids.push(ProtoBlockId {
        hash: head_id.to_vec().into(),
        number: head_num as i64,
    });

    // Add exponential backoff blocks
    let mut step = 1u64;
    let mut current = head_num;
    while current > 0 && ids.len() < MAX_SUMMARY_SIZE {
        current = current.saturating_sub(step);
        if let Ok(block_id) = chain.get_block_id_by_num(current).await {
            ids.push(ProtoBlockId {
                hash: block_id.to_vec().into(),
                number: current as i64,
            });
        }
        step *= 2; // Exponential backoff
    }

    // Always include genesis
    if current > 0 {
        if let Ok(genesis_id) = chain.get_genesis_block_id().await {
            ids.push(ProtoBlockId {
                hash: genesis_id.to_vec().into(),
                number: 0,
            });
        }
    }

    Ok(Message::SyncBlockChain(tron_proto::ChainInventory {
        ids,
        remain_num: 0,
    }))
}

/// Build FETCH_INV_DATA request for blocks
pub fn build_fetch_request(block_ids: &[BlockId]) -> Message {
    let ids: Vec<Vec<u8>> = block_ids
        .iter()
        .map(|id| id.to_vec())
        .collect();

    Message::FetchInvData(Inventory {
        r#type: tron_proto::inventory::InventoryType::Block as i32,
        ids,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tron_chain_adapter::{ChainAdapter, MemoryChainAdapter};
    use tron_proto::{block_header, BlockHeader};
    use tron_types::PeerId;

    fn create_test_block(num: u64) -> Block {
        Block {
            block_header: Some(BlockHeader {
                raw_data: Some(block_header::Raw {
                    number: num as i64,
                    timestamp: num as i64 * 1000,
                    parent_hash: vec![0u8; 32].into(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn test_block_handler() {
        let genesis = create_test_block(0);
        let chain = MemoryChainAdapter::with_genesis(genesis).unwrap();

        let handler = BlockHandler::new();
        let peer = Arc::new(Peer::new(PeerId::from_vec(vec![1, 2, 3])));

        let block1 = create_test_block(1);
        handler.handle(&chain, &peer, block1).await.unwrap();

        let head_num = chain.get_head_block_num().await.unwrap();
        assert_eq!(head_num, 1);
    }
}
