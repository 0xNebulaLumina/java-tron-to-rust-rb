use async_trait::async_trait;
use bytes::Bytes;
use tron_proto::Block;
use tron_types::{BlockId, BlockNum};

use crate::ChainResult;

/// Chain adapter trait mirroring java-tron's TronNetDelegate
/// Reference: java-tron/framework/src/main/java/org/tron/core/net/TronNetDelegate.java
#[async_trait]
pub trait ChainAdapter: Send + Sync {
    // ===== Chain State Accessors =====

    /// Get the current head block ID
    async fn get_head_block_id(&self) -> ChainResult<BlockId>;

    /// Get the current head block number
    async fn get_head_block_num(&self) -> ChainResult<BlockNum>;

    /// Get the solid block ID (last irreversible block)
    async fn get_solid_block_id(&self) -> ChainResult<BlockId>;

    /// Get the genesis block ID
    async fn get_genesis_block_id(&self) -> ChainResult<BlockId>;

    /// Get the lowest block number stored
    async fn get_lowest_block_num(&self) -> ChainResult<BlockNum>;

    // ===== Block Queries =====

    /// Check if a block exists in storage
    async fn contain_block(&self, block_id: &BlockId) -> bool;

    /// Check if a block is in the main chain
    async fn contain_block_in_main_chain(&self, block_id: &BlockId) -> bool;

    /// Get block ID by number
    async fn get_block_id_by_num(&self, num: BlockNum) -> ChainResult<BlockId>;

    /// Get block by ID
    async fn get_block_by_id(&self, block_id: &BlockId) -> ChainResult<Block>;

    /// Get block by number
    async fn get_block_by_num(&self, num: BlockNum) -> ChainResult<Block>;

    /// Get block timestamp
    async fn get_block_time(&self, block_id: &BlockId) -> ChainResult<i64>;

    // ===== Block Validation and Processing =====

    /// Validate block signature
    async fn valid_signature(&self, block: &Block) -> ChainResult<bool>;

    /// Process and apply a block to the chain
    /// `is_sync` indicates if this is from sync flow (vs. gossip)
    async fn process_block(&self, block: Block, is_sync: bool) -> ChainResult<()>;

    // ===== PBFT Support (stubs for phase 1) =====

    /// Check if PBFT is enabled
    fn allow_pbft(&self) -> bool {
        false // Disabled in phase 1
    }

    /// Get PBFT commit data for a block number
    async fn get_pbft_commit_data(&self, _num: BlockNum) -> Option<Bytes> {
        None // Not implemented in phase 1
    }

    /// Get SRL commit data for an epoch
    async fn get_srl_commit_data(&self, _epoch: i64) -> Option<Bytes> {
        None // Not implemented in phase 1
    }

    // ===== Sync State =====

    /// Check if a block is unsolidified (beyond the solid block)
    async fn is_block_unsolidified(&self, num: BlockNum) -> bool {
        match self.get_solid_block_id().await {
            Ok(solid_id) => {
                // Simplified: compare with solid block number
                // In full implementation, would check block height
                if let Ok(solid_block) = self.get_block_by_id(&solid_id).await {
                    num > solid_block.block_header.as_ref()
                        .and_then(|h| h.raw_data.as_ref())
                        .map(|r| r.number as u64)
                        .unwrap_or(0)
                } else {
                    true
                }
            }
            Err(_) => true,
        }
    }

    // ===== Khaos DB (Fork Management) =====

    /// Get the head block ID from fork database (khaos db)
    async fn get_khaos_db_head_block_id(&self) -> Option<BlockId> {
        // In phase 1, we don't maintain a separate fork db
        None
    }

    /// Get fork blocks starting from a block ID
    async fn get_fork_blocks(&self, _start: &BlockId) -> Vec<Block> {
        // Simplified in phase 1
        Vec::new()
    }
}
