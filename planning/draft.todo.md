Title: Rust Tron P2P (java-tron interop) — Detailed Plan and TODOs

Status: draft
Target OS: Ubuntu (runtime + CI)
Interop: Day-one compatibility with existing java-tron nodes

---

1) Scope & Goals
- Deliver a Rust node that can handshake and fully sync blocks from java-tron mainnet peers using the java-tron wire protocol.
- Phase 1 endpoints/messages: P2P_HELLO, P2P_PING/PONG, SYNC_BLOCK_CHAIN, BLOCK_CHAIN_INVENTORY, FETCH_INV_DATA, BLOCK, INVENTORY (parse), TRX (parse but do not serve), Disconnect (ReasonCode mapping).
- Postpone: PBFT data sending, TRX gossip advertisement (we can accept inbound but won’t advertise/send), libp2p backend.
- Keep java code under `java-tron/`; place Rust workspace under `rust-tron/`.

Non-goals (Phase 1)
- Smart contract execution (revm integration) — later phase.
- Mempool and tx propagation — limited to parsing and safe ignoring.
- Consensus participation and PBFT — parse only, no participation.

---

2) Ground Rules / Constraints
- Match java-tron wire format: single type byte + protobuf payload (from `java-tron/protocol/src/main/protos/core/Tron.proto`).
- Mirror `MessageTypes` numeric codes from `java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java`.
- Use prost/prost-build to generate proto types exactly from the same .proto files.
- Use static seeds + DNS tree initially. DISCOVER_* messages optional for later.
- Strict disconnect reasons per `Protocol.ReasonCode`.

---

3) Architecture Overview (Rust)
- `rust-tron/` (workspace)
  - `crates/proto`: prost-build from java-tron .proto files; re-export core types (HelloMessage, Inventory, ChainInventory, Block, Transaction, ReasonCode, etc.).
  - `crates/types`: domain newtypes (BlockId, Hash, PeerId), conversions to/from proto.
  - `crates/p2p-core`: transport-agnostic traits, message codec, handler registry, peer events.
  - `crates/p2p-tron-compat`: TCP (and later UDP) transport compatible with java-tron framing; seed dialing and DNS bootstrap.
  - `crates/sync`: sync engine/state machines mirroring java logic; per-peer queues, scheduling, validation/apply loop.
  - `crates/chain-adapter`: TronNetDelegate-like trait + initial storage impl (file/RocksDB) to store headers/bodies and expose chain queries.
  - `crates/config`: config schema, load from file/env (ports, seeds, network id, limits).
  - `crates/metrics`: tracing + Prometheus exporter; categories similar to java logs.
  - `crates/node`: binary that wires config + transport + sync + adapter; systemd friendly.

Key traits
- Transport: `dial`, `listen`, `send(peer, bytes)`, `request_response(peer, req) -> resp`, `incoming() -> stream of frames`.
- Codec: `encode(message) -> bytes`, `decode(bytes) -> message`, mapping to `[type byte][protobuf payload]`.
- ChainAdapter (TronNetDelegate eqv.): access to head/solid/genesis IDs, block time, contains checks, block fetch by number, process/validate block, PBFT accessors (stub), unsolidified checks.
- SyncEngine: `on_connect`, `on_message`, `tick` loops; summary/inventory/fetch handling; apply blocks.

---

4) Protocol & Message Mapping (Parity)
- Envelope: prepend 1-byte MessageTypes code to protobuf payload (Hello/Inventory/ChainInventory/etc.).
- MessageTypes: mirror exact codes from Java (FIRST..LAST, e.g., P2P_HELLO 0x20, P2P_PING 0x22, P2P_PONG 0x23, INVENTORY 0x06, FETCH_INV_DATA 0x07, SYNC_BLOCK_CHAIN 0x08, BLOCK_CHAIN_INVENTORY 0x09, PBFT_COMMIT_MSG 0x14, etc.).
- Protobuf: build Rust types from `java-tron/protocol/src/main/protos/core/Tron.proto` (HelloMessage at ~614, ReasonCode at ~590, Inventory and ChainInventory definitions present in same file).
- Disconnect mapping: map internal errors to `Protocol.ReasonCode` consistent with java (BAD_BLOCK, BAD_PROTOCOL, SYNC_FAIL, FETCH_FAIL, NO_SUCH_MESSAGE, etc.).

TODOs
- [x] Extract MessageTypes mapping from Java and codify a Rust enum (with explicit numeric values) and conversions.
- [x] Generate prost structs for Tron.proto; verify byte-for-byte compatibility with known java-tron payloads.
- [x] Define Rust `Message` enum covering required types + a raw passthrough for unknown/pbft.

---

5) Transport (Tron‑Compat TCP)
Framing
- Implement a configurable length-delimited frame for TCP: `[len-prefix][type][payload]`.
- Validate against java-tron’s actual frame encoder. If unclear, packet-capture interop testing to confirm prefix size/endianness/varint.

Connection lifecycle
- Outbound dials to seeds; inbound accepts; both pass through handshake step.
- Timeouts, liveness via PING/PONG; track last interaction.

TODOs
- [ ] Implement TCP listener/dialer with Tokio; bounded queues; backpressure.
- [ ] Implement frame codec; support multiple length-prefix modes (u32 LE/BE, varint) via config to ensure interop.
- [ ] Round-trip tests: encode/decode frames with golden vectors.
- [ ] Connection manager: min/max peers, per-IP caps, disconnect/ban windows.

---

6) Discovery
- Phase 1: static seeds + DNS tree URLs (like `TronNetService.updateConfig`). Persist good peers (sqlite/json) for warm start.
- Phase 2: DISCOVER_* message support (0x30–0x33) to improve peer coverage.

TODOs
- [ ] Config schema for `seed_nodes`, `dns_tree_urls`, `max_connections`, `min_connections`, `min_active_connections`.
- [ ] Implement DNS tree fetch & parse (match java behavior) and add to bootstrap set.
- [ ] Persist active/trust nodes; reload on boot.
- [ ] (Later) DISCOVER_* message handlers.

---

7) Sync Engine (Parity with Java)
Flow (high level)
- Handshake: exchange Hello; decide sync direction.
- Request chain summary: build sparse summary (fork-aware) and send SYNC_BLOCK_CHAIN.
- Receive BLOCK_CHAIN_INVENTORY: validate, update queues, either fetch now or request next summary.
- Fetch blocks: send FETCH_INV_DATA for queued IDs per peer with caps/windowing.
- Receive BLOCKs: enqueue, order-respecting handler applies blocks after validation.

Key logic mirrors
- Summary generation & fork handling (port from `SyncService.getBlockChainSummary`).
- Lost block IDs calculation (`SyncBlockChainMsgHandler.getLostBlockIds`).
- Validation gates and batch sizing (`ChainInventoryMsgHandler.check`).
- Fetch scheduling and request dedupe (`SyncService.startFetchSyncBlock`).
- Ordered application + peer progress update (`SyncService.handleSyncBlock`).

TODOs
- [ ] Implement per-peer state struct: tron state, queues, requested maps, lastSyncBlockId, remainNum, blockBothHave, etc.
- [ ] Implement summary builder using ChainAdapter (`getHeadBlockId`, `getKhaosDbHeadBlockId`, `getBlockIdByNum`, fork hashes).
- [ ] Implement handlers: SYNC_BLOCK_CHAIN, BLOCK_CHAIN_INVENTORY, FETCH_INV_DATA, BLOCK.
- [ ] Implement timers/schedulers for fetch and handle loops.
- [ ] Implement reasoned disconnects on validation failures.

---

8) Chain Adapter & Storage
- ChainAdapter trait (TronNetDelegate-like):
  - `get_head_block_id()`, `get_solid_block_id()`, `get_genesis_block_id()`
  - `contain_block(block_id)`, `contain_block_in_main_chain(block_id)`
  - `get_block_id_by_num(num)`, `get_block_time(block_id)`
  - `process_block(block, is_sync)` with basic validation hooks
  - `valid_signature(block)`
  - `allow_pbft()`, `get_pbft_commit_data(num)`, `get_srl_commit_data(epoch)` (stubs)
  - `is_block_unsolidified()`
- Storage: initial RocksDB/file-based store for headers/bodies; minimal fork DB to support summary/fork queries.

TODOs
- [ ] Define trait + error types mapped to ReasonCode.
- [ ] Implement minimal store: by-hash, by-number, head/solid/genesis pointers.
- [ ] Implement basic verification (timestamp bounds, sig check stub), deferring heavy validation.
- [ ] Provide “in-memory” mock for tests; RocksDB impl for dev runs.

---

9) Peer Management & Rate Limiting
- Track peers and categorize active/passive; sort by latency for scheduling.
- Rate limits: per-peer caps for inventories and fetches; drop TRX inv when busy (as in InventoryMsgHandler).
- Disconnection policy: bad protocol/block/tx mapped to ban window; graceful on quit.

TODOs
- [ ] Implement PeerManager with periodic checks, stats logging, and pruning.
- [ ] Implement per-peer caches: advInvReceive/spread/request equivalents (for compatibility with checks).
- [ ] Add metrics counters and gauges (peers_all/active/passive/valid).

---

10) Message Handlers (Phase 1)
- P2P_HELLO: build/parse; validate version/networkId/genesis; set needSyncFromPeer/us.
- P2P_PING/PONG: keepalive and latency.
- SYNC_BLOCK_CHAIN: server side — check firstId in our main chain; compute lost IDs; send BLOCK_CHAIN_INVENTORY with remainNum.
- BLOCK_CHAIN_INVENTORY: client side — validate, update queues, trigger fetch or next summary.
- FETCH_INV_DATA: server side — serve BLOCK messages for requested hashes (validate window and range).
- BLOCK: client side — ordering and apply; update both-have and queues.
- INVENTORY/TRX: accept and record minimal state; do not fetch in Phase 1.

TODOs
- [ ] Implement handler registry; wire message type -> handler.
- [ ] Implement all above handlers with parity checks and logs.
- [ ] Map exceptions to ReasonCode and enforce disconnects.

---

11) Configuration
- Node listen port (default 18888), networkId, version, IP/IPv6, min/max connections, per-peer fetch window, sync batch sizes, seeds, trust nodes, DNS tree URLs.

TODOs
- [ ] Define config structs; parse from `config.toml`/env.
- [ ] Parity with key Args settings in Java (`TronNetService.getConfig`).

---

12) Metrics & Logging
- Prometheus: message processing latency histograms, disconnection counters by reason, peer gauges.
- Logging: structured logs with categories: p2p, sync, peer, codec.

TODOs
- [ ] Add tracing spans for message receive/handle/send; measure durations.
- [ ] Prom metrics: peers, message latency, disconnection counts.
- [ ] Log summaries akin to `PeerManager.logPeerStats`.

---

13) Testing & Validation
Unit
- [ ] Message codec round-trip tests for all message types.
- [ ] Summary builder with fork scenarios produces expected chain summaries.
- [ ] Fetch scheduler respects per-peer caps/windows.

Integration (Rust-only)
- [ ] 2–3 nodes syncing from a seed node to target height; enforce ordering and disconnections on bad blocks.

Interop (Java <-> Rust)
- [ ] Golden vectors: create Hello/Inventory/ChainInventory in Java, ensure Rust decodes/encodes identical bytes.
- [ ] Live test: connect to a java-tron node; exchange HELLO; run chain summary -> inventory -> fetch; sync to N.
- [ ] Confirm frame format via capture (Wireshark/tcpdump); adjust codec config if needed.

CI (Ubuntu)
- [ ] Install protoc; build proto; run unit/integration tests; ensure formatting/lints.

---

14) Milestones & Acceptance
M0: Workspace + Proto ✓ COMPLETED
- [x] rust-tron workspace scaffold
- [x] prost-build for Tron.proto
- [x] MessageTypes enum parity + tests
Acceptance: proto compiles, Message enum exists, tests green ✓

M1: Codec + Core Messages ✓ COMPLETED
- [x] Encode/decode "[type][protobuf]"
- [x] Implement Hello/Inventory/ChainInventory/FETCH/BLOCK message structs
- [x] Error mapping to ReasonCode
Acceptance: Round-trip tests with golden vectors, error mapping unit tests ✓

M2: Tron‑Compat Transport (TCP) + Seeds/DNS ⏳ IN PROGRESS
- [x] TCP dial/listen + frame codec (configurable length prefix)
- [ ] Bootstrap from seeds + DNS tree (TODO for next session)
- [x] PING/PONG; Hello exchange; connection limits
Acceptance: Successful HELLO with java-tron; stable ping/pong; multiple peers connected

M3: Sync Engine (Client + Server)
- [ ] Summary builder + SYNC_BLOCK_CHAIN
- [ ] BLOCK_CHAIN_INVENTORY server/client
- [ ] FETCH_INV_DATA server/client; request windows
- [ ] BLOCK receive ordering + apply
Acceptance: Rust node syncs blocks from java-tron from 0→N reliably; logs reflect progress

M4: Robustness + Metrics
- [ ] Timeouts/retries/disconnects with ReasonCode
- [ ] Backpressure + rate limiting
- [ ] Prometheus metrics + structured logs
Acceptance: Runs stably under churn; metrics visible; throttles correctly

M5: Discovery Enhancements (optional)
- [ ] DISCOVER_* message support
- [ ] Persist/score peers, resilience checks
Acceptance: Wider peer coverage without manual seeds

---

15) Risks & Mitigations
- Framing ambiguity: mitigate by capture + codec config switch; document variants.
- Validation complexity: start with minimal sig/time checks; don’t advertise data until validation matures.
- Discovery limitations: rely on seeds/DNS first; add DISCOVER_* later.
- Abuse/rate spikes: enforce per-peer windows; drop TRX inv when busy; disconnect offenders.

---

16) Timeline (indicative)
- Week 1: M0–M1
- Week 2: M2
- Week 3: M3 (core sync flows)
- Week 4: M4 (hardening + metrics) ; begin interop soak

---

17) Open Items / Follow-ups
- Confirm TCP framing after first interop test; finalize codec default.
- Confirm minimum validation rules acceptable for Phase 1.
- Decide when to enable TRX advertisement (post Phase 1 sync stability).

---

18) Appendix — Java↔Rust Reference Map
- P2P glue: java `framework/src/main/java/org/tron/core/net/P2pEventHandlerImpl.java` → rust `p2p-core` handlers
- Transport service start: java `TronNetService.java` → rust `node` main wiring
- Message types: java `chainbase/.../MessageTypes.java` → rust `types::MessageType`
- Messages factory/creation: java `TronMessageFactory.java` → rust `codec`
- Hello: java `message/handshake/HelloMessage.java` → rust `proto::HelloMessage`
- Sync handlers: java `messagehandler/*` (SyncBlockChainMsgHandler, ChainInventoryMsgHandler, FetchInvDataMsgHandler) → rust `sync` module
- Sync service: java `service/sync/SyncService.java` → rust `sync::engine`
- Peer model: java `peer/PeerConnection.java` → rust `p2p-core::Peer`
- Delegate: java `TronNetDelegate.java` → rust `chain-adapter`

