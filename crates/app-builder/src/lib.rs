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

fn licenses_variant(
    graphics: Option<crate::aot_artifacts::GraphicsPresence>,
) -> webrogue_licenses::AotVariant {
    use crate::aot_artifacts::{VulkanPresence, WebGPUPresence};
    use webrogue_licenses::AotVariant;
    let Some(graphics) = graphics else {
        return AotVariant::NoGfx;
    };
    match (graphics.vulkan, graphics.webgpu) {
        (VulkanPresence::Disabled, WebGPUPresence::Disabled) => AotVariant::GfxNoVulkanNoWebgpu,
        (VulkanPresence::Disabled, WebGPUPresence::Enabled) => AotVariant::GfxNoVulkanWebgpu,
        (VulkanPresence::Enabled, WebGPUPresence::Disabled) => AotVariant::GfxVulkanNoWebgpu,
        (VulkanPresence::Enabled, WebGPUPresence::Enabled) => AotVariant::GfxVulkanWebgpu,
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
