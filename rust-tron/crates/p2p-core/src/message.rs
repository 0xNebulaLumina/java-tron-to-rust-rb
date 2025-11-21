use bytes::Bytes;
use prost::Message as ProstMessage;
use tron_proto::*;

/// Tron network messages matching java-tron message types
#[derive(Debug, Clone)]
pub enum Message {
    // Handshake and keepalive
    Hello(HelloMessage),
    Disconnect(DisconnectMessage),
    Ping(PingMessage),
    Pong(PongMessage),

    // Sync messages
    SyncBlockChain(ChainInventory),
    BlockChainInventory(ChainInventory),
    FetchInvData(Inventory),
    FetchBlockHeaders(Inventory),
    Block(Block),
    Blocks(Bytes),                      // BLOCKS (0x04) - batch blocks
    BlockHeaders(Bytes),                // BLOCKHEADERS (0x05)
    Inventory(Inventory),
    BlockInventory(BlockInventory),     // BLOCK_INVENTORY (0x12)

    // Transaction messages (parse but don't serve in phase 1)
    Trx(Transaction),
    Trxs(Bytes),                        // TRXS (0x03) - batch transactions
    TrxInventory(Inventory),

    // PBFT messages (parse but ignore in phase 1)
    PbftCommit(Bytes),
    PbftMsg(Bytes),                     // PBFT_MSG (0x34)

    // Item not found
    ItemNotFound(Inventory),

    // Discovery messages
    DiscoverPing(Bytes),
    DiscoverPong(Bytes),
    DiscoverFindPeer(Bytes),
    DiscoverPeers(Bytes),

    // Unknown/future message types - preserves original type byte
    Unknown { msg_type: u8, data: Bytes },
}

impl Message {
    /// Get the message type code
    /// For Unknown messages, returns None since we don't have a valid MessageType
    pub fn message_type(&self) -> Option<MessageType> {
        match self {
            Self::Trx(_) => Some(MessageType::Trx),
            Self::Block(_) => Some(MessageType::Block),
            Self::Trxs(_) => Some(MessageType::Trxs),
            Self::Blocks(_) => Some(MessageType::Blocks),
            Self::BlockHeaders(_) => Some(MessageType::BlockHeaders),
            Self::TrxInventory(_) => Some(MessageType::TrxInventory),
            Self::BlockInventory(_) => Some(MessageType::BlockInventory),
            Self::Inventory(_) => Some(MessageType::Inventory),
            Self::FetchInvData(_) => Some(MessageType::FetchInvData),
            Self::FetchBlockHeaders(_) => Some(MessageType::FetchBlockHeaders),
            Self::SyncBlockChain(_) => Some(MessageType::SyncBlockChain),
            Self::BlockChainInventory(_) => Some(MessageType::BlockChainInventory),
            Self::ItemNotFound(_) => Some(MessageType::ItemNotFound),
            Self::PbftCommit(_) => Some(MessageType::PbftCommitMsg),
            Self::PbftMsg(_) => Some(MessageType::PbftMsg),
            Self::Hello(_) => Some(MessageType::P2pHello),
            Self::Disconnect(_) => Some(MessageType::P2pDisconnect),
            Self::Ping(_) => Some(MessageType::P2pPing),
            Self::Pong(_) => Some(MessageType::P2pPong),
            Self::DiscoverPing(_) => Some(MessageType::DiscoverPing),
            Self::DiscoverPong(_) => Some(MessageType::DiscoverPong),
            Self::DiscoverFindPeer(_) => Some(MessageType::DiscoverFindPeer),
            Self::DiscoverPeers(_) => Some(MessageType::DiscoverPeers),
            Self::Unknown { .. } => None, // Unknown preserves original type in encode
        }
    }

    /// Encode message to bytes (type byte + payload)
    pub fn encode(&self) -> Result<Bytes, prost::EncodeError> {
        let mut buf = Vec::with_capacity(1024);

        // For Unknown messages, preserve the original type byte
        match self {
            Self::Unknown { msg_type, data } => {
                buf.push(*msg_type);
                buf.extend_from_slice(data);
            }
            _ => {
                // For known messages, use the MessageType enum
                let msg_type = self.message_type()
                    .expect("Known message should have MessageType")
                    .as_u8();
                buf.push(msg_type);

                match self {
                    Self::Hello(msg) => msg.encode(&mut buf)?,
                    Self::Disconnect(msg) => msg.encode(&mut buf)?,
                    // IMPORTANT: java-tron uses a fixed single-byte payload 0xC0 for TCP PING/PONG
                    // (see java-tron/framework/.../keepalive/PingMessage.java & PongMessage.java)
                    // Encode exactly that for wire compatibility.
                    Self::Ping(_msg) => buf.push(0xC0),
                    Self::Pong(_msg) => buf.push(0xC0),
                    Self::SyncBlockChain(msg) => msg.encode(&mut buf)?,
                    Self::BlockChainInventory(msg) => msg.encode(&mut buf)?,
                    Self::FetchInvData(msg) => msg.encode(&mut buf)?,
                    Self::FetchBlockHeaders(msg) => msg.encode(&mut buf)?,
                    Self::Block(msg) => msg.encode(&mut buf)?,
                    Self::Inventory(msg) => msg.encode(&mut buf)?,
                    Self::BlockInventory(msg) => msg.encode(&mut buf)?,
                    Self::Trx(msg) => msg.encode(&mut buf)?,
                    Self::TrxInventory(msg) => msg.encode(&mut buf)?,
                    Self::ItemNotFound(msg) => msg.encode(&mut buf)?,
                    Self::Blocks(data)
                    | Self::Trxs(data)
                    | Self::BlockHeaders(data)
                    | Self::PbftCommit(data)
                    | Self::PbftMsg(data)
                    | Self::DiscoverPing(data)
                    | Self::DiscoverPong(data)
                    | Self::DiscoverFindPeer(data)
                    | Self::DiscoverPeers(data) => buf.extend_from_slice(data),
                    Self::Unknown { .. } => unreachable!("Handled above"),
                }
            }
        }

        Ok(Bytes::from(buf))
    }

    /// Decode message from bytes (type byte + payload)
    pub fn decode(data: &[u8]) -> Result<Self, crate::P2pError> {
        if data.is_empty() {
            return Err(crate::P2pError::Codec(
                "Empty message data".to_string(),
            ));
        }

        let msg_type = data[0];
        let payload = &data[1..];

        // Try to decode as a known message type
        let message = if let Some(msg_type_enum) = MessageType::from_u8(msg_type) {
            match msg_type_enum {
                MessageType::P2pHello => {
                    Self::Hello(HelloMessage::decode(payload)?)
                }
                MessageType::P2pDisconnect => {
                    Self::Disconnect(DisconnectMessage::decode(payload)?)
                }
                // Accept java-tron's fixed one-byte payload 0xC0 for PING/PONG; fallback to protobuf if present
                MessageType::P2pPing => {
                    if payload == [0xC0] {
                        Self::Ping(PingMessage::default())
                    } else {
                        Self::Ping(PingMessage::decode(payload)?)
                    }
                }
                MessageType::P2pPong => {
                    if payload == [0xC0] {
                        Self::Pong(PongMessage::default())
                    } else {
                        Self::Pong(PongMessage::decode(payload)?)
                    }
                }
                MessageType::SyncBlockChain => {
                    Self::SyncBlockChain(ChainInventory::decode(payload)?)
                }
                MessageType::BlockChainInventory => {
                    Self::BlockChainInventory(ChainInventory::decode(payload)?)
                }
                MessageType::FetchInvData => {
                    Self::FetchInvData(Inventory::decode(payload)?)
                }
                MessageType::FetchBlockHeaders => {
                    Self::FetchBlockHeaders(Inventory::decode(payload)?)
                }
                MessageType::Block => Self::Block(Block::decode(payload)?),
                MessageType::Blocks => Self::Blocks(Bytes::copy_from_slice(payload)),
                MessageType::BlockHeaders => Self::BlockHeaders(Bytes::copy_from_slice(payload)),
                MessageType::Inventory => Self::Inventory(Inventory::decode(payload)?),
                MessageType::BlockInventory => {
                    Self::BlockInventory(BlockInventory::decode(payload)?)
                }
                MessageType::Trx => Self::Trx(Transaction::decode(payload)?),
                MessageType::Trxs => Self::Trxs(Bytes::copy_from_slice(payload)),
                MessageType::TrxInventory => {
                    Self::TrxInventory(Inventory::decode(payload)?)
                }
                MessageType::ItemNotFound => {
                    Self::ItemNotFound(Inventory::decode(payload)?)
                }
                MessageType::PbftCommitMsg => Self::PbftCommit(Bytes::copy_from_slice(payload)),
                MessageType::PbftMsg => Self::PbftMsg(Bytes::copy_from_slice(payload)),
                MessageType::DiscoverPing => Self::DiscoverPing(Bytes::copy_from_slice(payload)),
                MessageType::DiscoverPong => Self::DiscoverPong(Bytes::copy_from_slice(payload)),
                MessageType::DiscoverFindPeer => Self::DiscoverFindPeer(Bytes::copy_from_slice(payload)),
                MessageType::DiscoverPeers => Self::DiscoverPeers(Bytes::copy_from_slice(payload)),
            }
        } else {
            // Unknown message type - preserve it for passthrough
            Self::Unknown {
                msg_type,
                data: Bytes::copy_from_slice(payload),
            }
        };

        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tron_proto::{block_inventory, chain_inventory, inventory};

    #[test]
    fn test_message_encode_decode_ping() {
        let ping = Message::Ping(PingMessage::default());
        let encoded = ping.encode().unwrap();

        assert_eq!(encoded[0], MessageType::P2pPing.as_u8());

        let decoded = Message::decode(&encoded).unwrap();
        assert!(matches!(decoded, Message::Ping(_)));
    }

    #[test]
    fn test_message_type_extraction() {
        let hello = Message::Hello(HelloMessage::default());
        assert_eq!(hello.message_type(), Some(MessageType::P2pHello));

        let block = Message::Block(Block::default());
        assert_eq!(block.message_type(), Some(MessageType::Block));
    }

    #[test]
    fn test_unknown_message_preserves_type() {
        // Create an unknown message with type 0xFF
        let unknown_type = 0xFF;
        let payload = vec![1, 2, 3, 4];
        let unknown = Message::Unknown {
            msg_type: unknown_type,
            data: Bytes::from(payload.clone()),
        };

        // message_type() should return None for unknown
        assert_eq!(unknown.message_type(), None);

        // Encode should preserve the original type byte
        let encoded = unknown.encode().unwrap();
        assert_eq!(encoded[0], unknown_type);
        assert_eq!(&encoded[1..], &payload[..]);

        // Decode should recreate the Unknown variant
        let decoded = Message::decode(&encoded).unwrap();
        match decoded {
            Message::Unknown { msg_type, data } => {
                assert_eq!(msg_type, unknown_type);
                assert_eq!(data.as_ref(), &payload[..]);
            }
            _ => panic!("Expected Unknown variant"),
        }
    }

    #[test]
    fn test_all_message_types_roundtrip() {
        // Test critical message types with correct codes
        let test_cases = vec![
            (MessageType::ItemNotFound, 0x10),
            (MessageType::FetchBlockHeaders, 0x11),
            (MessageType::BlockInventory, 0x12),
            (MessageType::TrxInventory, 0x13),
            (MessageType::PbftCommitMsg, 0x14),
            (MessageType::P2pHello, 0x20),
            (MessageType::DiscoverFindPeer, 0x32),
            (MessageType::PbftMsg, 0x34),
        ];

        for (msg_type, expected_code) in test_cases {
            assert_eq!(msg_type.as_u8(), expected_code);
            let recovered = MessageType::from_u8(expected_code).unwrap();
            assert_eq!(recovered, msg_type);
        }
    }

    #[test]
    fn test_roundtrip_hello_message() {
        let hello = HelloMessage {
            version: 1,
            timestamp: 123,
            ..Default::default()
        };
        let msg = Message::Hello(hello);
        let encoded = msg.encode().unwrap();
        assert_eq!(encoded[0], MessageType::P2pHello.as_u8());
        let decoded = Message::decode(&encoded).unwrap();
        assert!(matches!(decoded, Message::Hello(_)));
        let reencoded = decoded.encode().unwrap();
        assert_eq!(encoded, reencoded);
    }

    #[test]
    fn test_roundtrip_inventory_block() {
        let inv = Inventory {
            r#type: inventory::InventoryType::Block as i32,
            ids: vec![vec![0u8; 32].into()],
        };
        let msg = Message::Inventory(inv);
        let encoded = msg.encode().unwrap();
        assert_eq!(encoded[0], MessageType::Inventory.as_u8());
        let decoded = Message::decode(&encoded).unwrap();
        assert!(matches!(decoded, Message::Inventory(_)));
        let reencoded = decoded.encode().unwrap();
        assert_eq!(encoded, reencoded);
    }

    #[test]
    fn test_roundtrip_chain_inventory() {
        let cid = chain_inventory::BlockId {
            hash: vec![1u8; 32].into(),
            number: 42,
        };
        let ci = ChainInventory {
            ids: vec![cid],
            remain_num: 5,
        };
        // As SYNC_BLOCK_CHAIN request
        let msg = Message::SyncBlockChain(ci);
        let encoded = msg.encode().unwrap();
        assert_eq!(encoded[0], MessageType::SyncBlockChain.as_u8());
        let decoded = Message::decode(&encoded).unwrap();
        assert!(matches!(decoded, Message::SyncBlockChain(_)));
        let reencoded = decoded.encode().unwrap();
        assert_eq!(encoded, reencoded);
    }

    #[test]
    fn test_roundtrip_fetch_inv_data() {
        let fetch = Inventory {
            r#type: inventory::InventoryType::Block as i32,
            ids: vec![vec![2u8; 32].into()],
        };
        let msg = Message::FetchInvData(fetch);
        let encoded = msg.encode().unwrap();
        assert_eq!(encoded[0], MessageType::FetchInvData.as_u8());
        let decoded = Message::decode(&encoded).unwrap();
        assert!(matches!(decoded, Message::FetchInvData(_)));
        let reencoded = decoded.encode().unwrap();
        assert_eq!(encoded, reencoded);
    }

    #[test]
    fn test_roundtrip_block_message() {
        let block = Block::default();
        let msg = Message::Block(block);
        let encoded = msg.encode().unwrap();
        assert_eq!(encoded[0], MessageType::Block.as_u8());
        let decoded = Message::decode(&encoded).unwrap();
        assert!(matches!(decoded, Message::Block(_)));
        let reencoded = decoded.encode().unwrap();
        assert_eq!(encoded, reencoded);
    }

    #[test]
    fn test_roundtrip_block_inventory_message() {
        let bid = block_inventory::BlockId {
            hash: vec![3u8; 32].into(),
            number: 100,
        };
        let bi = BlockInventory {
            ids: vec![bid],
            r#type: block_inventory::Type::Sync as i32,
        };
        let msg = Message::BlockInventory(bi);
        let encoded = msg.encode().unwrap();
        assert_eq!(encoded[0], MessageType::BlockInventory.as_u8());
        let decoded = Message::decode(&encoded).unwrap();
        assert!(matches!(decoded, Message::BlockInventory(_)));
        let reencoded = decoded.encode().unwrap();
        assert_eq!(encoded, reencoded);
    }
}
