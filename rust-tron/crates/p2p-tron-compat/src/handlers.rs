use std::sync::Arc;
use tracing::{debug, info};
use tron_chain_adapter::ChainAdapter;
use tron_config::NetworkConfig;
use tron_p2p_core::{Message, NodeIdentity, PeerManager, P2pError};
use tron_proto::{
    hello_message, DisconnectMessage, Endpoint, HelloMessage, PingMessage, PongMessage,
    ReasonCode,
};
use tron_types::PeerId;

use crate::ConnectionManager;

/// Handles protocol messages (Hello, Ping, Pong, Disconnect)
pub struct MessageHandler {
    network_config: Arc<NetworkConfig>,
    peer_manager: Arc<PeerManager>,
    connection_manager: Arc<ConnectionManager>,
    chain_adapter: Arc<dyn ChainAdapter>,
    node_identity: Arc<NodeIdentity>,
}

impl MessageHandler {
    pub fn new(
        network_config: Arc<NetworkConfig>,
        peer_manager: Arc<PeerManager>,
        connection_manager: Arc<ConnectionManager>,
        chain_adapter: Arc<dyn ChainAdapter>,
        node_identity: Arc<NodeIdentity>,
    ) -> Self {
        Self {
            network_config,
            peer_manager,
            connection_manager,
            chain_adapter,
            node_identity,
        }
    }

    /// Handle incoming message from a peer
    pub async fn handle_message(
        &self,
        peer_id: &PeerId,
        message: Message,
    ) -> Result<Option<Message>, P2pError> {
        match message {
            Message::Hello(hello) => self.handle_hello(peer_id, hello).await,
            Message::Ping(ping) => self.handle_ping(peer_id, ping).await,
            Message::Pong(_pong) => {
                // Pong is handled in connection handler for latency tracking
                Ok(None)
            }
            Message::Disconnect(disconnect) => {
                self.handle_disconnect(peer_id, disconnect).await
            }
            _ => {
                // Other messages are not handled here, passed up to application
                Ok(None)
            }
        }
    }

    /// Handle HELLO message - verify compatibility and respond
    async fn handle_hello(
        &self,
        peer_id: &PeerId,
        hello: HelloMessage,
    ) -> Result<Option<Message>, P2pError> {
        info!(
            "Received HELLO from {}: version={}",
            peer_id,
            hello.version
        );

        // Extract peer info
        let peer = self
            .peer_manager
            .get_peer(peer_id)
            .ok_or_else(|| P2pError::Protocol("Peer not found".to_string()))?;

        // Adopt canonical peer id from HELLO.from.node_id
        if let Some(from) = hello.from.as_ref() {
            debug!(
                "HELLO from endpoint: addr='{}' port={} node_id_len={} ipv6_len={}",
                String::from_utf8_lossy(&from.address),
                from.port,
                from.node_id.len(),
                from.address_ipv6.len()
            );
            let node_id_bytes: Vec<u8> = from.node_id.clone().into();
            let len = node_id_bytes.len();
            // java-tron uses 64-byte nodeId (uncompressed pubkey without 0x04),
            // while our local identity is 32 bytes. Accept both 32 and 64 for interop.
            if len == 32 || len == 64 {
                let canonical_id = PeerId::from_vec(node_id_bytes);
                if &canonical_id != peer_id {
                    // Alias connection/sender under canonical id and update peer's id
                    let _ = self.connection_manager.alias_peer_id(peer_id, canonical_id.clone());
                    peer.set_id(canonical_id.clone());
                    // Note: we keep old key aliased to avoid breaking in-flight sends
                    debug!("Updated peer id from temporary to canonical (len={}): {}", len, canonical_id);
                }
            } else {
                // Invalid node id length => disconnect for unexpected identity
                self.connection_manager.disconnect(peer_id, ReasonCode::UnexpectedIdentity);
                return Err(P2pError::Protocol("Invalid node_id length in HELLO".to_string()));
            }
        } else {
            // Missing 'from' endpoint => disconnect
            self.connection_manager.disconnect(peer_id, ReasonCode::UnexpectedIdentity);
            return Err(P2pError::Protocol("Missing 'from' endpoint in HELLO".to_string()));
        }

        // Note: java-tron does NOT strictly validate the version field
        // The version field is the P2P protocol version (default: 0), not network ID
        // java-tron only validates genesis/solid/head block IDs in HelloMessage.valid()
        // We log the version for informational purposes but don't disconnect on mismatch
        if hello.version != self.network_config.p2p_version {
            debug!(
                "P2P version difference: peer {} has {}, we have {} (continuing anyway)",
                peer_id, hello.version, self.network_config.p2p_version
            );
        }

        // Validate genesis block ID if present
        // Configurable strictness: for now we enforce genesis validation in mainnet/testnet
        if let Some(peer_genesis) = hello.genesis_block_id.as_ref() {
            if peer_genesis.hash.len() != 32 {
                info!(
                    "Invalid genesis block ID from {}: hash length {}",
                    peer_id,
                    peer_genesis.hash.len()
                );
                self.connection_manager.disconnect(peer_id, ReasonCode::BadProtocol);
                return Err(P2pError::Protocol("Invalid genesis block ID".to_string()));
            }

            // Compare with our genesis block ID
            let our_genesis = self.chain_adapter.get_genesis_block_id().await
                .unwrap_or_else(|_| tron_types::BlockId::new([0u8; 32]));

            if &peer_genesis.hash[..] != our_genesis.as_bytes() {
                let expected_hex = hex::encode(our_genesis.as_bytes());
                let got_hex = hex::encode(&peer_genesis.hash);
                info!(
                    "Genesis block ID mismatch from {}: expected 0x{}, got 0x{}",
                    peer.id(), expected_hex, got_hex
                );
                self.connection_manager.disconnect(peer_id, ReasonCode::IncompatibleChain);
                return Err(P2pError::Protocol(
                    "Incompatible chain: genesis block ID mismatch".to_string()
                ));
            }
            debug!("Genesis block ID validated for {}", peer.id());
        }

        // Validate solid and head block IDs (basic sanity checks)
        if let Some(solid_id) = hello.solid_block_id.as_ref() {
            if solid_id.hash.len() != 32 {
                info!(
                    "Invalid solid block ID from {}: hash length {}",
                    peer_id,
                    solid_id.hash.len()
                );
                self.connection_manager.disconnect(peer_id, ReasonCode::BadProtocol);
                return Err(P2pError::Protocol("Invalid solid block ID".to_string()));
            }
        }

        if let Some(head_id) = hello.head_block_id.as_ref() {
            if head_id.hash.len() != 32 {
                info!(
                    "Invalid head block ID from {}: hash length {}",
                    peer_id,
                    head_id.hash.len()
                );
                self.connection_manager.disconnect(peer_id, ReasonCode::BadProtocol);
                return Err(P2pError::Protocol("Invalid head block ID".to_string()));
            }
        }

        // Update peer sync state with validated blocks
        {
            let mut sync_state = peer.sync_state.write();
            if let Some(genesis_id) = hello.genesis_block_id.as_ref() {
                sync_state.genesis_block_id =
                    Some(tron_types::Hash::from_slice(&genesis_id.hash).unwrap());
            }
            if let Some(solid_id) = hello.solid_block_id.as_ref() {
                sync_state.solid_block_id =
                    Some(tron_types::Hash::from_slice(&solid_id.hash).unwrap());
            }
            if let Some(head_id) = hello.head_block_id.as_ref() {
                sync_state.head_block_id =
                    Some(tron_types::Hash::from_slice(&head_id.hash).unwrap());
                sync_state.head_block_num = head_id.number as u64;
            }
        }

        debug!("HELLO validated and accepted from {}", peer_id);

        // Respond with our HELLO for bidirectional exchange
        // Get real chain state from ChainAdapter
        let listen_addr = "0.0.0.0:18888".parse().unwrap();  // Default Tron P2P port

        // Fetch chain state from chain adapter
        let genesis_id = self.chain_adapter.get_genesis_block_id().await
            .unwrap_or_else(|_| tron_types::BlockId::new([0u8; 32]));
        let solid_id = self.chain_adapter.get_solid_block_id().await
            .unwrap_or_else(|_| tron_types::BlockId::new([0u8; 32]));
        let head_id = self.chain_adapter.get_head_block_id().await
            .unwrap_or_else(|_| tron_types::BlockId::new([0u8; 32]));

        // Get block numbers (genesis is always 0)
        let solid_num = if let Ok(block) = self.chain_adapter.get_block_by_id(&solid_id).await {
            block.block_header
                .and_then(|h| h.raw_data)
                .map(|r| r.number)
                .unwrap_or(0)
        } else {
            0
        };
        let head_num = self.chain_adapter.get_head_block_num().await.unwrap_or(0);

        let response = self.create_hello(listen_addr, &genesis_id, &solid_id, solid_num, &head_id, head_num);
        debug!("Sending HELLO response to {}", peer_id);
        info!("Responding HELLO to {} (head_num={})", peer_id, head_num);

        Ok(Some(response))
    }

    /// Handle PING message - respond with PONG
    async fn handle_ping(
        &self,
        peer_id: &PeerId,
        _ping: PingMessage,
    ) -> Result<Option<Message>, P2pError> {
        debug!("Received PING from {}, sending PONG", peer_id);
        Ok(Some(Message::Pong(PongMessage::default())))
    }

    /// Handle DISCONNECT message
    async fn handle_disconnect(
        &self,
        peer_id: &PeerId,
        disconnect: DisconnectMessage,
    ) -> Result<Option<Message>, P2pError> {
        let reason = ReasonCode::try_from(disconnect.reason).unwrap_or(ReasonCode::Unknown);
        info!("Peer {} disconnected: {:?}", peer_id, reason);
        self.connection_manager.remove(peer_id);
        Ok(None)
    }

    /// Create a HELLO message for outgoing handshake
    pub fn create_hello(
        &self,
        listen_addr: std::net::SocketAddr,
        genesis_id: &tron_types::BlockId,
        solid_id: &tron_types::BlockId,
        solid_num: i64,
        head_id: &tron_types::BlockId,
        head_num: u64,
    ) -> Message {
        let from_endpoint = Endpoint {
            address: listen_addr.ip().to_string().into_bytes().into(),
            port: listen_addr.port() as i32,
            node_id: self.node_identity.as_bytes().to_vec().into(),
            address_ipv6: vec![].into(),
        };

        // Determine lowest block number
        // For fullnode: 0 (we have all blocks from genesis)
        // For lite node: would be the actual lowest block number stored
        let lowest_block_num = 0i64; // Phase 1: assume fullnode

        // Node type: 0 = FULL, 1 = LITE (from java-tron NodeType enum)
        let node_type = if self.network_config.node_type.to_lowercase() == "lite" {
            1
        } else {
            0 // Default to fullnode
        };

        let hello = HelloMessage {
            from: Some(from_endpoint),
            // java-tron peers expect Hello.version to match their NodeP2pVersion,
            // which in practice equals the network id (e.g., 11111 for mainnet).
            // Use network_id to maximize interop; can be overridden by config if needed.
            version: self.network_config.network_id as i32,
            genesis_block_id: Some(hello_message::BlockId {
                hash: genesis_id.to_vec().into(),
                number: 0,
            }),
            solid_block_id: Some(hello_message::BlockId {
                hash: solid_id.to_vec().into(),
                number: solid_num,
            }),
            head_block_id: Some(hello_message::BlockId {
                hash: head_id.to_vec().into(),
                number: head_num as i64,
            }),
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64,
            code_version: self.network_config.version.as_bytes().to_vec().into(),
            node_type,
            lowest_block_num,
            ..Default::default()
        };

        Message::Hello(hello)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tron_chain_adapter::MemoryChainAdapter;
    use tron_types::Hash;

    #[test]
    fn test_create_hello() {
        // Create a temporary directory for node identity
        let temp_dir = tempfile::TempDir::new().unwrap();
        let node_identity = Arc::new(NodeIdentity::load_or_create(temp_dir.path()).unwrap());

        let network_config = Arc::new(NetworkConfig {
            network_id: 11111,
            p2p_version: 0,
            version: "test/0.1.0".to_string(),
            node_type: "FullNode".to_string(),
        });

        let peer_manager = Arc::new(PeerManager::new());
        let connection_manager = Arc::new(ConnectionManager::new(10, 0));

        // Create a simple genesis block for the chain adapter
        let genesis_block = tron_proto::Block {
            block_header: Some(tron_proto::BlockHeader {
                raw_data: Some(tron_proto::block_header::Raw {
                    timestamp: 0,
                    tx_trie_root: Hash::sha256(b"test-genesis").to_vec().into(),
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
        };

        let chain_adapter = Arc::new(MemoryChainAdapter::with_genesis(genesis_block).unwrap());

        let handler = MessageHandler::new(
            network_config,
            peer_manager,
            connection_manager,
            chain_adapter,
            node_identity.clone(),
        );

        let listen_addr = "127.0.0.1:18888".parse().unwrap();
        let genesis_id = tron_types::BlockId::new([0u8; 32]);
        let solid_id = tron_types::BlockId::new([1u8; 32]);
        let head_id = tron_types::BlockId::new([2u8; 32]);

        let hello_msg = handler.create_hello(listen_addr, &genesis_id, &solid_id, 0, &head_id, 0);

        match hello_msg {
            Message::Hello(hello) => {
                assert_eq!(hello.version, 11111); // matches default network_id
                assert_eq!(&hello.code_version[..], b"test/0.1.0");
                // Verify node_id is populated
                let node_id = &hello.from.as_ref().unwrap().node_id;
                assert_eq!(node_id.len(), 32);
                assert_eq!(&node_id[..], node_identity.as_bytes());
                // Verify nodeType and lowestBlockNum are populated
                assert_eq!(hello.node_type, 0); // FullNode
                assert_eq!(hello.lowest_block_num, 0); // Fullnode has all blocks from genesis
            }
            _ => panic!("Expected Hello message"),
        }
    }
}
