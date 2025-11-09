use std::fs;
use std::path::Path;
use tron_types::PeerId;

/// Node identity management
/// Handles persistent node ID storage and generation
pub struct NodeIdentity {
    pub node_id: PeerId,
}

impl NodeIdentity {
    /// Load or create a node identity from the data directory
    pub fn load_or_create(data_dir: &Path) -> Result<Self, NodeIdentityError> {
        let node_id_path = data_dir.join("node_id");

        if node_id_path.exists() {
            // Load existing node ID
            let bytes = fs::read(&node_id_path)
                .map_err(|e| NodeIdentityError::IoError(e.to_string()))?;

            if bytes.len() != 32 {
                return Err(NodeIdentityError::InvalidFormat(format!(
                    "Expected 32 bytes, got {}",
                    bytes.len()
                )));
            }

            let node_id = PeerId::from_vec(bytes);

            tracing::info!("Loaded node ID from {}: {}", node_id_path.display(), node_id);
            Ok(Self { node_id })
        } else {
            // Generate new node ID
            fs::create_dir_all(data_dir)
                .map_err(|e| NodeIdentityError::IoError(e.to_string()))?;

            let node_id = Self::generate_node_id();

            // Save to file
            fs::write(&node_id_path, node_id.as_bytes())
                .map_err(|e| NodeIdentityError::IoError(e.to_string()))?;

            tracing::info!(
                "Generated new node ID and saved to {}: {}",
                node_id_path.display(),
                node_id
            );

            Ok(Self { node_id })
        }
    }

    /// Generate a new random node ID
    fn generate_node_id() -> PeerId {
        use rand::RngCore;
        let mut rng = rand::thread_rng();
        let mut bytes = vec![0u8; 32];
        rng.fill_bytes(&mut bytes);
        PeerId::from_vec(bytes)
    }

    /// Get the node ID
    pub fn node_id(&self) -> &PeerId {
        &self.node_id
    }

    /// Get the node ID as bytes
    pub fn as_bytes(&self) -> &[u8] {
        self.node_id.as_bytes()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum NodeIdentityError {
    #[error("IO error: {0}")]
    IoError(String),
    #[error("Invalid format: {0}")]
    InvalidFormat(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_generate_and_load_node_id() {
        let temp_dir = TempDir::new().unwrap();
        let data_dir = temp_dir.path();

        // First creation
        let identity1 = NodeIdentity::load_or_create(data_dir).unwrap();
        let node_id1 = identity1.node_id().clone();

        // Second load should return the same ID
        let identity2 = NodeIdentity::load_or_create(data_dir).unwrap();
        let node_id2 = identity2.node_id();

        assert_eq!(&node_id1, node_id2);

        // Verify file exists
        assert!(data_dir.join("node_id").exists());
    }

    #[test]
    fn test_node_id_persistence() {
        let temp_dir = TempDir::new().unwrap();
        let data_dir = temp_dir.path();

        let identity = NodeIdentity::load_or_create(data_dir).unwrap();
        let node_id = identity.node_id();

        // Read file directly and verify
        let bytes = fs::read(data_dir.join("node_id")).unwrap();
        assert_eq!(bytes.len(), 32);
        assert_eq!(&bytes[..], node_id.as_bytes());
    }
}
