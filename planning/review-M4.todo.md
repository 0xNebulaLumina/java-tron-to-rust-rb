Title: M4 — Robustness & Metrics Review & TODOs

Status: planning
Scope: Hardening the P2P + Sync stack for stability under churn and misbehavior, and exposing actionable Prometheus metrics + improved structured logging. Target: Ubuntu. Interop: Compatible with java-tron peers.

---

1) Goals & Outcomes

- Robustness: Enforce timeouts, retries with backoff, correct ReasonCode disconnects, and bounded queues to stay healthy under adverse network conditions.
- Metrics: Expose a Prometheus `/metrics` endpoint with clear counters/gauges/histograms for P2P, Sync, and Block processing. Keep cardinality low.
- Logging: Provide structured logs with optional JSON output and consistent fields (peer_id, msg_type, reason_code).
- Acceptance (M4):
  - Node remains stable under churn; no panics; bounded memory growth; backpressure avoids overload; TRX drops under pressure when enabled.
  - `/metrics` returns non-empty payload with key series populated during runtime activity.
  - Timeouts trigger retries and then disconnect with appropriate ReasonCode; metrics reflect timeouts, retries, and disconnects.
  - Sync engine applies a sync-level timeout; fetch timeouts already exist; both reflected in metrics and logs.

---

2) Current State Snapshot (as of review)

- Robustness building blocks present:
  - RetryPolicy, TimeoutTracker, RateLimiter, BackpressureController exist and are used in sync and connection handlers.
  - ReasonCode mapping implemented in `tron-p2p-core` errors.
  - Backpressure and rate limiting enforced in `p2p-tron-compat` connection handler; TRX messages can be dropped under pressure.
- Metrics:
  - `MetricsCollector` exists (P2P/Sync/Block metrics) with getters and a console summary. No Prometheus registry/exporter wired; limited increments in transport; more in sync.
- Gaps blocking M4 acceptance:
  - No Prometheus HTTP endpoint; no registry; metrics not incremented in transport for key events (connect/disconnect, bytes, drops, rate-limit hits).
  - Sync-level timeout is constructed but not enforced in the sync loop.
  - No tests or runbook for metrics/robustness behaviors.

---

3) Acceptance Criteria (detailed)

- Prometheus
  - `/metrics` HTTP endpoint binds (default localhost) and exports counters/gauges/histograms with stable names and documentation strings.
  - Includes: p2p_active_connections, p2p_messages_sent_total, p2p_messages_received_total, p2p_bytes_{sent,received}_total, p2p_rate_limit_drops_total, p2p_backpressure_drops_total, p2p_latency_seconds (histogram), sync_sessions_{started,completed,failed}_total, sync_fetch_{requests,timeouts,retries}_total, sync_blocks_{fetched,processed,rejected}_total, chain_head, solid_block.
- Robustness
  - Fetch timeout causes retry with exponential backoff; on exceeding retry limit disconnects with ReasonCode::FetchFail.
  - Sync request timeout causes retry/backoff; on exceeding retry limit disconnects with ReasonCode::SyncFail.
  - Inactivity/ping timeouts result in ReasonCode::TimeOut; no tight reconnect loops.
  - Backpressure prevents unbounded pending messages; TRX dropping when enabled increments a counter and logs a structured event.
- Logging
  - JSON output toggleable via config/CLI; logs include peer_id, msg_type, reason_code where applicable.
- Tests
  - Integration: loopback tests verify rate limit/backpressure behavior and that metrics counters increase.
  - Unit: metrics registration/export smoke test; retry/backoff logic already covered; add coverage for sync timeout path.

---

4) Detailed TODOs

4.1 Prometheus Exporter & Registry

- Design
  - Use `prometheus` crate for registry + metric types; consider `axum` for a lightweight HTTP endpoint at `/metrics`.
  - Keep Prom-specific code inside `tron-metrics` crate and expose:
    - `start_http_exporter(addr: SocketAddr, registry: Registry)`
    - Metric handles (counters/gauges/histograms) returned or accessible via a singleton/state in `tron-metrics`.
  - Configuration (new): `metrics.enable` (bool, default true), `metrics.http_addr` (string, default `127.0.0.1:9615`).

- Mapping & Naming (preliminary)
  - p2p_active_connections: gauge
  - p2p_connections_total, p2p_disconnections_total, p2p_connection_failures_total: counters
  - p2p_messages_sent_total, p2p_messages_received_total: counters
  - p2p_bytes_sent_total, p2p_bytes_received_total: counters
  - p2p_rate_limit_drops_total, p2p_backpressure_drops_total: counters
  - p2p_message_latency_seconds: histogram (buckets: 5ms..5s, exp)
  - sync_sessions_{started,completed,failed}_total: counters
  - sync_fetch_{requests,timeouts,retries}_total: counters
  - sync_blocks_{fetched,processed,rejected}_total: counters
  - chain_head, solid_block: gauges

- Wire-up tasks
  - Add `prometheus`, `axum` (or `hyper`) deps to `tron-metrics`.
  - Expose a global registry and typed metrics (struct holding Counter, Gauge, Histogram). Provide a safe initializer used once by `tron-node`.
  - Implement `/metrics` handler that gathers from registry and returns text format.
  - Node startup: read config; if enabled, call `tron_metrics::start_http_exporter` and log bound address.

- Instrumentation tasks
  - Transport (p2p-tron-compat):
    - Increment connections_total/active gauge on connect/disconnect.
    - Track bytes_{sent,received}_total in connection handler when send/recv succeed.
    - Increment messages_{sent,received}_total; by_type labels are useful but default to aggregate to avoid cardinality blowup; if by_type is added, limit to core sync types.
    - Increment rate_limit_drops_total and backpressure_drops_total at the exact drop paths.
    - Observe message latency on ping/pong round-trip (or derive from existing timing) into histogram.
  - Sync Engine:
    - Record sync_sessions_* at start/completion/failure.
    - Record fetch_requests_sent/blocks_fetched/fetch_timeouts/fetch_retries.
    - Record blocks_processed/rejected and update chain_head/solid_block gauges.

- Tests
  - Unit: initialize registry, increment a subset of metrics, `gather()` and assert metric family names exist.
  - Integration (optional): spawn exporter on ephemeral port and scrape once using a client within test; skip on CI if networking constraints apply.

4.2 Logging Improvements (structured + JSON)

- Add config keys: `logging.level` (existing via env), `logging.format` in node ("text"|"json").
- Extend `tron_metrics::init_logging()` to support JSON format; accept env override.
- Ensure logs include fields: peer_id, msg_type, reason_code; audit log statements in handlers to add these consistently.

4.3 Timeout & Retry Enforcement (Sync + Transport)

- Sync-level timeout
  - Enforce `sync_timeout_tracker` in `SyncEngine` loop: if `last_sync_request_time` exceeds `sync_timeout_secs`, increment timeout and retry counters; apply `RetryPolicy`; on max attempts, disconnect with ReasonCode::SyncFail, record sync_sessions_failed.
  - Return queued IDs when bailing out so engine can try other peers.
- Fetch path (already present)
  - Confirm backoff delay and retry counters are reflected in metrics; ensure we do not exceed `max_blocks_per_fetch` and guard memory.
- Transport inactivity
  - Already enforced via last activity and ping/pong; instrument metrics on timeout disconnects; ensure there’s no immediate reconnect loop.

4.4 Rate Limiting & Backpressure

- Inbound
  - Already applies per-connection RateLimiter; increment `p2p_rate_limit_drops_total` when exceeding.
- Outbound
  - Ensure backpressure controller decisions increment `p2p_backpressure_drops_total` when dropping sends (TRX drops and any other non-critical messages).
- Configuration validation
  - Validate `max_pending_messages`, `max_messages_per_sec` and document safe defaults in README.

4.5 ReasonCode Matrix & Disconnect Semantics

- Validate and document mapping in code comments and README:
  - BadProtocol: malformed frames, decode errors, invalid HELLO fields.
  - UnexpectedIdentity: HELLO missing/invalid node_id length.
  - IncompatibleVersion / IncompatibleChain: policy-dependent for HELLO chain mismatch (genesis/head/solid);
  - TimeOut: inactivity or missing pong.
  - SyncFail/FetchFail: max retries exceeded in sync/fetch stages.
  - BadBlock: invalid block while applying.
- Ensure disconnect sends `DisconnectMessage` and tears down internal state (remove from managers, purge queues) before closing.

4.6 Memory Bounds, Queues, and Cleanup

- Enforce queue size caps using `sync.max_blocks_in_queue`; when exceeded, drop oldest or pause requesting more inventory; increment a `sync_queue_overflow_total` metric.
- On peer disconnect: return in-flight `sync_block_requested` items to queue or discard with metrics; reset fetch_flag.
- Add TODO comments where full fork handling would be added later.

4.7 Configuration Additions

- `tron-config` changes:
  - Add `[metrics]` section: `enable` (bool, default true), `http_addr` (string, default "127.0.0.1:9615").
  - Add `[logging]` section (optional): `format` = "text"|"json".
- `tron-node` CLI flags:
  - `--metrics-http` to override bind address; `--log-format json|text`.
- Validation: ensure ports and addresses parse and fail fast with helpful errors.

4.8 Documentation & Runbook

- README updates:
  - Prometheus usage, sample config, common panels.
  - Tuning guidance: rate limits, backpressure thresholds, timeouts.
- Runbook sections:
  - How to check health: `/metrics` scrape, key counters, troubleshoot disconnects by ReasonCode.
  - How to simulate stress (env vars/tests) and interpret metrics.

---

5) Work Breakdown (suggested PRs)

- PR#1: Metrics exporter + config
  - Add prometheus + axum in `tron-metrics`; config + node wiring; minimal metric registration; docs.
- PR#2: Instrumentation across transport + sync
  - Increment all counters/gauges; latency histogram; cover drop paths; tests for registry gather.
- PR#3: Timeout & retry enforcement + tests
  - Enforce sync timeout; ensure metrics increments and ReasonCodes; add integration tests for rate limiting/backpressure and timeout behavior.

---

6) Test Plan (detailed)

- Unit
  - Metrics registry smoke test: register, increment, gather, assert families present.
  - Sync timeout path: set extremely low `sync_timeout_secs`, simulate pending sync; assert retry then ReasonCode::SyncFail.
  - Backpressure and rate limiter logic: already covered in robust.rs; extend with metrics counters assertions via injected hooks.
- Integration (loopback)
  - Rate limiter: set `max_messages_per_sec=3`, flood inbound; expect drops and `p2p_rate_limit_drops_total > 0`, no disconnect.
  - Backpressure: reduce `max_pending_messages`, send many TRX; expect `p2p_backpressure_drops_total > 0` and sustained connection.
  - Exporter: start metrics HTTP on ephemeral port; perform a single in-process HTTP GET and assert body contains known metric names; skip if network disabled.

---

7) Risks & Mitigations

- Metrics cardinality explosion
  - Avoid unbounded labels (peer_id) in metrics; log peer_id, but keep Prom metrics aggregate or with low-cardinality labels (e.g., message_class). Document policy.
- Exporter lifecycle and shutdown
  - Gracefully stop the HTTP server on Ctrl+C; tolerate during tests; bind only on localhost by default.
- Overhead from histograms
  - Use coarse buckets; allow disabling histograms by config if needed.

---

8) File‑Level TODO Index

- rust-tron/crates/metrics/src/lib.rs
  - Add registry, prometheus metric types, exporter server, JSON logging option.
- rust-tron/crates/config/src/lib.rs
  - Add `[metrics]` + `[logging]` structs/defaults; parse CLI overrides; validate.
- rust-tron/crates/node/src/main.rs
  - Wire metrics exporter start; CLI flags; propagate logging format; log bound metrics address.
- rust-tron/crates/p2p-tron-compat/src/connection.rs
  - Increment metrics on send/recv, rate-limit/backpressure drops; record bytes and latency; add structured fields consistently.
- rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs
  - Increment connect/disconnect counters; maintain active connections gauge.
- rust-tron/crates/sync/src/engine.rs
  - Enforce sync_timeout_tracker; increment sync sessions/retries/timeouts; enforce queue caps; cleanup on disconnect.
- rust-tron/crates/sync/src/handlers.rs
  - Increment blocks processed/rejected; update head/solid gauges; ensure invalid inventory triggers disconnect via caller.

---

9) Milestone Exit Checklist

- [ ] `/metrics` endpoint serves data and includes all listed series
- [ ] Transport and sync instrumentation populate counters under normal operation
- [ ] Sync-level timeout enforced and visible in logs/metrics
- [ ] Backpressure/rate limit drops counted without destabilizing connections
- [ ] ReasonCode mapping documented and validated via tests/logs
- [ ] README/runbook updated with config, scraping, and tuning guidance

