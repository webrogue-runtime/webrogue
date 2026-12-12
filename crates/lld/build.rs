use std::env;
use std::path::PathBuf;
use std::str::FromStr as _;
use webrogue_object_compiler::{AotSymbol, Target};

fn main() {
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap();
    let out_dir = PathBuf::from_str(&env::var("OUT_DIR").unwrap()).unwrap();

    let object_path = out_dir.join("wrlldaot.o");

    println!("cargo::rerun-if-env-changed=WEBROGUE_LLD_WASM_PATH");
    let override_path = env::var_os("WEBROGUE_LLD_WASM_PATH");
    let has_override = override_path.is_some();
    let wasm_path = override_path
        .map(PathBuf::from)
        .unwrap_or_else(|| out_dir.join("lld.wasm"));
    let wasm_partial_path = out_dir.join("lld.wasm.partial");
    let try_download = || {
        if !wasm_path.exists() {
            let mut response = reqwest::blocking::get("https://github.com/webrogue-runtime/webrogue-lld-builder/releases/download/latest_build/lld.wasm")?.error_for_status()?;
            response
                .copy_to(&mut std::fs::File::create(&wasm_partial_path)?)
                .unwrap();
            std::fs::rename(&wasm_partial_path, &wasm_path)?;
        }
        anyhow::Ok(())
    };

    if !has_override {
        let _ = try_download();
        let _ = try_download();
        try_download().unwrap();
    }

    println!("cargo::rerun-if-changed={}", wasm_path.display());
    let wasm = std::fs::read(&wasm_path).unwrap();

    let object_file = webrogue_object_compiler::compile_wrapp_to_object(
        &wasm,
        match (
            target_os.as_str(),
            target_arch.as_str(),
            target_env.as_str(),
        ) {
            ("linux", "x86_64", "gnu") => Target::X86_64LinuxGNU,
            ("linux", "aarch64", "gnu") => Target::Aarch64LinuxGNU,
            ("linux", "x86_64", "musl") => Target::X86_64LinuxMUSL,
            ("linux", "aarch64", "musl") => Target::Aarch64LinuxMUSL,
            ("windows", "x86_64", "msvc") => Target::x86_64WindowsMSVC,
            ("windows", "aarch64", "msvc") => Target::Aarch64WindowsMSVC,
            ("macos", "x86_64", "") => Target::x86_64AppleDarwin,
            ("macos", "aarch64", "") => Target::ARM64AppleDarwin,
            _ => unimplemented!(
                "Unknown target: (\"{}\", \"{}\", \"{}\")",
                target_os,
                target_arch,
                target_env
            ),
        },
        None,
        false,
        AotSymbol::Lld,
        false,
    )
    .unwrap();
    std::fs::write(&object_path, object_file).unwrap();

    cc::Build::new().object(object_path).compile("wrlldaot");
}
