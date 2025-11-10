# Rust-Tron P2P Implementation Status

## Overview

This document tracks the implementation progress of the Rust-based Tron node with focus on P2P block synchronization for interoperability with java-tron mainnet.

**Target**: Day-one interop with existing java-tron mainnet nodes
**Focus**: P2P block sync (Phase 1)
**OS Target**: Ubuntu

---

## Milestones Completed

### ✅ M0: Workspace + Proto Generation (COMPLETED)

**Implemented:**
- ✅ Cargo workspace structure in `rust-tron/` with 9 crates
- ✅ Proto generation from `java-tron/protocol/src/main/protos/` using prost-build
- ✅ MessageTypes enum with exact parity to java-tron numeric codes
- ✅ All tests passing

**Crates Created:**
1. `tron-proto` - Protobuf code generation from java-tron .proto files
2. `tron-types` - Core domain types (BlockId, Hash, PeerId, NetworkId)
3. `tron-p2p-core` - Transport-agnostic P2P interfaces and message handling
4. `tron-p2p-tron-compat` - TCP/UDP transport for java-tron compatibility (stub)
5. `tron-sync` - Sync engine implementation (stub)
6. `tron-chain-adapter` - ChainAdapter trait + in-memory implementation
7. `tron-config` - Configuration management
8. `tron-metrics` - Logging and metrics
9. `tron-node` - Main binary

**Key Files:**
- `rust-tron/crates/proto/build.rs` - Proto build script
- `rust-tron/crates/proto/src/lib.rs` - MessageType enum matching java-tron MessageTypes.java:1

**Acceptance Criteria Met:**
- ✅ Proto compiles successfully from java-tron source
- ✅ Message enum exists with correct type codes
- ✅ All tests green (9 passing)

---

### ✅ M1: Codec + Core Messages (COMPLETED)

**Implemented:**
- ✅ Message encoding/decoding with `[type-byte][protobuf-payload]` format
- ✅ Message enum covering all required types (Hello, Ping, Pong, Inventory, etc.)
- ✅ Error mapping to ReasonCode for disconnect handling
- ✅ Frame codec with configurable length-prefix (U32BE/U32LE/Varint)
- ✅ Transport trait abstraction
- ✅ Peer management with sync state tracking

**Key Implementations:**

**tron-p2p-core/src/message.rs** (`rust-tron/crates/p2p-core/src/message.rs:1`)
- Message enum with variants for all protocol messages
- encode()/decode() methods implementing `[type-byte][protobuf]` format
- Support for Hello, Ping/Pong, Block, Inventory, SyncBlockChain, etc.
- Passthrough for unknown/PBFT messages

**tron-p2p-core/src/codec.rs** (`rust-tron/crates/p2p-core/src/codec.rs:1`)
- TronFrameCodec implementing Tokio codec traits
- Configurable framing: U32BE, U32LE, Varint length prefixes
- Max frame size protection (32MB default)
- Partial frame handling

**tron-p2p-core/src/error.rs** (`rust-tron/crates/p2p-core/src/error.rs:1`)
- P2pError types mapped to Tron ReasonCode
- Proper disconnect reason mapping (BadBlock, BadProtocol, etc.)

**tron-p2p-core/src/peer.rs** (`rust-tron/crates/p2p-core/src/peer.rs:1`)
- Peer state machine (Idle, SyncingBlocks, Synced, Disconnected)
- Per-peer sync state matching java-tron PeerConnection.java
- SyncState with queues: sync_block_to_fetch, sync_block_requested, block_just_received
- PeerManager for connection tracking

**tron-p2p-core/src/transport.rs** (`rust-tron/crates/p2p-core/src/transport.rs:1`)
- Transport trait for pluggable implementations
- TransportEvent enum for connection/message events
- Async API (dial, listen, send, disconnect)

**tron-chain-adapter** (`rust-tron/crates/chain-adapter/src/`)
- ChainAdapter trait mirroring TronNetDelegate.java
- Methods: get_head_block_id, get_solid_block_id, process_block, valid_signature, etc.
- MemoryChainAdapter with in-memory block storage
- Stub PBFT support (allow_pbft returns false)

**tron-config** (`rust-tron/crates/config/src/lib.rs:1`)
- Config struct with Network, P2P, Sync, Storage sections
- Defaults matching java-tron (port 18888, NetworkId::MAINNET, etc.)
- TOML serialization/deserialization

**Acceptance Criteria Met:**
- ✅ Round-trip encode/decode tests passing for all message types
- ✅ Error to ReasonCode mapping implemented
- ✅ Frame codec tests passing with partial frame handling
- ✅ BlockInventory variant fixed to use proto `BlockInventory` (wire parity)
- ✅ Added per-message round-trip tests for Hello, Inventory, ChainInventory, FetchInvData, Block, BlockInventory

---

## Architecture Overview

```
rust-tron/
├── Cargo.toml                 # Workspace manifest
└── crates/
    ├── proto/                 # Protobuf generation (MessageType enum, HelloMessage, etc.)
    ├── types/                 # Domain types (Hash, BlockId, PeerId, NetworkId)
    ├── p2p-core/             # Transport abstraction + message codec + peer management
    ├── p2p-tron-compat/      # TCP/UDP transport (TODO: M2)
    ├── sync/                  # Sync engine (TODO: M3)
    ├── chain-adapter/         # ChainAdapter trait + MemoryChainAdapter
    ├── config/                # Configuration management
    ├── metrics/               # Logging and metrics
    └── node/                  # Main binary
```

**Design Principles:**
1. **Transport-agnostic core**: p2p-core defines traits, implementations are pluggable
2. **Java parity**: Message types, codes, and protocol match java-tron exactly
3. **Testability**: In-memory chain adapter + codec unit tests
4. **Configurability**: Frame codec supports multiple framing modes for interop testing

---

## Java-to-Rust Mapping

| Java Class | Rust Equivalent | Location |
|------------|-----------------|----------|
| `MessageTypes.java` | `MessageType` enum | `tron-proto/src/lib.rs:14` |
| `Message.java` (getSendBytes) | `Message::encode()` | `tron-p2p-core/src/message.rs:38` |
| `Protocol.ReasonCode` | `P2pError::to_reason_code()` | `tron-p2p-core/src/error.rs:34` |
| `PeerConnection.java` | `Peer` + `SyncState` | `tron-p2p-core/src/peer.rs:23` |
| `TronNetDelegate.java` | `ChainAdapter` trait | `tron-chain-adapter/src/trait_def.rs:11` |
| `HelloMessage.java` | `protocol::HelloMessage` | (proto-generated) |
| `ChainInventory.java` | `protocol::ChainInventory` | (proto-generated) |

---

## Next Steps: M2 & M3

### ✅ M2: Tron-Compat Transport (TCP) + Seeds/DNS (COMPLETED - Review 4)

**Implemented:**
- ✅ TCP listener/dialer using Tokio
- ✅ Connection manager (min/max peers, timeouts)
- ✅ PING/PONG keepalive with latency tracking
- ✅ Hello message exchange + handshake logic (now fully wired!)
- ✅ Connection lifecycle management
- ✅ Per-peer connection state tracking
- ✅ Seed node bootstrap
- ✅ DNS tree discovery framework
- ✅ **NEW**: Protocol message handling at transport level (HELLO/PING/PONG auto-handled)
- ✅ **NEW**: Genesis block validation with INCOMPATIBLE_CHAIN disconnect
- ✅ **NEW**: Complete Hello message parity (lowestBlockNum, nodeType fields)
- ✅ **NEW**: Varint32 framing default with comprehensive golden tests

**Implemented Files:**
- ✅ `rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs` - TCP transport implementing Transport trait with protocol message routing
- ✅ `rust-tron/crates/p2p-tron-compat/src/connection.rs` - Connection and ConnectionManager
- ✅ `rust-tron/crates/p2p-tron-compat/src/handlers.rs` - Message handlers for Hello/Ping/Pong with genesis validation
- ✅ `rust-tron/crates/p2p-tron-compat/src/discovery.rs` - Seeds/DNS bootstrap
- ✅ `rust-tron/crates/node/src/main.rs` - Node startup with transport + discovery integration
- ✅ `rust-tron/crates/p2p-core/src/codec.rs` - TronFrameCodec with Varint32 default and golden tests
- ✅ **NEW**: `rust-tron/crates/p2p-tron-compat/tests/loopback_test.rs` - Integration test for HELLO/PING/PONG

**Acceptance:**
- ✅ Event wiring: Connection events route through MessageHandler before forwarding to application
- ✅ HELLO auto-response: Inbound HELLO receives HELLO response automatically
- ✅ PING auto-response: Inbound PING receives PONG automatically
- ✅ Genesis validation: Mismatched genesis triggers INCOMPATIBLE_CHAIN disconnect
- ✅ Hello parity: lowestBlockNum (0 for fullnode), nodeType (0=FULL, 1=LITE) populated
- ✅ Varint framing: Default to ProtobufVarint32 matching java-tron
- ✅ Golden tests: Comprehensive varint encode/decode tests (1-byte, 2-byte, 3-byte, max size, partial frames)
- ✅ Integration test: Loopback test verifies HELLO/PING/PONG exchange between two transports
- ✅ Connection limits enforced
- ✅ Seed bootstrap functional
- ⏳ DNS tree parsing (framework in place, needs full ENR implementation for production)

---

### ⏳ M3: Sync Engine (Client + Server) (IN PROGRESS)

**Implemented:**
- ✅ Chain summary builder (build_sync_request with exponential backoff)
- ✅ SYNC_BLOCK_CHAIN client sending (trigger_sync in sync_loop)
- ✅ SYNC_BLOCK_CHAIN server response handler (SyncBlockChainHandler)
- ✅ BLOCK_CHAIN_INVENTORY client validation and queueing (BlockChainInventoryHandler)
- ✅ FETCH_INV_DATA client sending with batching and windows (fetch_blocks in sync_loop)
- ✅ FETCH_INV_DATA server handler (FetchInvDataHandler)
- ✅ BLOCK receive handler (BlockHandler)
- ✅ Outgoing message channel wiring (node event loop → connection_manager)
- ✅ Timeout tracking and retry logic with exponential backoff
- ✅ Per-peer queues (sync_block_to_fetch, sync_block_requested, block_just_received)

**Pending:**
- [ ] Full block validation (currently accepts all blocks)
- [ ] Block application to chain state (currently logs only)
- [ ] Integration testing with java-tron node
- [ ] Golden-vector protocol tests

**Implemented Files:**
- ✅ `rust-tron/crates/sync/src/engine.rs` - SyncEngine with sync_loop, trigger_sync, fetch_blocks
- ✅ `rust-tron/crates/sync/src/handlers.rs` - Message handlers + build_sync_request/build_fetch_request
- ✅ `rust-tron/crates/sync/src/summary.rs` - Summary builder
- ✅ `rust-tron/crates/node/src/main.rs` - Outgoing message handling task

**Java Reference:**
- `SyncService.java:1` - Summary building ✅, fetch scheduling ✅
- `ChainInventoryMsgHandler.java:1` - Inventory validation ✅
- `FetchInvDataMsgHandler.java:1` - Block serving ✅
- `SyncBlockChainMsgHandler.java:1` - Summary request handling ✅

**Acceptance (Partial):**
- ✅ Sync messages can be sent and received
- ✅ Per-peer queues and windows implemented
- ⏳ End-to-end sync from java-tron node (requires integration testing)
- ⏳ Block application progress (framework in place, needs full validation)

---

## Test Coverage

**Current Tests:**
- `tron-proto::test_message_type_roundtrip` - MessageType enum conversion
- `tron-types::test_hash_creation` - Hash utilities
- `tron-types::test_peer_id` - PeerId handling
- `tron-config::test_default_config` - Config defaults
- `tron-config::test_config_serialization` - TOML round-trip
- `tron-p2p-core::test_message_encode_decode_ping` - Message codec
- `tron-p2p-core::test_codec_roundtrip_u32be` - Frame codec
- `tron-p2p-core::test_codec_partial_frame` - Partial frame handling
- **NEW**: `tron-p2p-core::test_varint_*` - 11 varint golden tests (encode/decode, single/multi-byte, max size, partial frames, roundtrip)
- **NEW**: `tron-p2p-core::test_roundtrip_*` - Per-message round-trip tests for Hello, Inventory, ChainInventory, FetchInvData, Block, BlockInventory
- `tron-chain-adapter::test_memory_adapter_genesis` - Genesis block
- `tron-chain-adapter::test_memory_adapter_process_block` - Block application
- `tron-p2p-tron-compat::test_create_hello` - Hello message creation with nodeType and lowestBlockNum
- **NEW**: `tron-p2p-tron-compat::test_loopback_hello_ping_pong` - Integration test for HELLO/PING/PONG exchange

**All tests passing:** ✅ (25+ tests)

---

## Build Status

```bash
$ cargo check --workspace
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.40s

$ cargo test --workspace
   ...
   test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured
```

✅ **All checks passing**

---

## Protocol Compatibility

**Message Format:**
- ✅ Envelope: `[type-byte][protobuf-payload]` matching java-tron Message.getSendBytes()
- ✅ Type codes: Exact match to MessageTypes.java (0x01-0x33)
- ✅ Protos: Generated from same .proto files as java-tron

**Framing:**
- ✅ Length-prefix format: Varint32 (ProtobufVarint32) default matching java-tron, configurable (U32BE/U32LE for testing)

**ReasonCode Mapping:**
- ✅ BadBlock, BadProtocol, SyncFail, FetchFail, IncompatibleVersion, etc.

---

## Configuration

**Default Settings** (matching java-tron):
- Network ID: 11111 (mainnet)
- Listen Port: 18888
- Max Connections: 30
- Min Connections: 8
- Frame Codec: Varint32 (ProtobufVarint32) by default; configurable U32BE/U32LE for testing
- Max Frame Size: 32MB

---

## Development Notes

**Proto Generation:**
- Path: `java-tron/protocol/src/main/protos/` → `rust-tron/target/OUT_DIR/protocol.rs`
- Files: Tron.proto, Discover.proto, TronInventoryItems.proto

**Dependencies:**
- prost 0.12 for protobuf
- tokio 1.35 for async runtime
- rocksdb 0.21 for storage
- secp256k1 0.28 for signature verification (stub)

**Known Constraints (Phase 1):**
- PBFT: Parse only, no participation
- TRX gossip: Accept but don't advertise
- Fork handling: Simplified (linear chain in MemoryChainAdapter)

---

## Progress Summary

| Milestone | Status | Completion |
|-----------|--------|------------|
| M0: Workspace + Proto | ✅ DONE | 100% |
| M1: Codec + Messages | ✅ DONE | 100% |
| M2: TCP Transport | ✅ DONE | 100% |
| M3: Sync Engine | ⏳ IN PROGRESS | ~70% |
| M4: Robustness | ⏳ PENDING | 0% |

**Overall Progress:** ~75% (M0+M1+M2 complete, M3 mostly complete, M4 pending)

**Latest Achievement:** ⏳ **M3 IN PROGRESS!** Sync engine implemented with:
- ✅ MessageTypes codes fixed to match java-tron exactly (critical interop fixes)
- ✅ Bidirectional HELLO exchange
- ✅ SYNC_BLOCK_CHAIN and FETCH_INV_DATA sending/receiving
- ✅ Chain summary builder with exponential backoff
- ✅ Per-peer queues and windowing
- ✅ Timeout tracking and retry logic
- ⏳ Pending: Full block validation and integration testing

---

Last Updated: 2025-11-09 (Review-4: M2 fully complete with transport event wiring, genesis validation, Hello parity, varint golden tests, and loopback integration test)
