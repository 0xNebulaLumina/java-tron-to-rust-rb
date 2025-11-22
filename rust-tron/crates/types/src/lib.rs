use bytes::Bytes;
use sha2::{Digest, Sha256};
use std::fmt;
use std::convert::TryInto;

/// 32-byte hash type (used for block IDs, transaction hashes, etc.)
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Hash([u8; 32]);

impl Hash {
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn from_slice(slice: &[u8]) -> Result<Self, InvalidHashError> {
        if slice.len() != 32 {
            return Err(InvalidHashError(slice.len()));
        }
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(slice);
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn to_vec(&self) -> Vec<u8> {
        self.0.to_vec()
    }

    pub fn sha256(data: &[u8]) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(data);
        let result = hasher.finalize();
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&result);
        Self(bytes)
    }

    /// Construct a TRON-style BlockId by combining a 32-byte hash with the block number.
    /// In java-tron, the BlockId bytes are constructed by copying the 8-byte big-endian
    /// block number into the first 8 bytes, and the remaining 24 bytes from the hash[8..].
    /// Reference: java-tron/common/.../Sha256Hash.generateBlockId(long, byte[])
    pub fn tron_block_id_from_hash_and_number(hash: &Hash, number: u64) -> Self {
        let mut out = [0u8; 32];
        out[..8].copy_from_slice(&number.to_be_bytes());
        out[8..].copy_from_slice(&hash.0[8..]);
        Self(out)
    }

    /// Extract block number from a TRON-style BlockId (first 8 bytes, big-endian)
    pub fn tron_block_num(&self) -> u64 {
        u64::from_be_bytes(self.0[..8].try_into().unwrap())
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Hash({})", hex::encode(self.0))
    }
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", hex::encode(self.0))
    }
}

impl From<[u8; 32]> for Hash {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl AsRef<[u8]> for Hash {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Invalid hash length: {0}, expected 32")]
pub struct InvalidHashError(usize);

/// Block identifier (hash)
pub type BlockId = Hash;

/// Peer identifier
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct PeerId(Bytes);

impl PeerId {
    pub fn new(bytes: Bytes) -> Self {
        Self(bytes)
    }

    pub fn from_vec(vec: Vec<u8>) -> Self {
        Self(Bytes::from(vec))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for PeerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PeerId({})", hex::encode(&self.0))
    }
}

impl fmt::Display for PeerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", hex::encode(&self.0))
    }
}

/// Block number
pub type BlockNum = u64;

/// Network ID (matches java-tron)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkId(u32);

impl NetworkId {
    pub const MAINNET: Self = Self(11111);
    pub const TESTNET: Self = Self(20180622);

    pub fn new(id: u32) -> Self {
        Self(id)
    }

    pub fn as_u32(&self) -> u32 {
        self.0
    }
}

impl From<u32> for NetworkId {
    fn from(id: u32) -> Self {
        Self(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hash_creation() {
        let data = b"hello world";
        let hash = Hash::sha256(data);
        assert_eq!(hash.as_bytes().len(), 32);
    }

    #[test]
    fn test_hash_from_slice() {
        let bytes = [0u8; 32];
        let hash = Hash::from_slice(&bytes).unwrap();
        assert_eq!(hash.as_bytes(), &bytes);
    }

    #[test]
    fn test_peer_id() {
        let id = PeerId::from_vec(vec![1, 2, 3, 4]);
        assert_eq!(id.as_bytes(), &[1, 2, 3, 4]);
    }
}
