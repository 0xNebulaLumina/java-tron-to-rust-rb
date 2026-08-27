# Java-Tron to Rust Migration Plan

## 1. Mission, authority, and scope

Port the node behavior of the pinned `java-tron` source at commit `72e31d9156408ed452a82ce602d816b8df6afc60` into `./rust-tron` with behavioral, logical, and public-interface parity. Java is the executable oracle whenever prose, recovered Rust, historical branches, or assumptions disagree.

The recovered parent history at `abb8e7fb63bf4cea6f6690451b04963acfdbbe3b` is an **incomplete P2P/sync baseline**, not a production node and not proof of compatibility. Historical archive/dangling branches are **audited salvage sources only**: preserve provenance, extract small ideas behind current interfaces, and re-prove every reused behavior. Never merge an archived tree wholesale or inherit its completion claims.

This plan covers the full node: protocol/codegen, primitives and crypto, configuration/genesis, durable/revoking state, transaction admission and execution, TVM, block import/forks, DPoS/PBFT, P2P/discovery/sync/gossip, all public APIs, events/plugins/metrics, operator lifecycle, verification, security, performance, licensing, and release gates.

## 2. Non-negotiable decisions

1. **Oracle:** pinned Java source and deterministic executions are authoritative. Existing Java tests are seeds, not always sufficient assertions.
2. **Wire and API parity:** exact P2P framing/envelopes/message codes, protobuf descriptors, gRPC methods, HTTP routes and JSON-RPC semantics are required. Compatibility includes error/reason codes, field presence, JSON names and encodings, cursor behavior, pagination/filter limits, and lifecycle effects.
3. **Storage format and startup:** Rust database bytes/layout do **not** need to match Java. Rust must preserve semantic stores, indexes, state transitions, HEAD/SOLIDITY/PBFT views, durability, rollback, checkpoint/recovery, and query results. The only supported initial migration path is an empty Rust database materialized from exact genesis and fresh-synced. Java DB in-place opening and distributable trusted state bootstraps are outside this plan and must not be advertised; adding either requires a separately approved profile, authenticated format and checklist work.
4. **Fresh sync:** fresh synchronization from exact genesis is required. Genesis identity/state must be constructed exactly, and replayed state/receipts/roots must match Java.
5. **Schema source:** `java-tron/protocol/src/main/protos/` at the pinned gitlink is the only canonical proto source. Do not maintain copied proto trees.
6. **Known wire facts:** TCP frames are `[protobuf-varint32 length][type byte][protobuf payload]`, with length including the type byte. `0x08` is `SYNC_BLOCK_CHAIN` carrying `BlockInventory` with `Type.SYNC`; `0x09` is `BLOCK_CHAIN_INVENTORY` carrying `ChainInventory`, whose returned contiguous IDs include the common anchor. A TRON `BlockId` is the raw-header digest with bytes 0..7 replaced by the big-endian block number. P2P version is a configured wire version and is distinct from chain/network ID.
7. **Reuse:** mature crates are welcome only behind TRON parity adapters. Ethereum, database, crypto, RPC, or metrics defaults are never presumed compatible. Each adapter requires differential vectors/replay evidence. `revm` may provide EVM mechanics, but TRON energy, addresses, storage, forks, opcodes, precompiles, host state, results, and commits remain explicit TRON code.
8. **No silent deferral:** every omitted or postponed surface has a checklist item with owner, blocker/defer reason, dependency, observable gate, and status. A parse-only or safe-ignore behavior cannot be reported as parity for an implemented Java feature.
9. **Clean cutovers:** when a production implementation replaces a recovered stub, migrate all callers and remove the obsolete production path. Test adapters may remain explicitly named and isolated.
10. **Correctness before performance:** no performance threshold can waive a parity failure.

## 3. Baseline and evidence posture

The pinned Java gitlink, recovered Rust history tip, and archive-tip list are trusted inputs, but they are not completion evidence. The only bootstrap exception is a narrow, machine-checked evidence format for ORCL-001, ORCL-002, and ORCL-004 while the standard ORCL-004 validator cannot yet exist. A `migration-bootstrap-evidence/v1` manifest must contain exactly: schema and item ID; bootstrap scope; validator implementation and exact command/exit status; exact staged input path, Git mode, Git blob ID, and SHA-256; exact output path and SHA-256; expected/executed/passed/failed/skipped cardinalities satisfying `executed = passed + failed + skipped`, `executed = expected`, `failed = skipped = 0`; pinned Java commit; result; and a SHA-256 manifest digest over canonical UTF-8 JSON with lexicographically sorted keys, no insignificant whitespace, and the entire `manifest_digest` member omitted. The bootstrap validator must be implemented inside the staged oracle tooling whose own mode/blob/SHA-256 values the manifest binds, must reject unstaged or mismatched inputs and outputs, and must return zero only after all declared checks pass. This is a temporary schema, not a prose waiver: no row outside ORCL-001/002/004 may consume it or become `DONE` from it.

ORCL-001 may be `DONE` from a valid bootstrap manifest because its already verified oracle self-check is the bootstrap validator and binds the exact staged oracle inputs and deterministic output. ORCL-002 becomes the sole `READY` frontier. ORCL-004 depends on ORCL-002 and, when implemented, must validate every bootstrap manifest against the standard schema, preserve its original staged-blob/provenance binding, emit a migration/retro-validation record, and replace or explicitly link the bootstrap digest with an ORCL-004 manifest digest. ORCL-004 cannot become `DONE` until all bootstrap manifests pass that migration. No non-bootstrap row may transition to `DONE` before ORCL-004 is `DONE`; afterward all rows, including ORCL-001/002/004 on any rerun or evidence replacement, use the standard schema. BASE-001 through BASE-003 therefore remain downstream of ORCL-004. Recorded bootstrap inputs are:


- Java gitlink `72e31d9156408ed452a82ce602d816b8df6afc60`.
- Recovered linear Rust history tip `abb8e7fb63bf4cea6f6690451b04963acfdbbe3b`.
- Recovery/archive refs and seven archived tips identified in the checklist; these are provenance sources, not acceptance evidence.
- Recovered Rust contains nine crates and partial codec/transport/sync scaffolding, but persistent chain state, exact sync, full validation, execution, consensus, RPC, events, and production operations are absent or incomplete.

Claims in `rust-tron/IMPLEMENTATION_STATUS.md`, `rust-tron/README.md`, and old planning are inventories to audit. They do not complete implementation checklist items without fresh observable evidence.

## 4. Target architecture and ownership boundaries

The final workspace should preserve narrow, dependency-directed boundaries. Names may evolve through reviewed changes, but responsibilities may not collapse into networking or the composition root.

```text
Pinned Java protos/config/oracle fixtures
                |
                v
 protocol/codegen -> primitives/crypto/capsules
                |             |
                v             v
 config/genesis -> storage/snapshots/trie/dynamic state
                              |
                              v
 transaction admission -> pending transaction service -> actuators/resources -> TVM host/executor
                                  |                    |                    |
                                  +--------------------+----------+---------+
                                                                  v
                                                     block validator/importer
                                                       |     |       |
                                                       v     v       v
                                                    Khaos  DPoS/PBFT events/finality cursors
                                                       |
                                                       v
 P2P transport -> handshake/peer -> sync/adv/broadcast -> ChainAdapter
                                  |                           |
                                  v                           v
                    SolidityNode trust-node ingestion   local producer
                                  |                           |
                                  +-------------+-------------+
                                                v
                             gRPC / HTTP / JSON-RPC / plugins / metrics
                                                |
                                                v
                                   service supervisor / operator tooling
```

### 4.1 Layer rules

- **Protocol/codegen:** generated-only types and descriptor inventories; no state or network policy.
- **Primitives/crypto/capsules:** canonical hashes, addresses, signatures, IDs, Merkle, protobuf wrappers and key formulas; no database ownership.
- **Configuration/genesis:** typed instance-scoped profiles, Java-compatible inputs/normalization, exact genesis materialization; no hidden defaults.
- **Storage/state:** byte-key stores, typed stores, snapshot journal, sessions, checkpoints, cursors, trie and dynamic properties. Rust physical schema is versioned internally.
- **Execution:** transaction admission is separate from actuator execution. One shared pending-transaction service owns API/P2P admission after validation, bounded ordering/backpressure, duplicate races, expiration/eviction, smart-contract queueing, accepted-block removal, reorg/failure requeue, restart policy, pending queries and shutdown drain. Resource/fee accounting is separate from TVM mechanics; child state always commits or reverts atomically.
- **Chain/consensus:** staged structural, state-root and DPoS/fork-rule block validation precedes Khaos admission; atomic import/reorg, DPoS maintenance/solidity, fork flags, PBFT side channel, and local witness block production are explicit services. The producer consumes the pending service and owns deterministic packing, block signing, consensus notification, real network broadcast and local import.
- **Networking:** wire codec, transport lifecycle, key-custodied peer identity/admission, handshake, discovery, sync, inventory/broadcast and anti-abuse are separate state machines. Networking never mutates stores except through the chain/transaction interfaces.
- **Public interfaces:** gRPC, HTTP and JSON-RPC are adapters over explicit FULL/SOLIDITY/PBFT read cursors and a fully integrated transaction execution/broadcast service. The standalone SolidityNode role is a separate supervised process mode: mandatory `trustNode`, remote `DatabaseGrpcClient` polling/retry/reconnect, ordered validated import, durable solidity advancement and role-specific services/ports.
- **Operations:** one supervisor owns service readiness, cancellation, shutdown, exit status, data lock, metrics, structured logging, API, event, producer, SolidityNode and network lifecycle. Initial-release rollback stops the Rust rollout and restores the independently retained Java deployment/data path; Rust binary downgrade is a later-release profile only after a qualified compatible predecessor exists.

### 4.2 Core interfaces to stabilize

- `NetworkProfile`: chain/network identity, P2P wire version, crypto engine, genesis bytes/ID, role, ports and feature defaults.
- `CryptoEngine`: SHA-256/ECKey and SM3/SM2 hashing, signing, recovery and address derivation.
- `BlockId`: digest plus number-prefix constructor/extractor; one canonical implementation used everywhere.
- `ReadCursor`: `Head | Solidity | Pbft`, never represented as one generic “solid” height.
- `Store`/`TypedStore`: ordered byte keys, batches, range/prefix/latest semantics, explicit deletes.
- `SnapshotManager`/`Session`: lockstep store depth, nested merge/commit/revoke, physical compaction and recovery.
- `Repository`: root/child account, code, contract, storage, dynamic, delegation, vote, market and transient state with atomic child commit/revert.
- `TransactionPipeline`: canonical protobuf admission, TAPOS/expiration/duplicate/signature/permission, resource billing, actuator/TVM execution, receipts/events.
- `PendingTransactionService`: one bounded, concurrency-safe pool for Wallet and P2P admission, deterministic producer selection, expiration/eviction, smart-contract scheduling, accepted-block removal, exactly-once canonical requeue, restart policy, pending queries and drain.
- `BlockImporter`: transport admissibility, consensus validation and atomic state application as distinct stages.
- `ChainAdapter`: networking-facing head/solid/genesis/fork/block/validation/process/PBFT interface backed by the real importer.
- `Transport`: framed bytes and lifecycle; `PeerService`: canonical identity, admission and state; `SyncService`: Java-equivalent transcript.
- `WalletService`: cursor-scoped query and transaction construction/broadcast semantics shared by gRPC/HTTP/JSON-RPC adapters.
- `BlockProducer`: role/backup eligibility, slot clock, pending-pool ordering and packing limits, execution-derived roots/results, signing, consensus/broadcast/local-import sequence and exact requeue/restart/shutdown behavior.
- `SolidityNodeService`: validates mandatory `trustNode`, polls the remote Database gRPC service with retry/reconnect, verifies and imports blocks in order, durably advances the local solidity cursor, rejects inconsistent remote sequences and exposes role-specific lifecycle/ports.
- `KeyCustody`: generation/import/encryption, atomic protected persistence, rotation/backup, noninteractive injection and redaction for witness, P2P, DNS, API/plugin, native private material and release-signing/attestation keys.
- `ReleaseAttestation`: four acyclic stages: implementation of deterministic assembly/signing/offline-verifier tooling plus pinned trust-root material; post-implementation license/SBOM coverage of that exact tool/trust set; deterministic assembly of one finite canonical pre-sign manifest that includes those compliance digests and canonical release config/docs/status; and detached signing followed by independent clean-offline verification against the pre-sign-pinned trust root. The verifier reconstructs the pre-sign digest and rejects signature, publication and verifier outputs as inputs to the signed set, as well as tampering, omission, addition, reordering, wrong signer, expiry and revocation.
- `EvidenceManifest`: versioned command/case/provenance/cardinality/package schema consumed by every row and aggregate gate.
- `PackageSourceClosure`: derived inventory of every tracker row owning package source, generated code, manifests, implementation, configuration, composition, service delivery or operator assets; one aggregate dependency places all such rows upstream of FRESH-001, while exact evidence-backed `non-packaged` classifications cover exclusions.
- `DecisionRecord`: accountable owner, alternatives/constraints, trigger or deadline, required oracle/license/security evidence, selected outcome and dependent-row re-entry impact; assignment is forbidden until required decisions are accepted.

## 5. Interface inventory

### 5.1 Binary/protobuf and P2P

- All schemas under `protocol/src/main/protos`, including core, all contract protos, `api/api.proto` and `api/zksnark.proto`.
- Message types `0x01..0x34`, fixed `0xC0` Ping/Pong, `ReasonCode`, unknown/malformed behavior, canonical protobuf filtering and `Any` type URLs.
- Varint32 framing, segmented input, EOF/oversize/malformed prefix behavior.
- HELLO identity/version/genesis/solid/head/role/lowest/code-version/relay fields and ordered reject reasons.
- Discovery UDP messages, seed/DNS/persisted peers, active/passive/trust/fast-forward lists, IPv4/IPv6/external endpoint and duplicate/per-IP limits.
- Advertisement, transaction batches, inventory/fetch authorization, block/PBFT broadcast and fast-forward relay.
- Exact sync summaries, inclusive common anchor, contiguous inventory, `remain_num`, 2000/2001 inventory rules, 100-block fetch windows, request ownership, ordering, timeout/requeue/resume.

### 5.2 State, execution and consensus

- Physical ordered stores, typed store inventory, direct versus revoking stores, transaction indirection and custom market ordering.
- Snapshot root/overlays/tombstones, lockstep sessions, checkpoint v1/v2 semantics, HEAD/SOLIDITY/PBFT cursors.
- Exact genesis assets/witnesses/transactions/Merkle/ID and atomic bootstrap.
- Dynamic property key set/defaults/encoding, account state trie and proofs.
- Transaction canonicalization, IDs, permissions, TAPOS, size, expiration, duplicate cache and results.
- Every supported actuator contract type, resource windows, bandwidth, energy, fees, rewards, proposals, markets, delegation and shielded flows.
- TVM opcodes, energy tables, call/create/revert behavior, custom native operations, precompiles, dynamic energy, fork/feature flags and receipt/result mapping.
- Block ID/Merkle/signatures, structural/state-root/DPoS/fork validation, Khaos, import/reorg/recovery, local pending-pool block assembly and signing, DPoS schedule/maintenance/solidification, fork-version flags and PBFT.

### 5.3 Public and operator interfaces

- gRPC `Wallet`, `WalletSolidity`, optional `WalletExtension`, `Database`, `Monitor`, cursor ports and disabled API/rate limiting.
- Actual registered HTTP routes under `/wallet`, `/walletsolidity`, `/walletpbft`, `/net`, `/monitor`; GET/POST/form, visible mode, aliases/casing and error bodies.
- JSON-RPC `/jsonrpc`, Ethereum-shaped synthetic fields, exact supported/unsupported methods, block tags, filters/blooms/expiry and errors.
- Lite-node/history filters and full/solidity/PBFT cursor behavior.
- Standalone SolidityNode/trust-node mode: mandatory configuration, remote Database gRPC polling/retry/reconnect, ordered verified import, durable solidity advancement/restart, inconsistent-remote handling, role-specific API ports/services and graceful shutdown.
- Event plugin/native queue trigger types, v0/v1, history/realtime/solidified, filter and reorg `removed` ordering.
- Prometheus names/labels, JSON node/metrics views, structured logs and optional legacy metrics if compatibility requires it.
- CLI/config precedence, lifecycle, readiness, graceful shutdown, autostop, backup/snapshot, DB admin/lite/archive tools, packaging and data locks.

## 6. Dependency graph and mandatory order

```text
B0 provenance/baseline
  -> P0 schema inventory/codegen
  -> C0 primitives/crypto/capsules
  -> G0 config/network profiles/genesis
  -> S0 physical stores
      -> S1 typed stores
      -> S2 snapshots/sessions/checkpoints/cursors
      -> S3 dynamic properties/account trie
  -> T0 transaction admission
      -> T1 resources/fees
      -> V0 repository contract/root-child atomic state
          -> T2 actuator domain fan-out
          -> V1 interpreter/opcodes/precompiles/fork rules
  -> B1 block validation/import
      -> B2 Khaos/reorg
      -> D0 DPoS/maintenance/solidification/fork flags
      -> F0 PBFT/finality cursors
  -> N0 wire/transport/identity/handshake
      -> N1 discovery/peer lifecycle
      -> N2 exact sync
      -> N3 inventory/broadcast/anti-abuse
  -> T0 transaction admission -> T0P shared pending transaction service
      -> T1 resources/fees
      -> T2 actuators
  -> P1 local producer (requires B2/D0, transaction execution, T0P and real N3 block broadcast)
  -> A0 Wallet read/query core + mutation/execution/broadcast integration (requires T0P)
      -> A1 gRPC/HTTP/JSON-RPC/lite filters
  -> S4 standalone SolidityNode (requires config, Database gRPC client, importer, solidity cursor, supervisor and APIs)
  -> O0 events/plugins -> O1 metrics/logging/key custody/operations/rollback
  -> Q0 complete-state replay/interoperability/producer/SolidityNode topology
  -> Q1 fuzz/security/performance/license/SBOM
  -> R0 filesystem-derived package-input inventory and package-source/composition closure aggregate (after every packaged manifest/lock/toolchain/build input, implementation, configuration, generated-source, node composition, service-delivery and operator-asset owner) -> immutable package -> package-bound replay/live/reload gates G0..G9 -> all-G0..G9 aggregate -> release-tool implementation -> post-implementation release-tool/trust-root license+SBOM -> canonical pre-sign release config/docs/status manifest -> detached signing -> independent trusted offline verification -> signed-artifact publication/audit
```

Cross-edges: bootstrap order is ORCL-001 `DONE` under `migration-bootstrap-evidence/v1` -> ORCL-002 `READY` -> ORCL-004. ORCL-004 must retro-validate and migrate every ORCL-001/002/004 bootstrap manifest before it can freeze the standard tracker/evidence schema or permit any non-bootstrap `DONE` transition. ORCL-003 then completes and freezes the pinned-Java acceptance-clause/case mapping. ARCH-001 and every implementation/codegen root, including PROTO-001 and MET-001, require ORCL-003; only oracle extraction and oracle-tool construction may precede that mapping freeze. The VM-001 Repository contract and applicable resource contracts must be accepted before ACT-001..ACT-006 fan out, leaving Repository ownership disjoint from actuator domain implementations. Block validation requires account-root construction, active/scheduled witness/slot rules and immutable per-block fork rules before Khaos admission; durable reorg requires checkpoint crash recovery. N2 requires B1/B2/S2, transaction gossip and Wallet mutation require the shared pending service, and local production requires the real ADV-002 block-broadcast boundary.

## 7. Work chunks, commit boundaries, and parallelism

The checklist is the executable ledger. Each item is a reviewable commit-sized change or a tightly coherent series explicitly split by IDs. Recommended parallel groups are encoded as `Group` values.

- **G-A Governance/oracle:** baseline ledger, descriptor inventory and harness formats. Parallel with narrow research-only fixture extraction.
- **G-B Pure primitives:** hash engines, addresses, signatures, BlockId, Merkle, capsules. Parallel files, shared vector schema fixed first.
- **G-C Storage substrate:** physical backend first; then typed stores and snapshot manager can split only after store interfaces freeze.
- **G-D State/execution domains:** dynamic properties/trie precede admission. Actuator domain slices can run in separate worktrees after Repository/resource contracts freeze.
- **G-E Chain/consensus:** importer before Khaos integration; DPoS and PBFT may develop in parallel against stable store/import interfaces, then integrate serially.
- **G-F Network:** codec/lifecycle/config can split, but canonical peer identity and event contracts must be fixed before parallel handshake/discovery/sync work.
- **G-G APIs:** descriptor-generated gRPC, JSON formatting, JSON-RPC DTO/filter work can split after Wallet/read-cursor contracts freeze. Route integration is serialized per server.
- **G-H Operations/events:** event core, metrics registry and supervisor can split against stable event/service interfaces.
- **G-I Verification/release:** differential gates may be authored alongside each feature, but the cross-node, replay, performance and release manifests integrate serially.
- **Interface freeze before fan-out:** ORCL-001 alone may complete with its machine-validated bootstrap manifest; ORCL-002 is next; ORCL-004 retro-validates/migrates all bootstrap manifests and accepts the standard tracker/evidence schema; then ORCL-003 accepts the complete pinned-Java clause/case mapping. ARCH-001, codegen and all implementation roots require that mapping freeze, and no non-bootstrap row may become `DONE` before ORCL-004. Only oracle extraction/tool construction may run earlier. Generated proto export, Repository, pending transaction service, ChainAdapter, peer identity and service lifecycle contracts must then be accepted before their dependent worktrees fan out; in particular ACT-001..ACT-006 require VM-001 and retain disjoint domain ownership.
- **Evidence and release ownership:** every ID exclusively owns `planning/evidence/<ID>/**`; shared generators have dedicated exact paths; aggregate gates consume child manifests and rerun package-applicable commands with the FRESH-001 digest. Backticked checklist paths are the sole ownership declarations and must be exact and non-overlapping. ARCH-001 owns the workspace manifest, `Cargo.lock`, toolchain and every current or planned ordinary crate manifest; MAN-* rows exclusively own dependency-selecting crate manifests; CONF-002 owns shipped Rust/TRON configuration inputs; OPS-006 owns root run/stop and package/service delivery scripts; each source, generated, composition, service and runtime asset remains with its dedicated implementation/integration row. ORCL-004 owns an actual filesystem package-input scanner that walks tracked files and generated declarations and follows Cargo workspace/build/include/embed, config include/profile, composition/service/container and transitively invoked/sourced-script edges. PKG-SOURCE-001 consumes that inventory and depends explicitly on every current packaged input owner; FRESH-001 depends on the aggregate and LIC-001. Validation rejects every discovered build/package/runtime input without exactly one backticked owner transitively upstream of FRESH-001 or an exact evidence-backed `non-packaged` classification; tracker declarations alone never establish closure. After the ten package-bound gates, GATE-ALL-001 accepts only one current package digest and all G0..G9 manifests. `REL-TOOL-001` depends on that aggregate and exclusively owns release assembly/sign/verify tooling and trust roots; `LIC-002` scans that completed set and emits release-tool SBOM/notices. FRESH-002 then owns and assembles canonical release configuration, documentation, status and the finite unsigned manifest from FRESH-001, GATE-ALL-001, LIC-002 and release-tool/trust-root digests; SIGN-001 owns only the detached signature, SIGN-VERIFY-001 owns independent verification output, and RELEASE-001 only publishes/audits the verified immutable set.

### Worktree guidance

- One checklist ID (or explicitly listed adjacent IDs) per worktree/branch.
- An item owns only its `Paths`; changing another range requires tracker reassignment before editing.
- Generated files belong to the codegen owner; consumers must not hand-edit them.
- Shared workspace ownership belongs to `ARCH-001`, including `rust-tron/Cargo.toml`, `rust-tron/Cargo.lock`, `rust-toolchain.toml` and every current or planned crate manifest not reserved to a MAN-* row; each dependency-selecting MAN-* row owns only its exact listed manifest paths and must land before the selecting implementation row. Shipped root/Rust configuration, root operator scripts, composition roots and service/package assets have dedicated exact owners and are not casually edited by parallel workers. The package-input inventory validator rejects unowned or multiply owned additions before assignment or release.
- Every commit message includes checklist ID(s), Java oracle paths/tests, evidence artifact path, and intentional differences.
- Rebase onto the latest dependency commit before producing evidence. Do not “fix forward” a dependency in a dependent worktree.

## 8. Verification strategy

### 8.1 Evidence hierarchy

1. Source/schema fingerprint.
2. Java-generated fixed vectors.
3. Differential pure-function/parser/handler executions.
4. Deterministic state replay with per-height digests and restart.
5. Live Java↔Rust interoperability in both directions and mixed topologies.
6. API server calls and event/metrics observations.
7. Fuzz, adversarial, restart/churn and security tests.
8. Comparative performance/soak after correctness.
9. Fresh-clone, offline codegen/build/test/package and license gates.

Every standard evidence manifest validates against the ORCL-004 versioned schema and records the exact command/package/exit status, acceptance-clause and oracle-case cardinalities, Java/Rust commits, submodule/proto hashes, compiler/protoc/tool versions, crypto engine, network profile, genesis bytes/ID, fixed clock, fixture keys/node IDs, random seed, fixture/input/output hashes, package digest and hardware/environment where relevant. Before ORCL-004, only ORCL-001/002/004 may use the closed `migration-bootstrap-evidence/v1` schema defined in Section 3; ORCL-004 must retro-validate and migrate all such manifests before accepting itself. Mismatch records name the first divergent layer, expected/actual bytes or state, reason/exception and minimized replay input. Production secrets never enter evidence; fixture keys are explicitly marked.

Tracker validation also enforces the assignment-state matrix globally: non-decision `TODO` and `READY` rows remain `unassigned`; decision rows name accountable roles; `BLOCKED`, `DEFERRED`, and `IN-PROGRESS` rows require named owners and their state-specific blocker, approval, or worktree fields. No named owner on an unchecked non-decision TODO is treated as an implicit assignment.

### 8.2 Comparison policy

- Raw byte equality: type byte, protobuf payload, frame and persisted canonical artifacts exposed publicly.
- Ordered equality: block IDs, transactions, witness schedules, inventory and event order.
- State semantic equality: generated inventory-complete digest of every semantic store/index with ordered key/value hashes and counts, roots, receipts, dynamic properties and cursor heads at transaction/block/reorg/restart boundaries. Exclusions require approved rationale; implicit selected-store or ignore lists are forbidden.
- Canonicalized JSON comparison retains exact field names, presence/null/empty behavior, numeric/string/hex formatting and error text/code.
- Normalization only when declared in the fixture (timestamps, ports, random IDs); no implicit ignore lists. Every Java-derived acceptance clause maps to pinned source/test paths and Java golden or cross-process differential cases; Rust-only structural tests are supplementary.

### 8.3 Gate sequence

- **G0:** provenance/source/schema fingerprint and manifest schema.
- **G1:** complete wire, crypto and capsule golden corpus.
- **G2:** storage/session/genesis/trie/restart.
- **G3:** transaction/actuator/TVM and inventory-complete state replay.
- **G4:** block/fork/DPoS/PBFT plus local producer replay/topology.
- **G5:** handshake/peer/all discovery/sync/gossip/anti-abuse interoperability.
- **G6:** every gRPC/HTTP/JSON-RPC/lite/event/plugin/native-queue/metrics/logging surface.
- **G7:** fuzz/key-custody/security/robustness.
- **G8:** performance/soak.
- **G9:** two-phase hermetic package, license/SBOM/provenance, backup/admin/keystore and executed rollback against the immutable package. GATE-ALL-001 then requires successful, current G0–G9 manifests for the same package digest before any release-tool implementation. Release processing remains a separate acyclic chain: all-G0..G9 aggregate, release-tool implementation, post-implementation tool/trust-root compliance, canonical pre-sign manifest assembly, protected detached signing, then pinned clean-offline verification with rotation/backup/recovery, revocation and tamper/wrong-signer rejection.

No later gate converts an earlier failure into acceptance.

## 9. Risk, containment, and rollback

- **Recovered code overclaim:** keep production-disabled until checklist evidence; remove stale status claims through the dedicated documentation item.
- **Protocol ambiguity:** capture pinned Java behavior and external P2P dependency traffic; fail closed on unknown config/framing. Roll back a networking chunk by reverting its isolated adapter commit.
- **State divergence:** compare per-transaction and per-block checkpoints; stop at first divergent store/root. Keep the last proven replay height and bisect checklist commits.
- **Storage corruption:** version Rust schema, use atomic manifests/checkpoints and verify reopen before promotion. For the first Rust release, rollback stops Rust rollout and restores the separately retained Java binary, configuration and Java-owned data path; Java never opens Rust state. From the second Rust release onward, binary downgrade additionally requires an immutable qualified predecessor digest and explicit supported schema range before restoring an authenticated compatible checkpoint.
- **Fork/reorg failure:** retain deterministic branch fixtures and crash at every rollback/apply/cursor/requeue/commit boundary; restart must expose exactly the old or new complete branch.
- **Crate/supply-chain mismatch:** adapter stays off until its decision record and exact manifest-integration row are accepted with differential, security and license evidence; exact packaged Cargo/native/vendored/salvage tree emits SBOM/notices. Rollback selects only a qualified prior adapter/package.
- **Consensus/fork/production:** derive immutable per-block rules from state; reject unknown activation state; the shared pending service proves admission/backpressure/removal/requeue and the producer proves slot eligibility and exactly-once pack/broadcast/import through ADV-002. Never map TRON forks to Ethereum hard-fork numbers by convenience.
- **API drift:** descriptor/route/method inventories fail on missing/extra endpoints. Keep cursor-specific services and standalone SolidityNode explicit; mutation remains unavailable until complete execution/pending/broadcast integration.
- **Operational shutdown/data loss:** supervisor proves drain/flush/close before production; structured logs expose correlated failures without secrets. First-release Java-fleet restoration and later qualified Rust predecessor rollback are separate executable profiles with RTO/RPO evidence.
- **Key compromise:** custody fails closed on insecure files/symlinks/decryption, supports audited rotation/continuity and excludes secrets from logs, arguments, metrics, crash data and evidence.
- **Release-signing compromise or substitution:** the release signer is an accountable named identity rooted in verifier trust-root material exclusively implemented under REL-TOOL-001; the signing/attestation key follows KEY-001 custody, offline backup/recovery and authorized continuity-preserving rotation. LIC-002 performs post-implementation license/source/advisory review and emits SBOM/notices for the exact assembly, signer, verifier and trust-root set before FRESH-002. The signed object is the finite canonical FRESH-002 pre-sign manifest containing the immutable package/member digest, package and release-tool SBOM/notices, G0..G9 manifests, canonical profiles/configuration, schema, release docs/status, approved differences, rollback profile and release-tool/trust-root digests—never a signature, publication or verifier output. Assembly-tool implementation, compliance, pre-sign assembly, signing, verification and publication have separate exact owners/paths and one-way dependencies. Revoked/expired/unknown/wrong signers, modified packages/manifests, omitted/extra/reordered members and altered trust roots fail closed in clean offline verification.
- **Historical salvage:** preserve source hash/provenance and license; delete adapted code if parity or license review fails.

## 10. Definition of parity and release

A surface is complete only when its checklist items are `DONE` with linked evidence, all dependencies are `DONE`, no blocker/defer field is unresolved, the Java differential result matches or an approved intentional difference is recorded, and the owning paths contain no production stub/placeholder for that surface.

The migration is releasable only when:

- every required checklist item is `DONE`;
- any `DEFERRED` item is explicitly outside the approved release profile and cannot be reached or advertised as supported;
- the exact Rust package, canonical finite pre-sign manifest and detached provenance attestation verify in a clean offline environment against the pinned, non-expired and non-revoked release signer/trust root; the ORCL-004 filesystem scanner inventories actual Cargo manifests/lock/toolchain/build inputs, configuration/includes, source/embed assets, composition/services/containers and transitively invoked operator scripts, and PKG-SOURCE-001 proves every discovered package/build/runtime input has exactly one owner transitively upstream of FRESH-001 or exact evidence-backed `non-packaged` classification; FRESH-001 binds that inventory/closure plus package compliance, package-bound gates rerun reload behavior, GATE-ALL-001 proves all ten G0..G9 manifests for the same package before REL-TOOL-001 implements release tooling/trust material, LIC-002 binds its post-implementation SBOM/notices, FRESH-002 binds the complete package/member digest plus both compliance sets, all gate manifests, canonical profiles/configuration, schema/docs/status, approved differences, rollback profile and trust-root/signer identity before SIGN-001 signs; SIGN-VERIFY-001 independently verifies that finite set before RELEASE-001 publishes it;
- that verified package fresh-syncs from empty Rust storage and exact genesis through a declared nontrivial final height containing maintenance, fork and PBFT transitions, survives mid-sync and post-sync restart, and matches Java's inventory-complete state digest plus HEAD/SOLIDITY/PBFT at named checkpoints;
- exact P2P and public API interoperability gates rerun against that package digest;
- event, metrics, producer, SolidityNode and operator lifecycle gates pass against that package;
- fuzz/security/performance/license and fresh-clone gates pass;
- canonical release documentation, supported network-profile configuration and release status are assembled before signing and state schema version, evidence bundle, trusted signer identity/trust-root fingerprint and rotation/revocation status, known intentional differences, and the first-release Java-fleet restoration procedure or, for later releases, the qualified predecessor digest/schema range and downgrade procedure; RELEASE-001 may publish but never rewrite them.
