use std::sync::Arc;
use tracing::{debug, info};
use tron_config::NetworkConfig;
use tron_p2p_core::{Message, PeerManager, P2pError};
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
}

impl MessageHandler {
    pub fn new(
        network_config: Arc<NetworkConfig>,
        peer_manager: Arc<PeerManager>,
        connection_manager: Arc<ConnectionManager>,
    ) -> Self {
        Self {
            network_config,
            peer_manager,
            connection_manager,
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

        // Validate network ID - disconnect if mismatch
        // In java-tron, the version field in HelloMessage is used for protocol version,
        // but network_id comparison is not directly in the proto. For now, we validate
        // the version field as protocol compatibility.
        if hello.version != self.network_config.network_id as i32 {
            info!(
                "Network ID mismatch: peer {} has {}, we have {}. Disconnecting.",
                peer_id, hello.version, self.network_config.network_id
            );
            self.connection_manager.disconnect(peer_id, ReasonCode::IncompatibleVersion);
            return Err(P2pError::Protocol(format!(
                "Network ID mismatch: expected {}, got {}",
                self.network_config.network_id, hello.version
            )));
        }

        // Validate genesis block ID if present
        if let Some(peer_genesis) = hello.genesis_block_id.as_ref() {
            // TODO: Compare with our actual genesis ID from ChainAdapter
            // For Phase 1, we accept any genesis (permissive mode)
            // In production, this should trigger ReasonCode::IncompatibleChain on mismatch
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
        // TODO: In full implementation, get chain state from ChainAdapter for genesis/solid/head
        // For Phase 1, use dummy values to establish basic handshake
        let listen_addr = "0.0.0.0:18888".parse().unwrap();  // Default Tron P2P port
        let genesis_id = tron_types::Hash::new([0u8; 32]);
        let solid_id = tron_types::Hash::new([0u8; 32]);
        let head_id = tron_types::Hash::new([0u8; 32]);

        let response = self.create_hello(listen_addr, &genesis_id, &solid_id, &head_id);
        debug!("Sending HELLO response to {}", peer_id);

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
        head_id: &tron_types::BlockId,
    ) -> Message {
        let from_endpoint = Endpoint {
            address: listen_addr.ip().to_string().into_bytes().into(),
            port: listen_addr.port() as i32,
            node_id: vec![].into(),  // Our node ID would go here
            address_ipv6: vec![].into(),
        };

        let hello = HelloMessage {
            from: Some(from_endpoint),
            version: self.network_config.network_id as i32,  // Using network_id as version
            genesis_block_id: Some(hello_message::BlockId {
                hash: genesis_id.to_vec().into(),
                number: 0,
            }),
            solid_block_id: Some(hello_message::BlockId {
                hash: solid_id.to_vec().into(),
                number: 0,  // Should be actual solid block number
            }),
            head_block_id: Some(hello_message::BlockId {
                hash: head_id.to_vec().into(),
                number: 0,  // Should be actual head block number
            }),
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64,
            ..Default::default()
        };

        Message::Hello(hello)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_hello() {
        let network_config = Arc::new(NetworkConfig {
            network_id: 11111,
            version: "test/0.1.0".to_string(),
            node_type: "FullNode".to_string(),
        });

        let peer_manager = Arc::new(PeerManager::new());
        let connection_manager = Arc::new(ConnectionManager::new(10));

        let handler = MessageHandler::new(network_config, peer_manager, connection_manager);

        let listen_addr = "127.0.0.1:18888".parse().unwrap();
        let genesis_id = tron_types::Hash::new([0u8; 32]);
        let solid_id = tron_types::Hash::new([1u8; 32]);
        let head_id = tron_types::Hash::new([2u8; 32]);

        let hello_msg = handler.create_hello(listen_addr, &genesis_id, &solid_id, &head_id);

        match hello_msg {
            Message::Hello(hello) => {
                assert_eq!(hello.version, 11111);
            }
            _ => panic!("Expected Hello message"),
        }
    }
}
