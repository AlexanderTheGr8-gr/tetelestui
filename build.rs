// Fingerprint the native Rust build contract used by experimental dynamic plugins.
use std::{env, fs, path::Path, process::Command};

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x100000001b3);
    }
}

fn hash_file(hash: &mut u64, path: &Path, base: &Path) {
    if let Ok(bytes) = fs::read(path) {
        hash_bytes(
            hash,
            path.strip_prefix(base)
                .unwrap_or(path)
                .to_string_lossy()
                .as_bytes(),
        );
        hash_bytes(hash, &bytes);
    }
}

fn hash_tree(hash: &mut u64, dir: &Path, base: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            hash_tree(hash, &path, base);
        } else if path.is_file() {
            hash_file(hash, &path, base);
        }
    }
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=Cargo.lock");
    let mut hash = 0xcbf29ce484222325u64;
    hash_tree(&mut hash, &root.join("src"), root);
    hash_file(&mut hash, &root.join("build.rs"), root);
    hash_file(&mut hash, &root.join("Cargo.toml"), root);
    hash_file(&mut hash, &root.join("Cargo.lock"), root);
    if let Ok(output) = Command::new(env::var("RUSTC").unwrap_or_else(|_| "rustc".into()))
        .arg("-vV")
        .output()
    {
        hash_bytes(&mut hash, &output.stdout);
    }
    for name in [
        "TARGET",
        "HOST",
        "PROFILE",
        "OPT_LEVEL",
        "DEBUG",
        "CARGO_CFG_TARGET_FEATURE",
        "CARGO_ENCODED_RUSTFLAGS",
    ] {
        hash_bytes(&mut hash, name.as_bytes());
        hash_bytes(&mut hash, env::var(name).unwrap_or_default().as_bytes());
    }
    let mut features: Vec<_> = env::vars()
        .filter(|(key, _)| key.starts_with("CARGO_FEATURE_"))
        .collect();
    features.sort();
    for (key, value) in features {
        hash_bytes(&mut hash, key.as_bytes());
        hash_bytes(&mut hash, value.as_bytes());
    }
    println!("cargo:rustc-env=TETELESTUI_NATIVE_BUILD_ID=native-abi1-{hash:016x}");
}
