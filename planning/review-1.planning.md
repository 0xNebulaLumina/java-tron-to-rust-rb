• I reviewed the planning docs and the current code. Here’s where it aligns and where it diverges.

Summary

- Structure and scope largely match the plan (proto generation, transport abstraction, config, initial sync engine).
- There’s a critical protocol mismatch: several MessageTypes numeric codes do not match java-tron, breaking interop.
- M3 sync wiring is partial; key request/response sends are TODOs.
- Docs have inconsistencies about milestone status.

What Matches

- Repo layout: Java in java-tron/, Rust in rust-tron/. Good.
- Protobuf: Built from java-tron sources via prost (build script points to java-tron/protocol/...). See rust-tron/crates/proto/build.rs:1.
- Envelope: “[type-byte][protobuf]” codec done, with configurable frame prefix (U32BE/U32LE/Varint). See rust-tron/crates/p2p-core/src/codec.rs:1.
- Transport abstraction: Transport trait + TCP “tron-compat” transport, PING/PONG, connection manager, seed bootstrap, DNS discovery stub. See rust-tron/crates/p2p-core/src/transport.rs:1 and rust-tron/
crates/p2p-tron-compat/src/tcp_transport.rs:1.
- ChainAdapter: Trait + in-memory impl for Phase 1. See rust-tron/crates/chain-adapter/src/trait_def.rs:1 and rust-tron/crates/chain-adapter/src/memory.rs:1.
- Sync Engine: Summary builder and handlers sketched (server/client sides). See rust-tron/crates/sync/src/handlers.rs:1, rust-tron/crates/sync/src/summary.rs:1, rust-tron/crates/sync/src/engine.rs:1.

Protocol Mismatches (Breaks Interop)

- MessageTypes numeric codes don’t match java-tron:
    - Rust maps ItemNotFound = 0x0a and FetchBlockHeaders = 0x0b, plus TrxInventory = 0x03, BlockInventory = 0x04, InventoryTrx = 0x05 (non-standard). See rust-tron/crates/proto/src/lib.rs:15–25,44–57.
    - Java codes are ITEM_NOT_FOUND = 0x10, FETCH_BLOCK_HEADERS = 0x11, BLOCK_INVENTORY = 0x12, TRX_INVENTORY = 0x13, and BLOCKHEADERS = 0x05. See java-tron/chainbase/src/main/java/org/tron/core/net/message/
    MessageTypes.java:28–36.
    - Java also includes PBFT_MSG = 0x34 and DISCOVER_FIND_PEER/PEERS; Rust uses DiscoverFindNode/Neighbors (names ok), but misses PBFT_MSG and adds PbftSrlMsg = 0x15 (not in this enum version). See rust-
    tron/crates/proto/src/lib.rs:27–41 vs java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java:46–54.
- Unknown message encoding fallback is unsafe: Message::Unknown re-encodes as P2pDisconnect due to message_type() fallback. See rust-tron/crates/p2p-core/src/message.rs:29–41,58–69. Unknown should not be re-
encoded or should preserve original type.

These conflict with planning/draft.todo.md section 4 (“Mirror MessageTypes numeric codes”), so this must be fixed before any interop.

Gaps vs TODO (Phase 1 expectations)

- SYNC flow wiring:
    - Engine logs “TODO: Send SYNC_BLOCK_CHAIN/FETCH_INV_DATA” but doesn’t send via transport yet. See rust-tron/crates/sync/src/engine.rs:172–176,274–281.
    - Node event loop doesn’t send responses produced by the sync engine. See rust-tron/crates/node/src/main.rs:72–104.
- HELLO exchange:
    - Outbound HELLO is sent on dial, but inbound HELLO handler never responds with our HELLO (plan wanted bidirectional exchange). See rust-tron/crates/p2p-tron-compat/src/handlers.rs:20–73.
- Discovery DNS:
    - Stub only (OK per plan), but acceptance for M2 noted as “framework in place” not full ENR parse. See rust-tron/crates/p2p-tron-compat/src/discovery.rs:1.
- Tests/validation:
    - No “golden vector” round‑trip tests against Java payloads; unit tests are present but not interop-grade.
- Documentation status mismatch:
    - README says M2 “In Progress” while IMPLEMENTATION_STATUS marks M2 “COMPLETED”. See rust-tron/README.md:96–101 vs rust-tron/IMPLEMENTATION_STATUS.md:204–232.

Verdict

- High-level architecture, code organization, and many M0–M2 pieces follow the plan.
- However, the incorrect MessageTypes mapping is a blocker for the plan’s day-one interop goal.
- M3 is not complete (as expected), and some M2 acceptance aspects (bidirectional HELLO, wire send paths, golden vectors) are not implemented.

Recommended Fixes (Priority)

- Correct MessageTypes to match java-tron exactly:
    - Update mappings in rust-tron/crates/proto/src/lib.rs:13–41,44–67 to reflect java codes from java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java:10–54.
    - Add missing codes (e.g., PBFT_MSG = 0x34) and remove non-existent ones for this version (PbftSrlMsg = 0x15 unless the target Java version defines it).
- Fix Message::Unknown handling to preserve original type on encode or prevent re-encode path. See rust-tron/crates/p2p-core/src/message.rs:58–69.
- Implement inbound HELLO response in handle_hello to complete the exchange. See rust-tron/crates/p2p-tron-compat/src/handlers.rs:20–73.
- Wire Transport::send in node event loop to actually send sync responses and add sends for SYNC/FETCH in SyncEngine. See rust-tron/crates/node/src/main.rs:72–104 and rust-tron/crates/sync/src/engine.rs:160–
220,270–281.
- Add golden-vector tests (Hello/Inventory/ChainInventory) generated in Java to validate exact byte parity.
- Reconcile docs: mark M2 consistently in README or adjust IMPLEMENTATION_STATUS.