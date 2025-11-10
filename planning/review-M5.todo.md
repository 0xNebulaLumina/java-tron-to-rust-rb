Title: M5 — Robustness & Metrics (java-tron interop) — Detailed Plan and TODOs

Status: review
Target OS: Ubuntu
Scope: Implement robustness hardening and metrics per M5 in draft.planning.md
Interop: Preserve on‑wire compatibility (do not change wire format)

---

1) Objectives & Non‑Goals

- Objectives (M5)
  - Enforce timeouts (sync and fetch) and apply retries/backoff.
  - Standardize disconnect reasons mapped to `Protocol.ReasonCode`.
  - Add peer ban windows (temporary bans by reason; admission checks on dial/accept).
  - Add metrics with a Prometheus exporter and structured logging categories.
  - Keep java‑tron wire format intact (type byte + protobuf; varint framing default).

- Non‑Goals (M5)
  - No protocol changes; no PBFT participation; no libp2p.
  - No full tx gossip behavior; only safe parsing + optional drop under pressure.

---

2) Current State (quick inventory)

- Timeouts: Fetch timeout (active), connection idle/ping timeouts (active). Sync timeout tracker created but not enforced.
- Retries: `RetryPolicy` exists and used for block fetch only.
- Disconnect reasons: Mapped in `tron-p2p-core/src/error.rs`, used in several places; coverage not consistent.
- Backpressure/rate limit: Present; TRX drop path present in connection receive loop when enabled.
- Ban lists: Not implemented.
- Metrics: In‑memory collector, no Prometheus exporter; instrumentation coverage is partial.
- Logging: `tracing` enabled; categories not consistently applied as spans/targets.

---

3) Workstreams & Detailed TODOs

3.1 Sync Timeouts (END‑to‑END)

- Goal: Enforce SYNC timeout and retries similar to FETCH.
- TODO
  - [ ] Track `last_sync_request_time` and check via `sync_timeout_tracker.is_timed_out(...)` (rust-tron/crates/sync/src/engine.rs).
  - [ ] On SYNC timeout: increment failure count, apply `RetryPolicy` backoff, re‑issue SYNC if allowed; otherwise disconnect with `ReasonCode::SyncFail`.
  - [ ] Reset `sync_failure_count` on successful inventory receipt.
  - [ ] Emit metrics: `sync.fetch_timeouts` equivalent for SYNC, e.g., `sync.sync_timeouts`.
  - [ ] Tests: unit test for timeout -> retry -> disconnect sequence with small timeouts.

3.2 Fetch Timeouts (REFINE)

- Goal: Keep existing behavior, add clearer metrics and logs.
- TODO
  - [ ] Increment `sync.fetch_retries` on retry; add per‑peer log with backoff delay.
  - [ ] Add histogram for fetch latency (from send to first block received).
  - [ ] Tests: verify requeueing requested IDs on timeout and that retries obey backoff.

3.3 Disconnect Reasons (CONSISTENCY)

- Goal: Uniform mapping and usage across handlers/transports.
- TODO
  - [ ] Inventory invariant violations -> `BadProtocol` with disconnect (rust-tron/crates/sync/src/handlers.rs).
  - [ ] Invalid block processing -> `BadBlock` with disconnect (already done in part; audit for all paths).
  - [ ] Handshake mismatches (genesis/node_id) -> `IncompatibleChain` / `UnexpectedIdentity` (ensure both inbound/outbound paths).
  - [ ] Timeouts: distinguish `TimeOut` (connection inactivity) vs `SyncFail`/`FetchFail` (operation failures).
  - [ ] Add unit tests for mapping and for emitted disconnect messages.

3.4 Peer Ban Windows (NEW)

- Goal: Temporarily ban misbehaving peers by reason and duration; consult on dial/accept.
- Design
  - In‑memory `BanManager` keyed by `PeerId` with entries: `reason`, `until`, `offense_count`.
  - Configurable durations per reason in `tron-config` (e.g., `ban_durations`: bad_block=3600s, bad_protocol=900s, timeout=300s).
  - Admission checks: on inbound accept and before outbound dial; if banned and `now < until`, reject/skip.
  - Increment offense_count and extend window on repeated offenses.
- TODO
  - [ ] Add `BanManager` (location: rust-tron/crates/p2p-core or p2p-tron-compat as a submodule), thread‑safe.
  - [ ] Add config: `p2p.ban_window_secs.{bad_block,bad_protocol,timeout,sync_fail,fetch_fail}` with sensible defaults.
  - [ ] Integrate in `tcp_transport` accept loop and dial path; log and metric on ban hits.
  - [ ] Provide helper `ban_peer(peer_id, reason)` invoked by sync/handlers on severe offenses.
  - [ ] Tests: ban insertion/expiry; admission check blocks peer; repeated offenses extend ban.

3.5 Backpressure & Rate Limiting (HARDEN + METRICS)

- Goal: Ensure block sync proceeds; TRX dropped under pressure with observability.
- TODO
  - [ ] Expose config knobs in `tron-config`: already present (max_messages_per_sec, max_pending_messages, drop_trx_when_busy). Validate boundaries.
  - [ ] Increment metrics on: TRX drops, rate limit hits, backpressure events (rust-tron/crates/metrics/src/lib.rs).
  - [ ] Tests: drive synthetic pressure (low limits) and assert TRX drops while BLOCK/INVENTORY continue.

3.6 Metrics & Prometheus Exporter (NEW)

- Goal: Provide operational visibility with Prometheus.
- Metrics scope
  - P2P: peers_total/active, messages_sent/received (by type), bytes sent/received, rate_limit_hits, backpressure_events, disconnections (by reason).
  - Sync: sessions_started/completed/failed, blocks_fetched, fetch_timeouts/retries, blocks_pending, highest_block_seen.
  - Blocks: processed/rejected/orphaned, processing_time histogram.
- TODO
  - [ ] Create registry and define counters/gauges/histograms mapped from MetricsCollector fields.
  - [ ] Expose HTTP `/metrics` server in `tron-node` (small Hyper/Axum service) with port from config (e.g., `metrics.listen_addr`).
  - [ ] Wire instrumentation: call sites in transport, handlers, sync engine to increment metrics (send/receive, drops, timeouts, retries, disconnects).
  - [ ] Document how to scrape via Prometheus; provide example config.
  - [ ] Tests: unit for metric registration and a smoke test serving `/metrics`.

3.7 Logging Categories & Spans (CLEANUP)

- Goal: Consistent tracing categories/spans for p2p/sync/codec/peer/metrics.
- TODO
  - [ ] Add `tracing::instrument` spans to key paths: SYNC request/response, FETCH send/receive, block apply.
  - [ ] Use structured fields: `peer_id`, `msg_type`, `block_num`, `reason`.
  - [ ] Document `RUST_LOG` examples and JSON logging option.

3.8 Configuration (EXTEND + VALIDATE)

- TODO
  - [ ] Add `metrics.listen_addr` (default `127.0.0.1:9898`).
  - [ ] Add ban window durations under `p2p` or a new `ban` section; update validation ranges.
  - [ ] Ensure env overrides documented and parsed (e.g., `TRON_METRICS__LISTEN_ADDR`).

---

4) File‑Level Changes (planned)

- rust-tron/crates/sync/src/engine.rs
  - Enforce SYNC timeout/backoff; integrate metrics for SYNC timeouts/retries; consistent disconnect reasons.
- rust-tron/crates/sync/src/handlers.rs
  - Ensure inventory validation failure triggers `BadProtocol` disconnect; reset sync counters on success.
- rust-tron/crates/p2p-tron-compat/src/connection.rs
  - Increment metrics for rate limits, TRX drops, backpressure; keep existing TRX drop logic guarded by config.
- rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs
  - Admission checks with `BanManager` on accept/dial; emit ban metrics.
- rust-tron/crates/p2p-core/src/robust.rs (or new module)
  - Add `BanManager` + reason→duration mapping helpers.
- rust-tron/crates/metrics/src/lib.rs
  - Bridge to Prometheus: define and export metrics via a registry, or create a new `metrics-exporter` module if preferable.
- rust-tron/crates/node/src/main.rs
  - Spawn metrics HTTP server; log endpoint; honor config/env overrides.
- rust-tron/crates/config/src/lib.rs
  - Add metrics listen addr; ban duration config; validation + env parsing.

---

5) Acceptance Criteria

- Timeouts
  - SYNC timeouts trigger retries with exponential backoff and eventually disconnect `SyncFail` after max attempts.
  - FETCH timeouts recorded; retries/backoff behavior observable via logs and metrics.
- Disconnect reasons
  - Inventory invariant violation -> `BadProtocol`; invalid block -> `BadBlock`; handshake mismatch -> `IncompatibleChain`/`UnexpectedIdentity`.
- Ban windows
  - Post‑disconnect, peer is rejected on dial/accept for configured window; ban hit counter increments.
- Metrics
  - `/metrics` exposes counters/gauges/histograms; values change during local runs; example Prometheus scrape config provided.
- Backpressure
  - Under pressure, TRX messages are dropped (if enabled) while block sync proceeds; drops counted.
- Logging
  - Tracing shows structured events with consistent categories and spans.

---

6) Test Plan

- Unit
  - Timeout trackers for SYNC/FETCH; RetryPolicy scheduling; BanManager expiry/admission; metrics registration.
- Integration (Rust‑only)
  - Loopback: induce fetch timeout; confirm retries/backoff and disconnect after max attempts.
  - TRX backpressure: force drops; ensure block sync continues; counters increment.
  - Metrics: start node and GET `/metrics`; assert presence of expected series.
- Interop (deferred beyond M5)
  - Wire capture against java‑tron to ensure no wire regression (already covered in earlier milestones; re‑verify after M5 changes).

---

7) Config Matrix (defaults)

- p2p
  - `max_messages_per_sec`: 100
  - `max_pending_messages`: 1000
  - `drop_trx_when_busy`: true
  - `ban_window_secs`: { bad_block: 3600, bad_protocol: 900, sync_fail: 600, fetch_fail: 600, timeout: 300 }
- sync
  - `sync_timeout_secs`: 120
  - `block_fetch_timeout_secs`: 60
  - `max_sync_retries`: 5
- metrics
  - `listen_addr`: 127.0.0.1:9898

---

8) Rollout Plan (PRs)

1. SYNC timeout enforcement + tests.
2. BanManager + config + admission checks + tests.
3. Metrics exporter + instrumentation + docs.
4. Backpressure metrics + TRX drop counters + tests.
5. Logging spans/categories polish.

---

9) Risks & Mitigations

- Over‑disconnect due to aggressive timeouts
  - Mitigation: conservative defaults; backoff; metrics to observe; configurable.
- Ban false positives (e.g., flaky networks)
  - Mitigation: separate reasons with shorter defaults; expire bans quickly on `TimeOut`.
- Metrics overhead
  - Mitigation: lightweight counters; optional histograms; allow disabling exporter.

---

10) Notes

- All changes are internal robustness/observability; wire compatibility remains intact.
- Prefer minimal, targeted changes; keep behavior aligned with java‑tron expectations where relevant.

