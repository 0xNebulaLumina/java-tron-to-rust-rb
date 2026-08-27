# AGENTS.md

## Scope

This repository ports pinned java-tron behavior into `rust-tron/`. Read `planning/MIGRATION_PLAN.md` and `planning/MIGRATION_CHECKLIST.md` before migration work. The checklist is the durable tracker; do not invent a second tracker or silently omit a listed surface.

## Working rules

- Keep `java-tron/` pinned and treat it as read-only oracle source unless a task explicitly changes the pin.
- Implement Rust under `rust-tron/`; do not alter Java to make Rust comparisons pass.
- Correctness and parity precede performance. A Rust self-roundtrip, compilation, old status claim, or archived implementation is not compatibility proof.
- Follow checklist dependency order and exclusive `Paths` ownership. One worktree/branch should own one checklist ID or an explicitly declared adjacent set.
- Every migration commit names checklist ID(s), Java oracle files/tests, evidence artifact, and intentional differences.
- Mature crates are allowed only behind TRON-specific adapters with differential evidence. Never inherit Ethereum/database/RPC defaults without proof.
- Rust DB files need not match Java DB files. Preserve semantic stores, state, cursors, rollback, checkpoint/recovery and public query behavior; fresh sync is allowed.
- Exact wire and public API compatibility is required. Do not “improve” externally observable errors, JSON, route names, field presence, framing or reason codes without an approved versioned incompatibility.
- No TODO may be silently deferred. Use the checklist `BLOCKED`/`DEFERRED` fields and keep unsupported behavior disabled and operator-visible.

## Lessons

### Canonical pins and history

- Java oracle commit: `72e31d9156408ed452a82ce602d816b8df6afc60` in the `java-tron` submodule.
- Recovered Rust baseline/history tip: `abb8e7fb63bf4cea6f6690451b04963acfdbbe3b` (`recovery/rust-tron-abb8e7` before promotion). Treat it as incomplete P2P/sync scaffolding, not a completed node.
- Historical archive tips are audited salvage sources only, never wholesale merge sources or proof: `bc69ec4d8af22c3a338bfd12349f3bb1a24fe5fd`, `5449ef28a7aa94fb13dfe9346fa3925ee2905055`, `bb4429e8291aeeb827acfcce43ffe0db858f1af2`, `4f1e3d0170f9f97b0c2234f50c123774b2809be9`, `c33f161911798d7118811e48cda72c2f22d39dc2`, `8123cbfe89b5ba80f20981e68f9bed21cf9949a5`, and `153298792f6a60d2cd39d110dff61618026fea4e`.
- Preserve provenance for any salvaged idea/code and re-prove it behind current interfaces. Old branches contain incompatible layouts, placeholders and stale completion claims.

### Protocol source and wire facts

- The sole canonical proto source is `java-tron/protocol/src/main/protos/` at the pinned Java gitlink. Rust codegen must consume it directly; do not copy proto trees.
- Java is the executable oracle for descriptors, bytes, state transitions, API output and errors. Deterministic Java-generated vectors and cross-process differential replay are preferred over reading names or trusting prose.
- P2P TCP uses protobuf Varint32 framing around `[type byte][protobuf payload]`; frame length includes the type byte.
- Message code `0x08` is `SYNC_BLOCK_CHAIN` with `BlockInventory` and `Type.SYNC`. Code `0x09` is `BLOCK_CHAIN_INVENTORY` with `ChainInventory`.
- A sync `ChainInventory` response contains a contiguous range with the common anchor **included**; the client removes that overlap after validating request correlation.
- A TRON `BlockId` hashes raw block-header data using the selected hash engine, then replaces bytes 0..7 with the block number in big-endian form. Use one canonical implementation everywhere.
- P2P wire version is distinct from chain/network ID. HELLO creation and validation must use the configured P2P version, never infer it from network ID.

### Recovery baseline limitations

- Recovered Rust has useful proto/message/codec/TCP/peer/sync scaffolding, but exact Java interop was not established by the historical docs.
- The current sync baseline has known semantic gaps: wrong `0x08` payload modeling, incomplete common-anchor/contiguous inventory behavior, inconsistent BlockId calculation, simplified queue/apply logic and missing Java differential evidence.
- `MemoryChainAdapter` is a test harness: volatile linear HashMaps, unconditional signature acceptance, approximate `head-19` solidity, no persistent stores, sessions, state trie, Khaos/reorg, real validation, execution, DPoS or PBFT.
- Declared RocksDB/prometheus dependencies do not imply a persistent chain adapter or exporter exists. Verify operational wiring.
- `rust-tron/IMPLEMENTATION_STATUS.md` and `rust-tron/README.md` are claim inventories and may be stale. Source plus fresh evidence controls tracker status.

### State and database decision

- Rust physical DB encoding/layout does **not** need Java byte compatibility and must not open Java databases in place unless separately designed later.
- Semantic parity is mandatory: named store behavior, indexes, dynamic properties, account/trie roots, transaction results, HEAD/SOLIDITY/PBFT cursors, revoking sessions, fork rollback, checkpoints/recovery and query results.
- Exact-genesis fresh sync is the sole supported initial migration path in the current plan. Do not advertise/import a distributable trusted state bootstrap unless a separately approved profile defines authentication, network/genesis/schema binding, atomic installation and release evidence.
- The standalone SolidityNode/trust-node role is required parity, not merely `/walletsolidity`: it must require `trustNode`, poll/retry/reconnect through Database gRPC, verify/import blocks in order, durably advance solidity, restart and expose only role-specific services.
- Wallet and P2P transaction admission, producer selection, accepted-block removal and reorg/failure requeue share one bounded pending-transaction service; no subsystem may maintain a private competing pool.
- Initial Rust release rollback restores the separately retained Java deployment and Java-owned data path after stopping Rust; Java never opens Rust DB files. Prior-Rust binary downgrade is required only from release 2 onward after a compatible predecessor digest/schema range is qualified.
- Dependency/security choices require accepted DEC-* records and exact MAN-* crate-manifest integration before dependent implementation assignment.
- Do not collapse head, consensus-solid height, snapshot solidity pointer, PBFT height or physical root into one value.

### Verification oracle strategy

- Record Java/Rust commits, proto hashes, compiler/protoc versions, crypto engine, network profile, exact genesis, fixed clock, keys/node IDs, random seed and fixture hash in every evidence manifest.
- Compare raw bytes for wire artifacts; ordered collections in order; semantic state/checkpoints rather than DB files; canonical JSON while preserving field presence, names, encodings and exact errors.
- Verification order: schema fingerprint → Java golden vectors → differential handlers/pure functions → deterministic chain/state replay and restart → live Java↔Rust mixed-node interop → API/event/metrics conformance → fuzz/security/robustness → performance/soak → fresh-clone/package/license release gate.
- Java tests are useful fixture seeds but include weak, ignored and empty cases. Strengthen oracle fixtures where assertions are insufficient; do not infer behavior from absence of a test.
- No performance result waives correctness. No parse-only/safe-ignore behavior counts as parity for Java functionality.
