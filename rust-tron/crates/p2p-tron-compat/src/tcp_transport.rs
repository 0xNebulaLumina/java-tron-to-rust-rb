use async_trait::async_trait;
use futures::stream::BoxStream;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};
use tron_chain_adapter::ChainAdapter;
use tron_config::{NetworkConfig, P2pConfig};
use tron_p2p_core::{
    Message, NodeIdentity, Peer, PeerManager, PeerState, Transport, TransportEvent, P2pError, P2pResult,
};
use tron_proto::ReasonCode;
use tron_types::{BlockId, PeerId};

use crate::{Connection, ConnectionEvent, ConnectionHandler, ConnectionManager, MessageHandler};

/// TCP-based transport implementing java-tron compatible P2P
pub struct TcpTransport {
    config: Arc<P2pConfig>,
    network_config: Arc<NetworkConfig>,
    peer_manager: Arc<PeerManager>,
    connection_manager: Arc<ConnectionManager>,
    message_handler: Arc<MessageHandler>,
    chain_adapter: Arc<dyn ChainAdapter>,
    node_identity: Arc<NodeIdentity>,
    event_tx: mpsc::UnboundedSender<TransportEvent>,
    event_rx: Option<mpsc::UnboundedReceiver<TransportEvent>>,
    listen_addr: Option<SocketAddr>,
}

impl TcpTransport {
    pub fn new(
        config: P2pConfig,
        network_config: NetworkConfig,
        chain_adapter: Arc<dyn ChainAdapter>,
        node_identity: Arc<NodeIdentity>,
    ) -> Self {
        Self::with_peer_manager(
            config,
            network_config,
            Arc::new(PeerManager::new()),
            chain_adapter,
            node_identity,
        )
    }

    pub fn with_peer_manager(
        config: P2pConfig,
        network_config: NetworkConfig,
        peer_manager: Arc<PeerManager>,
        chain_adapter: Arc<dyn ChainAdapter>,
        node_identity: Arc<NodeIdentity>,
    ) -> Self {
        let config = Arc::new(config);
        let network_config = Arc::new(network_config);
        let connection_manager = Arc::new(ConnectionManager::new(
            config.max_connections,
            // Reserve at least min_connections for outbound dials/maintenance
            config.min_connections,
        ));

        let message_handler = Arc::new(MessageHandler::new(
            network_config.clone(),
            peer_manager.clone(),
            connection_manager.clone(),
            chain_adapter.clone(),
            node_identity.clone(),
        ));

        let (event_tx, event_rx) = mpsc::unbounded_channel();

        Self {
            config,
            network_config,
            peer_manager,
            connection_manager,
            message_handler,
            chain_adapter,
            node_identity,
            event_tx,
            event_rx: Some(event_rx),
            listen_addr: None,
        }
    }

    /// Handle connection events from connection handlers
    async fn handle_connection_event(&self, event: ConnectionEvent) {
        match event {
            ConnectionEvent::MessageReceived { peer_id, message } => {
                let msg_type = message.message_type()
                    .map(|t| format!("{:?}", t))
                    .unwrap_or_else(|| "Unknown".to_string());
                debug!("Transport received message from {}: {}", peer_id, msg_type);

                // Handle protocol messages (Hello, Ping, Pong)
                match self.message_handler.handle_message(&peer_id, message.clone()).await {
                    Ok(Some(response)) => {
                        // Send response back to peer
                        if let Err(e) = self.connection_manager.send(&peer_id, response) {
                            warn!("Failed to send response to {}: {}", peer_id, e);
                        }
                    }
                    Ok(None) => {
                        // Forward message to application if not handled
                        if !matches!(message, Message::Ping(_) | Message::Pong(_) | Message::Hello(_)) {
                            let _ = self.event_tx.send(TransportEvent::Message {
                                peer_id,
                                message,
                            });
                        }
                    }
                    Err(e) => {
                        error!("Error handling message from {}: {}", peer_id, e);
                    }
                }
            }
            ConnectionEvent::Disconnected { peer_id, reason } => {
                info!("Peer {} disconnected: {:?}", peer_id, reason);
                self.connection_manager.remove(&peer_id);
                self.peer_manager.remove_peer(&peer_id);

                let _ = self.event_tx.send(TransportEvent::Disconnected { peer_id });
            }
            ConnectionEvent::Error { peer_id, error } => {
                error!("Connection error from {}: {}", peer_id, error);
                self.connection_manager.disconnect(&peer_id, error.to_reason_code());
            }
        }
    }

    /// Accept incoming TCP connection
    async fn accept_connection(
        &self,
        stream: TcpStream,
        addr: SocketAddr,
    ) -> P2pResult<()> {
        info!("Accepting inbound connection from {}", addr);

        // Create peer ID from address (simplified - should be from node ID in HELLO)
        let peer_id = PeerId::from_vec(addr.to_string().into_bytes());

        // Create peer and connection (register peer after successful add to connection manager)
        let peer = Arc::new(Peer::new(peer_id.clone()));
        peer.set_state(PeerState::Idle);
        let connection = Arc::new(Connection::new(peer.clone(), addr, false));

        // Create connection handler
        let (handler, tx_outgoing) = ConnectionHandler::new(connection.clone(), self.config.clone());

        // Add to connection manager first, then register peer to manager to avoid stale peers on failure
        self.connection_manager.add(peer_id.clone(), connection, tx_outgoing.clone())?;
        self.peer_manager.add_peer(peer.clone());

        // Proactively send HELLO for inbound connections as well.
        // Some java-tron peers expect the listener to initiate HELLO.
        let listen_addr = self.listen_addr.unwrap_or_else(|| "0.0.0.0:18888".parse().unwrap());
        // Fetch chain state for HELLO
        let genesis_id = self
            .chain_adapter
            .get_genesis_block_id()
            .await
            .unwrap_or_else(|_| tron_types::BlockId::new([0u8; 32]));
        let solid_id = self
            .chain_adapter
            .get_solid_block_id()
            .await
            .unwrap_or_else(|_| tron_types::BlockId::new([0u8; 32]));
        let head_id = self
            .chain_adapter
            .get_head_block_id()
            .await
            .unwrap_or_else(|_| tron_types::BlockId::new([0u8; 32]));
        // Get numbers
        let solid_num = if let Ok(block) = self.chain_adapter.get_block_by_id(&solid_id).await {
            block
                .block_header
                .and_then(|h| h.raw_data)
                .map(|r| r.number)
                .unwrap_or(0)
        } else {
            0
        };
        let head_num = self
            .chain_adapter
            .get_head_block_num()
            .await
            .unwrap_or(0);
        let hello = self
            .message_handler
            .create_hello(listen_addr, &genesis_id, &solid_id, solid_num, &head_id, head_num);
        if let Err(_) = tx_outgoing.send(hello) {
            warn!("Failed to enqueue HELLO on inbound connection to {}", addr);
        }

        // Spawn connection handler
        let (tx_events, mut rx_events) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            if let Err(e) = handler.run(stream, tx_events).await {
                error!("Connection handler error: {}", e);
            }
        });

        // Emit NewConnection event once
        let _ = self.event_tx.send(TransportEvent::NewConnection {
            peer_id: peer_id.clone(),
            addr,
        });

        // Spawn event forwarder that routes through protocol handler
        let message_handler = self.message_handler.clone();
        let connection_manager = self.connection_manager.clone();
        let peer_manager = self.peer_manager.clone();
        let event_tx = self.event_tx.clone();
        tokio::spawn(async move {
            while let Some(event) = rx_events.recv().await {
                // Route through message handler to handle HELLO/PING/PONG
                match event {
                    ConnectionEvent::MessageReceived { peer_id, message } => {
                        match message_handler.handle_message(&peer_id, message.clone()).await {
                            Ok(Some(response)) => {
                                // Send response back to peer
                                if let Err(e) = connection_manager.send(&peer_id, response) {
                                    tracing::warn!("Failed to send response to {}: {}", peer_id, e);
                                }
                            }
                            Ok(None) => {
                                // Forward unhandled messages to application
                                if !matches!(message, Message::Ping(_) | Message::Pong(_) | Message::Hello(_)) {
                                    let _ = event_tx.send(TransportEvent::Message {
                                        peer_id,
                                        message,
                                    });
                                }
                            }
                            Err(e) => {
                                tracing::error!("Error handling message from {}: {}", peer_id, e);
                            }
                        }
                    }
                    ConnectionEvent::Disconnected { peer_id, reason } => {
                        tracing::info!("Peer {} disconnected: {:?}", peer_id, reason);
                        connection_manager.remove(&peer_id);
                        peer_manager.remove_peer(&peer_id);
                        let _ = event_tx.send(TransportEvent::Disconnected { peer_id });
                    }
                    ConnectionEvent::Error { peer_id, error } => {
                        tracing::error!("Connection error from {}: {}", peer_id, error);
                        connection_manager.disconnect(&peer_id, error.to_reason_code());
                    }
                }
            }
        });

        info!("Inbound connection accepted from {} (peer_id: {})", addr, peer_id);

        Ok(())
    }

    /// Initiate outbound connection and handshake
    pub async fn initiate_connection(
        &mut self,
        addr: SocketAddr,
        genesis_id: &BlockId,
        solid_id: &BlockId,
        head_id: &BlockId,
    ) -> P2pResult<PeerId> {
        info!("Dialing peer at {}", addr);

        // Connect TCP stream
        let stream = TcpStream::connect(addr).await?;
        let peer_addr = stream.peer_addr()?;

        // Create peer ID (temporary, will be updated from HELLO)
        let peer_id = PeerId::from_vec(peer_addr.to_string().into_bytes());

        // Create peer and connection (register peer after successful add to connection manager)
        let peer = Arc::new(Peer::new(peer_id.clone()));
        peer.set_state(PeerState::Idle);
        let connection = Arc::new(Connection::new(peer.clone(), peer_addr, true));

        // Create connection handler
        let (handler, tx_outgoing) = ConnectionHandler::new(connection.clone(), self.config.clone());

        // Add to connection manager first, then register peer to manager to avoid stale peers on failure
        self.connection_manager.add(peer_id.clone(), connection, tx_outgoing.clone())?;
        self.peer_manager.add_peer(peer.clone());

        // Send HELLO message with real chain state
        let listen_addr = self.listen_addr.unwrap_or_else(|| "0.0.0.0:18888".parse().unwrap());

        // Get block numbers
        let solid_num = if let Ok(block) = self.chain_adapter.get_block_by_id(solid_id).await {
            block.block_header
                .and_then(|h| h.raw_data)
                .map(|r| r.number)
                .unwrap_or(0)
        } else {
            0
        };
        let head_num = self.chain_adapter.get_head_block_num().await.unwrap_or(0);

        let hello = self.message_handler.create_hello(
            listen_addr,
            genesis_id,
            solid_id,
            solid_num,
            head_id,
            head_num,
        );

        tx_outgoing.send(hello).map_err(|_| {
            P2pError::Protocol("Failed to send HELLO: channel closed".to_string())
        })?;

        // Spawn connection handler
        let (tx_events, mut rx_events) = mpsc::unbounded_channel();

        tokio::spawn(async move {
            if let Err(e) = handler.run(stream, tx_events).await {
                error!("Connection handler error: {}", e);
            }
        });

        // Emit NewConnection event once
        let _ = self.event_tx.send(TransportEvent::NewConnection {
            peer_id: peer_id.clone(),
            addr,
        });

        // Spawn event forwarder that routes through protocol handler
        let message_handler = self.message_handler.clone();
        let connection_manager = self.connection_manager.clone();
        let peer_manager = self.peer_manager.clone();
        let event_tx = self.event_tx.clone();
        tokio::spawn(async move {
            while let Some(event) = rx_events.recv().await {
                // Route through message handler to handle HELLO/PING/PONG
                match event {
                    ConnectionEvent::MessageReceived { peer_id, message } => {
                        match message_handler.handle_message(&peer_id, message.clone()).await {
                            Ok(Some(response)) => {
                                // Send response back to peer
                                if let Err(e) = connection_manager.send(&peer_id, response) {
                                    tracing::warn!("Failed to send response to {}: {}", peer_id, e);
                                }
                            }
                            Ok(None) => {
                                // Forward unhandled messages to application
                                if !matches!(message, Message::Ping(_) | Message::Pong(_) | Message::Hello(_)) {
                                    let _ = event_tx.send(TransportEvent::Message {
                                        peer_id,
                                        message,
                                    });
                                }
                            }
                            Err(e) => {
                                tracing::error!("Error handling message from {}: {}", peer_id, e);
                            }
                        }
                    }
                    ConnectionEvent::Disconnected { peer_id, reason } => {
                        tracing::info!("Peer {} disconnected: {:?}", peer_id, reason);
                        connection_manager.remove(&peer_id);
                        peer_manager.remove_peer(&peer_id);
                        let _ = event_tx.send(TransportEvent::Disconnected { peer_id });
                    }
                    ConnectionEvent::Error { peer_id, error } => {
                        tracing::error!("Connection error from {}: {}", peer_id, error);
                        connection_manager.disconnect(&peer_id, error.to_reason_code());
                    }
                }
            }
        });

        info!("Outbound connection initiated to {} (peer_id: {})", addr, peer_id);
        // State will transition after successful HELLO exchange

        Ok(peer_id)
    }

    /// Send a message to a peer
    pub fn send(&self, peer_id: &PeerId, message: Message) -> Result<(), P2pError> {
        self.connection_manager.send(peer_id, message)
    }

    /// Get a reference to the connection manager (for advanced use)
    pub fn connection_manager(&self) -> &Arc<ConnectionManager> {
        &self.connection_manager
    }

    /// Create a message sender that can be shared across tasks
    /// This allows sending messages without requiring &mut self
    pub fn create_sender(&self) -> TcpTransportSender {
        TcpTransportSender {
            connection_manager: self.connection_manager.clone(),
        }
    }

    /// Create a clonable dialer handle for parallel outbound dials
    pub fn create_dialer(&self) -> TcpDialer {
        TcpDialer {
            config: self.config.clone(),
            peer_manager: self.peer_manager.clone(),
            connection_manager: self.connection_manager.clone(),
            message_handler: self.message_handler.clone(),
            chain_adapter: self.chain_adapter.clone(),
            event_tx: self.event_tx.clone(),
            listen_addr: self.listen_addr, // captured snapshot
        }
    }
}

/// A clonable sender interface for TcpTransport
/// Allows sending messages from multiple tasks without &mut access to transport
#[derive(Clone)]
pub struct TcpTransportSender {
    connection_manager: Arc<ConnectionManager>,
}

impl TcpTransportSender {
    pub fn send(&self, peer_id: &PeerId, message: Message) -> Result<(), P2pError> {
        self.connection_manager.send(peer_id, message)
    }
}

/// A clonable dialer interface for TcpTransport that supports concurrent dialing
#[derive(Clone)]
pub struct TcpDialer {
    config: Arc<P2pConfig>,
    peer_manager: Arc<PeerManager>,
    connection_manager: Arc<ConnectionManager>,
    message_handler: Arc<MessageHandler>,
    chain_adapter: Arc<dyn ChainAdapter>,
    event_tx: mpsc::UnboundedSender<TransportEvent>,
    listen_addr: Option<SocketAddr>,
}

impl TcpDialer {
    /// Dial a peer and complete HELLO handshake using shared managers
    pub async fn dial_with_hello(
        &self,
        addr: SocketAddr,
        genesis_id: &BlockId,
        solid_id: &BlockId,
        head_id: &BlockId,
    ) -> P2pResult<PeerId> {
        // Connect TCP stream
        let stream = TcpStream::connect(addr).await?;
        let peer_addr = stream.peer_addr()?;

        // Create peer ID (temporary, will be updated from HELLO)
        let peer_id = PeerId::from_vec(peer_addr.to_string().into_bytes());

        // Create peer and connection (register peer after successful add to connection manager)
        let peer = Arc::new(Peer::new(peer_id.clone()));
        peer.set_state(PeerState::Idle);
        let connection = Arc::new(Connection::new(peer.clone(), peer_addr, true));

        // Create connection handler
        let (handler, tx_outgoing) = ConnectionHandler::new(connection.clone(), self.config.clone());

        // Add to connection manager first, then register peer to manager to avoid stale peers on failure
        self.connection_manager
            .add(peer_id.clone(), connection, tx_outgoing.clone())?;
        self.peer_manager.add_peer(peer.clone());

        // Send HELLO message with real chain state
        let listen_addr = self
            .listen_addr
            .unwrap_or_else(|| "0.0.0.0:18888".parse().unwrap());

        // Get block numbers
        let solid_num = if let Ok(block) = self.chain_adapter.get_block_by_id(solid_id).await {
            block
                .block_header
                .and_then(|h| h.raw_data)
                .map(|r| r.number)
                .unwrap_or(0)
        } else {
            0
        };
        let head_num = self
            .chain_adapter
            .get_head_block_num()
            .await
            .unwrap_or(0);

        let hello = self.message_handler.create_hello(
            listen_addr,
            genesis_id,
            solid_id,
            solid_num,
            head_id,
            head_num,
        );

        tx_outgoing.send(hello).map_err(|_| {
            P2pError::Protocol("Failed to send HELLO: channel closed".to_string())
        })?;

        // Spawn connection handler
        let (tx_events, mut rx_events) = mpsc::unbounded_channel();
        let message_handler = self.message_handler.clone();
        let connection_manager = self.connection_manager.clone();
        let peer_manager = self.peer_manager.clone();
        let event_tx = self.event_tx.clone();

        tokio::spawn(async move {
            if let Err(e) = handler.run(stream, tx_events).await {
                error!("Connection handler error: {}", e);
            }
        });

        // Emit NewConnection event once
        let _ = self.event_tx.send(TransportEvent::NewConnection {
            peer_id: peer_id.clone(),
            addr,
        });

        // Spawn event forwarder that routes through protocol handler
        tokio::spawn(async move {
            while let Some(event) = rx_events.recv().await {
                match event {
                    ConnectionEvent::MessageReceived { peer_id, message } => {
                        match message_handler.handle_message(&peer_id, message.clone()).await {
                            Ok(Some(response)) => {
                                if let Err(e) = connection_manager.send(&peer_id, response) {
                                    tracing::warn!("Failed to send response to {}: {}", peer_id, e);
                                }
                            }
                            Ok(None) => {
                                if !matches!(message, Message::Ping(_) | Message::Pong(_) | Message::Hello(_)) {
                                    let _ = event_tx.send(TransportEvent::Message { peer_id, message });
                                }
                            }
                            Err(e) => {
                                tracing::error!("Error handling message from {}: {}", peer_id, e);
                            }
                        }
                    }
                    ConnectionEvent::Disconnected { peer_id, reason } => {
                        tracing::info!("Peer {} disconnected: {:?}", peer_id, reason);
                        connection_manager.remove(&peer_id);
                        peer_manager.remove_peer(&peer_id);
                        let _ = event_tx.send(TransportEvent::Disconnected { peer_id });
                    }
                    ConnectionEvent::Error { peer_id, error } => {
                        tracing::error!("Connection error from {}: {}", peer_id, error);
                        connection_manager.disconnect(&peer_id, error.to_reason_code());
                    }
                }
            }
        });

        info!("Outbound connection initiated to {} (peer_id: {})", addr, peer_id);
        Ok(peer_id)
    }
}

#[async_trait]
impl Transport for TcpTransport {
    async fn listen(&mut self, addr: SocketAddr) -> P2pResult<()> {
        info!("Starting TCP listener on {}", addr);

        let listener = TcpListener::bind(addr).await?;
        self.listen_addr = Some(addr);

        info!("TCP listener bound to {}", addr);

        // Spawn accept loop
        let transport_clone = self.config.clone();
        let network_config = self.network_config.clone();
        let peer_manager = self.peer_manager.clone();
        let connection_manager = self.connection_manager.clone();
        let message_handler = self.message_handler.clone();
        let event_tx = self.event_tx.clone();

        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, addr)) => {
                        // debug!("Accepted connection from {}", addr);

                        // Create temporary transport to handle connection
                        // (In production, this would be refactored to avoid clone)
                        let peer_id = PeerId::from_vec(addr.to_string().into_bytes());
                        let peer = Arc::new(Peer::new(peer_id.clone()));

                        let connection = Arc::new(Connection::new(peer.clone(), addr, false));
                        let (handler, tx_outgoing) = ConnectionHandler::new(
                            connection.clone(),
                            transport_clone.clone(),
                        );

                        if let Err(e) = connection_manager.add(peer_id.clone(), connection, tx_outgoing) {
                            let msg = e.to_string();
                            if msg.contains("Max inbound connections reached") || msg.contains("Max connections reached") {
                                // debug!("Failed to add connection: {}", msg);
                            } else {
                                error!("Failed to add connection: {}", msg);
                            }
                            // Do not register peer on failure
                            continue;
                        }

                        info!("Successfully add peer {}, address {}", peer_id.clone(), addr);

                        // Register peer only after connection was accepted
                        peer_manager.add_peer(peer.clone());

                        // Spawn connection handler
                        let (tx_events, mut rx_events) = mpsc::unbounded_channel();
                        let event_tx_clone = event_tx.clone();
                        let message_handler_clone = message_handler.clone();
                        let connection_manager_clone = connection_manager.clone();
                        let peer_manager_clone = peer_manager.clone();

                        tokio::spawn(async move {
                            if let Err(e) = handler.run(stream, tx_events).await {
                                error!("Connection handler error: {}", e);
                            }
                        });

                        // Forward events through protocol handler
                        tokio::spawn(async move {
                            while let Some(event) = rx_events.recv().await {
                                match event {
                                    ConnectionEvent::MessageReceived { peer_id, message } => {
                                        match message_handler_clone.handle_message(&peer_id, message.clone()).await {
                                            Ok(Some(response)) => {
                                                // Send response back to peer
                                                if let Err(e) = connection_manager_clone.send(&peer_id, response) {
                                                    tracing::warn!("Failed to send response to {}: {}", peer_id, e);
                                                }
                                            }
                                            Ok(None) => {
                                                // Forward unhandled messages to application
                                                if !matches!(message, Message::Ping(_) | Message::Pong(_) | Message::Hello(_)) {
                                                    let _ = event_tx_clone.send(TransportEvent::Message {
                                                        peer_id,
                                                        message,
                                                    });
                                                }
                                            }
                                            Err(e) => {
                                                tracing::error!("Error handling message from {}: {}", peer_id, e);
                                            }
                                        }
                                    }
                                    ConnectionEvent::Disconnected { peer_id, reason } => {
                                        tracing::info!("Peer {} disconnected: {:?}", peer_id, reason);
                                        connection_manager_clone.remove(&peer_id);
                                        peer_manager_clone.remove_peer(&peer_id);
                                        let _ = event_tx_clone.send(TransportEvent::Disconnected {
                                            peer_id,
                                        });
                                    }
                                    ConnectionEvent::Error { peer_id, error } => {
                                        tracing::error!("Connection error from {}: {}", peer_id, error);
                                        connection_manager_clone.disconnect(&peer_id, error.to_reason_code());
                                    }
                                }
                            }
                        });

                        // Emit NewConnection event
                        let _ = event_tx.send(TransportEvent::NewConnection { peer_id, addr });
                    }
                    Err(e) => {
                        error!("Error accepting connection: {}", e);
                    }
                }
            }
        });

        Ok(())
    }

    async fn dial(&mut self, addr: SocketAddr) -> P2pResult<PeerId> {
        // Get real chain state from chain adapter
        let genesis_id = self.chain_adapter.get_genesis_block_id().await
            .unwrap_or_else(|_| BlockId::new([0u8; 32]));
        let solid_id = self.chain_adapter.get_solid_block_id().await
            .unwrap_or_else(|_| BlockId::new([0u8; 32]));
        let head_id = self.chain_adapter.get_head_block_id().await
            .unwrap_or_else(|_| BlockId::new([0u8; 32]));

        self.initiate_connection(addr, &genesis_id, &solid_id, &head_id).await
    }

    async fn send(&self, peer_id: &PeerId, message: Message) -> P2pResult<()> {
        self.connection_manager.send(peer_id, message)
    }

    fn events(&mut self) -> BoxStream<'static, TransportEvent> {
        let rx = self.event_rx.take().expect("Events already consumed");
        Box::pin(tokio_stream::wrappers::UnboundedReceiverStream::new(rx))
    }

    async fn disconnect(&mut self, peer_id: &PeerId) -> P2pResult<()> {
        self.connection_manager.disconnect(peer_id, ReasonCode::Requested);
        Ok(())
    }

    fn connected_peers(&self) -> Vec<PeerId> {
        self.connection_manager.peer_ids()
    }
}
