use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=../../web/dist/index.html");
    let pkg_ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
    let index_path = Path::new("../../web/dist/index.html");
    let mut hasher = DefaultHasher::new();
    pkg_ver.hash(&mut hasher);
    if let Ok(bytes) = std::fs::read(index_path) {
        bytes.hash(&mut hasher);
    } else {
        "no-dist".hash(&mut hasher);
    }
    let digest = format!("{:016x}", hasher.finish());
    let build_id = format!("{pkg_ver}-{}", &digest[..8]);
    println!("cargo:rustc-env=XTOOL_BUILD_ID={build_id}");
}
