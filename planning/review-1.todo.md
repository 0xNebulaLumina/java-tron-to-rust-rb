Title: Rust‑Tron P2P Interop — Review 1 Plan and TODOs

Status: review-draft
Scope: Align current implementation to planning/draft.planning.md and planning/draft.todo.md with day-one java-tron interop for P2P block sync.
Date: 2025-11-08

**Summary**
- Goal: Ensure wire-compatibility with java-tron and complete the SYNC flow (summary → inventory → fetch → block apply) using the Tron-compatible TCP transport.
- Key gaps found: MessageTypes numeric mismatches; incomplete handshake (unidirectional HELLO); missing send wiring in node/engine; lack of golden-vector tests; framing still assumed (U32BE) without verification.

**Decisions (Confirmed)**
- Interop: Required from day one with existing java-tron nodes.
- Transport: Tron-compatible TCP first; libp2p later via trait.
- Security: Match java-tron transport initially (no extra Noise/TLS).
- Discovery: Static seeds + optional DNS tree (stub acceptable in Phase 1).
- Scope (Phase 1): Full block sync; accept TRX/PBFT inbound (parse) but do not advertise/send.
- Target OS: Ubuntu.

**Critical Findings**
- Protocol mapping mismatch breaks interop: numeric codes for several messages differ from java-tron (`ITEM_NOT_FOUND`, `FETCH_BLOCK_HEADERS`, `BLOCK_INVENTORY`, `TRX_INVENTORY`, `BLOCKHEADERS`, etc.).
- HELLO handling currently one-way (outbound only); inbound does not respond.
- Sync engine generates responses but node does not send them; engine has TODOs for SYNC/FETCH sends.
- Framing (length prefix) unverified; default is `U32BE` but may require confirmation against java-tron.
- Documentation inconsistency: M2 status differs between `README.md` and `IMPLEMENTATION_STATUS.md`.

**Workstreams and TODOs**

1) Protocol Parity (MessageTypes + Protobuf)
- [ ] Align `MessageType` numeric values to java-tron exactly (source of truth: `java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java`).
  - Map precisely:
    - `TRX = 0x01`, `BLOCK = 0x02`, `TRXS = 0x03`, `BLOCKS = 0x04`, `BLOCKHEADERS = 0x05`
    - `INVENTORY = 0x06`, `FETCH_INV_DATA = 0x07`, `SYNC_BLOCK_CHAIN = 0x08`, `BLOCK_CHAIN_INVENTORY = 0x09`
    - `ITEM_NOT_FOUND = 0x10`, `FETCH_BLOCK_HEADERS = 0x11`, `BLOCK_INVENTORY = 0x12`, `TRX_INVENTORY = 0x13`, `PBFT_COMMIT_MSG = 0x14`
    - `P2P_HELLO = 0x20`, `P2P_DISCONNECT = 0x21`, `P2P_PING = 0x22`, `P2P_PONG = 0x23`
    - `DISCOVER_PING = 0x30`, `DISCOVER_PONG = 0x31`, `DISCOVER_FIND_PEER = 0x32`, `DISCOVER_PEERS = 0x33`, `PBFT_MSG = 0x34`
- [ ] Update `tron-p2p-core::Message` variants and encode/decode to reflect the above. Keep an `Unknown { msg_type, data }` passthrough.
- [ ] Ensure `Unknown` never re-encodes as a different type; preserve original type byte on encode.
- [ ] Add unit tests asserting every mapped code round-trips `u8 <-> enum` and matches the java constants we adopt.
- [ ] Golden-vector tests: construct Hello/Inventory/ChainInventory/FETCH messages as raw bytes (using prost output) with the correct type byte and assert decode/encode round-trip identity.
- [ ] Protobuf: continue to generate from `java-tron/protocol/src/main/protos/`; add tests for selected messages to ensure field presence and defaults align (e.g., `HelloMessage` `from`, `version`, `block ids`).

Definition of Done (WS1)
- All message codes match java-tron; codec tests pass; no accidental remapping for unknown types; golden-vector tests in place.

2) Handshake & Identity (HELLO, Ping/Pong)
- [ ] Inbound HELLO: respond (if we didn’t initiate) with our HELLO after validation.
- [ ] Validate network/version/genesis/solid/head; on mismatch, disconnect with mapped `ReasonCode`.
- [ ] Fill `HelloMessage.from.node_id` with a stable node ID; design simple persistent node identity (e.g., load/save to data dir) for Phase 1.
- [ ] Record peer head/solid/genesis IDs and numbers from HELLO into `Peer.sync_state`.
- [ ] Keepalive: ensure PING → PONG response path is reliable under load; maintain latency metric.

Definition of Done (WS2)
- Bidirectional HELLO works; invalid peers get proper disconnect; node ID persists; ping latency tracked.

3) Transport Wiring (Node ↔ Transport ↔ Sync)
- [ ] In `tron-node`, wire transport `events()` to pass messages to `SyncEngine` and send any returned responses via `Transport::send(peer, msg)`.
- [ ] Implement sends from engine for:
  - [ ] `SYNC_BLOCK_CHAIN` request to candidate peers
  - [ ] `FETCH_INV_DATA` requests for queued block IDs
- [ ] Avoid duplicating `PeerManager`: use the transport’s peer tracking (or pass a shared instance) so engine/handlers reference the same peers.
- [ ] Ensure connection lifecycle emits `NewConnection` early enough to seed `Peer` objects for sync.

Definition of Done (WS3)
- Messages produced by sync/handlers are actually sent; peer state is shared (no duplicate managers); can observe SYNC → INVENTORY → FETCH messages on the wire.

4) Sync Engine (M3) — Client + Server Parity
- [ ] Summary builder: validate sparse history matches expectations (head, exponential steps back to solid).
- [ ] `SYNC_BLOCK_CHAIN` client: build and send summary to peer to initiate inventory.
- [ ] `BLOCK_CHAIN_INVENTORY` client: compute common block, queue missing blocks, set `fetch_flag` and windows.
- [ ] `FETCH_INV_DATA` server: enforce caps/windowing; map not-found to `ITEM_NOT_FOUND` (0x10).
- [ ] `BLOCK` client: apply in order; maintain queues (`sync_block_to_fetch`, `sync_block_requested`, `block_just_received`).
- [ ] Timeouts/retries: use `TimeoutTracker`/`RetryPolicy` for sync & fetch; return requested IDs to queue on retry.
- [ ] Backpressure and rate limiting: apply `BackpressureController` and per-peer rate limits.

Definition of Done (WS4)
- Single-peer sync completes from height 0→N against a cooperating peer; logs show steady progress; queues and windows respected; retries behave.

5) Framing & Wire Confirmation
- [ ] Verify TCP length-prefix format against java-tron (expected `U32BE`, but confirm via capture or by reading upstream P2P lib behavior).
- [ ] If mismatch is found, switch default and document; keep config override (`frame_codec`).
- [ ] Add codec tests for chosen format with partial frames and max size limits.

Definition of Done (WS5)
- Confirmed framing; tests pass; default matches mainnet behavior.

6) Discovery
- [ ] Seeds: ensure `P2pConfig.seed_nodes` are dialed at startup; add exponential backoff on failures.
- [ ] DNS tree: leave stub in Phase 1; document follow-up to parse TXT/ENR (Phase 2).
- [ ] Persist successful peers for warm start (optional JSON/SQLite), guarded behind config.

Definition of Done (WS6)
- Node connects to at least one seed when configured; optional periodic discovery task stub present and documented.

7) Configuration & CLI
- [ ] Support `Config::from_file("config.toml")` in `tron-node`, fallback to defaults if missing; optional `--config` CLI flag.
- [ ] Ensure defaults: port `18888`, `network_id = 11111`, frame codec, limits.
- [ ] Document config fields with examples; include seed list placeholders.

Definition of Done (WS7)
- Node loads config file; sane defaults; README examples match implementation.

8) Metrics & Logging
- [ ] Integrate `tron-metrics` into transport and engine paths (message sent/recv, fetch counts, timeouts, processing times).
- [ ] Add a periodic metrics summary log; expose a simple HTTP Prometheus endpoint in a later pass (optional).

Definition of Done (WS8)
- Metrics counters move under basic traffic; summary printing shows peers/messages/blocks.

9) Security & Abuse Handling
- [ ] Enforce per-peer message rate and pending queues; drop or defer when exceeding thresholds.
- [ ] Map protocol/validation errors to `ReasonCode` and disconnect; add basic ban/backoff windows for offenders (in-memory, time-based).
- [ ] Sanitize large payloads (32 MB max frame) and unexpected message types.

Definition of Done (WS9)
- Node remains stable under synthetic spam; disconnections carry meaningful reasons; no unbounded memory growth.

10) Storage (Phase 1 minimal)
- [ ] Keep `MemoryChainAdapter` for tests; add a simple RocksDB-backed adapter later (Phase 1.5) if needed for persistence.
- [ ] Ensure chain ID lookups, head/solid tracking, and get-by-number are efficient enough for sync tests.

Definition of Done (WS10)
- In-memory adapter passes sync tests up to target N; path for RocksDB is designed and documented.

11) Interop Validation & Test Plan
- [ ] Golden-vector tests: encode Hello/Inventory/ChainInventory/FETCH/Block in Rust; ensure type bytes match expected mapping.
- [ ] Offline interop harness: record raw frames from a java-tron node (HELLO, INVENTORY) and verify Rust decodes (note: requires local java-tron or PCAP; document procedure).
- [ ] Live test plan: with seeds configured, confirm HELLO exchange, inventory receipt, and block fetch progression.
- [ ] Packet capture: confirm length prefix (endianness/varint) and message boundaries.

Definition of Done (WS11)
- Evidence (logs/pcaps) that messages exchange correctly; no decode errors; framing confirmed.

12) Documentation Hygiene
- [ ] Reconcile `rust-tron/README.md` M2 status with `rust-tron/IMPLEMENTATION_STATUS.md`.
- [ ] Update README run instructions (config file, seeds, logging env var). Add a Troubleshooting section.
- [ ] Add a short runbook: “connect to a seed and print sync status”.

Definition of Done (WS12)
- Docs accurately reflect current state; new users can run with a seed and observe behavior.

**Risks & Mitigations**
- Unknown exact framing: mitigate with capture and configurable codec; default to confirmed setting once verified.
- Message mapping drift across java-tron versions: pin to a specific `MessageTypes.java` version in this repo; add a unit test asserting numeric codes.
- Validation complexity: keep signature/consistency checks minimal in Phase 1; do not advertise data we can’t validate.
- Discovery coverage: rely on seeds initially; add DISCOVER_* later.

**Timeline (Indicative)**
- Week 1: WS1 Protocol parity, WS2 HELLO, WS3 wiring; fix docs.
- Week 2: WS4 Sync engine behaviors, WS5 framing confirmation; initial interop dry run.
- Week 3: WS6/7/8 metrics + config polish; WS9 abuse handling; interop soak.

**Acceptance (Phase 1)**
- Node connects to a java-tron peer, exchanges HELLO, completes summary → inventory → fetch cycles, and applies blocks 0→N with no codec/type mismatches; framing confirmed; basic metrics/logging present.

**File Pointers (for implementers)**
- Protocol enum: `rust-tron/crates/proto/src/lib.rs`
- Message encode/decode: `rust-tron/crates/p2p-core/src/message.rs`
- Frame codec: `rust-tron/crates/p2p-core/src/codec.rs`
- HELLO handlers: `rust-tron/crates/p2p-tron-compat/src/handlers.rs`
- Transport: `rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs`
- Sync engine: `rust-tron/crates/sync/src/engine.rs`
- Sync handlers: `rust-tron/crates/sync/src/handlers.rs`
- Summary builder: `rust-tron/crates/sync/src/summary.rs`
- Chain adapter: `rust-tron/crates/chain-adapter/src/trait_def.rs`
- Node main: `rust-tron/crates/node/src/main.rs`

