I want to rewrite `java-tron` in rust

we will probably use revm to handle evm-type txs

important:
+ keep the original java codes inside `java-tron/`
+ our new rust codes should sit inside `rust-tron/`
+ outline the architecture design, but focus on p2p (to sync blocks) at the moment, we will add other parts in the future
+ you can look into `java-tron` codes if it helps

---

• Here’s a thoughtful, structured plan focused on designing the Rust rewrite’s P2P for block sync, grounded in the java-tron code structure you’ve kept in java-tron/.

Restatement

- Goal: Rewrite java-tron in Rust, focusing first on P2P to sync blocks; keep existing Java code in java-tron/, place Rust in rust-tron/. Later, use revm for EVM execution.
- Output now: A detailed, multi-option architecture and plan (no implementation), with emphasis on P2P block sync.

Open Questions

- Interop now or later: Do you need our Rust node to interoperate with existing java-tron mainnet nodes from day one, or is a Rust-only network acceptable initially?
- Transport: Do you prefer using rust-libp2p (Kademlia/Gossipsub/QUIC) or a custom TCP/UDP stack compatible with java-tron’s P2P service?
- Security: Should we add Noise/TLS for encrypted sessions, or match java-tron’s current transport?
- Discovery: Should we replicate java-tron’s discovery (DISCOVER_* messages) or start with static seed bootstrapping/DNS?
- Scope for phase 1: Is it okay to postpone TRX gossip and PBFT to later phases and focus purely on block sync?
- OS targets: Which platforms (Linux distros) are target environments for running and testing?

What the Java Code Tells Us (P2P + Sync Path)

- P2P stack is split: transport is external (org.tron.p2p), java-tron handles messages + sync orchestration.
    - Boot + config + P2P start: java-tron/framework/src/main/java/org/tron/core/net/TronNetService.java:1
    - Event glue: java-tron/framework/src/main/java/org/tron/core/net/P2pEventHandlerImpl.java:1
    - Message framing: “type byte” + protobuf payload (see getSendBytes): java-tron/chainbase/src/main/java/org/tron/common/overlay/message/Message.java:1
    - Message types/codes: java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java:1
    - Hello handshake content (genesis/solid/head IDs, version, nodeType): java-tron/framework/src/main/java/org/tron/core/net/message/handshake/HelloMessage.java:1
    - Block sync flow:
        - SYNC_BLOCK_CHAIN request (sparse chain summary): java-tron/framework/src/main/java/org/tron/core/net/message/sync/SyncBlockChainMessage.java:1
        - BLOCK_CHAIN_INVENTORY reply (contiguous block ids + remain count): java-tron/framework/src/main/java/org/tron/core/net/message/sync/ChainInventoryMessage.java:1
        - FETCH_INV_DATA request for missing blocks: java-tron/framework/src/main/java/org/tron/core/net/message/adv/FetchInvDataMessage.java:1
        - BLOCK responses (+ PBFT commits optionally): java-tron/framework/src/main/java/org/tron/core/net/messagehandler/FetchInvDataMsgHandler.java:1
        - Sync orchestration and queues: java-tron/framework/src/main/java/org/tron/core/net/service/sync/SyncService.java:1
        - Peer state and queues: java-tron/framework/src/main/java/org/tron/core/net/peer/PeerConnection.java:1
        - TronNetDelegate (abstraction for chain/storage/validation): java-tron/framework/src/main/java/org/tron/core/net/TronNetDelegate.java:1
    - Protobuf schema (HelloMessage, Inventory, ChainInventory, ReasonCode): java-tron/protocol/src/main/protos/core/Tron.proto:614

Solution Exploration (Transport/Stack Options)

- Option A: Custom Tokio TCP/UDP transport, match java-tron wire format
    - Pros: Direct path to mainnet interop; full control over framing/timeouts; preserves message codes (type byte + protobuf).
    - Cons: Must implement connection mgmt, discovery, NAT traversal, rate limiting, backpressure; takes time.
    - Fit: Best if cross-compatibility is an early requirement.
- Option B: rust-libp2p (Kademlia for discovery, Gossipsub for gossip, RequestResponse for RPC-like exchange, QUIC)
    - Pros: Mature, scalable; less boilerplate; NAT traversal; stream multiplexing; production-ready features.
    - Cons: Not interoperable with java-tron transport unless we add a second “compat” transport; custom protocol mapping needed.
    - Fit: Best for fast iteration + robust foundation; add java-tron compat as a second transport later.
- Option C: Hybrid from day 1 (libp2p for “Rust network”; a parallel Tron-compat TCP for mainnet)
    - Pros: Quick progress + eventual interop; flexible deployments.
    - Cons: Highest complexity up front; two transports to maintain.

Recommendation

- Phase 1–2: Use rust-libp2p for the primary P2P (RequestResponse protocol for SYNC/FETCH style flows; optional Gossipsub later for INV broadcasts). Build protocol messages with prost from Tron.proto to
ensure payload parity. Implement the same sync state machine as java-tron.
- Phase 3: Add a “Tron-compat TCP transport” behind a Transport trait to interoperate with java-tron (replicate type-byte + protobuf payload and stream framing; reuse the same handlers/logic). This preserves
long-term interoperability with the existing ecosystem.
- Rationale: Faster delivery, strong maintainability, easier scaling; we keep compatibility path available without blocking early progress.

Architecture (Rust)

- Workspace layout (kept separate from java code):
    - rust-tron/Cargo.toml (workspace)
    - rust-tron/crates/proto: prost-build for Tron.proto + any extra p2p messages
    - rust-tron/crates/types: newtypes + conversions (BlockId, Hash, PeerId, etc.)
    - rust-tron/crates/p2p-core: transport-agnostic P2P interface + codecs + handlers
    - rust-tron/crates/p2p-libp2p: libp2p-based Transport impl (Kademlia, RequestResponse, optionally Gossipsub)
    - rust-tron/crates/p2p-tron-compat: TCP codec + framing for java-tron compatible mode
    - rust-tron/crates/sync: sync orchestration (chain summary -> inventory -> fetch -> block apply), mirroring java-tron SyncService
    - rust-tron/crates/chain-adapter: trait (like TronNetDelegate) + an in-memory stub; later a RocksDB-backed impl
    - rust-tron/crates/node: binary that wires components (config, p2p, sync, adapter)
    - rust-tron/crates/metrics: tracing + prometheus exporters
    - rust-tron/crates/config: load config file/env (ports, seeds, limits, network id)
- Key traits and boundaries:
    - Transport: connect, listen, send_frame, subscribe, request_response; pluggable impls (libp2p, tron-compat).
    - Codec: exact mapping to java message codes + protobuf payload (MessageTypes enum parity from java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java:1).
    - ChainAdapter (TronNetDelegate equivalent): methods for head/solid/genesis id, containBlockInMainChain, getBlockIdByNum, processBlock, validSignature, isBlockUnsolidified, etc. (see
    TronNetDelegate.java:1).
    - SyncEngine: state machine following java-tron’s SyncService (SyncService.java:1) and message handlers (ChainInventoryMsgHandler.java:1, FetchInvDataMsgHandler.java:1, SyncBlockChainMsgHandler.java:1).
    - PeerManager: tracks peers, states (TronState), per-peer queues, rate limits, and health (PeerConnection.java:1 logic mirrored).
    - MessageHandlers: modular handlers per message type with shared context (config, metrics, peer manager, chain adapter).

P2P Block Sync Design (Parity with java-tron)

- Handshake (P2P_HELLO)
    - Send HelloMessage with fields from ChainAdapter: genesis, solid, head, node type, network id, codeVersion (HelloMessage.java:1; Tron.proto:614).
    - Compute sync direction by comparing head numbers; set needSyncFromPeer/us states (PeerConnection.onConnect logic in PeerConnection.java:1).
- Chain summary request (SYNC_BLOCK_CHAIN)
    - Build sparse summary over [low..head], mix fork path and queued pending (SyncService.getBlockChainSummary in SyncService.java:1).
    - Peer replies with BLOCK_CHAIN_INVENTORY (contiguous block ids + remainNum), we enqueue and set fetchFlag or syncNext based on thresholds (ChainInventoryMsgHandler + SyncService).
- Fetch blocks (FETCH_INV_DATA)
    - Split requests per peer with MAX_BLOCK_FETCH_PER_PEER caps; track requestBlockIds cache; set per-peer syncBlockRequested (SyncService.startFetchSyncBlock).
- Receive blocks (BLOCK)
    - Validate order with peer.getSyncBlockToFetch().peek() and process in handleSyncBlock loop; on success, advance blockBothHave and continue syncing; on failure, disconnect or ban per reason
    (SyncService.handleSyncBlock + TronNetDelegate.processBlock).
- Keepalive/rate limiting
    - P2P_PING/PONG; fair sending of requests; drop over-limit TRX inv; per-peer caches for INV spread/receive to avoid abuse (InventoryMsgHandler.java:1).

Message Encoding/Protocol

- Payloads: Use prost for Tron.proto to match Java (ensures interoperability for HelloMessage, ChainInventory, Inventory, Block, etc.).
- Envelope: Conform to java-tron “type byte + protobuf” at the Message layer (Message.getSendBytes in java-tron/chainbase/src/main/java/org/tron/common/overlay/message/Message.java:1).
- Framing:
    - For libp2p: embedded length framing is handled by RequestResponse; we carry “type byte + protobuf” as the response body to stay compatible with Java payload format.
    - For tron-compat TCP: replicate whatever framing java-tron’s org.tron.p2p library uses; if not fully specified, start with length-delimited (varint/u32) + [type byte][payload]. To finalize interop, we’ll
    confirm the exact frame length scheme (Open Question).

Configuration and Metrics

- Config: ports, max peers, min peers, batches, per-peer limits, seeds (TronNetService.getConfig pattern in TronNetService.java:1).
- Logging/tracing: tracing + logfmt/json toggles; map java categories where helpful.
- Prometheus metrics: latency histograms for message processing (as in P2pEventHandlerImpl.java:1), gauges for peers/queues.

Scalability & Maintainability

- Isolate protocol, transport, and sync logic with clean traits and bounded contexts.
- Use bounded queues, backpressure, and per-peer rate limits to avoid overload, mirroring Java logic (e.g., drop high-rate TRX inv).
- Ensure deterministic state machines; write integration tests simulating forks and lagging peers.
- Keep a compatibility module for Java-wire tests without contaminating core logic.

Milestones & Deliverables

- M0: Repo scaffolding
    - rust-tron workspace; proto crate building Tron.proto; basic config + logging crate.
- M1: Protocol + types
    - Implement MessageTypes enum parity; encode/decode for core messages; unit tests validating “type byte + protobuf” round-trip.
- M2: ChainAdapter + in-memory ledger
    - Provide genesis/solid/head id; dummy validation; hooks to store block headers/bodies; API for tests to inject blocks.
- M3: P2P-libp2p baseline
    - Transport with RequestResponse for Hello/Sync/Inventory/Fetch/Block; PeerManager and heartbeat; config-driven bootstrap seeds.
- M4: SyncEngine
    - Implement chain summary, inventory handling, fetch scheduling, receive/validate/apply loop; acceptance test: 3-node network syncs from genesis to target height.
- M5: Robustness and metrics
    - Timeouts, retries, disconnect reasons, peer ban windows; Prometheus metrics; logging categories.
- M6: Tron-compat transport
    - TCP transport replicating java-tron wire; acceptance test against a java-tron node (requires exact framing confirmation).
- M7: Extend scope
    - TRX gossip + backpressure; PBFT commit data carriage; then integrate revm for EVM execution in later phases.

Environment Considerations

- Rust stable 1.76+ recommended; tokio 1.x; prost/prost-build; libp2p 0.53+; optional quinn for QUIC if desired.
- OpenSSL or rustls if TLS is used; if libp2p QUIC: platform packages may be needed.
- Protobuf compiler (protoc) version compatible with prost; verify with CI.
- Ensure port 18888 availability; if dual-transport, use separate configurable ports.

Risks & Mitigations

- Unknown java-tron stream framing details
    - Mitigation: keep libp2p primary; add tron-compat later once framing is confirmed; or inspect org.tron.p2p library docs.
- NAT traversal and peer availability
    - Mitigation: rely on libp2p NAT traversal/Kademlia; also support static seeds/DNS.
- Performance under high-latency links
    - Mitigation: per-peer fetch caps, adaptive batch sizes, pipelining.
- Message compatibility drift
    - Mitigation: generate proto structs directly from java-tron/’s Tron.proto; add wire-level tests with captured frames.

Next Steps (Pending Your Answers)

- Confirm interop requirement and preferred transport (libp2p-first vs. tron-compat-first).
- Confirm we can temporarily ignore TRX gossip and PBFT for phase 1.
- Confirm OS targets and CI constraints.
- I’ll then draft a concrete technical design doc and a task breakdown for M0–M3 with acceptance tests.

If helpful, I can also map more Java classes into the Rust plan to ease parity, but the above covers the core P2P sync path tightly aligned with the current code.


---


think harder.

- Interop now or later: Do you need our Rust node to interoperate with existing java-tron mainnet nodes from day one, or is a Rust-only network acceptable initially?
interoperate with existing java-tron mainnet nodes from day one.

- Transport: Do you prefer using rust-libp2p (Kademlia/Gossipsub/QUIC) or a custom TCP/UDP stack compatible with java-tron’s P2P service?
you can decide.

- Security: Should we add Noise/TLS for encrypted sessions, or match java-tron’s current transport?
as long as we can sync with `java-tron` nodes. so I guess we should match java-tron’s current transport. but you can decide.

- Discovery: Should we replicate java-tron’s discovery (DISCOVER_* messages) or start with static seed bootstrapping/DNS?
you can decide.

- Scope for phase 1: Is it okay to postpone TRX gossip and PBFT to later phases and focus purely on block sync?
as long as we can sync with `java-tron` nodes. so I guess we can postpone PBFT, but I'm not sure about TRX gossip. you can decide.

- OS targets: Which platforms (Linux distros) are target environments for running and testing?
ubuntu.

now no need to start implementing, just update and restate the plan in details.

---

• Summary

- Build a Rust node that interoperates with java-tron mainnet from day one.
- Focus phase 1 on P2P block sync parity (handshake, summary-inventory-fetch). Postpone PBFT and TRX gossip sending; accept inbound TRX messages safely without advertising them.
- Keep java-tron in java-tron/, put new Rust in rust-tron/. Use prost for protobuf from the existing Tron.proto. Match Java’s message types and disconnect reasons.

Decisions

- Interop: Day one interop with java-tron is mandatory.
- Transport: Implement a “Tron‑compat” transport first (custom TCP/UDP compatible with java-tron). Abstract behind a Transport trait so a libp2p backend can be added later without disrupting core logic.
- Security: Match java-tron’s transport (no extra Noise/TLS initially) to ensure compatibility; consider optional secure transport in a later phase.
- Discovery: Start with static seeds and DNS tree (like java-tron) for bootstrap; replicate DISCOVER_* later if needed for broader peer discovery.
- Scope: Implement full block sync flows; do not advertise TRX initially (to avoid being requested for txs we don’t serve). Parse but ignore PBFT messages in phase 1.
- OS: Ubuntu target for runtime/CI.

Compatibility Surface (parity with java-tron)

- Envelope: “type byte + protobuf payload” for all messages (see java-tron/chainbase/src/main/java/org/tron/common/overlay/message/Message.java:1 getSendBytes()).
- Message types: Mirror MessageTypes exactly, including P2P_HELLO, P2P_PING/PONG, SYNC_BLOCK_CHAIN, BLOCK_CHAIN_INVENTORY, INVENTORY, FETCH_INV_DATA, TRX, BLOCK, PBFT_* (java-tron/chainbase/src/main/java/org/
tron/core/net/message/MessageTypes.java:1).
- Protos: Generate Rust types from java-tron/protocol/src/main/protos/core/Tron.proto:614 (HelloMessage, Inventory, ChainInventory, ReasonCode, Block, Transaction).
- Disconnect codes: Map to Protocol.ReasonCode for identical behavior (java-tron/protocol/src/main/protos/core/Tron.proto:590).
- Handlers/state: Follow flows in:
    - P2P glue: java-tron/framework/src/main/java/org/tron/core/net/P2pEventHandlerImpl.java:1
    - Sync orchestration: java-tron/framework/src/main/java/org/tron/core/net/service/sync/SyncService.java:1
    - Sync msg handlers: java-tron/framework/src/main/java/org/tron/core/net/messagehandler/SyncBlockChainMsgHandler.java:1, ChainInventoryMsgHandler.java:1, FetchInvDataMsgHandler.java:1
    - Peer state: java-tron/framework/src/main/java/org/tron/core/net/peer/PeerConnection.java:1
    - Delegate (chain access/validation): java-tron/framework/src/main/java/org/tron/core/net/TronNetDelegate.java:1

Architecture

- Layout
    - rust-tron/ (workspace root)
    - crates/proto: prost-build from java-tron/protocol/src/main/protos, keeps Rust and Java payloads identical.
    - crates/types: shared newtypes (BlockId, Hash, PeerId) + converters to/from proto.
    - crates/p2p-core: transport-agnostic traits (connect/listen/send/request/notify), message codec (type mapping), handler registry.
    - crates/p2p-tron-compat: TCP/UDP implementation to match java-tron wire; discovery bootstrap via static seeds + DNS tree; optional DISCOVER_* later.
    - crates/sync: Sync engine mirroring java-tron’s SyncService and handlers; per-peer queues, batch fetch, validation/apply loop.
    - crates/chain-adapter: trait like TronNetDelegate (head/solid/genesis IDs, containBlock, getBlockIdByNum, processBlock, validSignature, etc.) with an initial file/RocksDB-backed impl.
    - crates/node: binary wiring config + p2p + sync + adapter; Ubuntu service scripts later.
    - crates/config: load ports/networkId/seeds/limits.
    - crates/metrics: tracing + Prometheus.
- Key traits
    - Transport: dial, listen, send_message(peer, bytes), request_response(peer, req)->resp, subscribe_incoming().
    - Codec: encode/decode to “[type byte][protobuf]”.
    - ChainAdapter: mirror TronNetDelegate essentials (e.g., getHeadBlockId, getSolidBlockId, containBlockInMainChain, getBlockIdByNum, processBlock, validSignature, isBlockUnsolidified) based on
    TronNetDelegate.java:1.
    - SyncEngine: state machine that follows Java flows with backpressure and batching.

P2P Block Sync Flow (mirrors Java)

- Handshake (P2P_HELLO)
    - Exchange Hello with fields: from endpoint, version (networkId), timestamp, genesis/solid/head block IDs, nodeType, lowestBlockNum, codeVersion (HelloMessage.java:1, Tron.proto:614).
    - Decide direction: if peerHead > ourHead, we sync from peer, else we may serve them (PeerConnection.onConnect at java-tron/framework/src/main/java/org/tron/core/net/peer/PeerConnection.java:1).
    - On version/network mismatch, disconnect with INCOMPATIBLE_VERSION.
- Chain summary request (SYNC_BLOCK_CHAIN)
    - Build sparse summary [low..head] with fork handling (SyncService.getBlockChainSummary in SyncService.java:1, getUnForkId/getLostBlockIds in SyncBlockChainMsgHandler.java:1).
    - Send SYNC_BLOCK_CHAIN request (SyncBlockChainMessage.java:1). Peer replies with BLOCK_CHAIN_INVENTORY (ChainInventoryMessage.java:1) containing contiguous block IDs + remain_num.
- Receiving inventory (BLOCK_CHAIN_INVENTORY)
    - Validate: non-empty, contiguous, respect batch size, match previous request head (ChainInventoryMsgHandler.java:1).
    - Update per-peer queues: syncBlockToFetch, remainNum; set fetchFlag when thresholds met; otherwise syncNext.
- Fetching blocks (FETCH_INV_DATA)
    - From syncBlockToFetch, per peer pick up to MAX_BLOCK_FETCH_PER_PEER. Track requestBlockIds (expiry) + syncBlockRequested per peer (SyncService.startFetchSyncBlock).
    - Send FETCH_INV_DATA with block IDs (Inventory type BLOCK).
- Receiving blocks (BLOCK)
    - Place into blockJustReceived; scheduler moves to blockWaitToProcess. In loop, only process next expected block (head of syncBlockToFetch) for some peer (SyncService.handleSyncBlock).
    - Validate signature and basic invariants via ChainAdapter; on success: processBlock and advance blockBothHave; on error: disconnect with BAD_BLOCK or BAD_PROTOCOL (TronNetDelegate.processBlock and
    exception mapping).
    - Continue until remainNum==0 and queues empty; handshake idle state achieved.
- Keepalive and rates
    - Support P2P_PING/PONG; maintain per-peer counters and last interaction time; drop/bound busy inventories (especially TRX) as in InventoryMsgHandler.java:1.

Transport & Framing (Tron‑Compat)

- TCP for messaging; UDP for discovery (later). Use a length-delimited frame for TCP. The Java side (Netty Channel) sends raw [type][payload] through a frame encoder; we will:
    - Confirm framing by inspecting java P2P library or packet capture.
    - Implement configurable frame parser supporting common schemes (u32 length prefix before the type; or varint). Default to what java-tron expects.
- Backpressure: bounded read buffers, per-peer send queues, and request windows (same limits as Java configs).

Discovery

- Phase 1: Static seeds + DNS tree (match TronNetService.updateConfig behavior in java-tron/framework/src/main/java/org/tron/core/net/TronNetService.java:1), read and use treeUrls and persisted nodes.
- Phase 2: DISCOVER_* messages (codes 0x30–0x33 in MessageTypes.java:1) to improve peer coverage.

Transactions & PBFT

- TRX: Do not advertise TRX inv in phase 1 (so peers won’t request transactions we don’t serve). Accept inbound TRX inventory without fetching; no disconnect expected since Java only fetches TRX that a peer
advertised (FetchInvDataMsgHandler.check).
- PBFT: Parse PBFT messages if received but ignore; do not send PBFT commits when serving blocks in phase 1. This aligns with FetchInvDataMsgHandler.sendPbftCommitMessage being optional.

Storage & Chain Adapter

- Minimal store: header/body storage with indexes by BlockId and height; maintain head/solid/genesis IDs.
- ChainAdapter:
    - Validation: at least signature verification (ECDSA over witness) as a stub; stricter rules later.
    - processBlock: insert block, advance head; basic fork handling (store alt tips) for summary generation.
    - isBlockUnsolidified: mimic TronNetDelegate.isBlockUnsolidified logic behind a flag.

Configuration & Metrics

- Config: port (default 18888), max/min connections, per-peer batch caps, networkId/version, seeds, DNS tree URLs.
- Metrics: histograms for message parsing/processing, gauges for peers (all/active/passive/valid), counters per reason code (mirror P2pEventHandlerImpl.java:1, PeerManager.java:1).

Testing & Validation

- Unit tests
    - Message codec round-trips for all message types (use golden protobuf vectors).
    - Summary/inventory/fetch scheduling logic with deterministic forks.
- Integration tests
    - Two Rust nodes syncing from a seed to a target height.
    - Simulated slow/fast peers; disconnect on bad blocks; per-peer windows.
- Interop tests (manual to start)
    - Frame-level capture against a java-tron node: Hello exchange, summary/inventory, block fetch.
    - Cross-lang golden vectors: construct Hello + Inventory in Java (type byte + protobuf), ensure Rust decodes/encodes identically.
- Ubuntu CI pipeline
    - Rust stable, protoc check, fmt/clippy, test suite, basic e2e.

Milestones

- M0: Workspace + proto generation
    - prost-build from java-tron/protocol/.../Tron.proto, MessageTypes/ReasonCode parity, CI on Ubuntu.
    - Acceptance: Rust types match Java, compile from source proto.
- M1: Codec + core message handlers
    - Implement type mapping, handlers stubs, reason code mapping.
    - Acceptance: Round-trip encode/decode for Hello/Inventory/ChainInventory/Fetch/Block.
- M2: Tron‑compat transport (TCP) + seeds/DNS
    - Implement length framing compatible with java-tron; connect to seeds; handshake; ping/pong.
    - Acceptance: Successful Hello with java-tron node; stable connection.
- M3: Sync engine (summary → inventory → fetch → apply)
    - Per-peer queues; batching; request windows; handle blocks in order; basic fork awareness.
    - Acceptance: Sync from height 0 to N from a java-tron node; head and solid ids updated.
- M4: Robustness + metrics
    - Disconnect reasons; retries/timeouts; backpressure; Prometheus metrics; logs.
    - Acceptance: Stays healthy under churn; publishes metrics; respects limits.
- M5: Discovery enhancements
    - Optional DISCOVER_* support; persisted peers; resilience service equivalents.
    - Acceptance: Broad peer set without static seeds.
- M6: Optional libp2p backend
    - Transport trait impl using libp2p for Rust-only nets; not used for mainnet interop.
    - Acceptance: Rust-only network sync using libp2p.

Risks & Mitigations

- Unknown exact TCP frame format
    - Plan: Read java P2P module or capture packets; add a configurable frame parser supporting common variants; ship with toggles and clear logs.
- Validation complexity for mainnet blocks
    - Plan: Phase 1 stores blocks with minimal signature checking; add full validation later; ensure we do not advertise invalid data.
- Discovery reach
    - Plan: Use published DNS seeds; allow config to add seed nodes; add DISCOVER_* later if needed.
- Rate/abuse handling
    - Plan: Enforce per-peer caps; drop TRX inv when busy; mirror Java thresholds where practical.

Environment (Ubuntu)

- Dependencies: Rust stable (>=1.76), protoc, OpenSSL or rustls only if needed later, ufw rules for TCP/UDP 18888, systemd service template.
- Kernel/network tuning: reasonable fd limits, TCP backlog, and UDP buffers; documented defaults that work out of the box, with optional tuning notes.

Next Steps

- Confirm acceptance of: Tron‑compat transport first; seeds/DNS discovery; defer TRX advertising and PBFT sending; libp2p later.
- I’ll produce a short technical design doc for M0–M3 with:
    - Exact Rust crates, trait signatures, and message/state diagrams.
    - Frame format hypotheses and verification steps.
    - Acceptance tests and runbooks for interop on Ubuntu.
