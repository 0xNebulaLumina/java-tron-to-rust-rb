use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::PathBuf;
use tron_types::NetworkId;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub network: NetworkConfig,
    pub p2p: P2pConfig,
    pub sync: SyncConfig,
    pub storage: StorageConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkConfig {
    /// Network ID (11111 for mainnet, 20180622 for testnet)
    #[serde(default = "default_network_id")]
    pub network_id: u32,

    /// P2P protocol version (not network ID!)
    #[serde(default = "default_p2p_version")]
    pub p2p_version: i32,

    /// Node version string
    #[serde(default = "default_version")]
    pub version: String,

    /// Node type
    #[serde(default)]
    pub node_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct P2pConfig {
    /// Listen address
    #[serde(default = "default_listen_addr")]
    pub listen_addr: SocketAddr,

    /// Seed nodes for bootstrap
    #[serde(default)]
    pub seed_nodes: Vec<String>,

    /// DNS tree URLs for peer discovery
    #[serde(default)]
    pub dns_tree_urls: Vec<String>,

    /// Maximum number of connected peers
    #[serde(default = "default_max_connections")]
    pub max_connections: usize,

    /// Minimum number of connected peers
    #[serde(default = "default_min_connections")]
    pub min_connections: usize,

    /// Minimum number of active connections
    #[serde(default = "default_min_active_connections")]
    pub min_active_connections: usize,

    /// Connection timeout in seconds
    #[serde(default = "default_connection_timeout")]
    pub connection_timeout_secs: u64,

    /// Ping interval in seconds
    #[serde(default = "default_ping_interval")]
    pub ping_interval_secs: u64,

    /// Frame codec configuration (U32BE, U32LE, Varint)
    #[serde(default = "default_frame_codec")]
    pub frame_codec: String,

    /// Maximum frame size in bytes
    #[serde(default = "default_max_frame_size")]
    pub max_frame_size: usize,

    /// Message response timeout in seconds
    #[serde(default = "default_message_timeout")]
    pub message_timeout_secs: u64,

    /// Maximum retry attempts for failed connections
    #[serde(default = "default_max_retries")]
    pub max_retries: usize,

    /// Retry backoff base in seconds (exponential backoff)
    #[serde(default = "default_retry_backoff_base")]
    pub retry_backoff_base_secs: u64,

    /// Maximum messages per second per peer (rate limiting)
    #[serde(default = "default_max_messages_per_sec")]
    pub max_messages_per_sec: usize,

    /// Maximum pending outbound messages per peer (backpressure)
    #[serde(default = "default_max_pending_messages")]
    pub max_pending_messages: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    /// Maximum blocks to fetch per peer per request
    #[serde(default = "default_max_blocks_per_fetch")]
    pub max_blocks_per_fetch: usize,

    /// Maximum blocks in sync queue
    #[serde(default = "default_max_blocks_in_queue")]
    pub max_blocks_in_queue: usize,

    /// Sync batch size for chain inventory
    #[serde(default = "default_sync_batch_size")]
    pub sync_batch_size: usize,

    /// Fetch threshold to trigger next fetch
    #[serde(default = "default_fetch_threshold")]
    pub fetch_threshold: usize,

    /// Sync operation timeout in seconds
    #[serde(default = "default_sync_timeout")]
    pub sync_timeout_secs: u64,

    /// Block fetch timeout in seconds
    #[serde(default = "default_block_fetch_timeout")]
    pub block_fetch_timeout_secs: u64,

    /// Maximum sync retries before considering peer unresponsive
    #[serde(default = "default_max_sync_retries")]
    pub max_sync_retries: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    /// Data directory path
    #[serde(default = "default_data_dir")]
    pub data_dir: PathBuf,

    /// Whether to use RocksDB or in-memory storage
    #[serde(default = "default_use_rocksdb")]
    pub use_rocksdb: bool,
}

// Default values matching java-tron configuration

fn default_network_id() -> u32 {
    NetworkId::MAINNET.as_u32()
}

fn default_p2p_version() -> i32 {
    // java-tron defaults to 0 for P2P protocol version
    0
}

fn default_version() -> String {
    "rust-tron/0.1.0".to_string()
}

fn default_listen_addr() -> SocketAddr {
    "0.0.0.0:18888".parse().unwrap()
}

fn default_max_connections() -> usize {
    30
}

fn default_min_connections() -> usize {
    8
}

fn default_min_active_connections() -> usize {
    3
}

fn default_connection_timeout() -> u64 {
    60
}

fn default_ping_interval() -> u64 {
    30
}

fn default_frame_codec() -> String {
    // java-tron uses ProtobufVarint32 framing
    "Varint".to_string()
}

fn default_max_frame_size() -> usize {
    32 * 1024 * 1024 // 32MB
}

fn default_message_timeout() -> u64 {
    30 // 30 seconds
}

fn default_max_retries() -> usize {
    3
}

fn default_retry_backoff_base() -> u64 {
    2 // 2 seconds base, exponential: 2s, 4s, 8s, etc.
}

fn default_max_messages_per_sec() -> usize {
    100 // Max 100 messages per second per peer
}

fn default_max_pending_messages() -> usize {
    1000 // Max 1000 pending messages per peer
}

fn default_max_blocks_per_fetch() -> usize {
    100
}

fn default_max_blocks_in_queue() -> usize {
    1000
}

fn default_sync_batch_size() -> usize {
    200
}

fn default_fetch_threshold() -> usize {
    50
}

fn default_sync_timeout() -> u64 {
    120 // 2 minutes
}

fn default_block_fetch_timeout() -> u64 {
    60 // 1 minute
}

fn default_max_sync_retries() -> usize {
    5
}

fn default_data_dir() -> PathBuf {
    PathBuf::from("./data")
}

fn default_use_rocksdb() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            network: NetworkConfig {
                network_id: default_network_id(),
                p2p_version: default_p2p_version(),
                version: default_version(),
                node_type: "FullNode".to_string(),
            },
            p2p: P2pConfig {
                listen_addr: default_listen_addr(),
                seed_nodes: Vec::new(),
                dns_tree_urls: Vec::new(),
                max_connections: default_max_connections(),
                min_connections: default_min_connections(),
                min_active_connections: default_min_active_connections(),
                connection_timeout_secs: default_connection_timeout(),
                ping_interval_secs: default_ping_interval(),
                frame_codec: default_frame_codec(),
                max_frame_size: default_max_frame_size(),
                message_timeout_secs: default_message_timeout(),
                max_retries: default_max_retries(),
                retry_backoff_base_secs: default_retry_backoff_base(),
                max_messages_per_sec: default_max_messages_per_sec(),
                max_pending_messages: default_max_pending_messages(),
            },
            sync: SyncConfig {
                max_blocks_per_fetch: default_max_blocks_per_fetch(),
                max_blocks_in_queue: default_max_blocks_in_queue(),
                sync_batch_size: default_sync_batch_size(),
                fetch_threshold: default_fetch_threshold(),
                sync_timeout_secs: default_sync_timeout(),
                block_fetch_timeout_secs: default_block_fetch_timeout(),
                max_sync_retries: default_max_sync_retries(),
            },
            storage: StorageConfig {
                data_dir: default_data_dir(),
                use_rocksdb: default_use_rocksdb(),
            },
        }
    }
}

impl Config {
    pub fn from_file(path: &str) -> Result<Self, ConfigError> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| ConfigError::IoError(e.to_string()))?;
        let config: Config = toml::from_str(&content)
            .map_err(|e| ConfigError::ParseError(e.to_string()))?;
        Ok(config)
    }

    pub fn to_file(&self, path: &str) -> Result<(), ConfigError> {
        let content = toml::to_string_pretty(self)
            .map_err(|e| ConfigError::SerializeError(e.to_string()))?;
        std::fs::write(path, content)
            .map_err(|e| ConfigError::IoError(e.to_string()))?;
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("IO error: {0}")]
    IoError(String),
    #[error("Parse error: {0}")]
    ParseError(String),
    #[error("Serialize error: {0}")]
    SerializeError(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert_eq!(config.network.network_id, NetworkId::MAINNET.as_u32());
        assert_eq!(config.p2p.max_connections, 30);
    }

    #[test]
    fn test_config_serialization() {
        let config = Config::default();
        let toml_str = toml::to_string(&config).unwrap();
        let deserialized: Config = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.network.network_id, deserialized.network.network_id);
    }
}
