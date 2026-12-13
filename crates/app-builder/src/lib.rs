mod android;
mod aot_artifacts;
mod cli;
#[cfg(feature = "internal-commands")]
mod internal_commands;
mod link;
mod linux;
mod utils;
mod windows;
mod xcode;

pub use cli::*;

/// Map the AOT graphics selection to the license inventory variant.
pub(crate) fn aot_licenses_variant(
    graphics: &aot_artifacts::GraphicsPresence,
) -> webrogue_licenses::AotVariant {
    use aot_artifacts::{GraphicsPresence, VulkanPresence};
    match graphics {
        GraphicsPresence::Disabled => webrogue_licenses::AotVariant::NoGfx,
        GraphicsPresence::Enabled(VulkanPresence::Disabled) => {
            webrogue_licenses::AotVariant::GfxNoVulkan
        }
        GraphicsPresence::Enabled(VulkanPresence::Enabled) => {
            webrogue_licenses::AotVariant::GfxVulkan
        }
    }
}

/// `<output>.THIRD_PARTY_LICENSES.txt` next to a single-file output
/// (Linux/Windows executables, APKs).
pub(crate) fn sibling_third_party_licenses_path(
    output_file_path: &std::path::Path,
) -> std::path::PathBuf {
    let file_name = output_file_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".to_string());
    output_file_path.with_file_name(format!("{file_name}.THIRD_PARTY_LICENSES.txt"))
}

/// Write the variant's `THIRD_PARTY_LICENSES.txt` inventory to `dest`.
pub(crate) fn write_third_party_licenses_for_variant(
    variant: webrogue_licenses::AotVariant,
    dest: &std::path::Path,
) -> anyhow::Result<()> {
    let licenses = webrogue_licenses::aot_third_party_licenses(variant);
    std::fs::write(dest, licenses)?;
    webrogue_cli_goodies::note(&format!(
        "Third-party license inventory written to '{}'",
        dest.display()
    ));
    anyhow::Ok(())
}

pub(crate) fn write_third_party_licenses(
    graphics: aot_artifacts::GraphicsPresence,
    dest: &std::path::Path,
) -> anyhow::Result<()> {
    write_third_party_licenses_for_variant(aot_licenses_variant(&graphics), dest)
}

#[cfg(feature = "internal-commands")]
pub use internal_commands::InternalCommands;
