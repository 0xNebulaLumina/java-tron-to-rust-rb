#[path = "../build.rs"]
mod build_script;

use build_script::{git, proto_metadata, sha256_hex, verify_gitlink, verify_locked_files, verify_proto_tree, LockedProto, PROTO_PREFIX};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct Fixture {
    root: PathBuf,
    java: PathBuf,
    proto_root: PathBuf,
    source: PathBuf,
    locked: Vec<LockedProto>,
    tracked: BTreeMap<String, (String, String)>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn run(cwd: &Path, args: &[&str]) {
    let output = Command::new("git").current_dir(cwd).args(args).output().unwrap();
    assert!(output.status.success(), "git {}: {}", args.join(" "), String::from_utf8_lossy(&output.stderr));
}

fn fixture() -> Fixture {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("tron-proto-fingerprint-{}-{nonce}", std::process::id()));
    let java = root.join("java-tron");
    let proto_root = java.join(PROTO_PREFIX);
    fs::create_dir_all(&proto_root).unwrap();
    let source = proto_root.join("sample.proto");
    let bytes = b"syntax = \"proto3\";\npackage fixture;\nimport \"google/protobuf/any.proto\";\noption java_package = \"fixture\";\nmessage Sample {}\n";
    fs::write(&source, bytes).unwrap();
    run(&java, &["init", "-q"]);
    run(&java, &["config", "user.email", "fixture@example.invalid"]);
    run(&java, &["config", "user.name", "fixture"]);
    run(&java, &["add", "."]);
    run(&java, &["commit", "-q", "-m", "fixture"]);
    let blob = git(&java, &["rev-parse", "HEAD:protocol/src/main/protos/sample.proto"]).unwrap().trim().to_owned();
    let (package, imports, options) = proto_metadata(std::str::from_utf8(bytes).unwrap());
    let locked = vec![LockedProto {
        path: "sample.proto".to_owned(),
        mode: "100644".to_owned(),
        blob: blob.clone(),
        size: bytes.len() as u64,
        sha256: sha256_hex(bytes),
        package,
        imports,
        options,
    }];
    let tracked = BTreeMap::from([("sample.proto".to_owned(), ("100644".to_owned(), blob))]);
    Fixture { root, java, proto_root, source, locked, tracked }
}

fn rejected<T>(result: Result<T, Box<dyn std::error::Error>>, needle: &str) {
    let error = result.err().expect("drift was accepted").to_string();
    assert!(error.contains(needle), "expected {needle:?} in {error:?}");
}

fn metadata_case(mut transform: impl FnMut(&mut String), needle: &str) {
    let fixture = fixture();
    let mut text = fs::read_to_string(&fixture.source).unwrap();
    transform(&mut text);
    fs::write(&fixture.source, text.as_bytes()).unwrap();
    let mut locked = fixture.locked.clone();
    locked[0].size = text.len() as u64;
    locked[0].sha256 = sha256_hex(text.as_bytes());
    rejected(verify_locked_files(&fixture.proto_root, &locked, &fixture.tracked), needle);
}

#[test]
fn proto_source_fingerprint() {
    let fixture = fixture();
    verify_proto_tree(&fixture.java, &fixture.proto_root, &fixture.locked).unwrap();

    fs::write(&fixture.source, b"modified").unwrap();
    rejected(verify_proto_tree(&fixture.java, &fixture.proto_root, &fixture.locked), "modified");
    run(&fixture.java, &["checkout", "-q", "--", PROTO_PREFIX]);

    fs::remove_file(&fixture.source).unwrap();
    rejected(verify_proto_tree(&fixture.java, &fixture.proto_root, &fixture.locked), "missing");
    run(&fixture.java, &["checkout", "-q", "--", PROTO_PREFIX]);

    fs::write(fixture.proto_root.join("untracked.proto"), b"syntax = \"proto3\";").unwrap();
    rejected(verify_proto_tree(&fixture.java, &fixture.proto_root, &fixture.locked), "untracked");
    fs::remove_file(fixture.proto_root.join("untracked.proto")).unwrap();

    let mut wrong = fixture.locked.clone();
    wrong[0].size += 1;
    rejected(verify_locked_files(&fixture.proto_root, &wrong, &fixture.tracked), "size drift");
    wrong = fixture.locked.clone();
    wrong[0].sha256 = "00".repeat(32);
    rejected(verify_locked_files(&fixture.proto_root, &wrong, &fixture.tracked), "content hash drift");
    wrong = fixture.locked.clone();
    wrong[0].blob = "0".repeat(40);
    rejected(verify_locked_files(&fixture.proto_root, &wrong, &fixture.tracked), "git identity drift");
    wrong = fixture.locked.clone();
    wrong[0].mode = "120000".to_owned();
    let symlink_tracked = BTreeMap::from([("sample.proto".to_owned(), ("120000".to_owned(), wrong[0].blob.clone()))]);
    rejected(verify_locked_files(&fixture.proto_root, &wrong, &symlink_tracked), "symlink");
    wrong = fixture.locked.clone();
    wrong[0].mode = "160000".to_owned();
    let gitlink_tracked = BTreeMap::from([("sample.proto".to_owned(), ("160000".to_owned(), wrong[0].blob.clone()))]);
    rejected(verify_locked_files(&fixture.proto_root, &wrong, &gitlink_tracked), "unsupported proto mode");

    let mut collision = fixture.locked.clone();
    let mut duplicate = collision[0].clone();
    duplicate.path = "SAMPLE.PROTO".to_owned();
    collision.push(duplicate.clone());
    let mut collision_tracked = fixture.tracked.clone();
    collision_tracked.insert(duplicate.path.clone(), (duplicate.mode.clone(), duplicate.blob.clone()));
    rejected(verify_locked_files(&fixture.proto_root, &collision, &collision_tracked), "case-colliding");

    metadata_case(|text| *text = text.replace("package fixture", "package drifted"), "package drift");
    metadata_case(|text| *text = text.replace("google/protobuf/any.proto", "google/protobuf/empty.proto"), "import drift");
    metadata_case(|text| *text = text.replace("option java_package = \"fixture\"", "option java_package = \"drifted\""), "option drift");

    let superproject = fixture.root.join("superproject");
    fs::create_dir_all(superproject.join("java-tron")).unwrap();
    run(&superproject, &["init", "-q"]);
    run(&superproject, &["config", "user.email", "fixture@example.invalid"]);
    run(&superproject, &["config", "user.name", "fixture"]);
    fs::write(superproject.join("java-tron/README"), b"not the pinned gitlink").unwrap();
    run(&superproject, &["add", "."]);
    run(&superproject, &["commit", "-q", "-m", "fixture"]);
    rejected(verify_gitlink(&superproject, &superproject.join("java-tron")), "gitlink drift");
}
