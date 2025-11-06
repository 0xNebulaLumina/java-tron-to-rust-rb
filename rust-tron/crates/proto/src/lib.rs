// Generated protobuf types from java-tron
pub mod protocol {
    include!(concat!(env!("OUT_DIR"), "/protocol.rs"));
}

// Re-export commonly used types
pub use protocol::*;

/// Message types matching java-tron MessageTypes.java
/// Reference: java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MessageType {
    // First = 0x00
    Trx = 0x01,
    Block = 0x02,
    TrxInventory = 0x03,
    BlockInventory = 0x04,
    InventoryTrx = 0x05,
    Inventory = 0x06,
    FetchInvData = 0x07,
    SyncBlockChain = 0x08,
    BlockChainInventory = 0x09,
    ItemNotFound = 0x0a,
    FetchBlockHeaders = 0x0b,

    // PBFT messages
    PbftCommitMsg = 0x14,
    PbftSrlMsg = 0x15,

    // P2P handshake and keepalive
    P2pHello = 0x20,
    P2pDisconnect = 0x21,
    P2pPing = 0x22,
    P2pPong = 0x23,

    // Discovery messages (for phase 2)
    DiscoverPing = 0x30,
    DiscoverPong = 0x31,
    DiscoverFindNode = 0x32,
    DiscoverNeighbors = 0x33,
}

impl MessageType {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0x01 => Some(Self::Trx),
            0x02 => Some(Self::Block),
            0x03 => Some(Self::TrxInventory),
            0x04 => Some(Self::BlockInventory),
            0x05 => Some(Self::InventoryTrx),
            0x06 => Some(Self::Inventory),
            0x07 => Some(Self::FetchInvData),
            0x08 => Some(Self::SyncBlockChain),
            0x09 => Some(Self::BlockChainInventory),
            0x0a => Some(Self::ItemNotFound),
            0x0b => Some(Self::FetchBlockHeaders),
            0x14 => Some(Self::PbftCommitMsg),
            0x15 => Some(Self::PbftSrlMsg),
            0x20 => Some(Self::P2pHello),
            0x21 => Some(Self::P2pDisconnect),
            0x22 => Some(Self::P2pPing),
            0x23 => Some(Self::P2pPong),
            0x30 => Some(Self::DiscoverPing),
            0x31 => Some(Self::DiscoverPong),
            0x32 => Some(Self::DiscoverFindNode),
            0x33 => Some(Self::DiscoverNeighbors),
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
}
