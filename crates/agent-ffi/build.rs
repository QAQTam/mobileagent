use std::path::PathBuf;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=src/lib.rs");
    println!("cargo:rerun-if-changed=cbindgen.toml");

    let crate_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let config = cbindgen::Config::from_file(crate_dir.join("cbindgen.toml"))
        .expect("failed to load cbindgen.toml");

    let mut out = Vec::<u8>::new();
    cbindgen::Builder::new()
        .with_crate(&crate_dir)
        .with_config(config)
        .generate()
        .expect("cbindgen failed to generate C header")
        .write(&mut out);

    let header_path = crate_dir.join("include").join("agent_ffi.h");
    if let Some(parent) = header_path.parent() {
        fs::create_dir_all(parent).expect("failed to create include directory");
    }

    // Avoid dirtying mtime when the generated header is unchanged.
    let existing = fs::read(&header_path).ok();
    if existing.as_deref() != Some(out.as_slice()) {
        fs::write(&header_path, out).expect("failed to write agent_ffi.h");
    }
}
