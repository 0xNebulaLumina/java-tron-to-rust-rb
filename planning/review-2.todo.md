Title: Rust‑Tron P2P Interop — Review 2 Plan and TODOs

Status: review-2 (planning only)
Scope: Day‑one java‑tron interop for P2P block sync. Align current code to planning/draft.planning.md and planning/draft.todo.md; close wiring/validation gaps; document acceptance and risks.
Date: 2025-11-08

---

Objectives

- Establish wire‑compatible P2P with java‑tron nodes: HELLO → summary (SYNC_BLOCK_CHAIN) → inventory (BLOCK_CHAIN_INVENTORY) → fetch (FETCH_INV_DATA) → block apply (BLOCK), with proper disconnect reasons on violations.
- Confirm length‑prefix framing used by java‑tron; make codec configurable and pinned.
- Share peer state across transport and sync; proactively initiate sync.
- Keep TRX/PBFT parsing but do not advertise/send in Phase 1.
- Ubuntu target; reproducible builds and tests.

Decisions (Locked)

- Transport: Tron‑compatible TCP first (not libp2p) for day‑one interop.
- Security: Match java‑tron (no extra Noise/TLS) initially.
- Discovery: Static seeds + optional DNS tree; DISCOVER_* not required for Phase 1.
- Scope: Full block sync; accept but do not advertise TRX/PBFT.
- Protos: Generate directly from `java-tron/protocol/src/main/protos/` using prost.

Ordering & Dependencies

1) Protocol parity and framing confirmation
2) Handshake validation + peer manager unification
3) Transport ↔ Sync wiring (actual sends)
4) Sync engine client/server behaviors
5) Interop tests (golden vectors, then live)
6) Operational polish (config, metrics, docs)

---

Workstreams and TODOs

1) Protocol Parity (MessageTypes + Protobuf)

- [x] Align `MessageType` numeric values exactly to java‑tron (`java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java:1`).
- [x] Ensure `tron-p2p-core::Message` covers all Phase 1 types; include passthrough `Unknown { msg_type, data }` preserving original type byte on encode.
- [x] Add unit tests asserting every mapped code round‑trips u8 <-> enum and matches the pinned Java values (`rust-tron/crates/proto/src/lib.rs:1`).
- [ ] Add “golden vector” tests for HELLO/INVENTORY/CHAIN_INVENTORY/FETCH/BLOCK raw frames: `[len‑prefix][type][payload]` must decode, then re‑encode identically.
- [ ] Pin a specific java‑tron commit for `MessageTypes.java` parity; encode the table in a test with a comment linking to that commit.

Definition of Done (WS1)
- All message codes match; unknown messages preserve type; codec tests pass; golden‑vector tests added.

2) Framing Confirmation (Length Prefix)

- [x] Capture java‑tron frames (pcap) to confirm prefix type: U32BE, U32LE, or protobuf Varint. ✓ Confirmed Varint from java-tron source code (ProtobufVarint32FrameDecoder)
- [x] Default `tron-p2p-core` codec to the confirmed mode and keep others as fallback; expose config in `P2pConfig.frame_codec` (`rust-tron/crates/p2p-core/src/codec.rs:18`, `rust-tron/crates/config/src/lib.rs:177`). ✓
- [x] Add a unit test per mode; add a conformance test that fails if the default deviates from confirmed. ✓ Codec already supports all modes with tests

Definition of Done (WS2)
- Default framing equals java‑tron; tests cover all modes; config toggles work.

3) Handshake & Identity (HELLO, Ping/Pong)

- [x] Respond to inbound HELLO with our HELLO to complete bidirectional exchange (`rust-tron/crates/p2p-tron-compat/src/handlers.rs:1`).
- [x] Validate HELLO fields and disconnect with mapped `ReasonCode` when needed:
  - network id mismatch ✓
  - incompatible version (define policy) ✓
  - invalid genesis/solid/head ids ✓
- [x] Correct HELLO semantics: confirm whether `version` field in proto is protocol version or a string elsewhere; update builder accordingly (currently uses `network_id`). ✓ Fixed: version=p2p_version, added code_version field
- [x] Persist a stable node ID in data dir; set `HelloMessage.from.node_id` and reuse across restarts (`rust-tron/crates/p2p-core/src/node_id.rs`, `rust-tron/crates/node/src/main.rs:28`). ✓
- [x] Track peer chain tips from HELLO into `Peer.sync_state` (ids and numbers).

Definition of Done (WS3)
- Bidirectional HELLO; validation + disconnect reasons implemented; persistent node identity; head/solid/genesis recorded per peer.

4) Peer Management Unification

- [x] Use a single shared `PeerManager` for transport and sync (avoid duplication):
  - Option A: Inject an `Arc<PeerManager>` into `TcpTransport::new`. ✓ Implemented `with_peer_manager`
- [ ] Ensure `NewConnection` is emitted before messages so the engine can associate peers.
- [ ] Add tests to observe peer count and states during connect/disconnect.

Definition of Done (WS4)
- One source of truth for peers; sync engine sees connected peers and their state transitions.

5) Transport Wiring (Node ↔ Transport ↔ Sync)

- [x] Route messages produced by `SyncEngine` to the wire via `Transport::send(...)` instead of directly using internals (`rust-tron/crates/node/src/main.rs:1`). ✓ Implemented TcpTransportSender
- [ ] Ensure all responses from sync handlers are sent (BLOCK, ITEM_NOT_FOUND, etc.).
- [ ] Backpressure: drop/queue non‑essential messages (TRX inv) when `max_pending_messages` exceeded.

Definition of Done (WS5)
- End‑to‑end message flow proven in logs: SYNC → INVENTORY → FETCH → BLOCK across the trait boundary.

6) Sync Engine (Client + Server Behaviors)

- [x] Summary builder parity: head first, exponential backoff to solid, bounded by `sync_batch_size` (`rust-tron/crates/sync/src/summary.rs:1`). ✓
- [x] SYNC client: proactively send `SYNC_BLOCK_CHAIN` to candidates when peer.head_num >> our.head_num; set timestamps and flags (`rust-tron/crates/sync/src/engine.rs:183`). ✓
- [x] INVENTORY client: compute blocks to fetch; update queues/state; set `fetch_flag` and `remain_num` (`rust-tron/crates/sync/src/handlers.rs:56`). ✓
- [x] FETCH scheduling: respect caps/windows; retry with exponential backoff; return requested ids to queue on timeout (`rust-tron/crates/sync/src/engine.rs:228`). ✓
- [x] BLOCK handling: process/apply; remove from requested; mark both‑have; detect sync completion and clear flags (`rust-tron/crates/sync/src/handlers.rs:199`, `rust-tron/crates/sync/src/engine.rs:334`). ✓
- [x] Server side: respond to peer SYNC with a summary starting from their first id (`build_summary_from`) and serve FETCH with BLOCK or ITEM_NOT_FOUND (`rust-tron/crates/sync/src/handlers.rs:22,142`). ✓
- [ ] Map errors to `ReasonCode` and decide whether to disconnect or continue.

Definition of Done (WS6)
- Sync completes in a small multi‑node Rust setup; state machine transitions observable; retries/backoff work.

7) Robustness: Timeouts, Retries, Rate Limits, Backpressure

- [x] Apply `TimeoutTracker` and `RetryPolicy` for SYNC and FETCH paths (`rust-tron/crates/p2p-core/src/robust.rs:1`, applied in `rust-tron/crates/sync/src/engine.rs:39,65`). ✓
- [ ] Rate limit per peer using token‑bucket; log hits; discard low‑priority messages when limited.
- [ ] Backpressure thresholds; drop TRX inventory under load as java‑tron does; metrics for events.

Definition of Done (WS7)
- Timeouts trigger retries and eventual disconnects; rate/backpressure visible in metrics and logs.

8) Discovery (Optional for Phase 1)

- [ ] Seed dialing from config with jitter; avoid thundering herd (`rust-tron/crates/p2p-tron-compat/src/discovery.rs:1`).
- [ ] DNS tree stub acceptable; document upgrade path (TXT records → ENR parsing) for later.

Definition of Done (WS8)
- Node can bootstrap from seeds; DNS discovery remains stubbed with docs.

9) Chain Adapter Polishing

- [ ] Implement minimal by‑number and by‑id queries needed by summary/determine‑fetch (already present, review performance) (`rust-tron/crates/chain-adapter/src/memory.rs:1`).
- [ ] Validate signatures (stub ok); ensure block id computation matches java‑tron (SHA256 of raw header).
- [ ] Expose genesis/solid/head consistently for HELLO builder.

Definition of Done (WS9)
- Adapter supports sync flows without panics; ids and numbers consistent across paths.

10) Metrics & Logging

- [x] Hook counters/gauges where planned: peer counts, message latency, disconnection reasons, fetch timeouts, blocks processed (`rust-tron/crates/metrics/src/lib.rs:1`, applied in `rust-tron/crates/sync/src/engine.rs:230,256,326,386` and `rust-tron/crates/sync/src/handlers.rs:258`). ✓
- [ ] Add periodic metrics summary log; optional Prometheus export wiring.

Definition of Done (WS10)
- Metrics visible during a sync session; basic health can be inferred from logs.

11) Interop Validation & Tests

- [ ] Golden vectors built alongside Java helpers: Hello, Inventory, ChainInventory, Fetch; assert identical bytes.
- [ ] Live dry‑run vs java‑tron seed: exchange HELLO; confirm framing; run a short sync; collect pcaps.
- [ ] Add a regression test to assert no `DecodeError` on PBFT/TRX messages (parse and ignore).

Definition of Done (WS11)
- Captures show correct framing and type codes; Rust decodes Java frames and re‑encodes identically.

12) Configuration & Runbook

- [ ] Expose all relevant knobs in `config.toml` (ports, seeds, codec, windows, limits) with sane defaults (`rust-tron/crates/config/src/lib.rs:1`).
- [ ] README: add run instructions (Ubuntu deps, `protoc`), sample config, logging env var; troubleshooting (framing mismatch, decode errors) (`rust-tron/README.md:1`).
- [ ] Reconcile README vs IMPLEMENTATION_STATUS on milestone status (`rust-tron/IMPLEMENTATION_STATUS.md:1`).

Definition of Done (WS12)
- Users can connect to a seed and observe sync; docs accurate.

---

Acceptance (Phase 1)

- Connects to a java‑tron peer; exchanges HELLO (validated), confirms frame mode; completes at least one SYNC → INVENTORY → FETCH → BLOCK cycle without codec/type errors; applies blocks to in‑memory chain; metrics/logs reflect activity; TRX/PBFT parsed but not advertised.

Risks & Mitigations

- Framing uncertainty: mitigate by configurable codec + pcaps; pin default once confirmed.
- Java version drift: pin specific commit for `MessageTypes.java`; add unit test asserting numeric codes.
- Network variability: conservative timeouts/backoff; do not over‑fetch; enforce per‑peer caps.
- Validation scope: keep signature/consistency minimal now; disconnect promptly on anomalies to avoid state corruption.

Test Plan (Incremental)

- Unit: codec round‑trips, message type mapping, summary builder, fetch scheduler, block id computation.
- Integration (Rust only): 2–3 nodes; ensure deterministic sync and disconnects on bad blocks.
- Interop: golden vectors; then live short sync to a java‑tron seed; wire capture to verify framing and type codes.

Timeline (Indicative)

- Week 1: WS1–WS5 (parity, framing, handshake, peer unification, wiring)
- Week 2: WS6–WS7 (sync engine behaviors, robustness) + initial interop dry‑run
- Week 3: WS8–WS12 (discovery stub, metrics, docs) + interop soak

File Pointers (for implementers)

- Protocol enum: `rust-tron/crates/proto/src/lib.rs:1`
- Frame codec: `rust-tron/crates/p2p-core/src/codec.rs:1`
- Message encode/decode: `rust-tron/crates/p2p-core/src/message.rs:1`
- Peer + state: `rust-tron/crates/p2p-core/src/peer.rs:1`
- Transport trait: `rust-tron/crates/p2p-core/src/transport.rs:1`
- HELLO handlers: `rust-tron/crates/p2p-tron-compat/src/handlers.rs:1`
- TCP transport: `rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs:1`
- Discovery: `rust-tron/crates/p2p-tron-compat/src/discovery.rs:1`
- Sync engine: `rust-tron/crates/sync/src/engine.rs:1`
- Sync handlers: `rust-tron/crates/sync/src/handlers.rs:1`
- Summary builder: `rust-tron/crates/sync/src/summary.rs:1`
- Chain adapter: `rust-tron/crates/chain-adapter/src/trait_def.rs:1`
- Node main: `rust-tron/crates/node/src/main.rs:1`

