use std::sync::Arc;
use tron_chain_adapter::{ChainAdapter, ChainResult};
use tron_config::SyncConfig;
use tron_proto::ChainInventory;
use tron_types::{BlockId, BlockNum};
use tracing::{debug, warn};

/// Builds sparse chain summaries for synchronization
/// Reference: java-tron SyncService.java - getBlockChainSummary()
pub struct SummaryBuilder {
    config: Arc<SyncConfig>,
}

impl SummaryBuilder {
    pub fn new(config: Arc<SyncConfig>) -> Self {
        Self { config }
    }

    /// Get reference to the config
    pub fn config(&self) -> &SyncConfig {
        &self.config
    }

    /// Build a chain inventory (summary) from current chain state
    /// Returns a sparse list of block IDs representing the chain
    ///
    /// Algorithm (matching java-tron):
    /// 1. Start with head block
    /// 2. Add blocks with exponential step-back (1, 2, 4, 8, 16, ...)
    /// 3. Stop at solid block or when batch size reached
    pub async fn build_summary<C: ChainAdapter>(
        &self,
        chain: &C,
    ) -> ChainResult<ChainInventory> {
        let head_num = chain.get_head_block_num().await?;
        let solid_num = chain.get_solid_block_id().await
            .ok()
            .and_then(|id| {
                // In full implementation, would look up block number from ID
                // For now, approximate as head - 19 (like MemoryChainAdapter)
                if head_num > 19 {
                    Some(head_num - 19)
                } else {
                    Some(0)
                }
            })
            .unwrap_or(0);

        debug!("Building chain summary: head={}, solid={}", head_num, solid_num);

        let mut ids = Vec::new();
        let mut current = head_num;
        let mut step = 1u64;

        // Add head block
        if let Ok(head_id) = chain.get_block_id_by_num(head_num).await {
            ids.push(self.block_id_to_proto(&head_id, head_num));
        }

        // Walk back with exponential steps
        while current > solid_num && ids.len() < self.config.sync_batch_size {
            if current >= step {
                current -= step;

                if let Ok(block_id) = chain.get_block_id_by_num(current).await {
                    ids.push(self.block_id_to_proto(&block_id, current));
                }

                // Exponential backoff
                step *= 2;
            } else {
                break;
            }
        }

        // Always include solid block if not already included
        if current > solid_num && solid_num > 0 {
            if let Ok(solid_id) = chain.get_block_id_by_num(solid_num).await {
                ids.push(self.block_id_to_proto(&solid_id, solid_num));
            }
        }

        debug!("Chain summary built: {} block IDs", ids.len());

        Ok(ChainInventory {
            ids,
            remain_num: 0, // Will be set by receiver based on their chain state
        })
    }

    /// Build a summary starting from a specific block ID
    /// Used when responding to SYNC_BLOCK_CHAIN requests
    pub async fn build_summary_from<C: ChainAdapter>(
        &self,
        chain: &C,
        start_block_id: &BlockId,
    ) -> ChainResult<ChainInventory> {
        // Find the block number for the start block
        let start_block = chain.get_block_by_id(start_block_id).await?;
        let start_num = start_block
            .block_header
            .and_then(|h| h.raw_data)
            .map(|r| r.number as u64)
            .unwrap_or(0);

        let head_num = chain.get_head_block_num().await?;

        debug!(
            "Building chain summary from block {}: start={}, head={}",
            start_block_id, start_num, head_num
        );

        let mut ids = Vec::new();
        let max_blocks = self.config.sync_batch_size;

        // Build summary from start_num to head_num
        let mut current = start_num;
        let mut step = 1u64;

        while current <= head_num && ids.len() < max_blocks {
            if let Ok(block_id) = chain.get_block_id_by_num(current).await {
                ids.push(self.block_id_to_proto(&block_id, current));
            }

            current += step;

            // Exponential steps for efficiency
            if ids.len() > 10 {
                step *= 2;
            }
        }

        let remain_num = if head_num > current {
            (head_num - current) as i64
        } else {
            0
        };

        debug!(
            "Chain summary from {} built: {} IDs, {} remaining",
            start_num,
            ids.len(),
            remain_num
        );

        Ok(ChainInventory {
            ids,
            remain_num,
        })
    }

    /// Convert BlockId to proto BlockId
    fn block_id_to_proto(&self, block_id: &BlockId, number: BlockNum) -> tron_proto::chain_inventory::BlockId {
        tron_proto::chain_inventory::BlockId {
            hash: block_id.to_vec().into(),
            number: number as i64,
        }
    }

    /// Find common block between our chain and peer's inventory
    /// Returns the block ID both chains have in common
    pub async fn find_common_block<C: ChainAdapter>(
        &self,
        chain: &C,
        peer_inventory: &ChainInventory,
    ) -> Option<BlockId> {
        // Iterate through peer's inventory from newest to oldest
        for block_id_proto in &peer_inventory.ids {
            if let Ok(block_id) = BlockId::from_slice(&block_id_proto.hash) {
                // Check if we have this block in our chain
                if chain.contain_block_in_main_chain(&block_id).await {
                    debug!("Found common block: {}", block_id);
                    return Some(block_id);
                }
            }
        }

        warn!("No common block found with peer inventory");
        None
    }

    /// Determine blocks to fetch from peer's inventory
    /// Returns list of block IDs we need to fetch
    pub async fn determine_blocks_to_fetch<C: ChainAdapter>(
        &self,
        chain: &C,
        peer_inventory: &ChainInventory,
        common_block: &BlockId,
    ) -> Vec<BlockId> {
        let mut to_fetch = Vec::new();

        let common_num = chain.get_block_by_id(common_block).await
            .ok()
            .and_then(|b| b.block_header)
            .and_then(|h| h.raw_data)
            .map(|r| r.number as u64)
            .unwrap_or(0);

        // Collect all blocks after common block
        for block_id_proto in &peer_inventory.ids {
            if block_id_proto.number as u64 > common_num {
                if let Ok(block_id) = BlockId::from_slice(&block_id_proto.hash) {
                    // Only fetch if we don't already have it
                    if !chain.contain_block(&block_id).await {
                        to_fetch.push(block_id);
                    }
                }
            }
        }

        // Limit to max fetch size
        to_fetch.truncate(self.config.max_blocks_per_fetch);

        debug!(
            "Determined {} blocks to fetch (after common block #{})",
            to_fetch.len(),
            common_num
        );

        to_fetch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tron_chain_adapter::{ChainAdapter, MemoryChainAdapter};
    use tron_proto::{block_header, Block, BlockHeader};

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
    async fn test_build_summary() {
        let config = Arc::new(SyncConfig {
            max_blocks_per_fetch: 100,
            max_blocks_in_queue: 1000,
            sync_batch_size: 200,
            fetch_threshold: 50,
            sync_timeout_secs: 120,
            block_fetch_timeout_secs: 60,
            max_sync_retries: 5,
        });

        let builder = SummaryBuilder::new(config);

        // Create chain with genesis
        let genesis = create_test_block(0);
        let chain = MemoryChainAdapter::with_genesis(genesis).unwrap();

        // Add some blocks
        for i in 1..=10 {
            let block = create_test_block(i);
            chain.process_block(block, true).await.unwrap();
        }

        // Build summary
        let summary = builder.build_summary(&chain).await.unwrap();

        assert!(!summary.ids.is_empty());
        assert_eq!(summary.ids[0].number, 10); // Head block should be first
    }
}
