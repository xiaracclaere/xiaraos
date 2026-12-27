use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let shader_src = manifest_dir.join("../../shaders/style.comp");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let spv_out = out_dir.join("style.comp.spv");

    println!("cargo:rerun-if-changed={}", shader_src.display());

    let glslc_ok = Command::new("glslc")
        .arg(&shader_src)
        .arg("-O")
        .arg("-o")
        .arg(&spv_out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if glslc_ok {
        return;
    }

    let glslang_ok = Command::new("glslangValidator")
        .arg("-V")
        .arg(&shader_src)
        .arg("-o")
        .arg(&spv_out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !glslang_ok {
        panic!("Failed to compile shaders/style.comp: install glslc or glslangValidator");
    }
}
