use futures::{SinkExt, StreamExt};
use parking_lot::RwLock;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time;
use tokio_util::codec::Framed;
use tracing::{debug, error, info, warn};
use tron_config::P2pConfig;
use tron_p2p_core::{BackpressureController, Message, Peer, PeerState, RateLimiter, TronFrameCodec, P2pError};
use tron_proto::{DisconnectMessage, PingMessage, ReasonCode};
use tron_types::PeerId;

/// Connection state for a single peer
pub struct Connection {
    pub peer: Arc<Peer>,
    pub addr: SocketAddr,
    pub outbound: bool,
    pub connected_at: Instant,
    last_ping_sent: Arc<RwLock<Option<Instant>>>,
    last_pong_received: Arc<RwLock<Option<Instant>>>,
}

impl Connection {
    pub fn new(peer: Arc<Peer>, addr: SocketAddr, outbound: bool) -> Self {
        Self {
            peer,
            addr,
            outbound,
            connected_at: Instant::now(),
            last_ping_sent: Arc::new(RwLock::new(None)),
            last_pong_received: Arc::new(RwLock::new(None)),
        }
    }

    /// Check if connection is still alive based on ping/pong activity
    pub fn is_alive(&self, timeout: Duration) -> bool {
        let last_pong = self.last_pong_received.read();
        match *last_pong {
            Some(last) => last.elapsed() < timeout,
            None => self.connected_at.elapsed() < timeout,
        }
    }

    /// Record that we sent a ping
    pub fn record_ping_sent(&self) {
        *self.last_ping_sent.write() = Some(Instant::now());
    }

    /// Record that we received a pong and calculate latency
    pub fn record_pong_received(&self) -> Option<Duration> {
        let now = Instant::now();
        *self.last_pong_received.write() = Some(now);

        let last_ping = self.last_ping_sent.read();
        last_ping.map(|ping_time| now.duration_since(ping_time))
    }
}

/// Manages the connection lifecycle for a single peer
pub struct ConnectionHandler {
    connection: Arc<Connection>,
    config: Arc<P2pConfig>,
    tx_outgoing: mpsc::UnboundedSender<Message>,
    rx_outgoing: mpsc::UnboundedReceiver<Message>,
    rate_limiter: RateLimiter,
    rate_limit_count: usize,
    rate_limit_window: Option<Instant>,
    backpressure: BackpressureController,
    pending_outgoing: usize,
    last_activity: Instant,
    // Handshake gating
    handshake_received: bool,
    unauth_message_count: usize,
}

impl ConnectionHandler {
    pub fn new(
        connection: Arc<Connection>,
        config: Arc<P2pConfig>,
    ) -> (Self, mpsc::UnboundedSender<Message>) {
        let (tx_outgoing, rx_outgoing) = mpsc::unbounded_channel();
        let tx_clone = tx_outgoing.clone();

        (
            Self {
                connection,
                rate_limiter: RateLimiter::new(config.max_messages_per_sec),
                rate_limit_count: 0,
                rate_limit_window: None,
                backpressure: BackpressureController::new(config.max_pending_messages),
                pending_outgoing: 0,
                last_activity: Instant::now(),
                config,
                tx_outgoing,
                rx_outgoing,
                handshake_received: false,
                unauth_message_count: 0,
            },
            tx_clone,
        )
    }

    /// Run the connection handler loop
    pub async fn run(
        mut self,
        stream: TcpStream,
        tx_events: mpsc::UnboundedSender<ConnectionEvent>,
    ) -> Result<(), P2pError> {
        let peer_id = self.connection.peer.id().clone();
        let addr = self.connection.addr;

        debug!("Connection handler started for peer {} at {}", peer_id, addr);

        // Set up framed codec (tolerant to case/format)
        let codec_cfg = match self.config.frame_codec.to_ascii_uppercase().as_str() {
            "U32LE" => tron_p2p_core::FrameCodecConfig::U32LE,
            "VARINT" => tron_p2p_core::FrameCodecConfig::Varint,
            "U32BE" => tron_p2p_core::FrameCodecConfig::U32BE,
            other => {
                tracing::warn!("Unknown frame codec '{}', defaulting to U32BE", other);
                tron_p2p_core::FrameCodecConfig::U32BE
            }
        };

        tracing::debug!("Using frame codec: {:?}, max_frame_size={}B", codec_cfg, self.config.max_frame_size);

        let codec = TronFrameCodec::new(codec_cfg)
            .with_max_frame_size(self.config.max_frame_size);

        let framed = Framed::new(stream, codec);
        let (mut sink, mut stream) = framed.split();

        // Spawn ping task
        let connection_clone = self.connection.clone();
        let tx_outgoing_clone = self.tx_outgoing.clone();
        let ping_interval = Duration::from_secs(self.config.ping_interval_secs);

        tokio::spawn(async move {
            Self::ping_loop(connection_clone, tx_outgoing_clone, ping_interval).await;
        });

        // Main message loop
        loop {
            tokio::select! {
                // Incoming messages from peer
                Some(result) = stream.next() => {
                    match result {
                        Ok(message) => {
                            // Update last activity timestamp
                            self.last_activity = Instant::now();

                            // Handshake gate: require HELLO within N seconds or M messages
                            if !self.handshake_received {
                                if matches!(message, Message::Hello(_)) {
                                    self.handshake_received = true; // MessageHandler will validate
                                } else {
                                    self.unauth_message_count = self.unauth_message_count.saturating_add(1);
                                    if self.unauth_message_count >= self.config.handshake_max_unauth_messages {
                                        warn!(
                                            "Disconnecting {}: exceeded unauth message limit before HELLO ({} >= {})",
                                            peer_id,
                                            self.unauth_message_count,
                                            self.config.handshake_max_unauth_messages
                                        );
                                        // Best-effort send Disconnect to peer
                                        let _ = self.tx_outgoing.send(Message::Disconnect(DisconnectMessage { reason: ReasonCode::BadProtocol as i32 }));
                                        let _ = tx_events.send(ConnectionEvent::Disconnected {
                                            peer_id: peer_id.clone(),
                                            reason: ReasonCode::BadProtocol,
                                        });
                                        break;
                                    }
                                }
                            }

                            // Check rate limit for incoming messages
                            if !self.rate_limiter.allow_message(
                                &mut self.rate_limit_count,
                                &mut self.rate_limit_window
                            ) {
                                warn!("Rate limit exceeded for peer {}, disconnecting with USER_REASON", peer_id);
                                let _ = tx_events.send(ConnectionEvent::Disconnected {
                                    peer_id: peer_id.clone(),
                                    reason: ReasonCode::UserReason,
                                });
                                break;
                            }

                            let msg_type = message.message_type()
                                .map(|t| format!("{:?}", t))
                                .unwrap_or_else(|| "Unknown".to_string());
                            debug!("Received message from {}: {}", peer_id, msg_type);
                            self.connection.peer.update_message_stats(false, 0);

                            // TRX-specific backpressure drop logic
                            if self.config.drop_trx_when_busy {
                                let is_trx_message = matches!(
                                    message,
                                    Message::Trx(_) | Message::Trxs(_) | Message::TrxInventory(_)
                                ) || matches!(
                                    &message,
                                    Message::Inventory(inv) if inv.r#type == tron_proto::inventory::InventoryType::Trx as i32
                                );

                                if is_trx_message {
                                    // Check backpressure conditions
                                    let should_drop = !self.backpressure.can_send(self.pending_outgoing)
                                        || !self.rate_limiter.allow_message(
                                            &mut self.rate_limit_count,
                                            &mut self.rate_limit_window
                                        );

                                    if should_drop {
                                        debug!("Dropping TRX message from {} due to backpressure", peer_id);
                                        // TODO: Increment metrics counter for TRX drops
                                        continue; // Skip forwarding this message
                                    }
                                }
                            }

                            // Send event to transport
                            let event = ConnectionEvent::MessageReceived {
                                peer_id: self.connection.peer.id(),
                                message: message.clone(),
                            };

                            if tx_events.send(event).is_err() {
                                warn!("Event channel closed, stopping connection handler");
                                break;
                            }

                            // Handle PONG specially to update latency
                            if matches!(message, Message::Pong(_)) {
                                if let Some(latency) = self.connection.record_pong_received() {
                                    debug!("Peer {} latency: {:?}", peer_id, latency);
                                }
                            }
                        }
                        Err(e) => {
                            error!("Error receiving message from {}: {}", peer_id, e);
                            let _ = tx_events.send(ConnectionEvent::Error {
                                peer_id: peer_id.clone(),
                                error: e,
                            });
                            break;
                        }
                    }
                }

                // Outgoing messages to peer
                Some(message) = self.rx_outgoing.recv() => {
                    // Update last activity timestamp
                    self.last_activity = Instant::now();

                    // Check backpressure before sending
                    if !self.backpressure.can_send(self.pending_outgoing) {
                        warn!("Backpressure limit exceeded for peer {}, dropping message", peer_id);
                        // Drop the message rather than disconnecting
                        // This allows the connection to recover
                        continue;
                    }

                    if self.backpressure.should_apply_backpressure(self.pending_outgoing) {
                        debug!("Applying backpressure for peer {} ({} pending)",
                               peer_id, self.pending_outgoing);
                    }

                    let msg_type = message.message_type()
                        .map(|t| format!("{:?}", t))
                        .unwrap_or_else(|| "Unknown".to_string());
                    debug!("Sending message to {}: {}", peer_id, msg_type);

                    // Increment pending count before send
                    self.pending_outgoing += 1;

                    if let Err(e) = sink.send(message).await {
                        error!("Error sending message to {}: {}", peer_id, e);
                        self.pending_outgoing = self.pending_outgoing.saturating_sub(1);
                        let _ = tx_events.send(ConnectionEvent::Error {
                            peer_id: peer_id.clone(),
                            error: P2pError::Io(std::io::Error::new(
                                std::io::ErrorKind::BrokenPipe,
                                e.to_string()
                            )),
                        });
                        break;
                    }

                    // Decrement pending count after successful send
                    self.pending_outgoing = self.pending_outgoing.saturating_sub(1);
                    self.connection.peer.update_message_stats(true, 0);
                }

                // Check connection timeout using last activity
                _ = time::sleep(Duration::from_secs(10)) => {
                    let timeout = Duration::from_secs(self.config.connection_timeout_secs);

                    // Check last activity time (any message activity)
                    if self.last_activity.elapsed() >= timeout {
                        warn!("Connection to {} timed out (no activity for {:?})",
                              peer_id, self.last_activity.elapsed());
                        let _ = tx_events.send(ConnectionEvent::Disconnected {
                            peer_id: peer_id.clone(),
                            reason: ReasonCode::TimeOut,
                        });
                        break;
                    }

                    // Handshake timeout check (prior to ping/pong health)
                    if !self.handshake_received {
                        let hs_timeout = Duration::from_secs(self.config.handshake_timeout_secs);
                        if self.connection.connected_at.elapsed() >= hs_timeout {
                            warn!(
                                "Disconnecting {}: handshake not received within {:?}",
                                peer_id, hs_timeout
                            );
                            // Best-effort send Disconnect to peer
                            let _ = self.tx_outgoing.send(Message::Disconnect(DisconnectMessage { reason: ReasonCode::TimeOut as i32 }));
                            let _ = tx_events.send(ConnectionEvent::Disconnected {
                                peer_id: peer_id.clone(),
                                reason: ReasonCode::TimeOut,
                            });
                            break;
                        }
                    }

                    // Also check ping/pong health for redundancy
                    if !self.connection.is_alive(timeout) {
                        warn!("Connection to {} timed out (no pong received)", peer_id);
                        let _ = tx_events.send(ConnectionEvent::Disconnected {
                            peer_id: peer_id.clone(),
                            reason: ReasonCode::TimeOut,
                        });
                        break;
                    }
                }
            }
        }

        debug!("Connection handler stopped for peer {}", peer_id);
        self.connection.peer.set_state(PeerState::Disconnected);
        Ok(())
    }

    /// Periodic ping loop
    async fn ping_loop(
        connection: Arc<Connection>,
        tx_outgoing: mpsc::UnboundedSender<Message>,
        interval: Duration,
    ) {
        let mut ticker = time::interval(interval);

        loop {
            ticker.tick().await;

            let ping = Message::Ping(PingMessage::default());
            if tx_outgoing.send(ping).is_err() {
                debug!("Ping channel closed, stopping ping loop");
                break;
            }

            connection.record_ping_sent();
        }
    }
}

/// Events emitted by connection handler
#[derive(Debug)]
pub enum ConnectionEvent {
    MessageReceived {
        peer_id: PeerId,
        message: Message,
    },
    Disconnected {
        peer_id: PeerId,
        reason: ReasonCode,
    },
    Error {
        peer_id: PeerId,
        error: P2pError,
    },
}

/// Connection manager for tracking active connections
pub struct ConnectionManager {
    connections: Arc<RwLock<std::collections::HashMap<PeerId, Arc<Connection>>>>,
    senders: Arc<RwLock<std::collections::HashMap<PeerId, mpsc::UnboundedSender<Message>>>>,
    max_connections: usize,
    // Reserve some slots for outbound connections so inbound floods don't starve dials
    reserved_outbound_slots: usize,
}

impl ConnectionManager {
    pub fn new(max_connections: usize, reserved_outbound_slots: usize) -> Self {
        Self {
            connections: Arc::new(RwLock::new(std::collections::HashMap::new())),
            senders: Arc::new(RwLock::new(std::collections::HashMap::new())),
            max_connections,
            reserved_outbound_slots,
        }
    }

    /// Add a new connection
    pub fn add(
        &self,
        peer_id: PeerId,
        connection: Arc<Connection>,
        sender: mpsc::UnboundedSender<Message>,
    ) -> Result<(), P2pError> {
        let mut connections = self.connections.write();

        // Count existing inbound/outbound connections
        let mut inbound_count = 0usize;
        let mut outbound_count = 0usize;
        for conn in connections.values() {
            if conn.outbound { outbound_count += 1; } else { inbound_count += 1; }
        }

        // Total cap always enforced
        if inbound_count + outbound_count >= self.max_connections {
            return Err(P2pError::Protocol("Max connections reached".to_string()));
        }

        // Enforce reserved slots for outbound by limiting inbound count
        if !connection.outbound {
            let inbound_limit = self.max_connections.saturating_sub(self.reserved_outbound_slots);
            if inbound_count >= inbound_limit {
                return Err(P2pError::Protocol(
                    format!(
                        "Max inbound connections reached (reserved outbound slots: {})",
                        self.reserved_outbound_slots
                    )
                ));
            }
        }

        connections.insert(peer_id.clone(), connection);
        self.senders.write().insert(peer_id, sender);
        Ok(())
    }

    /// Remove a connection
    pub fn remove(&self, peer_id: &PeerId) {
        self.connections.write().remove(peer_id);
        self.senders.write().remove(peer_id);
    }

    /// Get connection for a peer
    pub fn get(&self, peer_id: &PeerId) -> Option<Arc<Connection>> {
        self.connections.read().get(peer_id).cloned()
    }

    /// Send a message to a peer
    pub fn send(&self, peer_id: &PeerId, message: Message) -> Result<(), P2pError> {
        let senders = self.senders.read();
        if let Some(sender) = senders.get(peer_id) {
            sender.send(message).map_err(|_| {
                P2pError::Protocol("Failed to send message: channel closed".to_string())
            })
        } else {
            Err(P2pError::Protocol(format!("Peer {} not connected", peer_id)))
        }
    }

    /// Get count of active connections
    pub fn count(&self) -> usize {
        self.connections.read().len()
    }

    /// Get all connected peer IDs
    pub fn peer_ids(&self) -> Vec<PeerId> {
        self.connections.read().keys().cloned().collect()
    }

    /// Disconnect a peer
    pub fn disconnect(&self, peer_id: &PeerId, reason: ReasonCode) {
        if let Some(sender) = self.senders.read().get(peer_id) {
            let disconnect_msg = Message::Disconnect(DisconnectMessage {
                reason: reason as i32,
            });
            let _ = sender.send(disconnect_msg);
        }
        self.remove(peer_id);
    }

    /// Alias an existing connection/sender under a new PeerId while keeping the old key.
    /// Useful when a temporary id (e.g., from socket addr) is replaced by canonical id from HELLO.
    pub fn alias_peer_id(&self, old_id: &PeerId, new_id: PeerId) -> Result<(), P2pError> {
        let (conn_opt, sender_opt) = {
            let conns = self.connections.read();
            let sends = self.senders.read();
            (conns.get(old_id).cloned(), sends.get(old_id).cloned())
        };

        if let (Some(conn), Some(sender)) = (conn_opt, sender_opt) {
            self.connections.write().insert(new_id.clone(), conn);
            self.senders.write().insert(new_id, sender);
            Ok(())
        } else {
            Err(P2pError::Protocol(format!(
                "Cannot alias peer id: old peer {} not found",
                old_id
            )))
        }
    }
}
