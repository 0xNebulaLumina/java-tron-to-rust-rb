use thiserror::Error;
use tron_proto::ReasonCode;

#[derive(Debug, Error)]
pub enum ChainError {
    #[error("Block not found: {0}")]
    BlockNotFound(String),

    #[error("Invalid block: {0}")]
    InvalidBlock(String),

    #[error("Invalid signature")]
    InvalidSignature,

    #[error("Storage error: {0}")]
    StorageError(String),

    #[error("Validation error: {0}")]
    ValidationError(String),

    #[error("Fork detected")]
    ForkDetected,

    #[error("Block already exists")]
    BlockExists,
}

impl ChainError {
    pub fn to_reason_code(&self) -> ReasonCode {
        match self {
            Self::InvalidBlock(_) => ReasonCode::BadBlock,
            Self::InvalidSignature => ReasonCode::BadBlock,
            Self::ValidationError(_) => ReasonCode::BadBlock,
            Self::ForkDetected => ReasonCode::Forked,
            _ => ReasonCode::Unknown,
        }
    }
}

pub type ChainResult<T> = Result<T, ChainError>;
