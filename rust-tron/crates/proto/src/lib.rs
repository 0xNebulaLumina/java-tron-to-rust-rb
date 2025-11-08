// Generated protobuf types from java-tron
pub mod protocol {
    include!(concat!(env!("OUT_DIR"), "/protocol.rs"));
}

// Re-export commonly used types
pub use protocol::*;

/// Message types matching java-tron MessageTypes.java
/// Reference: java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java
/// IMPORTANT: These numeric codes MUST match java-tron exactly for wire compatibility
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MessageType {
    // First = 0x00
    Trx = 0x01,
    Block = 0x02,
    Trxs = 0x03,                    // TRXS in java-tron
    Blocks = 0x04,                  // BLOCKS in java-tron
    BlockHeaders = 0x05,            // BLOCKHEADERS in java-tron
    Inventory = 0x06,
    FetchInvData = 0x07,
    SyncBlockChain = 0x08,
    BlockChainInventory = 0x09,

    ItemNotFound = 0x10,            // 0x10 not 0x0a!
    FetchBlockHeaders = 0x11,       // 0x11 not 0x0b!
    BlockInventory = 0x12,          // 0x12 (was missing)
    TrxInventory = 0x13,            // 0x13 (was at wrong position)

    // PBFT messages
    PbftCommitMsg = 0x14,

    // P2P handshake and keepalive
    P2pHello = 0x20,
    P2pDisconnect = 0x21,
    P2pPing = 0x22,
    P2pPong = 0x23,

    // Discovery messages
    DiscoverPing = 0x30,
    DiscoverPong = 0x31,
    DiscoverFindPeer = 0x32,        // DISCOVER_FIND_PEER in java-tron
    DiscoverPeers = 0x33,           // DISCOVER_PEERS in java-tron

    PbftMsg = 0x34,                 // PBFT_MSG in java-tron
}

impl MessageType {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0x01 => Some(Self::Trx),
            0x02 => Some(Self::Block),
            0x03 => Some(Self::Trxs),
            0x04 => Some(Self::Blocks),
            0x05 => Some(Self::BlockHeaders),
            0x06 => Some(Self::Inventory),
            0x07 => Some(Self::FetchInvData),
            0x08 => Some(Self::SyncBlockChain),
            0x09 => Some(Self::BlockChainInventory),
            0x10 => Some(Self::ItemNotFound),
            0x11 => Some(Self::FetchBlockHeaders),
            0x12 => Some(Self::BlockInventory),
            0x13 => Some(Self::TrxInventory),
            0x14 => Some(Self::PbftCommitMsg),
            0x20 => Some(Self::P2pHello),
            0x21 => Some(Self::P2pDisconnect),
            0x22 => Some(Self::P2pPing),
            0x23 => Some(Self::P2pPong),
            0x30 => Some(Self::DiscoverPing),
            0x31 => Some(Self::DiscoverPong),
            0x32 => Some(Self::DiscoverFindPeer),
            0x33 => Some(Self::DiscoverPeers),
            0x34 => Some(Self::PbftMsg),
            _ => None,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_message_type_roundtrip() {
        let types = vec![
            MessageType::P2pHello,
            MessageType::P2pPing,
            MessageType::SyncBlockChain,
            MessageType::BlockChainInventory,
            MessageType::FetchInvData,
            MessageType::Block,
        ];

        for msg_type in types {
            let byte = msg_type.as_u8();
            let recovered = MessageType::from_u8(byte).unwrap();
            assert_eq!(msg_type, recovered);
        }
    }

    /// Test that ALL message type codes exactly match java-tron MessageTypes.java
    /// Reference: java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java
    #[test]
    fn test_message_type_codes_match_java_tron() {
        // Test each code matches the Java enum exactly
        assert_eq!(MessageType::Trx.as_u8(), 0x01);
        assert_eq!(MessageType::Block.as_u8(), 0x02);
        assert_eq!(MessageType::Trxs.as_u8(), 0x03);
        assert_eq!(MessageType::Blocks.as_u8(), 0x04);
        assert_eq!(MessageType::BlockHeaders.as_u8(), 0x05);
        assert_eq!(MessageType::Inventory.as_u8(), 0x06);
        assert_eq!(MessageType::FetchInvData.as_u8(), 0x07);
        assert_eq!(MessageType::SyncBlockChain.as_u8(), 0x08);
        assert_eq!(MessageType::BlockChainInventory.as_u8(), 0x09);

        // Critical: These were wrong (0x0a, 0x0b) - must be 0x10, 0x11
        assert_eq!(MessageType::ItemNotFound.as_u8(), 0x10);
        assert_eq!(MessageType::FetchBlockHeaders.as_u8(), 0x11);

        // These were missing or wrongly positioned
        assert_eq!(MessageType::BlockInventory.as_u8(), 0x12);
        assert_eq!(MessageType::TrxInventory.as_u8(), 0x13);

        assert_eq!(MessageType::PbftCommitMsg.as_u8(), 0x14);

        // P2P messages
        assert_eq!(MessageType::P2pHello.as_u8(), 0x20);
        assert_eq!(MessageType::P2pDisconnect.as_u8(), 0x21);
        assert_eq!(MessageType::P2pPing.as_u8(), 0x22);
        assert_eq!(MessageType::P2pPong.as_u8(), 0x23);

        // Discovery messages
        assert_eq!(MessageType::DiscoverPing.as_u8(), 0x30);
        assert_eq!(MessageType::DiscoverPong.as_u8(), 0x31);
        assert_eq!(MessageType::DiscoverFindPeer.as_u8(), 0x32);
        assert_eq!(MessageType::DiscoverPeers.as_u8(), 0x33);

        // PBFT message
        assert_eq!(MessageType::PbftMsg.as_u8(), 0x34);
    }

    #[test]
    fn test_message_type_from_u8_all_codes() {
        // Test all valid codes decode correctly
        assert_eq!(MessageType::from_u8(0x01), Some(MessageType::Trx));
        assert_eq!(MessageType::from_u8(0x02), Some(MessageType::Block));
        assert_eq!(MessageType::from_u8(0x03), Some(MessageType::Trxs));
        assert_eq!(MessageType::from_u8(0x04), Some(MessageType::Blocks));
        assert_eq!(MessageType::from_u8(0x05), Some(MessageType::BlockHeaders));
        assert_eq!(MessageType::from_u8(0x06), Some(MessageType::Inventory));
        assert_eq!(MessageType::from_u8(0x07), Some(MessageType::FetchInvData));
        assert_eq!(MessageType::from_u8(0x08), Some(MessageType::SyncBlockChain));
        assert_eq!(MessageType::from_u8(0x09), Some(MessageType::BlockChainInventory));
        assert_eq!(MessageType::from_u8(0x10), Some(MessageType::ItemNotFound));
        assert_eq!(MessageType::from_u8(0x11), Some(MessageType::FetchBlockHeaders));
        assert_eq!(MessageType::from_u8(0x12), Some(MessageType::BlockInventory));
        assert_eq!(MessageType::from_u8(0x13), Some(MessageType::TrxInventory));
        assert_eq!(MessageType::from_u8(0x14), Some(MessageType::PbftCommitMsg));
        assert_eq!(MessageType::from_u8(0x20), Some(MessageType::P2pHello));
        assert_eq!(MessageType::from_u8(0x21), Some(MessageType::P2pDisconnect));
        assert_eq!(MessageType::from_u8(0x22), Some(MessageType::P2pPing));
        assert_eq!(MessageType::from_u8(0x23), Some(MessageType::P2pPong));
        assert_eq!(MessageType::from_u8(0x30), Some(MessageType::DiscoverPing));
        assert_eq!(MessageType::from_u8(0x31), Some(MessageType::DiscoverPong));
        assert_eq!(MessageType::from_u8(0x32), Some(MessageType::DiscoverFindPeer));
        assert_eq!(MessageType::from_u8(0x33), Some(MessageType::DiscoverPeers));
        assert_eq!(MessageType::from_u8(0x34), Some(MessageType::PbftMsg));

        // Test invalid codes return None
        assert_eq!(MessageType::from_u8(0x00), None);
        assert_eq!(MessageType::from_u8(0x0a), None); // Old wrong code
        assert_eq!(MessageType::from_u8(0x0b), None); // Old wrong code
        assert_eq!(MessageType::from_u8(0x15), None); // PbftSrlMsg removed
        assert_eq!(MessageType::from_u8(0xff), None);
    }
}
