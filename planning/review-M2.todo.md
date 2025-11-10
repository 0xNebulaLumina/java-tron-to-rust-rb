Title: M2 — Tron‑Compat Transport (TCP) + Seeds/DNS — Detailed Plan and TODOs

Status: planning (no code changes in this review)
Target: Achieve M2 acceptance as defined in drafts (successful HELLO with a java‑tron node; stable PING/PONG; seed bootstrap; DNS optional)

---

0) Context & Scope

- We focus solely on Milestone M2: Tron‑compatible TCP transport with seed dialing and basic liveness (HELLO, PING/PONG). No sync (M3) work here beyond what’s needed to surface protocol events cleanly.
- Current repo already contains a largely complete transport stack with codec, connection lifecycle, protocol handlers, and seed bootstrap. This plan enumerates the precise gaps and acceptance tasks to close M2 per the drafts.

References (key files):
- Codec: rust-tron/crates/p2p-core/src/codec.rs
- Message mapping: rust-tron/crates/p2p-core/src/message.rs, rust-tron/crates/proto/src/lib.rs
- Transport: rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs
- Connection lifecycle: rust-tron/crates/p2p-tron-compat/src/connection.rs
- Protocol handlers (HELLO, PING/PONG, DISCONNECT): rust-tron/crates/p2p-tron-compat/src/handlers.rs
- Discovery (seeds + DNS stub): rust-tron/crates/p2p-tron-compat/src/discovery.rs
- Node wiring (binary): rust-tron/crates/node/src/main.rs
- Config schema: rust-tron/crates/config/src/lib.rs, rust-tron/config.example.toml
- Status doc: rust-tron/IMPLEMENTATION_STATUS.md

---

1) M2 Goals & Acceptance Criteria

Goals
- Implement a TCP transport that is wire-compatible with java‑tron:
  - Framing: Protobuf Varint32 length prefix followed by “[type byte][protobuf payload]”.
  - Message codes exactly match java‑tron’s MessageTypes.java.
  - Protocol: HELLO handshake; PING/PONG liveness; DISCONNECT with ReasonCode mapping.
- Seed-based bootstrap, with DNS discovery optional.

Acceptance (Definition of Done)
- Live interop: Rust node connects to a running java‑tron peer, completes HELLO in both directions, and maintains a stable PING/PONG loop without disconnects for ≥ 2 minutes.
- Framing: Default “Varint” mode; round-trip tests for alternative modes exist (U32BE/U32LE) for investigative purposes.
- Seeds: Node dials at least one configured seed and reaches stable liveness.
- DNS: Documented as optional; either implemented or clearly marked as stubbed but not required for M2 acceptance.
- Documentation: README/IMPLEMENTATION_STATUS reflect M2 status accurately, with runbook for the interop smoke test.

---

2) Current State Snapshot

Already present (good)
- Codec supports Varint32 by default and alternative length prefixes; extensive varint tests exist.
- Message envelope and type codes match java‑tron; encode/decode round-trips covered by tests.
- TcpTransport wires connection events through MessageHandler so HELLO/PING/PONG are auto‑handled at the transport level.
- Connection lifecycle includes ping loop, activity/timeout checks, and disconnect reason mapping.
- Seed dialing exists; DNS discovery is scaffolded (returns empty).
- TRX backpressure drop logic is gated by config.
- Loopback integration test for HELLO/PING/PONG exists.

Gaps vs. M2 acceptance
- java‑tron interop: default in‑memory genesis differs from mainnet/testnet; current HELLO validation disconnects on genesis mismatch.
- DNS discovery: optional but currently stubbed; needs documentation to set user expectations.
- Interop test/runbook: loopback exists, but no documented live interop steps; acceptance is unverified.
- Documentation consistency: ensure M2 is reported accurately (not “complete” unless interop criteria are met).

---

3) Risks & Constraints (M2)

- Genesis parity: Without correct genesis/head ids, HELLO will fail by design.
- Multiple networks: mainnet vs testnet require distinct genesis ids; misconfiguration causes disconnect loop.
- DNS tree discovery: optional; implementing ENR/TXT parsing is non‑trivial; do not gate M2 on DNS.
- Net environments: NAT/egress firewalls may block outbound 18888; test environments must allow TCP.

Mitigations
- Provide config to select network and load known genesis ids; document how to point to mainnet/testnet.
- Make strict genesis validation configurable (interop mode) for early smoke tests; keep strict by default for safety.
- Treat DNS discovery as optional; document status; keep seeds sufficient for interop.

---

4) Detailed TODOs (M2)

4.1 Configuration & Node Wiring
- [ ] Add “interop mode” flag (CLI/env/config) to relax genesis strictness for initial live tests (log warning; still verify id size/format).
- [ ] Provide a way to source the expected genesis id for selected network:
      - Option A (preferred): ship known mainnet/testnet genesis ids as constants; select via `network.network_id`.
      - Option B: allow loading `genesis_hash` from config TOML.
- [ ] Expose all relevant P2P settings via env/CLI overrides (already exists; verify coverage in rust-tron/crates/config/src/lib.rs).
- [ ] Update node startup logs to clearly print selected network and the effective genesis id.

4.2 HELLO Handshake Parity & Liveness
- [ ] Verify HELLO fields parity with java‑tron: `from.node_id`, `version` (p2p), `code_version`, `node_type`, `lowest_block_num`, `genesis/solid/head (hash+number)`, `timestamp`.
- [ ] Inbound HELLO:
      - Adopt canonical `peer_id` from `from.node_id` (aliasing existing id) — present; add explicit test for alias path.
      - Validate genesis id size and (by default) equality; on mismatch use ReasonCode::IncompatibleChain.
      - Send our HELLO in response on first inbound HELLO (confirm bidirectional exchange for inbound).
- [ ] Outbound HELLO:
      - Ensure we send HELLO immediately after dial with proper addresses and chain ids.
      - Verify we accept peers with different p2p_version (log only), matching java‑tron behavior.
- [ ] PING/PONG:
      - Maintain periodic ping loop; record latency on PONG; disconnect on timeouts; verify intervals come from config.
- [ ] DISCONNECT mapping: map protocol/codec/timeout errors to appropriate ReasonCode consistently.

4.3 Framing & Codec
- [ ] Keep default `Varint` framing; confirm encode/decode of full HELLO payloads in tests.
- [ ] Extend golden tests to include Varint framing around HELLO and PING/PONG messages (not just raw varint lengths).
- [ ] Ensure max frame size guard matches java‑tron practical limits (32MB default) and is configurable.

4.4 Seed Bootstrap & DNS
- [ ] Seeds: Validate parsing of “host:port” with DNS resolution; add retry/backoff strategy and reasonable spacing between dials.
- [ ] Document required seed set for interop (example mainnet seeds) in README.
- [ ] DNS discovery (optional):
      - Keep stub, but add explicit logs when enabled indicating current status (experimental, may return empty).
      - Document as optional and not required for M2 acceptance.

4.5 Tests & Verification
- Unit
  - [ ] Message round‑trip tests include HELLO with realistic fields (nodeType, lowestBlockNum).
  - [ ] Transport handler tests: inbound HELLO triggers HELLO response; peer id aliasing path covered.
  - [ ] DISCONNECT reason mapping tests (timeout, bad protocol, incompatible chain).
- Integration (Rust‑only)
  - [ ] Loopback test asserts: NewConnection, bidirectional HELLO (handled internally), stable PING/PONG for ≥ N intervals without disconnect.
  - [ ] Negative: genesis mismatch results in IncompatibleChain disconnect; rate‑limit/timeout tests.
- Interop (manual smoke)
  - [ ] Documented runbook (see §5) to connect to a java‑tron node and validate HELLO + stable PING/PONG.
  - [ ] Capture logs showing successful exchange and no disconnects for ≥ 2 minutes.

4.6 Documentation & Status
- [ ] Update rust-tron/README.md with:
      - Interop prerequisites and config examples for mainnet/testnet.
      - Seed examples; note DNS is optional/experimental.
      - Default framing “Varint” is required for java‑tron; other codecs for test only.
- [ ] Align rust-tron/IMPLEMENTATION_STATUS.md to mark M2 as “complete” only after interop smoke passes;
      before that, mark “pending interop verification”. Add a short checklist.

---

5) Interop Smoke Test Runbook (Manual)

Prereqs
- A reachable java‑tron node (local docker or remote) listening on TCP 18888, with known network id (mainnet/testnet).
- OS firewall allows outbound TCP 18888.
- Known seed(s) for the target network or the explicit address of the java‑tron node.

Steps
1. Configure the Rust node:
   - Set `network.network_id` to match target network.
   - Provide `p2p.seed_nodes = ["<java-tron-host>:18888"]`.
   - Ensure `p2p.frame_codec = "Varint"`.
   - If using interop mode initially: set `p2p.interop_relax_genesis = true` (or equivalent), and monitor logs.
2. Start the Rust node:
   - Observe logs: listener bound; seed dialing; NewConnection; inbound/outbound HELLO accepted; periodic PING/PONG with latency.
3. Verify acceptance:
   - No disconnects for ≥ 2 minutes; periodic PING/PONG logged.
   - If disconnect occurs with `IncompatibleChain`, correct network selection or supply proper genesis id.

Artifacts to collect
- Node logs demonstrating: HELLO received/validated, HELLO responded (for inbound), PING/PONG cadence and stable connection.
- Optional: packet capture (tcpdump/Wireshark) to confirm Varint framing.

---

6) Definition of Done (Checklist)

- [ ] Rust node completes HELLO with a java‑tron peer and stays connected with stable PING/PONG for ≥ 2 minutes.
- [ ] Seeds dialing works reliably; at least one seed connects and stays live.
- [ ] DNS discovery documented as optional (implemented or clearly noted as stubbed) and disabled by default.
- [ ] Codec tests cover HELLO + PING/PONG framing under Varint; max frame size enforced.
- [ ] DISCONNECT reasons mapped and tested (timeout, bad protocol, incompatible chain).
- [ ] README updated with interop guidance and sample config; IMPLEMENTATION_STATUS reflects verified M2.

---

7) Timeline (Indicative)

- Day 1: Config finalization (genesis sourcing, interop flag), README updates, seed list examples.
- Day 2: Unit/integration tests for HELLO aliasing, DISCONNECT mapping, longer PING/PONG stability check.
- Day 3: Interop smoke session; iterate on config/logging; flip M2 to “complete” post‑verification.

---

8) Nice‑to‑Haves (Not required for M2)

- DNS discovery implementation (ENR/TXT parsing) behind a feature flag.
- Prometheus exporter for liveness/metrics.
- Automated interop harness (spins up java‑tron in docker and runs a scripted check).

---

Appendix — Quick Pointers in Code
- HELLO validation and response: rust-tron/crates/p2p-tron-compat/src/handlers.rs
- Ping loop and latency: rust-tron/crates/p2p-tron-compat/src/connection.rs
- Transport event flow: rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs
- Varint codec default: rust-tron/crates/p2p-core/src/codec.rs
- Message codes parity: rust-tron/crates/proto/src/lib.rs

