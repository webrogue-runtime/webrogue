//! Generate the per-component `THIRD_PARTY_LICENSES` inventories
//! embedded in this crate (`aot_*()` / `cli_third_party_licenses()`
//! accessors in lib.rs).
//!
//! Generation runs `cargo metadata` (via webrogue-licenses-gen) for
//! the `webrogue` root package (the CLI; printed by
//! `webrogue licenses`) and for the `webrogue-aot-lib` root package
//! once per AOT feature variant: `nogfx`, `gfx` and `gfx,vulkan`
//! (written next to generated applications by `webrogue compile`).
//! If metadata is unavailable (for example in a sandboxed docs
//! build), fall back to the curated non-Cargo texts so the binary
//! still carries license notices.

use std::path::{Path, PathBuf};

use webrogue_licenses_gen::{Spec, Variant, generate};

const VARIANTS: [(&str, &str, Variant, &[&str]); 6] = [
    (
        "cli.txt",
        "webrogue",
        Variant::Cli,
        &["full", "downloadable-artifacts"],
    ),
    ("aot-nogfx.txt", "webrogue-aot-lib", Variant::AotNoGfx, &[]),
    (
        "aot-gfx-novulkan-nowebgpu.txt",
        "webrogue-aot-lib",
        Variant::AotGfxNoVulkanNoWebgpu,
        &["gfx"],
    ),
    (
        "aot-gfx-vulkan-nowebgpu.txt",
        "webrogue-aot-lib",
        Variant::AotGfxVulkanNoWebgpu,
        &["gfx", "vulkan"],
    ),
    (
        "aot-gfx-novulkan-webgpu.txt",
        "webrogue-aot-lib",
        Variant::AotGfxNoVulkanWebgpu,
        &["gfx", "webgpu"],
    ),
    (
        "aot-gfx-vulkan-webgpu.txt",
        "webrogue-aot-lib",
        Variant::AotGfxVulkanWebgpu,
        &["gfx", "vulkan", "webgpu"],
    ),
];

fn fallback_text(curated_dir: &Path) -> String {
    let mut out = String::from(
        "THIRD-PARTY LICENSES FOR WEBROGUE\n\
         ==================================\n\n\
         (generated inventory unavailable in this build; curated non-Cargo\n\
         components follow)\n",
    );
    if let Ok(entries) = std::fs::read_dir(curated_dir) {
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.push_str(&format!(
                    "\n=== {} ===\n\n{}\n",
                    path.file_name().unwrap().to_string_lossy(),
                    text.trim()
                ));
            }
        }
    }
    out
}

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace_root = manifest_dir.join("../..");
    let curated_dir = manifest_dir.join("licenses");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    // Re-run when the graph or the curated texts change.
    for rel in [
        "../../Cargo.toml",
        "../../Cargo.lock",
        "../aot-lib/Cargo.toml",
        "../licenses-gen/src/lib.rs",
    ] {
        println!(
            "cargo:rerun-if-changed={}",
            workspace_root.join(rel).display()
        );
    }
    if let Ok(entries) = std::fs::read_dir(&curated_dir) {
        for entry in entries.flatten() {
            println!("cargo:rerun-if-changed={}", entry.path().display());
        }
    }

    for (file_name, root_package, variant, features) in VARIANTS {
        let spec = Spec {
            workspace_manifest: workspace_root.join("Cargo.toml"),
            root_package: root_package.to_string(),
            features: features.iter().map(|s| s.to_string()).collect(),
            target: None,
            variant: Some(variant),
            curated_dir: curated_dir.clone(),
            offline: true,
        };
        let content = match generate(&spec) {
            Ok(text) => text,
            Err(e) => {
                println!(
                    "cargo:warning=webrogue-licenses: inventory generation for {} failed ({e:#}); embedding curated texts only",
                    variant.as_str()
                );
                fallback_text(&curated_dir)
            }
        };
        std::fs::write(out_dir.join(file_name), content).unwrap();
    }
}
