• Short answer: Partially. The core M3 flow is implemented, but key details don’t match the plan’s intent, and acceptance isn’t demonstrated yet.

What matches M3

- Sync engine exists and is wired to transport: summary → inventory → fetch → apply
    - Message routing: rust-tron/crates/node/src/main.rs:116
    - SyncEngine entrypoint: rust-tron/crates/sync/src/engine.rs:123
- Client-side handlers:
    - BLOCK_CHAIN_INVENTORY processing and windowing: rust-tron/crates/sync/src/handlers.rs:93
    - FETCH_INV_DATA serving: rust-tron/crates/sync/src/handlers.rs:220
    - BLOCK buffering + ordered apply loop: rust-tron/crates/sync/src/engine.rs:372
- Transport and bootstrap:
    - Tron-compatible TCP transport with varint frame codec (default), HELLO/PING/PONG, event stream, seeds: rust-tron/crates/p2p-tron-compat/src/tcp_transport.rs:372, rust-tron/crates/p2p-tron-compat/src/
    discovery.rs:1
- Parity foundations:
    - Message type codes mirroring java-tron: rust-tron/crates/proto/src/lib.rs:1
    - Codec framing + tests: rust-tron/crates/p2p-core/src/codec.rs:1
    - Hello parity and peer ID aliasing on node_id: rust-tron/crates/p2p-tron-compat/src/handlers.rs:1

Where it diverges from M3

- Wrong server reply for SYNC_BLOCK_CHAIN:
    - SyncBlockChainHandler ignores the peer’s summary and returns “our summary” instead of a proper inventory starting after the common block, with remain count.
    - Evidence: rust-tron/crates/sync/src/handlers.rs:26 uses build_summary(...) and ignores the sync_msg (named _sync_msg). This conflicts with the plan’s “inventory = contiguous block ids + remain count.”
- Inventory shape not contiguous:
    - The helper intended “for responding to SYNC_BLOCK_CHAIN” actually builds a sparse, exponentially stepped list rather than a contiguous range.
    - Evidence: rust-tron/crates/sync/src/summary.rs:93 (build_summary_from) uses exponential stepping. M3 requires contiguous IDs plus remain_num.
- remain_num handling is incomplete:
    - Server replies via build_summary(...) set remain_num = 0 (rust-tron/crates/sync/src/summary.rs:26), which breaks client-side waterline logic and can prematurely stop inventory requests (sync may stall).
- Acceptance not demonstrated:
    - planning/draft.todo.md shows M3 items unchecked and no interop test proves 0→N sync from a java-tron node. IMPLEMENTATION_STATUS.md claims ~70% but there’s no live test.

Concrete fixes to align with M3

- Fix server-side SYNC_BLOCK_CHAIN handling:
    - In rust-tron/crates/sync/src/handlers.rs:26, parse the peer’s ChainInventory to find the best common block (use SummaryBuilder::find_common_block). Then reply with a proper BLOCK_CHAIN_INVENTORY built
    from the next block after that common point:
        - Use a new helper or change build_summary_from(...) to produce contiguous IDs from common+1 up to sync_batch_size, and compute remain_num = head_num - last_included.
- Change build_summary_from to contiguous:
    - In rust-tron/crates/sync/src/summary.rs:93, iterate sequentially from start_num+1 to head_num (bounded by sync_batch_size) instead of exponential steps; set remain_num correctly.
- Drive request/response windows off remain_num:
    - With correct remain_num, rust-tron/crates/sync/src/handlers.rs:93 can decide whether to request more inventory or start fetching in line with the plan.

Status vs planning files

- planning/draft.planning.md (M3 = “Sync engine (summary → inventory → fetch → apply); acceptance: sync 0→N”): Core framework is present, but server inventory reply and remain_num are incorrect, blocking
acceptance.
- planning/draft.todo.md (M3 checklist): Items are unchecked; the code covers most, but the two deviations above must be fixed, and an interop test added, to claim completion.

Recommendation

- Do you want me to patch the two server-side issues (inventory generation + remain_num) and add a small integration test harness to simulate contiguous inventory and verify end-to-end flow locally?

