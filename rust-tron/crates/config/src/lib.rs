use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;
use tron_types::NetworkId;

/// Frame codec configuration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameCodecConfig {
    Varint,
    U32BE,
    U32LE,
}

impl FromStr for FrameCodecConfig {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "Varint" => Ok(FrameCodecConfig::Varint),
            "U32BE" => Ok(FrameCodecConfig::U32BE),
            "U32LE" => Ok(FrameCodecConfig::U32LE),
            _ => Err(anyhow::anyhow!("Invalid frame codec: {}. Valid values: Varint, U32BE, U32LE", s)),
        }
    }
}

impl std::fmt::Display for FrameCodecConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameCodecConfig::Varint => write!(f, "Varint"),
            FrameCodecConfig::U32BE => write!(f, "U32BE"),
            FrameCodecConfig::U32LE => write!(f, "U32LE"),
        }
    }
}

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

    /// Expected TRON genesis BlockId (hex, 64 chars). If set, used for handshake validation
    /// and to initialize the in-memory chain adapter to match mainnet/testnet.
    #[serde(default)]
    pub genesis_block_id: Option<String>,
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

    /// Drop TRX messages when under backpressure (prioritize block sync)
    #[serde(default = "default_drop_trx_when_busy")]
    pub drop_trx_when_busy: bool,

    /// Handshake timeout in seconds (must receive HELLO within this time)
    #[serde(default = "default_handshake_timeout_secs")]
    pub handshake_timeout_secs: u64,

    /// Maximum number of non-HELLO messages allowed before handshake completes
    /// If exceeded before HELLO is received, disconnect the peer
    #[serde(default = "default_handshake_max_unauth_messages")]
    pub handshake_max_unauth_messages: usize,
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

fn default_drop_trx_when_busy() -> bool {
    true // By default, drop TRX to prioritize block sync under backpressure
}

fn default_handshake_timeout_secs() -> u64 {
    10 // 10s to receive HELLO
}

fn default_handshake_max_unauth_messages() -> usize {
    5 // Allow up to 5 non-HELLO messages before disconnecting
}

fn default_max_blocks_per_fetch() -> usize {
    100
}

fn default_max_blocks_in_queue() -> usize {
    1000
}

fn default_sync_batch_size() -> usize {
    // Match java-tron NetConstants.SYNC_FETCH_BATCH_NUM (2000)
    2000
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
                genesis_block_id: None,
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
                drop_trx_when_busy: default_drop_trx_when_busy(),
                handshake_timeout_secs: default_handshake_timeout_secs(),
                handshake_max_unauth_messages: default_handshake_max_unauth_messages(),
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

    /// Load configuration from file, falling back to defaults if file doesn't exist
    pub fn load(path: Option<&str>) -> anyhow::Result<Self> {
        let config_path = path.unwrap_or("./config.toml");

        if std::path::Path::new(config_path).exists() {
            let config = Self::from_file(config_path)
                .map_err(|e| anyhow::anyhow!("Failed to load config from {}: {}", config_path, e))?;
            config.validate()?;
            Ok(config)
        } else {
            // Return defaults if file doesn't exist
            let config = Self::default();
            config.validate()?;
            Ok(config)
        }
    }

    /// Load configuration from file and merge environment variables
    /// Env vars use prefix TRON_ with double-underscore section separators
    /// Example: TRON_P2P__LISTEN_ADDR, TRON_P2P__FRAME_CODEC
    pub fn load_with_env(path: Option<&str>) -> anyhow::Result<Self> {
        let mut config = Self::load(path)?;

        // Network section
        if let Ok(val) = std::env::var("TRON_NETWORK__NETWORK_ID") {
            config.network.network_id = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_NETWORK__NETWORK_ID"))?;
        }
        if let Ok(val) = std::env::var("TRON_NETWORK__P2P_VERSION") {
            config.network.p2p_version = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_NETWORK__P2P_VERSION"))?;
        }
        if let Ok(val) = std::env::var("TRON_NETWORK__VERSION") {
            config.network.version = val;
        }
        if let Ok(val) = std::env::var("TRON_NETWORK__NODE_TYPE") {
            config.network.node_type = val;
        }
        if let Ok(val) = std::env::var("TRON_NETWORK__GENESIS_BLOCK_ID") {
            config.network.genesis_block_id = Some(val);
        }

        // P2P section
        if let Ok(val) = std::env::var("TRON_P2P__LISTEN_ADDR") {
            config.p2p.listen_addr = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_P2P__LISTEN_ADDR"))?;
        }
        if let Ok(val) = std::env::var("TRON_P2P__FRAME_CODEC") {
            config.p2p.frame_codec = val;
        }
        if let Ok(val) = std::env::var("TRON_P2P__MAX_CONNECTIONS") {
            config.p2p.max_connections = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_P2P__MAX_CONNECTIONS"))?;
        }
        if let Ok(val) = std::env::var("TRON_P2P__MAX_FRAME_SIZE") {
            config.p2p.max_frame_size = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_P2P__MAX_FRAME_SIZE"))?;
        }
        if let Ok(val) = std::env::var("TRON_P2P__MAX_MESSAGES_PER_SEC") {
            config.p2p.max_messages_per_sec = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_P2P__MAX_MESSAGES_PER_SEC"))?;
        }
        if let Ok(val) = std::env::var("TRON_P2P__MAX_PENDING_MESSAGES") {
            config.p2p.max_pending_messages = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_P2P__MAX_PENDING_MESSAGES"))?;
        }
        if let Ok(val) = std::env::var("TRON_P2P__DROP_TRX_WHEN_BUSY") {
            config.p2p.drop_trx_when_busy = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_P2P__DROP_TRX_WHEN_BUSY"))?;
        }

        // Sync section
        if let Ok(val) = std::env::var("TRON_SYNC__MAX_BLOCKS_PER_FETCH") {
            config.sync.max_blocks_per_fetch = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_SYNC__MAX_BLOCKS_PER_FETCH"))?;
        }
        if let Ok(val) = std::env::var("TRON_SYNC__SYNC_BATCH_SIZE") {
            config.sync.sync_batch_size = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_SYNC__SYNC_BATCH_SIZE"))?;
        }
        if let Ok(val) = std::env::var("TRON_SYNC__FETCH_THRESHOLD") {
            config.sync.fetch_threshold = val.parse()
                .map_err(|_| anyhow::anyhow!("Invalid TRON_SYNC__FETCH_THRESHOLD"))?;
        }

        config.validate()?;
        Ok(config)
    }

    /// Validate configuration values
    pub fn validate(&self) -> anyhow::Result<()> {
        // Validate frame codec
        FrameCodecConfig::from_str(&self.p2p.frame_codec)?;

        // Validate numeric bounds
        if self.p2p.max_connections == 0 {
            anyhow::bail!("max_connections must be > 0");
        }
        if self.p2p.max_connections > 10000 {
            eprintln!("Warning: max_connections {} is very high, consider lowering it", self.p2p.max_connections);
        }

        if self.p2p.max_frame_size == 0 {
            anyhow::bail!("max_frame_size must be > 0");
        }
        if self.p2p.max_frame_size > 100 * 1024 * 1024 {
            anyhow::bail!("max_frame_size cannot exceed 100MB");
        }

        if self.p2p.max_messages_per_sec == 0 {
            anyhow::bail!("max_messages_per_sec must be > 0");
        }
        if self.p2p.max_messages_per_sec > 10000 {
            eprintln!("Warning: max_messages_per_sec {} is very high", self.p2p.max_messages_per_sec);
        }

        if self.p2p.max_pending_messages == 0 {
            anyhow::bail!("max_pending_messages must be > 0");
        }
        if self.p2p.max_pending_messages > 100000 {
            eprintln!("Warning: max_pending_messages {} is very high", self.p2p.max_pending_messages);
        }

        if self.sync.sync_batch_size == 0 {
            anyhow::bail!("sync_batch_size must be > 0");
        }
        if self.sync.sync_batch_size > 10000 {
            eprintln!("Warning: sync_batch_size {} is very high", self.sync.sync_batch_size);
        }

        if self.sync.max_blocks_per_fetch == 0 {
            anyhow::bail!("max_blocks_per_fetch must be > 0");
        }
        if self.sync.max_blocks_per_fetch > 1000 {
            eprintln!("Warning: max_blocks_per_fetch {} is very high", self.sync.max_blocks_per_fetch);
        }

        if self.sync.fetch_threshold == 0 {
            anyhow::bail!("fetch_threshold must be > 0");
        }

        // Validate connection count relationships (mirror java-tron clamping logic as constraints)
        if self.p2p.min_connections > self.p2p.max_connections {
            anyhow::bail!(
                "min_connections ({}) must be <= max_connections ({})",
                self.p2p.min_connections,
                self.p2p.max_connections
            );
        }
        if self.p2p.min_active_connections > self.p2p.min_connections {
            anyhow::bail!(
                "min_active_connections ({}) must be <= min_connections ({})",
                self.p2p.min_active_connections,
                self.p2p.min_connections
            );
        }

        // Validate genesis_block_id if provided
        if let Some(ref hex) = self.network.genesis_block_id {
            let h = hex.trim_start_matches("0x");
            if h.len() != 64 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
                anyhow::bail!("genesis_block_id must be 32-byte hex (64 chars)");
            }
        }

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
        assert_eq!(config.p2p.drop_trx_when_busy, true);
    }

    #[test]
    fn test_config_serialization() {
        let config = Config::default();
        let toml_str = toml::to_string(&config).unwrap();
        let deserialized: Config = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.network.network_id, deserialized.network.network_id);
    }

    #[test]
    fn test_frame_codec_parsing() {
        assert_eq!(FrameCodecConfig::from_str("Varint").unwrap(), FrameCodecConfig::Varint);
        assert_eq!(FrameCodecConfig::from_str("U32BE").unwrap(), FrameCodecConfig::U32BE);
        assert_eq!(FrameCodecConfig::from_str("U32LE").unwrap(), FrameCodecConfig::U32LE);
        assert!(FrameCodecConfig::from_str("Invalid").is_err());
    }

    #[test]
    fn test_config_validation() {
        let mut config = Config::default();
        assert!(config.validate().is_ok());

        // Test invalid max_connections
        config.p2p.max_connections = 0;
        assert!(config.validate().is_err());
        config.p2p.max_connections = 30;

        // Test invalid frame codec
        config.p2p.frame_codec = "InvalidCodec".to_string();
        assert!(config.validate().is_err());
        config.p2p.frame_codec = "Varint".to_string();

        // Test max_frame_size bounds
        config.p2p.max_frame_size = 0;
        assert!(config.validate().is_err());
        config.p2p.max_frame_size = 200 * 1024 * 1024; // > 100MB
        assert!(config.validate().is_err());
        config.p2p.max_frame_size = 32 * 1024 * 1024;

        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_load_nonexistent_file() {
        // Should return defaults when file doesn't exist
        let config = Config::load(Some("/nonexistent/config.toml")).unwrap();
        assert_eq!(config.network.network_id, NetworkId::MAINNET.as_u32());
    }

    #[test]
    fn test_env_override() {
        // Set env vars
        std::env::set_var("TRON_P2P__MAX_CONNECTIONS", "50");
        std::env::set_var("TRON_P2P__FRAME_CODEC", "U32BE");
        std::env::set_var("TRON_P2P__DROP_TRX_WHEN_BUSY", "false");

        let config = Config::load_with_env(None).unwrap();
        assert_eq!(config.p2p.max_connections, 50);
        assert_eq!(config.p2p.frame_codec, "U32BE");
        assert_eq!(config.p2p.drop_trx_when_busy, false);

        // Cleanup
        std::env::remove_var("TRON_P2P__MAX_CONNECTIONS");
        std::env::remove_var("TRON_P2P__FRAME_CODEC");
        std::env::remove_var("TRON_P2P__DROP_TRX_WHEN_BUSY");
    }

    #[test]
    fn test_invalid_env_values() {
        std::env::set_var("TRON_P2P__MAX_CONNECTIONS", "not_a_number");
        let result = Config::load_with_env(None);
        assert!(result.is_err());
        std::env::remove_var("TRON_P2P__MAX_CONNECTIONS");
    }
}
