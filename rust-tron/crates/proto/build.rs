use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const PINNED_JAVA_COMMIT: &str = "72e31d9156408ed452a82ce602d816b8df6afc60";
pub const PROTO_PREFIX: &str = "protocol/src/main/protos/";
const PROTOC_VERSION: &str = "libprotoc 25.5";
const PROTOC_SHA256: &str = "d69b0a9ac8264bb3d464ae22742430943aa0a6cdf3734180af5a607c0bf8adaa";
const PROTOC_ARCHIVE_SHA256: &str = "e1ed237a17b2e851cf9662cb5ad02b46e70ff8e060e05984725bc4b4228c6b28";
const PROTOC_INCLUDE_SHA256: &str = "0f659670305df734990dae5be8696e0c09d19747c61f23dd053addbfe27c2c98";
const GOOGLE_COMMON_PROTOS_VERSION: &str = "2.15.0";
const GOOGLE_COMMON_PROTOS_ARTIFACT_SHA256: &str = "f106164776b2a6ccd0426adb7d136ee26771d479940578708cb241c5f8521490";
const ANNOTATIONS_SHA256: &str = "d3d3b4bbe80c0481c35507376f5653fcfdfcbdc7f168aab097f25ae643b7ebe8";
const HTTP_SHA256: &str = "2ffe191f209a9a68e30f0493c66d5ce15be8deac276d55bcd4127f8cc7f453e2";
const GOOGLE_COMMON_PROTOS_LICENSE_SHA256: &str = "c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4";
const PROTOC_LICENSE_SHA256: &str = "6e5e117324afd944dcf67f36cf329843bc1a92229a8cd9bb573d7a83130fea7d";

#[derive(Debug, Clone)]
pub struct LockedProto {
    pub path: String,
    pub mode: String,
    pub blob: String,
    pub size: u64,
    pub sha256: String,
    pub package: String,
    pub imports: Vec<String>,
    pub options: Vec<String>,
}

#[cfg(not(test))]
fn main() -> Result<(), Box<dyn Error>> {
    let crate_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let repo = crate_dir
        .ancestors()
        .nth(3)
        .ok_or("proto crate is not nested under the repository root")?;
    let java = repo.join("java-tron");
    let proto_root = java.join(PROTO_PREFIX);
    let lock_path = crate_dir.join("proto-source.lock");
    let toolchain = crate_dir.join("toolchain");
    let google_root = crate_dir.join("vendor/google-common-protos-2.15.0");

    println!("cargo:rerun-if-changed={}", lock_path.display());
    println!("cargo:rerun-if-changed={}", toolchain.display());
    println!("cargo:rerun-if-changed={}", google_root.display());
    println!("cargo:rerun-if-changed={}", repo.join(".gitmodules").display());
    println!("cargo:rerun-if-changed={}", proto_root.display());

    let protoc = verify_toolchain(&toolchain)?;
    verify_google_common_protos(&google_root)?;
    verify_gitlink(repo, &java)?;
    let locked = read_lock(&lock_path)?;
    verify_proto_tree(&java, &proto_root, &locked)?;

    env::set_var("PROTOC", &protoc);
    let files: Vec<PathBuf> = locked.iter().map(|p| proto_root.join(&p.path)).collect();
    let includes = [proto_root, google_root, toolchain.join("include")];
    let descriptor = PathBuf::from(env::var("OUT_DIR")?).join("tron_descriptor.bin");
    let mut config = prost_build::Config::new();
    config
        .file_descriptor_set_path(descriptor)
        .protoc_arg("--experimental_allow_proto3_optional")
        .extern_path(".google.protobuf.Any", "::prost_types::Any");
    config.compile_protos(&files, &includes)?;
    Ok(())
}

pub fn verify_toolchain(toolchain: &Path) -> Result<PathBuf, Box<dyn Error>> {
    if env::consts::OS != "linux" || env::consts::ARCH != "x86_64" {
        return Err(format!(
            "the repository-pinned protoc 25.5 toolchain supports linux-x86_64, not {}-{}",
            env::consts::OS,
            env::consts::ARCH
        )
        .into());
    }
    let expected_files = [
        "LICENSE",
        "include/google/protobuf/any.proto",
        "include/google/protobuf/api.proto",
        "include/google/protobuf/compiler/plugin.proto",
        "include/google/protobuf/descriptor.proto",
        "include/google/protobuf/duration.proto",
        "include/google/protobuf/empty.proto",
        "include/google/protobuf/field_mask.proto",
        "include/google/protobuf/source_context.proto",
        "include/google/protobuf/struct.proto",
        "include/google/protobuf/timestamp.proto",
        "include/google/protobuf/type.proto",
        "include/google/protobuf/wrappers.proto",
        "protoc",
    ];
    verify_file_set(toolchain, &expected_files, "repository protoc toolchain")?;
    verify_file_hash(toolchain, "LICENSE", PROTOC_LICENSE_SHA256, "repository protoc toolchain")?;
    let protoc = toolchain.join("protoc");
    let bytes = fs::read(&protoc)?;
    if sha256_hex(&bytes) != PROTOC_SHA256 {
        return Err("repository protoc binary hash drift".into());
    }
    let include = toolchain.join("include");
    if sha256_tree(&include)? != PROTOC_INCLUDE_SHA256 {
        return Err("repository protoc include tree hash drift".into());
    }
    let output = Command::new(&protoc).arg("--version").output()?;
    if !output.status.success() {
        return Err(format!("pinned protoc --version failed: {}", String::from_utf8_lossy(&output.stderr).trim()).into());
    }
    let version = String::from_utf8(output.stdout)?;
    if version.trim() != PROTOC_VERSION {
        return Err(format!("pinned protoc drift: expected {PROTOC_VERSION}, got {}", version.trim()).into());
    }
    Ok(protoc)
}

pub fn verify_google_common_protos(root: &Path) -> Result<(), Box<dyn Error>> {
    const COMPILED_PROTOS: [(&str, &str); 2] = [
        ("google/api/annotations.proto", ANNOTATIONS_SHA256),
        ("google/api/http.proto", HTTP_SHA256),
    ];
    const PROVENANCE_FILES: [(&str, &str); 1] = [("LICENSE", GOOGLE_COMMON_PROTOS_LICENSE_SHA256)];
    let expected_files: Vec<_> = COMPILED_PROTOS
        .iter()
        .chain(PROVENANCE_FILES.iter())
        .map(|(path, _)| *path)
        .collect();
    verify_file_set(root, &expected_files, "Google Common Protos 2.15.0")?;
    for (relative, hash) in COMPILED_PROTOS.into_iter().chain(PROVENANCE_FILES) {
        verify_file_hash(root, relative, hash, "Google Common Protos 2.15.0")?;
    }
    Ok(())
}

fn verify_file_set(root: &Path, expected: &[&str], label: &str) -> Result<(), Box<dyn Error>> {
    let mut actual = Vec::new();
    collect_files(root, root, &mut actual)?;
    let actual: BTreeSet<_> = actual.into_iter().collect();
    let wanted: BTreeSet<_> = expected.iter().map(|path| (*path).to_owned()).collect();
    if actual != wanted {
        return Err(format!("{label} file set drift: expected {wanted:?}, got {actual:?}").into());
    }
    Ok(())
}

fn verify_file_hash(root: &Path, relative: &str, expected: &str, label: &str) -> Result<(), Box<dyn Error>> {
    let bytes = fs::read(root.join(relative))?;
    if sha256_hex(&bytes) != expected {
        return Err(format!("{label} hash drift for {relative}").into());
    }
    Ok(())
}

pub fn verify_gitlink(repo: &Path, java: &Path) -> Result<(), Box<dyn Error>> {
    let gitlink = git(repo, &["rev-parse", "HEAD:java-tron"])?;
    if gitlink.trim() != PINNED_JAVA_COMMIT {
        return Err(format!("java-tron gitlink drift: expected {PINNED_JAVA_COMMIT}, got {}", gitlink.trim()).into());
    }
    if !java.join(".git").exists() {
        return Err("java-tron submodule is not initialized".into());
    }
    let checkout = git(java, &["rev-parse", "HEAD"])?;
    if checkout.trim() != PINNED_JAVA_COMMIT {
        return Err(format!("java-tron checkout drift: expected {PINNED_JAVA_COMMIT}, got {}", checkout.trim()).into());
    }
    Ok(())
}

pub fn verify_proto_tree(java: &Path, proto_root: &Path, locked: &[LockedProto]) -> Result<(), Box<dyn Error>> {
    let status = git(java, &["status", "--porcelain=v1", "--untracked-files=all", "--", PROTO_PREFIX])?;
    if !status.is_empty() {
        return Err(format!("canonical proto tree has modified, missing, or untracked inputs:\n{status}").into());
    }
    let index = git(java, &["ls-files", "-s", "--", PROTO_PREFIX])?;
    let mut tracked = BTreeMap::new();
    for line in index.lines() {
        let (metadata, path) = line.split_once('\t').ok_or("malformed git ls-files output")?;
        if !path.ends_with(".proto") {
            continue;
        }
        let mut fields = metadata.split_whitespace();
        let mode = fields.next().ok_or("missing git mode")?;
        let blob = fields.next().ok_or("missing git blob")?;
        let stage = fields.next().ok_or("missing git stage")?;
        if stage != "0" {
            return Err(format!("unmerged canonical proto input: {path}").into());
        }
        let relative = path.strip_prefix(PROTO_PREFIX).ok_or("proto escaped canonical root")?;
        tracked.insert(relative.to_owned(), (mode.to_owned(), blob.to_owned()));
    }
    verify_locked_files(proto_root, locked, &tracked)
}

pub fn verify_locked_files(
    proto_root: &Path,
    locked: &[LockedProto],
    tracked: &BTreeMap<String, (String, String)>,
) -> Result<(), Box<dyn Error>> {
    let locked_paths: BTreeSet<_> = locked.iter().map(|p| p.path.as_str()).collect();
    let tracked_paths: BTreeSet<_> = tracked.keys().map(String::as_str).collect();
    if locked_paths != tracked_paths {
        let missing: Vec<_> = locked_paths.difference(&tracked_paths).copied().collect();
        let added: Vec<_> = tracked_paths.difference(&locked_paths).copied().collect();
        return Err(format!("proto source set drift; missing={missing:?}, added={added:?}").into());
    }
    let mut folded = BTreeMap::new();
    for proto in locked {
        if let Some(previous) = folded.insert(proto.path.to_ascii_lowercase(), &proto.path) {
            return Err(format!("case-colliding proto paths: {previous} and {}", proto.path).into());
        }
        let (mode, blob) = tracked.get(&proto.path).ok_or("lock/index mismatch")?;
        if mode != &proto.mode || blob != &proto.blob {
            return Err(format!("git identity drift for {}: expected {} {}, got {mode} {blob}", proto.path, proto.mode, proto.blob).into());
        }
        if proto.mode == "120000" {
            return Err(format!("symlink proto input is forbidden: {}", proto.path).into());
        }
        if proto.mode != "100644" && proto.mode != "100755" {
            return Err(format!("unsupported proto mode {} for {}", proto.mode, proto.path).into());
        }
        let path = proto_root.join(&proto.path);
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!("proto input is not a regular file: {}", proto.path).into());
        }
        let content = fs::read(&path)?;
        if content.len() as u64 != proto.size {
            return Err(format!("size drift for {}", proto.path).into());
        }
        if sha256_hex(&content) != proto.sha256 {
            return Err(format!("content hash drift for {}", proto.path).into());
        }
        let text = std::str::from_utf8(&content)?;
        let (package, imports, options) = proto_metadata(text);
        if package != proto.package {
            return Err(format!("package drift for {}", proto.path).into());
        }
        if imports != proto.imports {
            return Err(format!("import drift for {}", proto.path).into());
        }
        if options != proto.options {
            return Err(format!("option drift for {}", proto.path).into());
        }
    }
    Ok(())
}

pub fn read_lock(path: &Path) -> Result<Vec<LockedProto>, Box<dyn Error>> {
    let text = fs::read_to_string(path)?;
    let mut lines = text.lines();
    if lines.next() != Some("proto-source-lock-v1") {
        return Err("unsupported proto source lock version".into());
    }
    let mut headers = BTreeMap::new();
    let mut entries = Vec::new();
    for line in lines {
        let fields: Vec<_> = line.split('\t').collect();
        if fields[0] == "entry" {
            if fields.len() != 9 {
                return Err(format!("malformed proto lock entry: {line}").into());
            }
            entries.push(LockedProto {
                path: fields[1].to_owned(),
                mode: fields[2].to_owned(),
                blob: fields[3].to_owned(),
                size: fields[4].parse()?,
                sha256: fields[5].to_owned(),
                package: decode_hex_utf8(fields[6])?,
                imports: decode_list(fields[7])?,
                options: decode_list(fields[8])?,
            });
        } else if fields.len() == 2 {
            headers.insert(fields[0], fields[1]);
        } else {
            return Err(format!("malformed proto lock header: {line}").into());
        }
    }
    require_header(&headers, "java_gitlink", PINNED_JAVA_COMMIT)?;
    require_header(&headers, "proto_root", "protocol/src/main/protos")?;
    require_header(&headers, "google_common_protos_version", GOOGLE_COMMON_PROTOS_VERSION)?;
    require_header(&headers, "google_common_protos_artifact_sha256", GOOGLE_COMMON_PROTOS_ARTIFACT_SHA256)?;
    require_header(&headers, "google_annotations_sha256", ANNOTATIONS_SHA256)?;
    require_header(&headers, "google_http_sha256", HTTP_SHA256)?;
    require_header(&headers, "google_common_protos_proto_files", "google/api/annotations.proto,google/api/http.proto")?;
    require_header(&headers, "google_common_protos_provenance_files", "LICENSE")?;
    require_header(&headers, "google_common_protos_license_path", "vendor/google-common-protos-2.15.0/LICENSE")?;
    require_header(&headers, "google_common_protos_license_sha256", GOOGLE_COMMON_PROTOS_LICENSE_SHA256)?;
    require_header(&headers, "protoc_distribution", "protobuf-v25.5-linux-x86_64")?;
    require_header(&headers, "protoc_archive_sha256", PROTOC_ARCHIVE_SHA256)?;
    require_header(&headers, "protoc_binary_sha256", PROTOC_SHA256)?;
    require_header(&headers, "protoc_include_sha256", PROTOC_INCLUDE_SHA256)?;
    require_header(&headers, "protoc_executable", "toolchain/protoc")?;
    require_header(&headers, "protoc_compile_include_root", "toolchain/include")?;
    require_header(&headers, "protoc_provenance_files", "toolchain/LICENSE")?;
    require_header(&headers, "protoc_license_path", "toolchain/LICENSE")?;
    require_header(&headers, "protoc_license_sha256", PROTOC_LICENSE_SHA256)?;
    require_header(&headers, "any_type_url_prefix", "type.googleapis.com")?;
    require_header(&headers, "prost_build", "0.12")?;
    require_header(&headers, "protoc_version", PROTOC_VERSION)?;
    require_header(&headers, "protoc_args", "--experimental_allow_proto3_optional")?;
    require_header(&headers, "include_order", "protocol/src/main/protos,vendor/google-common-protos-2.15.0,toolchain/include")?;
    let expected_count: usize = headers.get("entry_count").ok_or("lock missing entry_count")?.parse()?;
    if entries.len() != expected_count || entries.is_empty() {
        return Err(format!("lock entry count mismatch: expected {expected_count}, got {}", entries.len()).into());
    }
    if entries.windows(2).any(|pair| pair[0].path >= pair[1].path) {
        return Err("proto lock entries are not strictly sorted and unique".into());
    }
    Ok(entries)
}

fn require_header(headers: &BTreeMap<&str, &str>, key: &str, expected: &str) -> Result<(), Box<dyn Error>> {
    match headers.get(key) {
        Some(value) if *value == expected => Ok(()),
        value => Err(format!("lock header {key} drift: expected {expected:?}, got {value:?}").into()),
    }
}

pub fn proto_metadata(text: &str) -> (String, Vec<String>, Vec<String>) {
    let package = statements(text, "package").into_iter().next().unwrap_or_default();
    let mut imports: Vec<_> = statements(text, "import")
        .into_iter()
        .filter_map(|statement| {
            let start = statement.find('"')? + 1;
            let end = statement[start..].find('"')? + start;
            Some(statement[start..end].to_owned())
        })
        .collect();
    imports.sort();
    (package, imports, statements(text, "option"))
}

fn statements(text: &str, keyword: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if current.is_empty() {
            if !trimmed.starts_with(keyword) || !trimmed[keyword.len()..].starts_with(char::is_whitespace) {
                continue;
            }
            current.push_str(trimmed[keyword.len()..].trim_start());
        } else {
            current.push(' ');
            current.push_str(trimmed);
        }
        if let Some(end) = current.find(';') {
            result.push(current[..end].split_whitespace().collect::<Vec<_>>().join(" "));
            current.clear();
        }
    }
    result
}

fn decode_list(value: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let decoded = decode_hex_utf8(value)?;
    Ok(if decoded.is_empty() { Vec::new() } else { decoded.split('\x1f').map(str::to_owned).collect() })
}

fn decode_hex_utf8(value: &str) -> Result<String, Box<dyn Error>> {
    if value.len() % 2 != 0 {
        return Err("odd-length hex field in proto lock".into());
    }
    let bytes = (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(String::from_utf8(bytes)?)
}

pub fn git(cwd: &Path, args: &[&str]) -> Result<String, Box<dyn Error>> {
    let output = Command::new("git").current_dir(cwd).args(args).output()?;
    if !output.status.success() {
        return Err(format!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim()).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn collect_files(root: &Path, directory: &Path, files: &mut Vec<String>) -> Result<(), Box<dyn Error>> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_files(root, &path, files)?;
        } else if entry.file_type()?.is_file() {
            files.push(path.strip_prefix(root)?.to_string_lossy().replace('\\', "/"));
        } else {
            return Err(format!("non-regular vendored input: {}", path.display()).into());
        }
    }
    Ok(())
}

fn sha256_tree(root: &Path) -> Result<String, Box<dyn Error>> {
    let mut files = Vec::new();
    collect_files(root, root, &mut files)?;
    files.sort();
    let mut bytes = Vec::new();
    for relative in files {
        bytes.extend_from_slice(relative.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(&fs::read(root.join(relative))?);
    }
    Ok(sha256_hex(&bytes))
}

pub fn sha256_hex(input: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
        0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
        0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
        0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
        0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
        0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
        0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
        0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2,
    ];
    let mut data = input.to_vec();
    let bit_len = (data.len() as u64) * 8;
    data.push(0x80);
    while data.len() % 64 != 56 { data.push(0); }
    data.extend_from_slice(&bit_len.to_be_bytes());
    let mut h = [0x6a09e667u32,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
    for chunk in data.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in w[..16].iter_mut().enumerate() { *word = u32::from_be_bytes(chunk[i*4..i*4+4].try_into().unwrap()); }
        for i in 16..64 { let s0=w[i-15].rotate_right(7)^w[i-15].rotate_right(18)^(w[i-15]>>3); let s1=w[i-2].rotate_right(17)^w[i-2].rotate_right(19)^(w[i-2]>>10); w[i]=w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1); }
        let [mut a,mut b,mut c,mut d,mut e,mut f,mut g,mut hh]=h;
        for i in 0..64 { let s1=e.rotate_right(6)^e.rotate_right(11)^e.rotate_right(25); let ch=(e&f)^(!e&g); let t1=hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]); let s0=a.rotate_right(2)^a.rotate_right(13)^a.rotate_right(22); let maj=(a&b)^(a&c)^(b&c); let t2=s0.wrapping_add(maj); hh=g;g=f;f=e;e=d.wrapping_add(t1);d=c;c=b;b=a;a=t1.wrapping_add(t2); }
        for (slot, value) in h.iter_mut().zip([a,b,c,d,e,f,g,hh]) { *slot=slot.wrapping_add(value); }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}
