+ During you interaction with the user, if you find anything reusable in this project (e.g. version of a library, model name), especially about a fix to a mistake you made or a correction you received, you should take note in the `Lessons` section in the `CLAUDE.md` file so you will not make the same mistake again.

## Lessons

### Proto Build Path Resolution
- When building from `rust-tron/crates/proto`, the path to java-tron protos requires going up 3 levels:
  - `CARGO_MANIFEST_DIR` -> `crates/` -> `rust-tron/` -> project root
  - Then join with `java-tron/protocol/src/main/protos`

### Prost Dependencies
- Always add `prost` as a dependency when using `prost::Message` trait, even in test code
- For tests using tokio::test, add tokio with `rt` and `macros` features to `[dev-dependencies]`

### Generated Proto Structs
- Proto message nested types use path syntax like `tron_proto::block_header::Raw` (not `block_header::raw`)
- Generated structs from prost follow Rust naming conventions (PascalCase for types)
- BlockId exists as nested types only (e.g., `chain_inventory::BlockId`, `hello_message::BlockId`), not as a top-level type
- Inventory.ids field is `Vec<Vec<u8>>` (repeated bytes), not `Vec<Bytes>` or a custom message type

### Library Versions
- prost: 0.12
- tokio: 1.35
- rocksdb: 0.21
- secp256k1: 0.28
- async-trait: 0.1

### Robustness Patterns
- Use TimeoutTracker for request/response timeouts with configurable durations
- Implement RetryPolicy with exponential backoff (base_delay * 2^retry_count)
- Apply RateLimiter using token bucket algorithm (reset window per second)
- Use BackpressureController with 80% threshold for applying backpressure
- Track failure counts per peer and reset on success to avoid flapping
- Timestamp all critical operations (last_sync_request_time, last_fetch_request_time)

### Metrics Collection
- Use Arc<RwLock<T>> for thread-safe metrics updates across async tasks
- Separate metrics into logical categories (P2P, Sync, Block processing)
- Record both counts and rates (total + per-second windows)
- Track both success and failure paths for comprehensive visibility
- Provide snapshot methods for non-blocking reads of metrics state

### java-tron P2P Protocol Details
- Message framing uses Protobuf Varint32 length prefix (not U32BE or U32LE)
- Confirmed from java-tron source: ProtobufVarint32FrameDecoder and ProtobufVarint32LengthFieldPrepender
- Source reference: java-tron/framework/src/test/java/org/tron/core/net/BaseNet.java
- Frame format: [varint32 length][message type byte][protobuf payload]

### HELLO Message Population
- HELLO messages must include real chain state from ChainAdapter (genesis/solid/head block IDs and numbers)
- Node identity from NodeIdentity must be included in the Endpoint.node_id field
- MessageHandler, TcpTransport require Arc<dyn ChainAdapter> and Arc<NodeIdentity> dependencies
- Block numbers must be fetched separately from block IDs (extract from Block.block_header.raw_data.number)
- Use fallback values (zeros) when chain adapter calls fail to maintain connectivity

### Connection Robustness
- RateLimiter enforced on incoming messages to prevent DoS (disconnect on rate limit exceeded)
- BackpressureController enforced on outgoing channel to prevent memory exhaustion (drop messages when limit exceeded)
- Connection timeout uses last_activity timestamp (updated on any message send/receive)
- NewConnection transport event must be emitted exactly once per connection (not in event forwarding loop)

### M2 Transport Event Wiring (Review-4)
- Transport event forwarders must route ConnectionEvents through MessageHandler BEFORE forwarding to application
- HELLO/PING/PONG are handled at transport level and NOT forwarded to application (filtered out)
- Only unhandled messages (SYNC/FETCH/BLOCK) are forwarded as TransportEvent::Message
- Each event forwarder (inbound accept, outbound dial, listen loop) needs separate wiring to message_handler
- Genesis block validation: compare peer's genesisBlockId with local genesis; disconnect with ReasonCode::IncompatibleChain on mismatch
- Hello message fields: lowestBlockNum (0 for fullnode), nodeType (0=FULL from config, 1=LITE), version (P2P protocol version, not network ID)
- NodeType enum from java-tron: FULL(0), LITE(1) - determined by config.network.node_type string
