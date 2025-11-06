use thiserror::Error;
use tron_proto::ReasonCode;

#[derive(Debug, Error)]
pub enum P2pError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Codec error: {0}")]
    Codec(String),

    #[error("Protocol error: {0}")]
    Protocol(String),

    #[error("Invalid message type: {0}")]
    InvalidMessageType(u8),

    #[error("Decode error: {0}")]
    Decode(#[from] prost::DecodeError),

    #[error("Peer disconnected: {0:?}")]
    Disconnected(ReasonCode),

    #[error("Timeout")]
    Timeout,

    #[error("Bad block")]
    BadBlock,

    #[error("Bad protocol")]
    BadProtocol,

    #[error("Incompatible version")]
    IncompatibleVersion,

    #[error("Sync failed")]
    SyncFail,

    #[error("Fetch failed")]
    FetchFail,
}

impl P2pError {
    /// Map error to Tron ReasonCode for disconnection
    pub fn to_reason_code(&self) -> ReasonCode {
        match self {
            Self::Timeout => ReasonCode::TimeOut,
            Self::BadBlock => ReasonCode::BadBlock,
            Self::BadProtocol => ReasonCode::BadProtocol,
            Self::IncompatibleVersion => ReasonCode::IncompatibleVersion,
            Self::SyncFail => ReasonCode::SyncFail,
            Self::FetchFail => ReasonCode::FetchFail,
            Self::Codec(_) => ReasonCode::BadProtocol,
            Self::Protocol(_) => ReasonCode::BadProtocol,
            Self::Decode(_) => ReasonCode::BadProtocol,
            _ => ReasonCode::Unknown,
        }
    }
}

pub type P2pResult<T> = Result<T, P2pError>;
