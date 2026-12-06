//! Copies the myTerm binary into `OUT_DIR` so it can be embedded in the
//! installer. When it is not there yet, an empty file is written instead and
//! the installer reports a clear error at run time.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=MYTERM_BIN");
    println!("cargo:rerun-if-changed=build.rs");

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"))
        .join("myterm.bin");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let binary_name = if target_os == "windows" {
        "myterm.exe"
    } else {
        "myterm"
    };
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let source = std::env::var_os("MYTERM_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../target/release").join(binary_name));

    println!("cargo:rerun-if-changed={}", source.display());
    match std::fs::read(&source) {
        Ok(bytes) => std::fs::write(&out, bytes).expect("failed to write the payload copy"),
        Err(_) => {
            println!(
                "cargo:warning=myterm binary not found at {}; the installer will refuse to install",
                source.display()
            );
            std::fs::write(&out, []).expect("failed to write the empty payload");
        }
    }
}
