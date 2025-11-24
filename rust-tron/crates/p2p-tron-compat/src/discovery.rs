use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use tokio::time::{interval, Duration};
use futures::stream::{self, StreamExt};
use tracing::{debug, info, warn};
use tron_config::P2pConfig;
use tron_types::{BlockId, PeerId};

use crate::TcpTransport;

/// Peer discovery manager
///
/// Provides two discovery mechanisms:
/// 1. **Seed nodes** (required): Static list of known peers for bootstrap
/// 2. **DNS discovery** (optional): Dynamic peer discovery via DNS TXT records
///
/// ## Configuration
///
/// Seed nodes are configured via `config.p2p.seed_nodes` and are used for
/// initial network bootstrap. DNS discovery is configured via
/// `config.p2p.dns_tree_urls` and is optional - if the list is empty,
/// DNS discovery will be skipped.
///
/// ## Interoperability
///
/// - Seed node format: "ip:port" or "hostname:port" (e.g., "3.218.206.3:18888")
/// - DNS discovery: Optional ENR tree format (not required for basic operation)
///
/// For java-tron interoperability, seed nodes are sufficient. DNS discovery
/// can be added later if needed for dynamic peer discovery.
pub struct Discovery {
    config: Arc<P2pConfig>,
    seeds: Vec<String>,
    dns_tree_urls: Vec<String>,
}

impl Discovery {
    pub fn new(config: Arc<P2pConfig>) -> Self {
        let dns_enabled = !config.dns_tree_urls.is_empty();

        if dns_enabled {
            info!("DNS discovery enabled (experimental) with {} URLs", config.dns_tree_urls.len());
            warn!("DNS discovery is experimental and may not return peers until fully implemented");
        } else {
            info!("DNS discovery disabled (default) - using seed nodes only");
        }

        Self {
            seeds: config.seed_nodes.clone(),
            dns_tree_urls: config.dns_tree_urls.clone(),
            config,
        }
    }

    /// Bootstrap from seed nodes
    pub async fn bootstrap_from_seeds(
        &self,
        transport: &mut TcpTransport,
        genesis_id: &BlockId,
        solid_id: &BlockId,
        head_id: &BlockId,
    ) -> Vec<PeerId> {
        info!("Bootstrapping from {} seed nodes", self.seeds.len());

        // Pre-resolve seed addresses (sequential, small cost) so we can dial in parallel
        let mut targets: Vec<(String, SocketAddr)> = Vec::new();
        for seed in &self.seeds {
            match self.resolve_address(seed) {
                Ok(addr) => targets.push((seed.clone(), addr)),
                Err(e) => warn!("Failed to resolve seed {}: {}", seed, e),
            }
        }

        // Bounded parallelism to avoid hammering seeds
        let max_parallel = usize::min(self.config.max_connections, 8);
        let dialer = transport.create_dialer();

        let results: Vec<Result<PeerId, String>> = stream::iter(targets.into_iter())
            .map(|(seed, addr)| {
                let dialer = dialer.clone();
                let g = *genesis_id;
                let s = *solid_id;
                let h = *head_id;
                async move {
                    match dialer.dial_with_hello(addr, &g, &s, &h).await {
                        Ok(peer_id) => {
                            info!("Successfully connected to seed: {} (peer_id: {})", seed, peer_id);
                            Ok(peer_id)
                        }
                        Err(e) => {
                            warn!("Failed to connect to seed {}: {}", seed, e);
                            Err(e.to_string())
                        }
                    }
                }
            })
            .buffer_unordered(max_parallel)
            .collect()
            .await;

        let connected_peers: Vec<PeerId> = results.into_iter().filter_map(Result::ok).collect();

        info!(
            "Bootstrap complete: {}/{} seeds connected",
            connected_peers.len(),
            self.seeds.len()
        );
        connected_peers
    }

    /// Parse seed string and dial
    async fn parse_and_dial(
        &self,
        seed: &str,
        transport: &mut TcpTransport,
        genesis_id: &BlockId,
        solid_id: &BlockId,
        head_id: &BlockId,
    ) -> Result<PeerId, Box<dyn std::error::Error>> {
        // Parse seed address (supports formats like "127.0.0.1:18888" or "node.example.com:18888")
        let addr = self.resolve_address(seed)?;

        // Dial the peer
        let peer_id = transport.dial_with_hello(addr, genesis_id, solid_id, head_id).await?;

        Ok(peer_id)
    }

    /// Resolve address from string (handles DNS resolution)
    fn resolve_address(&self, addr_str: &str) -> Result<SocketAddr, Box<dyn std::error::Error>> {
        // Try to parse as direct socket address first
        if let Ok(addr) = addr_str.parse::<SocketAddr>() {
            return Ok(addr);
        }

        // Try DNS resolution
        let mut addrs = addr_str.to_socket_addrs()?;

        addrs.next()
            .ok_or_else(|| format!("No addresses resolved for {}", addr_str).into())
    }

    /// Discover peers from DNS tree (OPTIONAL - not required for basic operation)
    ///
    /// This method provides dynamic peer discovery via DNS TXT records.
    /// It is completely optional and the node will work fine with just seed nodes.
    ///
    /// Returns an empty list if `dns_tree_urls` is empty or if DNS discovery
    /// is not fully implemented yet.
    ///
    /// Reference: java-tron's DNS-based discovery (not widely used in practice)
    pub async fn discover_from_dns(&self) -> Vec<String> {
        // Skip DNS discovery if no URLs configured
        if self.dns_tree_urls.is_empty() {
            debug!("DNS discovery skipped: no dns_tree_urls configured");
            return Vec::new();
        }
        info!("Discovering peers from {} DNS tree URLs", self.dns_tree_urls.len());

        let mut discovered_peers = Vec::new();

        for dns_url in &self.dns_tree_urls {
            match self.fetch_peers_from_dns(dns_url).await {
                Ok(peers) => {
                    info!("Discovered {} peers from DNS tree: {}", peers.len(), dns_url);
                    discovered_peers.extend(peers);
                }
                Err(e) => {
                    warn!("Failed to fetch from DNS tree {}: {}", dns_url, e);
                }
            }
        }

        // Deduplicate
        discovered_peers.sort();
        discovered_peers.dedup();

        info!("DNS discovery complete: {} unique peers", discovered_peers.len());
        discovered_peers
    }

    /// Fetch peers from DNS tree URL
    /// This is a simplified implementation - full version would parse DNS TXT records
    async fn fetch_peers_from_dns(&self, dns_url: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        // In a full implementation, this would:
        // 1. Perform DNS TXT record lookups
        // 2. Parse the tree structure
        // 3. Extract peer ENR records
        // 4. Convert to socket addresses

        // For phase 1, we return empty as DNS discovery is optional
        debug!("DNS tree discovery not fully implemented yet for URL: {}", dns_url);
        Ok(Vec::new())
    }

    /// Periodic peer discovery task
    /// Note: In production, this would use a shared transport reference
    pub async fn periodic_discovery_task(
        config: Arc<P2pConfig>,
        genesis_id: BlockId,
        solid_id: BlockId,
        head_id: BlockId,
    ) {
        use tron_p2p_core::Transport;

        let discovery = Self::new(config.clone());
        let mut ticker = interval(Duration::from_secs(300)); // Every 5 minutes

        // In a full implementation, this would have access to the shared transport
        // For now, this is a skeleton showing the discovery logic

        loop {
            ticker.tick().await;

            info!("Periodic discovery tick (placeholder - needs transport integration)");

            // Try DNS discovery
            let dns_peers = discovery.discover_from_dns().await;
            info!("Discovered {} peers from DNS", dns_peers.len());

            // In production, would dial discovered peers here
            // This requires refactoring to use Arc<Mutex<TcpTransport>> or similar
        }
    }
}

/// Helper to add dial_with_hello method to TcpTransport
impl TcpTransport {
    /// Dial a peer and send HELLO message
    pub async fn dial_with_hello(
        &mut self,
        addr: SocketAddr,
        genesis_id: &BlockId,
        solid_id: &BlockId,
        head_id: &BlockId,
    ) -> Result<PeerId, tron_p2p_core::P2pError> {
        self.initiate_connection(addr, genesis_id, solid_id, head_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_address() {
        let config = Arc::new(P2pConfig {
            listen_addr: "0.0.0.0:18888".parse().unwrap(),
            seed_nodes: vec![],
            dns_tree_urls: vec![],
            max_connections: 30,
            min_connections: 8,
            min_active_connections: 3,
            connection_timeout_secs: 60,
            ping_interval_secs: 30,
            frame_codec: "U32BE".to_string(),
            max_frame_size: 32 * 1024 * 1024,
            message_timeout_secs: 30,
            max_retries: 3,
            retry_backoff_base_secs: 2,
            max_messages_per_sec: 100,
            max_pending_messages: 1000,
            drop_trx_when_busy: true,
        });

        let discovery = Discovery::new(config);

        // Test direct IP:port
        let addr = discovery.resolve_address("127.0.0.1:18888").unwrap();
        assert_eq!(addr.port(), 18888);

        // Test localhost (should resolve)
        let addr = discovery.resolve_address("localhost:18888").unwrap();
        assert_eq!(addr.port(), 18888);
    }

    #[tokio::test]
    async fn test_dns_discovery() {
        let config = Arc::new(P2pConfig {
            listen_addr: "0.0.0.0:18888".parse().unwrap(),
            seed_nodes: vec![],
            dns_tree_urls: vec!["enrtree://example.com".to_string()],
            max_connections: 30,
            min_connections: 8,
            min_active_connections: 3,
            connection_timeout_secs: 60,
            ping_interval_secs: 30,
            frame_codec: "U32BE".to_string(),
            max_frame_size: 32 * 1024 * 1024,
            message_timeout_secs: 30,
            max_retries: 3,
            retry_backoff_base_secs: 2,
            max_messages_per_sec: 100,
            max_pending_messages: 1000,
            drop_trx_when_busy: true,
        });

        let discovery = Discovery::new(config);
        let peers = discovery.discover_from_dns().await;

        // Should return empty for now (not fully implemented)
        assert!(peers.is_empty());
    }
}
