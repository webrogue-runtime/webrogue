const WEBROGUE_LICENSE: &str = include_str!("../../../LICENSE");

const APACHE_2_0: &str = include_str!("../licenses/apache-2.0.txt");
const APACHE_2_0_LLVM: &str = include_str!("../licenses/apache-2.0-llvm-extension.txt");
const LGPL_2_1: &str = include_str!("../licenses/lgpl-2.1.txt");
const GPL_3_0_GCC: &str = concat!(
    include_str!("../licenses/gpl-3.0.txt"),
    "\n",
    include_str!("../licenses/gcc-exception-for-gpl-3-0.txt")
);
const ZSTD: &str = include_str!("../licenses/zstd.txt");
const VIRGLRENDERER: &str = include_str!("../licenses/virglrenderer.txt");
const MUSL: &str = include_str!("../licenses/musl.txt");
const MICROSOFT_CRT: &str = include_str!("../licenses/microsoft-crt.txt");
// MoltenVK is Apache-2.0; upstream files are copyright The Brenwill
// Workshop Ltd. (original author) and contributors, stewarded by the
// Khronos Group. LICENSE text is identical to apache-2.0.txt.
const MOLTENVK: &str = concat!(
    "MoltenVK (Khronos Group; statically linked on macOS and bundled\n",
    "into generated Apple apps). Copyright (c) The Brenwill Workshop\n",
    "Ltd. and MoltenVK contributors.\n\n",
    include_str!("../licenses/apache-2.0.txt")
);

const LICENSES: &[(&str, &str)] = &[
    ("webrogue", WEBROGUE_LICENSE),
    ("wasmtime", APACHE_2_0_LLVM),
    ("cranelift", APACHE_2_0_LLVM),
    // ("wasi-gfx-runtime", APACHE_2_0_LLVM),
    ("llvm", APACHE_2_0_LLVM),
    ("binaryen", APACHE_2_0),
    ("virglrenderer", VIRGLRENDERER),
    ("moltenvk", MOLTENVK),
    ("zstd", ZSTD),
    ("microsoft_crt", MICROSOFT_CRT),
    ("glibc", LGPL_2_1),
    ("musl", MUSL),
    ("bionic", APACHE_2_0),
    ("libgcc", GPL_3_0_GCC),
];

pub fn get_licenses() -> impl Iterator<Item = (&'static str, &'static str)> {
    LICENSES.iter().copied()
}

/// AOT feature variant a generated application was built with. The
/// inventories below differ per variant (for example the `nogfx`
/// inventory contains no virglrenderer/MoltenVK entries).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AotVariant {
    NoGfx,
    GfxNoVulkanNoWebgpu,
    GfxVulkanNoWebgpu,
    GfxNoVulkanWebgpu,
    GfxVulkanWebgpu,
}

const AOT_NOGFX: &str = include_str!(concat!(env!("OUT_DIR"), "/aot-nogfx.txt"));
const AOT_GFX_NOVULKAN_NOWEBGPU: &str =
    include_str!(concat!(env!("OUT_DIR"), "/aot-gfx-novulkan-nowebgpu.txt"));
const AOT_GFX_VULKAN_NOWEBGPU: &str =
    include_str!(concat!(env!("OUT_DIR"), "/aot-gfx-vulkan-nowebgpu.txt"));
const AOT_GFX_NOVULKAN_WEBGPU: &str =
    include_str!(concat!(env!("OUT_DIR"), "/aot-gfx-novulkan-webgpu.txt"));
const AOT_GFX_VULKAN_WEBGPU: &str =
    include_str!(concat!(env!("OUT_DIR"), "/aot-gfx-vulkan-webgpu.txt"));

/// Full `THIRD_PARTY_LICENSES.txt` inventory (all Cargo dependencies
/// of the AOT runtime plus the applicable non-Cargo components) for
/// the given AOT variant, generated at build time by
/// `webrogue-licenses-gen` (see build.rs). Inventories are
/// cross-platform supersets: they list every platform's system
/// components and remain valid for any single target.
const CLI_THIRD_PARTY_LICENSES: &str = include_str!(concat!(env!("OUT_DIR"), "/cli.txt"));

/// Full `THIRD_PARTY_LICENSES.txt` inventory for the Webrogue CLI
/// binary itself: every Cargo dependency of the CLI (cross-platform
/// superset) plus the applicable non-Cargo components, generated at
/// build time by `webrogue-licenses-gen` (see build.rs). Printed by
/// the `webrogue licenses` command.
pub fn cli_third_party_licenses() -> &'static str {
    CLI_THIRD_PARTY_LICENSES
}

pub fn aot_third_party_licenses(variant: AotVariant) -> &'static str {
    match variant {
        AotVariant::NoGfx => AOT_NOGFX,
        AotVariant::GfxNoVulkanNoWebgpu => AOT_GFX_NOVULKAN_NOWEBGPU,
        AotVariant::GfxVulkanNoWebgpu => AOT_GFX_VULKAN_NOWEBGPU,
        AotVariant::GfxNoVulkanWebgpu => AOT_GFX_NOVULKAN_WEBGPU,
        AotVariant::GfxVulkanWebgpu => AOT_GFX_VULKAN_WEBGPU,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aot_inventories_differ_per_variant() {
        let nogfx = aot_third_party_licenses(AotVariant::NoGfx);
        let gfx = aot_third_party_licenses(AotVariant::GfxNoVulkanNoWebgpu);
        let vulkan = aot_third_party_licenses(AotVariant::GfxVulkanNoWebgpu);

        assert!(nogfx.len() > 10_000 && gfx.len() > 10_000 && vulkan.len() > 10_000);
        assert_ne!(nogfx, gfx);
        assert_ne!(gfx, vulkan);

        // virglrenderer only enters with the Vulkan variant.
        assert!(!nogfx.contains("\nvirglrenderer + Mesa-derived"));
        assert!(!gfx.contains("\nvirglrenderer + Mesa-derived"));
        assert!(vulkan.contains("\nvirglrenderer + Mesa-derived"));
    }

    #[test]
    fn cli_inventory_covers_cargo_dependencies() {
        let cli = cli_third_party_licenses();
        assert!(cli.len() > 100_000);
        assert!(cli.contains("Part A: Cargo dependencies"));
        // Part of the CLI graph but not of the AOT runtime graph.
        assert!(cli.contains("\nclap "));
        assert!(cli.contains("\nBinaryen (via the wasm-opt crate"));
    }
}
