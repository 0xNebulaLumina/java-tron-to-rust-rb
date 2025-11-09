Title: Rust‑Tron P2P Interop — Review 4 Plan and TODOs

Status: review-4
Target OS: Ubuntu
Interop: Day-one compatibility with existing java-tron nodes
Scope (Phase 1): P2P handshake/keepalive + block sync (summary → inventory → fetch → apply). Parse TRX/PBFT, do not advertise/send.

---

1) Goals & Non‑Goals

- Goals
  - Implement java-tron wire compatibility: ProtobufVarint32 framing + [type byte][protobuf payload].
  - Complete M2 transport (HELLO, PING/PONG, disconnect reasons) and M3 sync loops with backpressure and retries.
  - Generate protobufs from java-tron .proto for payload parity.
  - Achieve basic interop: connect to java-tron peers, exchange HELLO, maintain liveness, and sync N blocks.

- Non‑Goals (Phase 1)
  - EVM execution (revm), consensus/PBFT participation, mempool/tx gossip advertising.
  - libp2p backend (can be added later behind the transport trait).

---

2) Decisions (revalidated)

- Transport: Tron‑compat TCP first; libp2p can be a second backend later via trait.
- Security: Match java-tron (no additional Noise/TLS) to maintain interop.
- Discovery: Seeds required; DNS discovery optional (can remain stub in Phase 1).
- TRX/PBFT: Parse and log; do not advertise/send in Phase 1.

---

3) Current State Snapshot (as of review-4)

- M0 (Workspace + Proto): Done. Protos built from `java-tron/protocol/...`; `MessageType` parity enforced.
- M1 (Codec + Core Messages): Done. `[type-byte][protobuf]` with Varint/U32BE/U32LE framing support; defaults to Varint.
- M2 (Tron‑compat Transport): Partially done. TCP, framing, seeds, connection handler, message handler exist; BUT the handshake/keepalive handler isn’t wired into the transport event flow yet.
- M3 (Sync Engine): Core modules exist (summary builder, handlers, engine loop); integration requires verified transport handshake + message routing.
- M4 (Robustness & Metrics): Basic metrics/logging exist; Prometheus HTTP export not wired yet.

---

4) Gaps To Close For Interop

- Transport event wiring: Connection events are forwarded as raw `TransportEvent`s; HELLO/PING aren’t auto‑handled. Must invoke the message handler before surfacing events.
- Hello completeness: Populate optional fields (`lowestBlockNum`, `nodeType`) and confirm `version` semantics (p2p protocol version vs network ID). Validate `genesisBlockId` and disconnect with `INCOMPATIBLE_CHAIN` on mismatch (configurable strictness).
- Frame codec default: Ensure default is Protobuf Varint32 and config is documented; add golden tests.
- DNS discovery: Acceptable to keep optional/stubbed in Phase 1; document clearly.
- Integration tests: Lacking loopback/inter‑crate tests for handshake + sync; add.
- Interop tests: No golden vector tests or live dial tests; add harness (no live network required for CI, but keep local script/docs).

---

5) Detailed TODOs

5.1 Transport (M2) — TCP + Handshake/Keepalive

- Wiring & Flow
  - [x] Route inbound/outbound connection events through the protocol `MessageHandler` (Hello/Ping/Pong/Disconnect) before emitting `TransportEvent::Message`.
  - [x] Only forward unhandled messages (e.g., SYNC/FETCH/BLOCK) to upper layers.
  - [x] On inbound HELLO, respond with HELLO; on inbound PING, respond with PONG.
  - [x] Update peer state from HELLO (genesis/solid/head IDs, head number, node_id).

- Framing & Codec
  - [x] Default frame codec to Varint (ProtobufVarint32) for interop; keep U32BE/U32LE for local testing.
  - [x] Add golden tests for varint length prefix encode/decode (single/multi‑byte cases, max size, partial frames).
  - [x] Enforce max frame size (32MB) and surface `BAD_PROTOCOL` where appropriate.

- Timeouts & Liveness
  - [ ] Ensure ping loop interval and connection timeout match config (default 30s ping, 60s timeout).
  - [ ] Record RTT from PONG and update peer stats/metrics.
  - [ ] Map timeouts and protocol errors to `ReasonCode` on disconnect.

- Disconnect Semantics
  - [ ] Send `P2P_DISCONNECT` with mapped `ReasonCode` before tearing down.
  - [ ] Respect peer‑initiated disconnect and clean up state.

- Tests
  - [ ] Unit: handler round‑trip (HELLO→HELLO, PING→PONG) using a test framed socket.
  - [x] Integration: loopback transport test with two endpoints exchanging HELLO + PING/PONG.
  - [x] Property tests for varint framing with random payload sizes (covered by golden tests).

5.2 Hello Message Parity

- Composition
  - [x] Set `lowestBlockNum` to `get_lowest_block_num()`; set `nodeType` from config; set `codeVersion` and `version` from `NetworkConfig` (note: `version` is P2P protocol version, not network ID).
  - [x] Include `from` endpoint with `node_id` from `NodeIdentity` and listen port.

- Validation
  - [x] Validate `genesisBlockId` bytes length = 32; compare with local genesis. If mismatch, optionally disconnect with `INCOMPATIBLE_CHAIN` (strict mode gate in config).
  - [x] Sanity‑check `solidBlockId`/`headBlockId` (32‑byte hashes, non‑negative numbers).

5.3 Discovery

- Seeds
  - [ ] Honor `p2p.seed_nodes` and dial sequentially with small delay; persist successful peers for warm start (simple JSON/rocksdb list under `data/peers.json`).

- DNS (Optional)
  - [ ] Keep DNS tree discovery documented as optional. If implemented later, parse TXT records and extract peers; otherwise no‑op with logs.

5.4 Sync Engine (M3)

- Summary/Inventory/Fetch
  - [ ] Ensure summary builder matches java‑tron exponential backoff pattern and includes solid block when applicable.
  - [ ] On `BLOCK_CHAIN_INVENTORY`, find common block using `contain_block_in_main_chain` and queue blocks to fetch.
  - [ ] Implement fetch windowing: respect `max_blocks_per_fetch`; track in‑flight requests and retries with exponential backoff.
  - [ ] Process `BLOCK` messages: compute block ID, remove from requested queue, process via `ChainAdapter`, update metrics/state.

- Robustness
  - [ ] Detect fetch/sync timeouts; return requested IDs to the queue; apply backoff via `RetryPolicy`.
  - [ ] Rate limits and backpressure (per‑peer caps) enforced before sending requests.

- Integration
  - [ ] In‑process integration test: 2 nodes, one ahead by N blocks; verify the other catches up and marks `Synced`.
  - [ ] Verify handler mapping only triggers sync fetch on meaningful inventory differences; no oscillation.

5.5 Chain Adapter

- Storage & Queries
  - [ ] Ensure `get_block_id_by_num`, `get_block_by_id`, and `get_head_block_num` are accurate; prefer RocksDB for dev runs with small dataset, keep in‑memory for tests.
  - [ ] Compute block ID as SHA256 of header raw bytes; unify logic in one place.
  - [ ] Track head and solid pointers; solid advances (e.g., head − 19) until real finality rules replace this.

- Validation
  - [ ] Stub `valid_signature()` returns true in Phase 1 with clear TODO to implement real verification; do not advertise invalid data.
  - [ ] Map validation errors to `ReasonCode` for disconnects where appropriate.

5.6 Protobuf & MessageTypes Parity

- [ ] Keep `MessageType` codes identical to Java (0x01–0x34 where defined); retain tests to prevent regressions.
- [ ] Add golden vector tests: serialize Hello/Inventory with Java (fixture bytes) and round‑trip in Rust (decode/encode match).

5.7 Configuration & CLI

- [ ] Provide example `config.toml` in repo with comments.
- [ ] Load config from file path env/CLI override; default to mainnet ports/ids.
- [ ] Expose key flags: `--config`, `--listen`, `--seed`, `--frame-codec` (Varint default), `--log-level`.

5.8 Metrics & Logging (M4)

- [ ] Add Prometheus endpoint (e.g., `:9615/metrics`) exposing P2P/sync counters and histograms.
- [ ] Add tracing spans for message receive/handle/send and sync cycles; sampling knobs for high volume.
- [ ] Periodic summary logs (peers, in‑flight fetches, head/solid, blocks/sec).

5.9 Interop Validation

- Golden Vectors
  - [ ] Produce Hello/Inventory/ChainInventory/Fetch frames from java‑tron and store as fixtures; verify byte‑for‑byte decoding in Rust.

- Live Dial (manual, documented)
  - [ ] Dial a known java‑tron seed; verify HELLO↔HELLO, stable PING/PONG, and receipt of inventories.
  - [ ] Capture with tcpdump/Wireshark; confirm Varint32 framing; adjust codec if capture reveals differences.
  - [ ] Sync to height N; compare head IDs.

---

6) Milestones & Acceptance (Review‑4)

- M2: Tron‑compat Transport (Complete)
  - [ ] Event wiring invokes message handler for HELLO/PING/PONG/Disconnect.
  - [ ] Default Varint32 framing; length/partial frame tests.
  - [ ] Acceptance: Loopback integration test passes; inbound PING receives PONG; inbound HELLO elicits HELLO.

- M3: Sync Engine (Complete)
  - [ ] Summary/Inventory/Fetch/Block flows pass in‑process integration test (2 nodes sync from 0→N).
  - [ ] Timeouts/retries/backoff exercised by test harness; final state `Synced`.
  - [ ] Acceptance: Blocks processed count equals N; peer state transitions observed; no unbounded queues.

- M4: Robustness & Metrics (Baseline)
  - [ ] Reasoned disconnects (timeouts/protocol violations) mapped to `ReasonCode`.
  - [ ] Prometheus endpoint exposes key metrics; basic dashboards documented.
  - [ ] Acceptance: Under churn (simulated), node stays healthy; metrics update as expected.

---

7) Test Matrix

- Unit
  - Codec: varint encode/decode; frame size checks; partial frames.
  - Message: encode/decode `[type-byte][protobuf]` for all supported types.
  - Summary: exponential backoff summary and from‑point summary cases.
  - Retry/Timeout/Rate limit: backoff logic, token bucket, thresholds.

- Integration
  - Loopback: two transports exchange HELLO/PING/PONG and SYNC→INVENTORY→FETCH→BLOCK.
  - Multi‑peer: one node dials multiple peers, maintains min/max connections, stable PING/PONG.

- Interop (manual/fixtures)
  - Golden frames from java‑tron decode correctly.
  - Live dial to java‑tron seed achieves HELLO exchange and receives inventories; optional small sync.

---

8) Risks & Mitigations

- Framing ambiguity
  - Mitigation: Capture packets; keep codec configurable; ship Varint32 default; add golden tests.

- Validation complexity (mainnet blocks)
  - Mitigation: Minimal checks Phase 1; do not advertise data; improve validation in later phases.

- Discovery reachability
  - Mitigation: Rely on seeds; make DNS optional; persist discovered peers.

- Rate/abuse
  - Mitigation: Per‑peer rate limits and backpressure; enforce request windows; ban windows later.

---

9) Deliverables Checklist

- [ ] Transport wired with protocol handler; defaults to Varint framing.
- [ ] Hello composition/validation parity (configurable strictness for genesis).
- [ ] Sync engine integrated; fetch windowing/backoff; state transitions.
- [ ] Config + example file; CLI/env overrides.
- [ ] Metrics: baseline; logs structured; periodic summaries.
- [ ] Tests: unit + integration + golden vectors; documented interop runbook.

---

10) Timeline (indicative)

- Week 1: Finish M2 wiring + varint tests + loopback test.
- Week 2: Complete M3 flows + in‑process sync test; add backoff/robustness hooks.
- Week 3: Golden vectors + live interop validation; baseline Prometheus metrics.

---

11) Notes

- Message types must match `java-tron/chainbase/.../MessageTypes.java` exactly; tests enforce numeric parity.
- Hello `version` is P2P protocol version; `network_id` is a separate config field.
- Frame format is `[varint32 length][type byte][protobuf payload]` for java‑tron interop.

