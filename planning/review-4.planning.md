• Short answer: mostly yes at the architecture level; a few critical wiring gaps keep M2 from being truly “complete.”

Highlights that follow the draft plan

- Structure: Rust workspace under rust-tron/ with crates for proto, types, p2p-core, p2p-tron-compat, sync, chain-adapter, config, metrics, and node (rust-tron/Cargo.toml:1).
- Proto parity: prost-build compiles Tron .proto directly from java-tron/ (rust-tron/crates/proto/build.rs:1), and MessageType numeric codes match Java (rust-tron/crates/proto/src/lib.rs:14).
- Wire format: messages encode as [type-byte][protobuf] with length prefix handled by TronFrameCodec supporting Varint by default for Java interop (rust-tron/crates/p2p-core/src/codec.rs:1).
- Core P2P: transport trait, message codec, error→ReasonCode mapping, peer state/queues implemented (rust-tron/crates/p2p-core/src/transport.rs:1, rust-tron/crates/p2p-core/src/message.rs:1, rust-tron/crates/
p2p-core/src/error.rs:1, rust-tron/crates/p2p-core/src/peer.rs:1).
- Chain adapter: ChainAdapter mirrors TronNetDelegate; in-memory store provided (rust-tron/crates/chain-adapter/src/trait_def.rs:1, rust-tron/crates/chain-adapter/src/memory.rs:1).
- Sync engine: summary builder, handlers for SYNC_BLOCK_CHAIN / BLOCK_CHAIN_INVENTORY / FETCH_INV_DATA / BLOCK, periodic loop and fetch/backoff windows (rust-tron/crates/sync/src/summary.rs:1, rust-tron/
crates/sync/src/handlers.rs:1, rust-tron/crates/sync/src/engine.rs:1).
- Seeds + optional DNS: seed bootstrap implemented; DNS discovery stubbed (optional per plan) (rust-tron/crates/p2p-tron-compat/src/discovery.rs:1).
- Node wiring: config defaults to mainnet, runs transport, routes messages to SyncEngine, creates genesis, sets NodeIdentity (rust-tron/crates/node/src/main.rs:1).

Gaps/mismatches vs draft.todo.md and draft.planning.md

- Handshake/PING-PONG handling not actually wired in transport:
    - There is a proper message handler that replies to HELLO and PING with PONG (rust-tron/crates/p2p-tron-compat/src/handlers.rs:1), and a transport helper intended to invoke it (rust-tron/crates/p2p-tron-
    compat/src/tcp_transport.rs:84).
    - But listen() and connection accept/dial paths forward raw ConnectionEvents straight to TransportEvent without invoking handle_connection_event, so HELLO/PING are never auto-handled, and PONG isn’t sent
    back (rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs:181, rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs:274).
    - Result: M2’s “HELLO exchange; PING/PONG” is not functionally complete despite code existing. This is the biggest interop blocker.
- M2 acceptance claims “Successful HELLO with java-tron; stable ping/pong”; the current wiring likely won’t complete a handshake with a java-tron peer for inbound connections and won’t respond to inbound
PING.
- Hello message fields are mostly set, but some optional fields from Tron.proto aren’t populated (e.g., lowestBlockNum, nodeType) (rust-tron/crates/p2p-tron-compat/src/handlers.rs:114). Plan allowed
discretion, but tracking lowestBlockNum helps parity.
- Discovery: DNS tree is stubbed only (acceptable per draft as optional), but the draft.todo “Seeds/DNS ✓ COMPLETED” overstates readiness; seeds work, DNS is non-functional placeholder (rust-tron/crates/p2p-
tron-compat/src/discovery.rs:88).
- Metrics: Collector exists, but Prometheus export isn’t wired; marked for M4 in the plan, so this is fine but the README says “Prometheus metrics” in scope later (rust-tron/crates/metrics/src/lib.rs:1).

Status vs draft.todo.md milestones

- M0: Workspace + Proto — implemented and consistent.
- M1: Codec + Core Messages — implemented; round-trip and type-code tests exist; “golden vectors” from Java aren’t present, but internal tests cover encode/decode (rust-tron/crates/p2p-core/src/
message.rs:129).
- M2: Tron‑compat transport — partially implemented. TCP, frame codec (Varint), seeds, ping loop exist, but the critical event path that auto-handles HELLO/PING isn’t connected, so interop is not reliable
yet.
- M3: Sync Engine — core pieces present and integrated; fetch windowing, request scheduling, handlers, and processing loop exist. Final validation and live interop not proven (as expected at “in progress”).

What to fix to align fully

- Wire handle_connection_event into both inbound and outbound connection event paths so HELLO/PING/PONG/Disconnect are handled in transport before surfacing to the node:
    - Replace direct forwarding in the spawned event forwarders with calls to self.handle_connection_event(event) or route through it before emitting TransportEvent::Message (rust-tron/crates/p2p-tron-compat/
    src/tcp_transport.rs:181, rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs:274).
- After wiring, verify inbound PING gets a PONG and inbound HELLO gets our HELLO.
- Optionally add lowestBlockNum/nodeType in Hello for closer parity (rust-tron/crates/p2p-tron-compat/src/handlers.rs:114).
- Adjust README and IMPLEMENTATION_STATUS to reflect that M2 interop is pending until the above wiring is completed and tested against a java-tron node.

Bottom line

- The repo structure and most components closely follow the planning and draft.todo documents. M0 and M1 match; M2 is close but not actually complete due to the handshake/keepalive handler not being invoked.
M3 is in motion and roughly matches the plan. If you want, I can patch the transport event wiring so HELLO/PING are handled at the transport level and update IMPLEMENTATION_STATUS accordingly.