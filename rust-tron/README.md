# Rust-Tron

A Rust implementation of the Tron blockchain node, focused on P2P block synchronization with compatibility for existing java-tron mainnet nodes.

## Project Goals

- **Day-one interop**: Connect to and sync from existing java-tron mainnet nodes
- **Phase 1 focus**: P2P block synchronization
- **Phase 2+**: Transaction gossip, PBFT consensus, EVM execution (via revm)

## Architecture

This workspace contains multiple crates organized by functionality:

```
rust-tron/
├── crates/
│   ├── proto/              Protocol buffer definitions and code generation
│   ├── types/              Core domain types (Hash, BlockId, PeerId, etc.)
│   ├── p2p-core/          Transport-agnostic P2P layer
│   ├── p2p-tron-compat/   Java-tron compatible TCP/UDP transport
│   ├── sync/               Block synchronization engine
│   ├── chain-adapter/      Blockchain interface and storage
│   ├── config/             Configuration management
│   ├── metrics/            Logging and metrics
│   └── node/               Main executable
```

## Building

### Prerequisites

- Rust 1.76 or later
- Protocol Buffers compiler (`protoc`)
- Ubuntu (primary target platform)

### Build Instructions

```bash
# Check that everything compiles
cargo check --workspace

# Run tests
cargo test --workspace

# Build release binary
cargo build --release

# Run the node
cargo run --bin tron-node
```

## Protocol Compatibility

Rust-Tron implements wire-level compatibility with java-tron:

- **Message Format**: `[type-byte][protobuf-payload]` matching `Message.getSendBytes()`
- **Message Types**: Exact numeric codes from `MessageTypes.java`
- **Protos**: Generated from java-tron's `.proto` files
- **Disconnect Codes**: Mapped to `Protocol.ReasonCode`
- **Frame Codec**: Protobuf Varint32 length prefix (java-tron's `ProtobufVarint32FrameDecoder`)

### Frame Encoding

Java-tron uses **Protobuf Varint32** framing for all P2P messages:
- Frame format: `[varint32 length][message type byte][protobuf payload]`
- Reference: `java-tron/framework/src/test/java/org/tron/core/net/BaseNet.java`
- Uses `ProtobufVarint32FrameDecoder` and `ProtobufVarint32LengthFieldPrepender`

Rust-tron defaults to `frame_codec = "Varint"` for java-tron compatibility. Alternative codecs (U32BE, U32LE) are provided for testing but should not be used with java-tron nodes.

## Configuration

Create a `config.toml` file:

```toml
[network]
network_id = 11111  # Mainnet
version = "rust-tron/0.1.0"
node_type = "FullNode"

[p2p]
listen_addr = "0.0.0.0:18888"
seed_nodes = [
    # Add mainnet seed nodes here
    # Example: "3.218.206.3:18888"
]
max_connections = 30
min_connections = 8

# Frame codec: "Varint" (default, for java-tron compatibility)
# Alternatives: "U32BE", "U32LE" (for testing only, not compatible with java-tron)
frame_codec = "Varint"

# DNS discovery (optional/experimental, disabled by default)
# Leave empty to disable. Seeds are sufficient for mainnet interop.
dns_tree_urls = []
# dns_tree_urls = ["enrtree://..."]  # Enable for testing only

# Drop TRX messages when under backpressure (prioritizes block sync)
drop_trx_when_busy = true

[sync]
max_blocks_per_fetch = 100
sync_batch_size = 200

[storage]
data_dir = "./data"
use_rocksdb = true
```

## Development Status

See [IMPLEMENTATION_STATUS.md](./IMPLEMENTATION_STATUS.md) for detailed progress tracking.

**Completed:**
- ✅ M0: Workspace structure + Proto generation
- ✅ M1: Message codec + Core types
- ✅ M2: TCP transport + Connection management + HELLO/PING/PONG

**In Progress:**
- ⏳ M3: Sync engine implementation (summary, handlers, message sending)

## Testing

```bash
# Run all tests
cargo test --workspace

# Run tests for specific crate
cargo test -p tron-proto
cargo test -p tron-p2p-core

# Run with logging
RUST_LOG=debug cargo test --workspace -- --nocapture
```

## Java-Tron Mapping

| Java Component | Rust Equivalent |
|----------------|-----------------|
| `MessageTypes.java` | `tron_proto::MessageType` |
| `Message.java` | `tron_p2p_core::Message` |
| `PeerConnection.java` | `tron_p2p_core::Peer` |
| `TronNetDelegate.java` | `tron_chain_adapter::ChainAdapter` |
| `SyncService.java` | `tron_sync::SyncEngine` (pending) |

## Contributing

This project follows the design outlined in:
- `planning/draft.planning.md` - Architecture and design decisions
- `planning/draft.todo.md` - Detailed task breakdown

## License

MIT OR Apache-2.0
