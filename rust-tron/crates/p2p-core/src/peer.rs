use parking_lot::RwLock;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tron_types::{BlockId, BlockNum, PeerId};
use tron_proto::Block;

/// Peer connection state matching java-tron TronState
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerState {
    /// Initial state
    Idle,
    /// Syncing blocks from this peer
    SyncingBlocks,
    /// Synced and ready
    Synced,
    /// Disconnected
    Disconnected,
}

/// Per-peer connection and sync state
/// Mirrors java-tron PeerConnection.java
pub struct Peer {
    id: Arc<RwLock<PeerId>>,
    pub state: Arc<RwLock<PeerState>>,
    pub stats: Arc<RwLock<PeerStats>>,
    pub sync_state: Arc<RwLock<SyncState>>,
}

/// Peer statistics
#[derive(Debug, Default)]
pub struct PeerStats {
    pub connected_at: Option<Instant>,
    pub last_message_at: Option<Instant>,
    pub messages_sent: u64,
    pub messages_received: u64,
    pub bytes_sent: u64,
    pub bytes_received: u64,
    pub avg_latency: Option<Duration>,

    /// Rate limiting: message count in current second
    pub messages_this_second: usize,
    /// Rate limiting: timestamp of current second window
    pub rate_limit_window_start: Option<Instant>,

    /// Backpressure: number of pending outbound messages
    pub pending_messages: usize,

    /// Retry tracking: number of connection retry attempts
    pub connection_retry_count: usize,
    /// Retry tracking: timestamp of last retry attempt
    pub last_retry_time: Option<Instant>,
}

/// Per-peer sync state matching java-tron logic
#[derive(Debug)]
pub struct SyncState {
    /// Peer's reported head block ID
    pub head_block_id: Option<BlockId>,
    /// Peer's reported head block number
    pub head_block_num: BlockNum,
    /// Peer's reported solid block ID
    pub solid_block_id: Option<BlockId>,
    /// Peer's genesis block ID
    pub genesis_block_id: Option<BlockId>,

    /// Do we need to sync from this peer?
    pub need_sync_from_peer: bool,
    /// Does this peer need to sync from us?
    pub need_sync_from_us: bool,

    /// Last block ID both nodes have in common
    pub block_both_have: Option<BlockId>,
    /// Last sync block ID sent to peer
    pub last_sync_block_id: Option<BlockId>,

    /// Queue of block IDs to fetch from this peer
    pub sync_block_to_fetch: VecDeque<BlockId>,
    /// Remaining blocks reported by peer in inventory
    pub remain_num: i64,
    /// Block IDs requested from peer (for dedup)
    pub sync_block_requested: VecDeque<BlockId>,

    /// Blocks just received, waiting to be processed
    pub block_just_received: VecDeque<BlockId>,

    /// Pending blocks buffered for ordered processing (out-of-order arrivals)
    pub pending_blocks: HashMap<BlockId, Block>,

    /// Fetch flag (ready to fetch more blocks)
    pub fetch_flag: bool,

    /// Timestamp when last sync request was sent
    pub last_sync_request_time: Option<Instant>,
    /// Timestamp when last fetch request was sent
    pub last_fetch_request_time: Option<Instant>,
    /// Number of consecutive sync failures
    pub sync_failure_count: usize,
    /// Number of consecutive fetch failures
    pub fetch_failure_count: usize,
}

impl Default for SyncState {
    fn default() -> Self {
        Self {
            head_block_id: None,
            head_block_num: 0,
            solid_block_id: None,
            genesis_block_id: None,
            need_sync_from_peer: false,
            need_sync_from_us: false,
            block_both_have: None,
            last_sync_block_id: None,
            sync_block_to_fetch: VecDeque::new(),
            remain_num: 0,
            sync_block_requested: VecDeque::new(),
            block_just_received: VecDeque::new(),
            pending_blocks: HashMap::new(),
            fetch_flag: false,
            last_sync_request_time: None,
            last_fetch_request_time: None,
            sync_failure_count: 0,
            fetch_failure_count: 0,
        }
    }
}

impl Peer {
    pub fn new(id: PeerId) -> Self {
        Self {
            id: Arc::new(RwLock::new(id)),
            state: Arc::new(RwLock::new(PeerState::Idle)),
            stats: Arc::new(RwLock::new(PeerStats::default())),
            sync_state: Arc::new(RwLock::new(SyncState::default())),
        }
    }

    /// Get current peer id (clone)
    pub fn id(&self) -> PeerId {
        self.id.read().clone()
    }

    /// Update peer id (after HELLO handshake reveals canonical node_id)
    pub fn set_id(&self, new_id: PeerId) {
        *self.id.write() = new_id;
    }

    pub fn set_state(&self, state: PeerState) {
        *self.state.write() = state;
    }

    pub fn get_state(&self) -> PeerState {
        *self.state.read()
    }

    pub fn update_message_stats(&self, sent: bool, bytes: usize) {
        let mut stats = self.stats.write();
        if sent {
            stats.messages_sent += 1;
            stats.bytes_sent += bytes as u64;
        } else {
            stats.messages_received += 1;
            stats.bytes_received += bytes as u64;
        }
        stats.last_message_at = Some(Instant::now());
    }
}

/// Peer manager for tracking active connections
#[derive(Default)]
pub struct PeerManager {
    peers: Arc<RwLock<Vec<Arc<Peer>>>>,
}

impl PeerManager {
    pub fn new() -> Self {
        Self {
            peers: Arc::new(RwLock::new(Vec::new())),
        }
    }

    pub fn add_peer(&self, peer: Arc<Peer>) {
        self.peers.write().push(peer);
    }

    pub fn remove_peer(&self, peer_id: &PeerId) {
        self.peers.write().retain(|p| &p.id() != peer_id);
    }

    pub fn get_peer(&self, peer_id: &PeerId) -> Option<Arc<Peer>> {
        self.peers.read().iter().find(|p| &p.id() == peer_id).cloned()
    }

    pub fn get_all_peers(&self) -> Vec<Arc<Peer>> {
        self.peers.read().clone()
    }

    pub fn count(&self) -> usize {
        self.peers.read().len()
    }
}
