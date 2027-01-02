fn main() {
    println!("cargo:rerun-if-changed=wit");

    // Then goes "wasmtime-internal-gdbstub-component-artifact"

    let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());

    let manifest_path = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../external/wasmtime/crates/gdbstub-component/Cargo.toml");
    if !manifest_path.exists() {
        panic!("{:?} does not exist", manifest_path)
    }

    let mut cmd = cargo();
    cmd.arg("build")
        .arg("--release")
        .arg("--target=wasm32-wasip2")
        .arg("--manifest-path")
        .arg(manifest_path)
        .env("CARGO_TARGET_DIR", &out_dir)
        .env("RUSTFLAGS", rustflags())
        .env_remove("CARGO_ENCODED_RUSTFLAGS");
    eprintln!("running: {cmd:?}");
    let status = cmd.status().unwrap();
    assert!(status.success());

    let wasm = out_dir
        .join("wasm32-wasip2")
        .join("release")
        .join("wasmtime_internal_gdbstub_component.wasm");

    // Read dep-info to get proper rerun-if-changed directives.
    let deps_file = wasm.with_extension("d");
    if let Ok(contents) = std::fs::read_to_string(&deps_file) {
        for line in contents.lines() {
            let Some(pos) = line.find(": ") else {
                continue;
            };
            let line = &line[pos + 2..];
            let mut parts = line.split_whitespace();
            while let Some(part) = parts.next() {
                let mut file = part.to_string();
                while file.ends_with('\\') {
                    file.pop();
                    file.push(' ');
                    file.push_str(parts.next().unwrap());
                }
                println!("cargo:rerun-if-changed={file}");
            }
        }
    }

    let generated = format!("pub const GDBSTUB_COMPONENT: &[u8] = include_bytes!({wasm:?});\n");
    std::fs::write(out_dir.join("gen.rs"), generated).unwrap();
}

fn cargo() -> std::process::Command {
    let mut cargo = std::process::Command::new("cargo");
    if std::env::var("CARGO_CFG_MIRI").is_ok() {
        cargo.env_remove("RUSTC").env_remove("RUSTC_WRAPPER");
    }
    cargo
}

fn rustflags() -> &'static str {
    match option_env!("RUSTFLAGS") {
        Some(s) if s.contains("-D warnings") => "-D warnings",
        _ => "",
    }
}
