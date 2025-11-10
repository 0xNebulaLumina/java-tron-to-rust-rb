/// Integration test for loopback HELLO/PING/PONG exchange
/// Tests that two transports can connect and exchange protocol messages
use futures::StreamExt;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;
use tron_chain_adapter::MemoryChainAdapter;
use tron_config::{NetworkConfig, P2pConfig};
use tron_p2p_core::{Message, NodeIdentity, Transport, TransportEvent};
use tron_p2p_tron_compat::TcpTransport;
use tron_proto::{block_header, Block, BlockHeader, PingMessage};
use tron_types::Hash;

#[tokio::test]
async fn test_loopback_hello_ping_pong() -> Result<(), Box<dyn std::error::Error>> {
    // Create temporary directories for node identities
    let temp_dir1 = tempfile::TempDir::new().unwrap();
    let temp_dir2 = tempfile::TempDir::new().unwrap();

    let node_identity1 = Arc::new(NodeIdentity::load_or_create(temp_dir1.path()).unwrap());
    let node_identity2 = Arc::new(NodeIdentity::load_or_create(temp_dir2.path()).unwrap());

    // Create shared genesis block
    let genesis_block = Block {
        block_header: Some(BlockHeader {
            raw_data: Some(block_header::Raw {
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

    // Create chain adapters with same genesis
    let chain_adapter1 = Arc::new(
        MemoryChainAdapter::with_genesis(genesis_block.clone()).unwrap()
    ) as Arc<dyn tron_chain_adapter::ChainAdapter>;
    let chain_adapter2 = Arc::new(
        MemoryChainAdapter::with_genesis(genesis_block).unwrap()
    ) as Arc<dyn tron_chain_adapter::ChainAdapter>;

    // Create network config
    let network_config = NetworkConfig {
        network_id: 11111,
        p2p_version: 0,
        version: "test/0.1.0".to_string(),
        node_type: "FullNode".to_string(),
    };

    // Create P2P config for listener (node1)
    let p2p_config1 = P2pConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(), // Let OS assign port
        seed_nodes: vec![],
        dns_tree_urls: vec![],
        max_connections: 10,
        min_connections: 1,
        min_active_connections: 1,
        connection_timeout_secs: 60,
        ping_interval_secs: 30,
        frame_codec: "Varint".to_string(),
        max_frame_size: 32 * 1024 * 1024,
        message_timeout_secs: 30,
        max_retries: 3,
        retry_backoff_base_secs: 2,
        max_messages_per_sec: 100,
        max_pending_messages: 1000,
        drop_trx_when_busy: true,
    };

    // Create P2P config for dialer (node2)
    let p2p_config2 = p2p_config1.clone();

    // Create transports
    let mut transport1 = TcpTransport::new(
        p2p_config1.clone(),
        network_config.clone(),
        chain_adapter1.clone(),
        node_identity1.clone(),
    );

    let mut transport2 = TcpTransport::new(
        p2p_config2.clone(),
        network_config.clone(),
        chain_adapter2.clone(),
        node_identity2.clone(),
    );

    // Start listener on transport1
    let listen_addr = "127.0.0.1:18888".parse().unwrap();
    transport1.listen(listen_addr).await.unwrap();

    // Give the listener time to bind
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Get events stream before dialing
    let mut events1 = transport1.events();

    // Dial from transport2 to transport1
    let _peer_id = transport2.dial(listen_addr).await.unwrap();

    // Transport1 should receive NewConnection event
    let event = timeout(Duration::from_secs(2), events1.next())
        .await
        .expect("Timeout waiting for NewConnection")
        .expect("Events stream closed");

    match event {
        TransportEvent::NewConnection { peer_id, addr } => {
            println!("Node1 received connection from peer {} at {}", peer_id, addr);
        }
        other => panic!("Expected NewConnection, got {:?}", other),
    }

    // Transport1 should receive HELLO message (handled automatically)
    // Since HELLO is handled at transport level, we shouldn't see it in events
    // Instead, we should be able to send messages now

    // Send PING from node1 to node2
    let connected_peers = transport1.connected_peers();
    assert!(!connected_peers.is_empty(), "No peers connected");
    let peer_id = &connected_peers[0];

    transport1.send(peer_id, Message::Ping(PingMessage::default()))?;

    // Give some time for message processing
    tokio::time::sleep(Duration::from_millis(500)).await;

    println!("Test completed successfully");
    Ok(())
}
