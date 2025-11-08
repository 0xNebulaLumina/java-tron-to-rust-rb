• Here’s a straight answer after comparing the code to both planning docs.

Summary

- Broadly aligned on structure, scope, and wire format. Core crates and protocol mapping match the draft plan.
- The biggest gaps are in wiring and sync orchestration: duplicated peer tracking, incomplete HELLO validation, and lack of proactive SYNC trigger.

Follows Plan

- Workspace layout and separation: java-tron/ kept, Rust in rust-tron/ (root) — good.
- Protobufs from java-tron via prost; message type enum parity:
    - rust-tron/crates/proto/src/lib.rs:1 implements MessageType with exact numeric codes matching java-tron/chainbase/src/main/java/org/tron/core/net/message/MessageTypes.java:1.
- Type-byte + protobuf envelope + length prefix (configurable): rust-tron/crates/p2p-core/src/message.rs:1, rust-tron/crates/p2p-core/src/codec.rs:1.
- Tron‑compat transport over TCP with PING/PONG and HELLO handling: rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs:1, rust-tron/crates/p2p-tron-compat/src/handlers.rs:1.
- ChainAdapter + in‑memory store and block-id computation: rust-tron/crates/chain-adapter/src/trait_def.rs:1, rust-tron/crates/chain-adapter/src/memory.rs:1.
- Sync primitives: summaries, handlers, engine skeleton present: rust-tron/crates/sync/src/summary.rs:1, rust-tron/crates/sync/src/handlers.rs:1, rust-tron/crates/sync/src/engine.rs:1.
- Config and defaults (ports, batch sizes, codec mode): rust-tron/crates/config/src/lib.rs:1.

Deviations / Gaps

- Peer tracking duplication blocks proactive sync:
    - TcpTransport maintains its own PeerManager, while SyncEngine is given a different one. Engine won’t see connected peers and thus won’t trigger SYNC/FETCH proactively. See rust-tron/crates/node/src/
    main.rs:41 creating a new PeerManager and rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs:1 building an internal one.
- HELLO processing incomplete:
    - Inbound HELLO responds (good), but does not validate network/version/genesis/solid/head nor set head_block_num; engine’s trigger_sync logic uses head_block_num and will never initiate sync. See rust-
    tron/crates/p2p-tron-compat/src/handlers.rs:1.
- Transport wiring not using trait method:
    - Node sends responses via connection_manager.send(...) instead of Transport::send(...), reducing pluggability. See rust-tron/crates/node/src/main.rs:82.
- Framing confirmation not proven:
    - Codec supports U32BE/U32LE/Varint; default U32BE not yet verified against java‑tron frames. No golden‑vector tests.
- Metrics exist but not hooked:
    - rust-tron/crates/metrics/src/lib.rs:1 is unused in the critical paths.
- Docs mismatch:
    - Progress claims differ between rust-tron/README.md:68 and rust-tron/IMPLEMENTATION_STATUS.md:1.

What to fix next (high impact)

- Share peer state: expose/reuse the transport’s PeerManager for the engine or pass a shared instance into both; update node wiring to avoid duplication (rust-tron/crates/node/src/main.rs:41 and transport).
- Complete HELLO handling: parse block numbers from HELLO and set peer.sync_state.head_block_num; validate network/version/genesis/solid/head and disconnect with ReasonCode on mismatch (rust-tron/crates/p2p-
tron-compat/src/handlers.rs:1).
- Use Transport::send(...) in node to keep transport pluggable (rust-tron/crates/node/src/main.rs:82).
- Add interop tests: golden vectors for HELLO/INVENTORY/CHAIN_INVENTORY/FETCH with exact type byte + payload; confirm framing mode against a java‑tron node.
- Optionally, reconcile README vs IMPLEMENTATION_STATUS.

---

