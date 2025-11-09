Title: Rust Tron P2P (java-tron interop) — Review 3 Plan and Detailed TODOs

Status: review-3 (plan only; no implementation changes in this revision)
Target OS: Ubuntu
Interop: Day‑one compatibility with existing java‑tron nodes

---

1) Scope & Goals (Phase 1)
- Deliver a Rust node that can handshake and sync blocks from java‑tron peers using the java‑tron wire protocol.
- Required messages: P2P_HELLO, P2P_PING/PONG, SYNC_BLOCK_CHAIN, BLOCK_CHAIN_INVENTORY, FETCH_INV_DATA, BLOCK.
- Parse but do not serve yet: INVENTORY, TRX, DISCOVER_*
- Strict ReasonCode mapping for disconnects.
- Keep `java-tron/` intact; Rust workspace in `rust-tron/`.

Non‑Goals (Phase 1)
- Full validation, PBFT participation, tx gossip/advertisement, EVM execution.
- libp2p transport (can be later behind the same Transport trait).

Acceptance (Phase 1 end)
- Connects to at least one java‑tron seed, two‑way HELLO succeeds, PING/PONG stable.
- SYNC_BLOCK_CHAIN → BLOCK_CHAIN_INVENTORY → FETCH_INV_DATA → BLOCK completes, chain head advances.
- Wire compatibility verified: type‑byte + protobuf; MessageTypes match; frame codec interoperates.

---

2) Current State Assessment (delta vs Review‑2)
- Repo layout, prost proto generation, MessageTypes parity, message codec, and Transport trait align with plan.
- Tron‑compat TCP transport exists; discovery scaffolding present; sync engine/handlers implemented; in‑memory ChainAdapter present; metrics/logging present.
- Gaps to close now (Phase 1 correctness/interoperability):
  - HELLO response uses placeholder IDs in inbound flow; should use ChainAdapter’s genesis/solid/head and persistent node_id.
  - Default frame codec is U32BE; java‑tron uses varint. Must default to varint or auto‑detect; document.
  - Rate limiting/backpressure not enforced in connection loops.
  - DNS discovery is placeholder; keep optional, document; static seeds required.
  - No RocksDB adapter yet (acceptable to defer), but document Phase 1 storage stance.
  - Event wiring in TcpTransport has duplicate/simplified NewConnection forwarding; clarify semantics.

---

3) Decisions (Review‑3)
- Transport framing: Default to varint to match java‑tron; keep U32BE/LE for testing fallback. Consider auto‑detect later.
- HELLO identity/state: Populate from NodeIdentity + ChainAdapter in both directions (inbound replies and outbound dials).
- Discovery: Static seeds are required; DNS tree is optional/experimental with a clear config gate and documentation.
- Robustness: Enforce per‑peer rate limiting and backpressure in TcpTransport send/recv loops with config‑driven limits.
- Storage: Phase 1 uses MemoryChainAdapter; RocksDB adapter is Phase 1.5/Phase 2.
- Tests: Add golden‑vector frame/message tests and local loopback integration tests; interop runbook outside CI.

---

4) Detailed TODOs by Component

4.1 Protos (`rust-tron/crates/proto`)
- [x] Generate prost structs from `java-tron/protocol/src/main/protos` (Tron.proto, Discover.proto, TronInventoryItems.proto).
- [x] MessageTypes parity enum with exact numeric codes and tests.
- [ ] Add a small script/docs to re‑generate protos when java‑tron updates (path, protoc note, troubleshooting).
- [ ] Golden‑vector tests for known Hello/Inventory/ChainInventory round‑trip (serialize/deserialize same bytes).

4.2 Types (`rust-tron/crates/types`)
- [x] Hash/BlockId/PeerId utilities.
- [ ] Add helpers to convert to/from proto BlockId for ChainInventory/Hello.
- [ ] Add debug formatting helpers for BlockId short prefixes for logs.

4.3 P2P Core (`rust-tron/crates/p2p-core`)
- [x] `Message` enum + encode/decode (type‑byte + protobuf) including Unknown passthrough.
- [x] Frame codec with U32BE/U32LE/Varint variants.
- [x] Transport trait abstraction.
- [x] NodeIdentity persistence (random 32‑byte id).
- [ ] Default codec in config to Varint and document interop rationale.
- [ ] Add codec golden tests for varint framing (multi‑byte lengths, partial frames, max size).
- [ ] Add Unknown passthrough test with arbitrary type‑byte preserved.

4.4 Tron‑Compat Transport (`rust-tron/crates/p2p-tron-compat`)
- Handshake
  - [ ] Inbound HELLO reply must use real ChainAdapter genesis/solid/head + NodeIdentity.node_id in Hello.from.node_id.
  - [ ] Outbound dial already sends HELLO; ensure it uses ChainAdapter provided IDs in all flows (seeds + manual dial).
- Liveness
  - [x] Periodic PING with latency accounting on PONG.
  - [ ] Enforce connection timeout using last activity (ping/pong or message).
- Rate limiting & backpressure
  - [ ] Enforce RateLimiter on incoming message handling (drop/queue with metrics when exceeded).
  - [ ] Enforce BackpressureController on outgoing channel (apply backpressure, metrics on threshold crossings).
  - [ ] Drop TRX inventory/messages when backpressured (Phase 1) to prioritize block sync.
- Events & state
  - [ ] Ensure exactly one NewConnection event per connection; avoid duplicate placeholder forwards.
  - [ ] Peer state transitions: Idle → Handshaking → Synced/SyncingBlocks/Disconnected; record timestamps.
- Discovery
  - [ ] Clarify DNS discovery as optional; leave stub but add config gate + logs.
  - [ ] Document seed format and resolution rules; improve error messages.
- Tests
  - [ ] Loopback integration: listener + dial, HELLO exchange, PING/PONG, a small message round‑trip.
  - [ ] Rate limit/backpressure behavior unit tests.

4.5 Sync (`rust-tron/crates/sync`)
- Summary & inventory
  - [x] Summary builder with exponential backoff to genesis.
  - [ ] Ensure ordering and dedupe; head first, then decreasing; always include genesis.
  - [ ] Validate peer inventories: empty checks, basic sanity on remain_num.
- Engine
  - [x] Periodic sync loop with trigger_sync, fetch_blocks, process_received_blocks.
  - [ ] ITEM_NOT_FOUND handling: re‑queue or decrement failure counts with retry policy.
  - [ ] Tighten retry/backoff logs; surface metrics.
  - [ ] Configurable window sizes per peer (requested/in‑flight) sourced from SyncConfig.
- Handlers
  - [x] SYNC_BLOCK_CHAIN, BLOCK_CHAIN_INVENTORY, FETCH_INV_DATA, BLOCK handlers exist.
  - [ ] Confirm BLOCK applies only once and updates per‑peer queues correctly (received removes requested; metrics reset).
- Tests
  - [ ] Unit tests for summary ordering, determine_blocks_to_fetch respecting limits.
  - [ ] Simulated fork inventory where no common block found → correct behavior/logs.

4.6 Chain Adapter (`rust-tron/crates/chain-adapter`)
- [x] Trait mirroring TronNetDelegate essentials.
- [x] In‑memory implementation for Phase 1.
- [ ] RocksDB‑backed header/body store (Phase 1.5):
  - [ ] Store by BlockId, by number; maintain head/solid; compute BlockId = sha256(header raw).
  - [ ] Minimal validation: header structure, timestamp monotonicity; signature verification later.
  - [ ] Migration path from memory to RocksDB; config flag.

4.7 Config (`rust-tron/crates/config`)
- [x] Config structs and defaults.
- [ ] Default `frame_codec = "Varint"` for interop with java‑tron; document how to override.
- [ ] Document seed_nodes format and DNS tree limits; add example config with multiple seeds.
- [ ] Add CLI/env overrides in node (Phase 1 QoL).

4.8 Metrics (`rust-tron/crates/metrics`)
- [x] Metrics collector and logging.
- [ ] Add Prometheus HTTP exporter (Phase 1.5) with p2p/sync/block metrics.
- [ ] Add periodic summary logs for key metrics at INFO.

4.9 Node (`rust-tron/crates/node`)
- [x] Wiring of config + identity + transport + sync + event loop.
- [ ] Pass ChainAdapter and NodeIdentity context into transport/message handler to populate HELLO in inbound path.
- [ ] CLI flags: `--config`, `--log-format json|text`, `--varint|--u32be|--u32le` override.
- [ ] Graceful shutdown improvements: disconnect peers with ReasonCode::Requested.

---

5) Interop Plan & Tests
- Defaults: varint frame codec; java MessageTypes exact mapping; same protos.
- Seed a known java‑tron node; observe HELLO/versions; compare fields.
- Message round‑trip sanity: send SYNC_BLOCK_CHAIN, receive BLOCK_CHAIN_INVENTORY, issue FETCH_INV_DATA, receive BLOCK.
- Packet capture (optional) to confirm frame prefix and message layout.
- Runbook (manual): prepare seeds; set `RUST_LOG=tron=debug`, confirm logs for HELLO and first BLOCK; verify head advances.

---

6) Risks & Mitigations
- Framing mismatch: Default to varint; provide config toggle; add capture‑based validation.
- Validation gaps: Accept minimal blocks now; do not advertise TRX; add strict validation in Phase 2.
- Discovery reliability: Depend on seeds; DNS optional; document fallbacks.
- Abuse/rate spikes: Enforce rate limiter/backpressure; drop TRX when pressured; disconnect on repeated protocol errors.

---

7) Timeline (indicative)
- Week 1: Transport corrections (HELLO state, varint default), rate/backpressure wiring, tests.
- Week 2: Sync polishing (ITEM_NOT_FOUND, retries/windows), metrics surfacing; loopback integ tests.
- Week 3: Interop dry‑run against java‑tron; adjust framing/fields as needed; write runbook.
- Week 4: Optional RocksDB adapter + Prometheus exporter (Phase 1.5) if time permits.

---

8) Definition of Done (Phase 1)
- Uses varint framing by default; successful HELLO/PING/PONG with java‑tron.
- Sync flow completes and advances head with at least one java‑tron peer.
- Inbound HELLO replies include real ChainAdapter genesis/solid/head and NodeIdentity.
- Rate limiting/backpressure enforced; no unbounded queues.
- Clear logs and basic metrics; loopback integ tests pass; interop runbook documented.

---

9) Out of Scope (tracked for Phase 2+)
- Full signature/consensus validation; PBFT participation; tx gossip/advertisement.
- libp2p transport; DNS tree full implementation; rich peer management (bans, scoring).

