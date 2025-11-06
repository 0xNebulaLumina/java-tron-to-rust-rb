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
    Block(Block),
    Inventory(Inventory),

    // Transaction messages (parse but don't serve in phase 1)
    Trx(Transaction),
    TrxInventory(Inventory),

    // PBFT messages (parse but ignore in phase 1)
    PbftCommit(Bytes),
    PbftSrl(Bytes),

    // Item not found
    ItemNotFound(Inventory),

    // Unknown/future message types
    Unknown { msg_type: u8, data: Bytes },
}

impl Message {
    /// Get the message type code
    pub fn message_type(&self) -> MessageType {
        match self {
            Self::Trx(_) => MessageType::Trx,
            Self::Block(_) => MessageType::Block,
            Self::TrxInventory(_) => MessageType::TrxInventory,
            Self::Inventory(_) => MessageType::Inventory,
            Self::FetchInvData(_) => MessageType::FetchInvData,
            Self::SyncBlockChain(_) => MessageType::SyncBlockChain,
            Self::BlockChainInventory(_) => MessageType::BlockChainInventory,
            Self::ItemNotFound(_) => MessageType::ItemNotFound,
            Self::PbftCommit(_) => MessageType::PbftCommitMsg,
            Self::PbftSrl(_) => MessageType::PbftSrlMsg,
            Self::Hello(_) => MessageType::P2pHello,
            Self::Disconnect(_) => MessageType::P2pDisconnect,
            Self::Ping(_) => MessageType::P2pPing,
            Self::Pong(_) => MessageType::P2pPong,
            Self::Unknown { msg_type, .. } => {
                MessageType::from_u8(*msg_type).unwrap_or(MessageType::P2pDisconnect)
            }
        }
    }

    /// Encode message to bytes (type byte + protobuf payload)
    pub fn encode(&self) -> Result<Bytes, prost::EncodeError> {
        let msg_type = self.message_type().as_u8();
        let mut buf = Vec::with_capacity(1024);
        buf.push(msg_type);

        match self {
            Self::Hello(msg) => msg.encode(&mut buf)?,
            Self::Disconnect(msg) => msg.encode(&mut buf)?,
            Self::Ping(msg) => msg.encode(&mut buf)?,
            Self::Pong(msg) => msg.encode(&mut buf)?,
            Self::SyncBlockChain(msg) => msg.encode(&mut buf)?,
            Self::BlockChainInventory(msg) => msg.encode(&mut buf)?,
            Self::FetchInvData(msg) => msg.encode(&mut buf)?,
            Self::Block(msg) => msg.encode(&mut buf)?,
            Self::Inventory(msg) => msg.encode(&mut buf)?,
            Self::Trx(msg) => msg.encode(&mut buf)?,
            Self::TrxInventory(msg) => msg.encode(&mut buf)?,
            Self::ItemNotFound(msg) => msg.encode(&mut buf)?,
            Self::PbftCommit(data) | Self::PbftSrl(data) => buf.extend_from_slice(data),
            Self::Unknown { data, .. } => buf.extend_from_slice(data),
        }

        Ok(Bytes::from(buf))
    }

    /// Decode message from bytes (type byte + protobuf payload)
    pub fn decode(data: &[u8]) -> Result<Self, crate::P2pError> {
        if data.is_empty() {
            return Err(crate::P2pError::Codec(
                "Empty message data".to_string(),
            ));
        }

        let msg_type = data[0];
        let payload = &data[1..];

        let msg_type_enum = MessageType::from_u8(msg_type)
            .ok_or_else(|| crate::P2pError::InvalidMessageType(msg_type))?;

        let message = match msg_type_enum {
            MessageType::P2pHello => {
                Self::Hello(HelloMessage::decode(payload)?)
            }
            MessageType::P2pDisconnect => {
                Self::Disconnect(DisconnectMessage::decode(payload)?)
            }
            MessageType::P2pPing => Self::Ping(PingMessage::decode(payload)?),
            MessageType::P2pPong => Self::Pong(PongMessage::decode(payload)?),
            MessageType::SyncBlockChain => {
                Self::SyncBlockChain(ChainInventory::decode(payload)?)
            }
            MessageType::BlockChainInventory => {
                Self::BlockChainInventory(ChainInventory::decode(payload)?)
            }
            MessageType::FetchInvData => {
                Self::FetchInvData(Inventory::decode(payload)?)
            }
            MessageType::Block => Self::Block(Block::decode(payload)?),
            MessageType::Inventory => Self::Inventory(Inventory::decode(payload)?),
            MessageType::Trx => Self::Trx(Transaction::decode(payload)?),
            MessageType::TrxInventory => {
                Self::TrxInventory(Inventory::decode(payload)?)
            }
            MessageType::ItemNotFound => {
                Self::ItemNotFound(Inventory::decode(payload)?)
            }
            MessageType::PbftCommitMsg => Self::PbftCommit(Bytes::copy_from_slice(payload)),
            MessageType::PbftSrlMsg => Self::PbftSrl(Bytes::copy_from_slice(payload)),
            _ => Self::Unknown {
                msg_type,
                data: Bytes::copy_from_slice(payload),
            },
        };

        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(hello.message_type(), MessageType::P2pHello);

        let block = Message::Block(Block::default());
        assert_eq!(block.message_type(), MessageType::Block);
    }
}
