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

pub(crate) fn write_third_party_licenses_for_variant(
    variant: webrogue_licenses::AotVariant,
    license_path: Option<&std::path::Path>,
    embedded_in_package: bool,
) -> anyhow::Result<()> {
    match license_path {
        Some(dest) => {
            let licenses = webrogue_licenses::aot_third_party_licenses(variant);
            std::fs::write(dest, licenses)?;
        }
        None => {
            if !embedded_in_package {
                webrogue_cli_goodies::warning(
                    "No --license path specified: THIRD_PARTY_LICENSES.txt will not be \
                     written. Redistributing the generated application normally requires \
                     accompanying third-party license notices; pass --license <PATH> to \
                     write the inventory for this build variant.",
                );
            }
        }
    }
    anyhow::Ok(())
}

#[cfg(feature = "internal-commands")]
pub use internal_commands::InternalCommands;
