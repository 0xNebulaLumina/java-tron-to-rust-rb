use async_trait::async_trait;
use futures::stream::BoxStream;
use std::net::SocketAddr;
use tron_types::PeerId;

use crate::{Message, P2pResult};

/// Event from transport layer
#[derive(Debug)]
pub enum TransportEvent {
    /// New inbound connection
    NewConnection { peer_id: PeerId, addr: SocketAddr },
    /// Message received from peer
    Message { peer_id: PeerId, message: Message },
    /// Peer disconnected
    Disconnected { peer_id: PeerId },
}

/// Abstract transport trait for P2P communication
/// Allows pluggable implementations (Tron-compat TCP, libp2p, etc.)
#[async_trait]
pub trait Transport: Send + Sync {
    /// Start listening for incoming connections
    async fn listen(&mut self, addr: SocketAddr) -> P2pResult<()>;

    /// Connect to a remote peer
    async fn dial(&mut self, addr: SocketAddr) -> P2pResult<PeerId>;

    /// Send a message to a peer
    async fn send(&mut self, peer_id: &PeerId, message: Message) -> P2pResult<()>;

    /// Get stream of transport events
    fn events(&mut self) -> BoxStream<'static, TransportEvent>;

    /// Disconnect a peer
    async fn disconnect(&mut self, peer_id: &PeerId) -> P2pResult<()>;

    /// Get list of connected peer IDs
    fn connected_peers(&self) -> Vec<PeerId>;
}
