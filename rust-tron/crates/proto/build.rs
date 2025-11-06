use std::env;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Navigate from rust-tron/crates/proto to project root, then to java-tron
    let proto_root = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?)
        .parent()  // crates/
        .unwrap()
        .parent()  // rust-tron/
        .unwrap()
        .parent()  // project root
        .unwrap()
        .join("java-tron/protocol/src/main/protos");

    let proto_files = vec![
        proto_root.join("core/Tron.proto"),
        proto_root.join("core/Discover.proto"),
        proto_root.join("core/TronInventoryItems.proto"),
    ];

    let proto_includes = vec![proto_root];

    // Configure prost-build
    prost_build::Config::new()
        .protoc_arg("--experimental_allow_proto3_optional")
        .compile_protos(&proto_files, &proto_includes)?;

    Ok(())
}
