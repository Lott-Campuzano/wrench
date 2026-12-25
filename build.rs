use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=WRENCH_EMBED_BIN");
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_INSTALLER");

    if env::var_os("CARGO_FEATURE_INSTALLER").is_none() {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR no definido"));
    let dest = out_dir.join("embedded-wrench.bin");
    let embed = env::var("WRENCH_EMBED_BIN").unwrap_or_default();
    if embed.trim().is_empty() {
        fs::write(&dest, b"").expect("no se pudo crear el marcador de binario embebido");
        return;
    }

    let src = PathBuf::from(embed.trim());
    println!("cargo:rerun-if-changed={}", src.display());
    fs::copy(&src, &dest).unwrap_or_else(|e| {
        panic!(
            "no se pudo embeber el binario de Wrench {}: {e}",
            src.display()
        )
    });
}
