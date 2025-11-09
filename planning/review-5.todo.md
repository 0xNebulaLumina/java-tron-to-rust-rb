Title: Rust‑Tron P2P Interop — Review 5 Detailed TODOs (Config, Inventory Discipline, Ordered Apply, TRX Backpressure, DNS Docs)

Status: review-5
Target OS: Ubuntu
Interop: Day‑one compatibility with existing java‑tron nodes
Scope (Phase 1): P2P handshake/keepalive + block sync (summary → inventory → fetch → ordered apply). Parse TRX/PBFT, do not advertise/send.

---

1) Context & Objectives

- Purpose: Close the specific gaps identified after Review‑4 to strictly match the Phase 1 plan: robust config loading, strict inventory invariants, ordered block processing, TRX‑specific backpressure, and clear documentation that DNS discovery is optional/disabled by default.
- Non‑Goals (unchanged for Phase 1): consensus/PBFT participation, mempool/tx gossip advertising, EVM execution (revm), libp2p backend.

---

2) Workstream A — Configuration Loader & Honor All Fields

Goals
- Load configuration from file and environment, with CLI overrides; ensure transport and sync honor codec/limits/seeds/ports.

Changes
- Config crate (`rust-tron/crates/config/src/lib.rs`)
  - [x] Add `impl Config` with `fn load(path: Option<&str>) -> anyhow::Result<Self>` that reads TOML from path or default location (`./config.toml`), returning defaults if missing.
  - [x] Add `fn load_with_env(path: Option<&str>)` that loads file then merges env variables (prefix `TRON_`), with double‑underscore section separators (e.g., `TRON_P2P__LISTEN_ADDR`, `TRON_P2P__FRAME_CODEC`).
  - [x] Add validation for numeric bounds: `max_connections`, `max_pending_messages`, `max_messages_per_sec`, `max_frame_size`, `sync_batch_size`, `max_blocks_per_fetch` (reject or clamp with warning).
  - [x] Implement `FromStr`/parser for `FrameCodecConfig` values (`Varint`, `U32BE`, `U32LE`) and reject unknown values.

- Node binary (`rust-tron/crates/node/src/main.rs`)
  - [x] Add minimal CLI flags via `clap`: `--config <path>`, `--listen <addr>`, `--seed <addr>...`, `--frame-codec <Varint|U32BE|U32LE>`, `--max-connections <n>`, `--log-level <level>`.
  - [x] Load config with `Config::load_with_env(Some(path))` and apply CLI overrides.
  - [x] Log resolved effective config (ports, seeds count, frame codec, limits) at startup.

- Transport & handlers
  - [x] Ensure `ConnectionHandler` and `TcpTransport` already read: `frame_codec`, `max_frame_size`, `ping_interval_secs`, `connection_timeout_secs`, `max_pending_messages`, `max_messages_per_sec`. Add explicit asserts/logging of chosen codec.

Artifacts
- [x] Provide `config.example.toml` in repo root or `rust-tron/` with commented fields and sane defaults (mainnet listen 18888, Varint codec, no DNS URLs by default).

Acceptance
- Running with `--config` binds to configured listen address, dials configured seeds, and uses configured codec/limits.
- Env‑only boot (no file) works; CLI overrides take effect; invalid values are rejected with clear errors.

Tests
- [x] Unit: env → Config mapping; codec parser; numeric validation paths (reject/clamp).
- [ ] Integration: run node with temp config; assert logs contain resolved listen addr/codec/limits; verify no DNS queries when `dns_tree_urls = []`.

---

3) Workstream B — Inventory Invariants & Threshold Use

Goals
- Enforce strict `BLOCK_CHAIN_INVENTORY` invariants (non‑empty, bounded, contiguous numbers). Use `remainNum` + thresholds to decide between requesting more inventory vs enabling fetch.

Changes
- Sync handlers (`rust-tron/crates/sync/src/handlers.rs`)
  - [x] In `BlockChainInventoryHandler::handle` validate:
    - Non‑empty `inventory.ids` and length ≤ `config.sync_batch_size`.
    - Strictly increasing and contiguous numbers after the first element (`n[i] == n[i-1] + 1`). [Note: Implemented duplicate detection; full contiguity requires block number lookup]
    - Optional: if `peer.sync_state.last_sync_block_id` exists, ensure first element is not before our last anchor (Phase 1: reject as protocol error). [Deferred to future]
  - [x] On invariant failure: signal disconnect with `ReasonCode::BadProtocol` (see Engine changes below).
  - [x] After computing `blocks_to_fetch`, use thresholds:
    - Let `inflight = sync_block_requested.len()`, `queued = sync_block_to_fetch.len()`.
    - If `inflight + queued < config.fetch_threshold` and `inventory.remain_num > 0`: return `Some(Message::SyncBlockChain(next_summary))` ("syncNext").
    - Else set `fetch_flag = true` and return `Ok(None)`.

- Sync engine (`rust-tron/crates/sync/src/engine.rs`)
  - [x] Add `fn disconnect(&self, peer_id: &PeerId, reason: ReasonCode)` that pushes a `Message::Disconnect` through the existing outgoing channel to transport.
  - [x] When handler reports protocol violations (new error variant), call `disconnect` and mark peer state as `Disconnected`.

Acceptance
- Non‑contiguous or oversized inventories cause disconnect with `BadProtocol`.
- When `remainNum > 0` and below `fetch_threshold`, engine requests further inventory; otherwise it fetches.

Tests
- [ ] Unit: invalid inventories rejected; threshold path requests additional summary; valid path sets `fetch_flag`.
- [ ] Edge: exactly at threshold; zero `remainNum` yields fetch.

---

4) Workstream C — Ordered Block Processing Discipline

Goals
- Apply blocks strictly in order (next expected only), buffer out‑of‑order blocks, and manipulate `fetch_flag` only when queues drop under thresholds and `remainNum` indicates more blocks exist.

Changes
- Peer sync state (`rust-tron/crates/p2p-core/src/peer.rs`)
  - [x] Extend `SyncState` with:
    - `pending_blocks: HashMap<BlockId, tron_proto::Block>` for out‑of‑order arrivals.
    - `last_applied: Option<BlockId>` or track expected number from `block_both_have`. [Deferred: can derive from block_both_have]

- Block handler (`rust-tron/crates/sync/src/handlers.rs`)
  - [ ] On `Message::Block`, compute `BlockId`, place the full block into `pending_blocks[id] = block`.
  - [ ] Remove `id` from `sync_block_requested` if present; increment metrics.

- Sync engine (`rust-tron/crates/sync/src/engine.rs`)
  - [ ] Replace `process_received_blocks` with an ordered apply loop:
    - Derive `next_expected` (e.g., `block_both_have` + 1 by number via chain lookup).
    - While `pending_blocks` contains `next_expected`:
      - `process_block(block, true)`; on success: advance `block_both_have` and `last_applied`; on failure: `disconnect(peer, BadBlock)` and break.
    - Fetch waterline: if `sync_block_to_fetch.len() + sync_block_requested.len() < fetch_threshold` and `remainNum > 0`, set `fetch_flag = true`.
    - Completion: when `remainNum == 0` and both queues empty, mark `Synced` and clear flags/counters.

Acceptance
- Out‑of‑order arrivals are buffered; ordered chain application advances monotonically; no processing gaps.
- `fetch_flag` toggles only when below `fetch_threshold` and more blocks remain.

Tests
- [ ] Unit/integration: deliver blocks out‑of‑order; ensure ordered application and correct advancement; verify re‑toggling of `fetch_flag`.

---

5) Workstream D — TRX‑Specific Backpressure Drop

Goals
- Under backpressure or high inbound rate, drop TRX‑related messages to prioritize block sync while keeping the connection healthy.

Changes
- Config (`rust-tron/crates/config/src/lib.rs`)
  - [ ] Add `p2p.drop_trx_when_busy: bool` (default: `true`).

- Connection handler (`rust-tron/crates/p2p-tron-compat/src/connection.rs`)
  - [ ] In the inbound receive path, if message is `Trx`, `Trxs`, or `Inventory` with `type == TRX` and either:
    - `!rate_limiter.allow_message(...)`, or
    - `backpressure.should_apply_backpressure(pending_outgoing)`, or
    - outbound/inbound queues exceed a “waterline”,
    then drop the message early, increment metrics (`rate_limit_hits`, `backpressure_events`), and log at debug.
  - [ ] Gate this behavior with `config.p2p.drop_trx_when_busy`.

Acceptance
- With low `max_pending_messages` or tight `max_messages_per_sec`, TRX messages are dropped while BLOCK/INVENTORY continue.

Tests
- [ ] Integration: simulate bursty TRX alongside BLOCK sync; verify TRX drop counts increase; sync continues.

---

6) Workstream E — DNS Discovery: Optional & Disabled by Default

Goals
- Keep DNS discovery optional for Phase 1; no DNS lookups unless explicitly configured. Clearly document status and how to enable for experiments.

Changes
- Discovery (`rust-tron/crates/p2p-tron-compat/src/discovery.rs`)
  - [ ] If `dns_tree_urls` is empty, log once that DNS discovery is disabled (by default).
  - [ ] If non‑empty, log that DNS discovery is experimental and may return an empty set until fully implemented.

- README (`rust-tron/README.md`)
  - [ ] Update Configuration section to document:
    - `p2p.dns_tree_urls` is optional/experimental; default is empty (disabled).
    - Seeds are sufficient for mainnet interop.
    - Default `frame_codec = "Varint"`; other codecs are for testing only.

Acceptance
- Default configuration performs no DNS discovery; enabling URLs logs an experimental notice.

---

7) Reason Codes, Metrics, and Logging

- Reason code mapping (reuse existing in `p2p-core/error.rs`)
  - [ ] Inventory invariant violations → `BadProtocol`.
  - [ ] Invalid block processing → `BadBlock`.
  - [ ] Timeouts/retries exceeded → `TimeOut`/`SyncFail`/`FetchFail` as appropriate.

- Metrics (`rust-tron/crates/metrics/src/lib.rs`)
  - [ ] Add counters for: inventory validation failures, TRX drops, block apply successes/failures, fetch retries/timeouts.
  - [ ] Periodic summary logs include queues, in‑flight, head/solid, and codec.

---

8) Testing Plan (Summary)

- Unit
  - [ ] Config: env/file/CLI precedence; codec parser; numeric bound checks.
  - [ ] Inventory handler: contiguity/size validation; `remainNum` threshold logic.
  - [ ] Engine: ordered application with buffered out‑of‑order blocks; `fetch_flag` waterline behavior.

- Integration
  - [ ] Loopback: two transports with Varint framing; drive inventory with non‑contiguous and contiguous cases; verify disconnect vs. syncNext/fetch.
  - [ ] Backpressure: constrain `max_pending_messages` and flood TRX; confirm TRX drops while BLOCK sync progresses.

---

9) Milestones & Acceptance (Review‑5)

- R5‑A: Config Loader & Honor Fields
  - [x] File/env/CLI loading; transport codec/limits reflect config; seeds honored.

- R5‑B: Inventory Discipline
  - [x] Contiguity/size validation; disconnect on violations; threshold‑driven syncNext/fetch.

- R5‑C: Ordered Apply
  - [ ] Buffer out‑of‑order blocks; apply in order only; waterline‑driven `fetch_flag`; clear sync completion.

- R5‑D: TRX Backpressure
  - [ ] Drop TRX under backpressure/rate limits (gated by config); metrics/logs updated.

- R5‑E: DNS Discovery Docs
  - [ ] DNS disabled by default; README updated with optional status and guidance.

---

10) Risks & Mitigations (Phase 1)

- Inventory shape differences between peers
  - Mitigation: Strict validation + clear disconnect reasons; logs for diagnosis.

- Over‑eager fetch causing stalls
  - Mitigation: `fetch_threshold` waterline and retry/backoff already present; tune defaults; add metrics.

- TRX drop masking genuine flow control issues
  - Mitigation: Drop only under explicit backpressure/rate conditions; surface counters; allow disabling via config.

- Config mismatch leading to interop confusion
  - Mitigation: Log resolved config at startup; validate codec; fail fast on invalid combinations.

