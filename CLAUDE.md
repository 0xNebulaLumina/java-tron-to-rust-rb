+ During you interaction with the user, if you find anything reusable in this project (e.g. version of a library, model name), especially about a fix to a mistake you made or a correction you received, you should take note in the `Lessons` section in the `CLAUDE.md` file so you will not make the same mistake again.

## Lessons

### Proto Build Path Resolution
- When building from `rust-tron/crates/proto`, the path to java-tron protos requires going up 3 levels:
  - `CARGO_MANIFEST_DIR` -> `crates/` -> `rust-tron/` -> project root
  - Then join with `java-tron/protocol/src/main/protos`

### Prost Dependencies
- Always add `prost` as a dependency when using `prost::Message` trait, even in test code
- For tests using tokio::test, add tokio with `rt` and `macros` features to `[dev-dependencies]`

### Generated Proto Structs
- Proto message nested types use path syntax like `tron_proto::block_header::Raw` (not `block_header::raw`)
- Generated structs from prost follow Rust naming conventions (PascalCase for types)
- BlockId exists as nested types only (e.g., `chain_inventory::BlockId`, `hello_message::BlockId`), not as a top-level type
- Inventory.ids field is `Vec<Vec<u8>>` (repeated bytes), not `Vec<Bytes>` or a custom message type

### Library Versions
- prost: 0.12
- tokio: 1.35
- rocksdb: 0.21
- secp256k1: 0.28
- async-trait: 0.1
