Title: M3 — Sync Engine (Tron‑compat) Review & TODOs

Status: review
Scope: Implement correct java‑tron compatible sync engine (summary → inventory → fetch → apply) atop the existing Tron‑compat TCP transport. No libp2p in M3.
Target OS: Ubuntu
Interop: Day‑one with existing java‑tron nodes (mainnet/testnet)

---

1) Goals & Outcomes
- Deliver a Rust node that syncs blocks 0→N from a java‑tron peer using the java‑tron wire protocol.
- Ensure server and client sides of sync adhere to java‑tron semantics: contiguous inventories and correct remain count; request windows; ordered block apply; proper disconnect reasons.
- Prove behavior with unit + integration tests; document acceptance.

Non‑Goals (M3)
- PBFT participation (parse only).
- TRX gossip advertisement (accept inbound, do not advertise/send).
- libp2p backend (may come later as optional transport).

---

2) Current State Snapshot (as of this review)
- Transport: Tron‑compat TCP with varint framing, HELLO/PING/PONG, event stream. Configurable codec; default Varint. Files:
  - `rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs`
  - `rust-tron/crates/p2p-core/src/codec.rs`
- Protocol parity: MessageType codes match java‑tron; envelope `[type-byte][protobuf]` implemented. Files:
  - `rust-tron/crates/proto/src/lib.rs`
  - `rust-tron/crates/p2p-core/src/message.rs`
- Sync engine: present with handlers and loop; fetch windowing and ordered apply scaffolded. Files:
  - `rust-tron/crates/sync/src/handlers.rs`
  - `rust-tron/crates/sync/src/summary.rs`
  - `rust-tron/crates/sync/src/engine.rs`
- Gaps vs M3:
  - Server reply to SYNC_BLOCK_CHAIN returns our sparse summary instead of a contiguous inventory segment starting after common block; `_sync_msg` is ignored; `remain_num` not set properly.
  - `build_summary_from(...)` uses exponential steps (sparse), not contiguous range; cannot populate `remain_num` correctly.
  - No acceptance test proving 0→N sync behavior.

---

3) Deliverables (M3)
- Correct server handling of SYNC_BLOCK_CHAIN:
  - Parse peer summary, find common block, reply with contiguous `BLOCK_CHAIN_INVENTORY` segment and correct `remain_num`.
- Correct client logic for inventory windowing:
  - Decide between “request more inventory” vs “start/continue fetch” based on inflight+queued and `remain_num`.
- Ordered block apply with backpressure and retries.
- Tests: unit coverage for inventory construction and `remain_num`; handler tests; integration loopback sync test; interop plan.
- Documentation updates and runbook.

---

4) Detailed TODOs

4.1 Protocol Correctness & Handshake
- [ ] Verify HELLO fields against java‑tron expectations (genesis/solid/head lengths = 32; version is p2p_version not network_id).
- [ ] Enforce disconnect mapping to `ReasonCode` for: bad protocol, incompatible chain, timeouts. File: `rust-tron/crates/p2p-core/src/error.rs`.
- [ ] Confirm default frame codec = Varint and document in `config.example.toml` (already set; re‑check docs).

4.2 Server‑Side SYNC_BLOCK_CHAIN Handling
- [ ] Change `SyncBlockChainHandler::handle(...)` to consume incoming peer summary (currently `_sync_msg`) and compute a reply segment:
  - Parse peer ChainInventory IDs newest→oldest; find best common block using `SummaryBuilder::find_common_block`.
  - If none found, reply with minimal inventory from genesis upward or disconnect with `IncompatibleChain` depending on policy.
  - Build a contiguous block ID list starting at `common+1`, length ≤ `sync_batch_size` (config), up to our head.
  - Compute `remain_num = max(0, our_head_num - last_included_num)`.
  - Return `Message::BlockChainInventory` with contiguous IDs + `remain_num`.
  - File: `rust-tron/crates/sync/src/handlers.rs` (section: SyncBlockChainHandler).

4.3 Summary/Inventory Builders
- [ ] Replace `build_summary_from(...)` to support contiguous segment construction for server replies; keep sparse `build_summary(...)` for client requests.
  - Inputs: `start_block_id` (common block), `max = sync_batch_size`, `head_num`.
  - Output: `ChainInventory { ids = [common+1 ..], remain_num }`.
  - File: `rust-tron/crates/sync/src/summary.rs`.

4.4 Client‑Side Inventory Handling
- [ ] Validate inventory invariants (already partially present): non‑empty, ≤ batch limit, no duplicates; consider contiguity check using block numbers.
- [ ] Waterline decisions:
  - If `(inflight + queued) < fetch_threshold` and `remain_num > 0`, send another `SYNC_BLOCK_CHAIN` to get more contiguous IDs.
  - Else set `fetch_flag = true` and proceed with `FETCH_INV_DATA`.
  - File: `rust-tron/crates/sync/src/handlers.rs` (BlockChainInventoryHandler).

4.5 Fetch Scheduling and Apply
- [ ] Ensure `SyncEngine::fetch_blocks` respects `max_blocks_per_fetch` and moves IDs from `sync_block_to_fetch` → `sync_block_requested` atomically.
- [ ] Maintain ordered apply loop:
  - Buffer incoming `BLOCK` in `pending_blocks` keyed by `BlockId` and number.
  - Apply sequentially from the lowest missing number after `block_both_have`.
  - On invalid block: disconnect with `BadBlock` and drop state for that peer.
  - File: `rust-tron/crates/sync/src/engine.rs`.

4.6 ChainAdapter Requirements (Phase 1)
- [ ] Confirm adapter provides: `get_head_block_id/num`, `get_genesis_block_id`, `get_block_id_by_num`, `get_block_by_id`, `contain_block(_in_main_chain)`, `process_block`, `valid_signature`.
- [ ] For MemoryAdapter, ensure `get_lowest_block_num` returns 0 and solid updates (head − 19) suffice for tests.
  - Files: `rust-tron/crates/chain-adapter/src/*.rs`.

4.7 Metrics & Logging
- [ ] Add counters and timings in handlers and engine for: inventories served, remain distribution, fetch retries, apply throughput.
- [ ] Summarize sync status periodically via `MetricsCollector::print_summary()`.
  - File: `rust-tron/crates/metrics/src/lib.rs` (+ call sites in engine/handlers).

4.8 Configuration
- [ ] Document that `frame_codec` must be `Varint` for java‑tron interop.
- [ ] Expose relevant sync thresholds in `config.example.toml` (already present; verify comments on `sync_batch_size`, `fetch_threshold`).
  - Files: `rust-tron/config.example.toml`, `rust-tron/crates/config/src/lib.rs`.

4.9 Tests
Unit
- [ ] `summary::build_summary_from` builds contiguous IDs and correct `remain_num` given head and start.
- [ ] `handlers::BlockChainInventoryHandler::validate_inventory` passes on contiguous, fails on duplicates/oversize; optional contiguity check.
- [ ] `p2p-core::codec` varint length prefix round‑trips messages (already in place; add one full BLOCK message with larger payload).

Handler
- [ ] SYNC_BLOCK_CHAIN server: Given a peer summary, respond with correct contiguous inventory and `remain_num`.
- [ ] BLOCK_CHAIN_INVENTORY client: Given inventory with `remain_num`, decide correctly to request more vs fetch.
- [ ] FETCH_INV_DATA server: Serve known blocks; send `ITEM_NOT_FOUND` for missing; cap at 100 items.
- [ ] BLOCK receive: Buffer in `pending_blocks`; ordered apply; update `block_both_have`.

Integration (Rust‑only loopback)
- [ ] Two nodes using `TcpTransport` + `SyncEngine` with identical genesis: Node A mines (inserts) blocks 1..N via `MemoryChainAdapter`; Node B connects and syncs to N.
- [ ] Assert Node B head = N; queues empty; state = Synced; metrics reflect progress.
  - File: `rust-tron/crates/p2p-tron-compat/tests/` or `rust-tron/crates/sync/tests/`.

Interop (Java ↔ Rust) — smoke plan
- [ ] Golden vectors: capture a few java‑tron frames (HELLO, ChainInventory samples) and verify Rust decodes; optional if capture infra unavailable.
- [ ] Live test (manual runbook): connect Rust node to a java‑tron seed, observe HELLO, inventory/fetch/blocks, and eventual head growth. Document logs to look for.

Docs
- [ ] Update `rust-tron/IMPLEMENTATION_STATUS.md` to reflect M3 completion and tests.
- [ ] Add a minimal runbook in `rust-tron/README.md` for M3 sync testing.

---

5) Acceptance Criteria (M3)
- Server inventory correctness:
  - Responds to SYNC_BLOCK_CHAIN with contiguous `BLOCK_CHAIN_INVENTORY` starting at `common+1`, `len ≤ sync_batch_size`, `remain_num = head − last_included`.
- Client sync windowing:
  - Requests additional inventory while `(inflight+queued) < fetch_threshold` and `remain_num > 0`; otherwise fetches.
- Ordered apply:
  - Applies blocks strictly in ascending order; buffers out‑of‑order; disconnects on invalid block.
- Tests:
  - All unit/handler tests above pass; loopback integration syncs 0→N deterministically.
- Interop signal:
  - Rust node completes HELLO with a java‑tron peer and progresses through at least one inventory→fetch→block cycle (manual run acceptable if CI lacks network).

---

6) Risks & Mitigations
- TCP framing ambiguity across java‑tron versions → Keep Varint default; add configurable U32BE/U32LE (already), and log framing negotiation.
- Inventory contiguity assumptions → Validate on the Rust side; if peer sends sparse/invalid, fallback to re‑request inventory or disconnect with `BadProtocol`.
- Out‑of‑order/missing blocks → Buffer with bounded memory (`max_blocks_in_queue`), use `ITEM_NOT_FOUND` handling, and backoff + retry.

---

7) Timeline (indicative)
- Day 1: Implement server reply flow + contiguous inventory builder + unit tests.
- Day 2: Finalize client windowing; refine fetch/apply; handler tests.
- Day 3: Loopback integration test; metrics polish; docs; manual interop smoke.

---

8) Ownership & Review
- Owner: <assign>
- Reviewer(s): <assign>

---

9) Pointers (Code Map)
- SYNC server handler: `rust-tron/crates/sync/src/handlers.rs`
- Summary helpers: `rust-tron/crates/sync/src/summary.rs`
- Sync engine loop: `rust-tron/crates/sync/src/engine.rs`
- Transport events: `rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs`
- Codec + messages: `rust-tron/crates/p2p-core/src/codec.rs`, `rust-tron/crates/p2p-core/src/message.rs`
- Config & examples: `rust-tron/crates/config/src/lib.rs`, `rust-tron/config.example.toml`

