use async_trait::async_trait;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;
use tron_proto::Block;
use tron_types::{BlockId, BlockNum, Hash};

use crate::{ChainAdapter, ChainError, ChainResult};

/// In-memory chain adapter for testing and initial development
/// Stores blocks in memory with simple linear chain (no fork handling in phase 1)
pub struct MemoryChainAdapter {
    /// Blocks indexed by hash
    blocks_by_id: Arc<RwLock<HashMap<BlockId, Block>>>,
    /// Blocks indexed by number (main chain only)
    blocks_by_num: Arc<RwLock<HashMap<BlockNum, BlockId>>>,
    /// Current head block ID
    head_block_id: Arc<RwLock<Option<BlockId>>>,
    /// Solid block ID (last irreversible)
    solid_block_id: Arc<RwLock<Option<BlockId>>>,
    /// Genesis block ID
    genesis_block_id: Arc<RwLock<Option<BlockId>>>,
}

impl MemoryChainAdapter {
    pub fn new() -> Self {
        Self {
            blocks_by_id: Arc::new(RwLock::new(HashMap::new())),
            blocks_by_num: Arc::new(RwLock::new(HashMap::new())),
            head_block_id: Arc::new(RwLock::new(None)),
            solid_block_id: Arc::new(RwLock::new(None)),
            genesis_block_id: Arc::new(RwLock::new(None)),
        }
    }

    /// Initialize with a genesis block
    pub fn with_genesis(genesis: Block) -> ChainResult<Self> {
        let adapter = Self::new();
        let block_id = adapter.compute_block_id(&genesis)?;

        adapter.blocks_by_id.write().insert(block_id, genesis.clone());
        adapter.blocks_by_num.write().insert(0, block_id);
        *adapter.head_block_id.write() = Some(block_id);
        *adapter.solid_block_id.write() = Some(block_id);
        *adapter.genesis_block_id.write() = Some(block_id);

        Ok(adapter)
    }

    /// Initialize with a provided TRON BlockId for genesis (e.g., from network config).
    /// Stores a minimal placeholder block at number 0 keyed by the given ID.
    pub fn with_genesis_id(genesis_id: BlockId) -> ChainResult<Self> {
        let adapter = Self::new();

        // Minimal placeholder block header (num=0, timestamp=0). The stored block's
        // computed id may not match, so we insert directly under the provided id.
        let block = tron_proto::Block {
            block_header: Some(tron_proto::BlockHeader {
                raw_data: Some(tron_proto::block_header::Raw {
                    timestamp: 0,
                    tx_trie_root: Vec::<u8>::new().into(),
                    parent_hash: vec![0u8; 32].into(),
                    number: 0,
                    witness_id: 0,
                    witness_address: Vec::<u8>::new().into(),
                    version: 0,
                    account_state_root: Vec::<u8>::new().into(),
                }),
                witness_signature: Vec::<u8>::new().into(),
            }),
            transactions: vec![],
        };

        adapter.blocks_by_id.write().insert(genesis_id, block);
        adapter.blocks_by_num.write().insert(0, genesis_id);
        *adapter.head_block_id.write() = Some(genesis_id);
        *adapter.solid_block_id.write() = Some(genesis_id);
        *adapter.genesis_block_id.write() = Some(genesis_id);

        Ok(adapter)
    }

    fn compute_block_id(&self, block: &Block) -> ChainResult<BlockId> {
        // Compute TRON-style BlockId from block header
        // 1) Hash is SHA256(raw block header)
        // 2) BlockId bytes = [block_num_be(8)] + hash[8..]
        let header = block
            .block_header
            .as_ref()
            .ok_or_else(|| ChainError::InvalidBlock("Missing block header".to_string()))?;

        let raw_data = header
            .raw_data
            .as_ref()
            .ok_or_else(|| ChainError::InvalidBlock("Missing raw data".to_string()))?;

        // Get block number
        let block_num = raw_data.number as u64;

        // Encode raw_data and hash it
        use prost::Message;
        let mut buf = Vec::new();
        raw_data
            .encode(&mut buf)
            .map_err(|e| ChainError::InvalidBlock(format!("Encode error: {}", e)))?;

        let header_hash = Hash::sha256(&buf);
        Ok(Hash::tron_block_id_from_hash_and_number(&header_hash, block_num))
    }

    fn get_block_num(&self, block: &Block) -> ChainResult<BlockNum> {
        block
            .block_header
            .as_ref()
            .and_then(|h| h.raw_data.as_ref())
            .map(|r| r.number as u64)
            .ok_or_else(|| ChainError::InvalidBlock("Missing block number".to_string()))
    }
}

impl Default for MemoryChainAdapter {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl ChainAdapter for MemoryChainAdapter {
    async fn get_head_block_id(&self) -> ChainResult<BlockId> {
        self.head_block_id
            .read()
            .ok_or_else(|| ChainError::BlockNotFound("No head block".to_string()))
    }

    async fn get_head_block_num(&self) -> ChainResult<BlockNum> {
        let head_id = self.get_head_block_id().await?;
        let block = self.get_block_by_id(&head_id).await?;
        self.get_block_num(&block)
    }

    async fn get_solid_block_id(&self) -> ChainResult<BlockId> {
        self.solid_block_id
            .read()
            .ok_or_else(|| ChainError::BlockNotFound("No solid block".to_string()))
    }

    async fn get_genesis_block_id(&self) -> ChainResult<BlockId> {
        self.genesis_block_id
            .read()
            .ok_or_else(|| ChainError::BlockNotFound("No genesis block".to_string()))
    }

    async fn get_lowest_block_num(&self) -> ChainResult<BlockNum> {
        // For in-memory, lowest is always 0 (genesis)
        Ok(0)
    }

    async fn contain_block(&self, block_id: &BlockId) -> bool {
        self.blocks_by_id.read().contains_key(block_id)
    }

    async fn contain_block_in_main_chain(&self, block_id: &BlockId) -> bool {
        // In simplified version, all stored blocks are in main chain
        self.contain_block(block_id).await
    }

    async fn get_block_id_by_num(&self, num: BlockNum) -> ChainResult<BlockId> {
        self.blocks_by_num
            .read()
            .get(&num)
            .copied()
            .ok_or_else(|| ChainError::BlockNotFound(format!("Block #{} not found", num)))
    }

    async fn get_block_by_id(&self, block_id: &BlockId) -> ChainResult<Block> {
        self.blocks_by_id
            .read()
            .get(block_id)
            .cloned()
            .ok_or_else(|| ChainError::BlockNotFound(format!("Block {} not found", block_id)))
    }

    async fn get_block_by_num(&self, num: BlockNum) -> ChainResult<Block> {
        let block_id = self.get_block_id_by_num(num).await?;
        self.get_block_by_id(&block_id).await
    }

    async fn get_block_time(&self, block_id: &BlockId) -> ChainResult<i64> {
        let block = self.get_block_by_id(block_id).await?;
        block
            .block_header
            .and_then(|h| h.raw_data)
            .map(|r| r.timestamp)
            .ok_or_else(|| ChainError::InvalidBlock("Missing timestamp".to_string()))
    }

    async fn valid_signature(&self, _block: &Block) -> ChainResult<bool> {
        // Stub implementation for phase 1
        // In full version, would verify ECDSA signature
        Ok(true)
    }

    async fn process_block(&self, block: Block, _is_sync: bool) -> ChainResult<()> {
        // Compute block ID
        let block_id = self.compute_block_id(&block)?;
        let block_num = self.get_block_num(&block)?;

        // Check if block already exists
        if self.contain_block(&block_id).await {
            return Err(ChainError::BlockExists);
        }

        // Validate signature (stub)
        if !self.valid_signature(&block).await? {
            return Err(ChainError::InvalidSignature);
        }

        // Store block
        self.blocks_by_id.write().insert(block_id, block.clone());
        self.blocks_by_num.write().insert(block_num, block_id);

        // Update head if this is a newer block
        let current_head_num = self.get_head_block_num().await.unwrap_or(0);
        if block_num > current_head_num {
            *self.head_block_id.write() = Some(block_id);
        }

        // Update solid block (simplified: solid = head - 19 blocks, or genesis)
        if block_num > 19 {
            if let Ok(solid_id) = self.get_block_id_by_num(block_num - 19).await {
                *self.solid_block_id.write() = Some(solid_id);
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tron_proto::*;

    fn create_test_block(num: u64, timestamp: i64) -> Block {
        Block {
            block_header: Some(BlockHeader {
                raw_data: Some(block_header::Raw {
                    number: num as i64,
                    timestamp,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn test_memory_adapter_genesis() {
        let genesis = create_test_block(0, 0);
        let adapter = MemoryChainAdapter::with_genesis(genesis).unwrap();

        let head_num = adapter.get_head_block_num().await.unwrap();
        assert_eq!(head_num, 0);

        let genesis_id = adapter.get_genesis_block_id().await.unwrap();
        assert!(adapter.contain_block(&genesis_id).await);
    }

    #[tokio::test]
    async fn test_memory_adapter_process_block() {
        let genesis = create_test_block(0, 0);
        let adapter = MemoryChainAdapter::with_genesis(genesis).unwrap();

        let block1 = create_test_block(1, 1000);
        adapter.process_block(block1, true).await.unwrap();

        let head_num = adapter.get_head_block_num().await.unwrap();
        assert_eq!(head_num, 1);
    }
}
