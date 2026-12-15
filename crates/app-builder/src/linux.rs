use std::{
    io::{Seek, Write},
    path::Path,
};

use schemars::JsonSchema;
use serde::Deserialize;
use webrogue_cli_goodies::step;
use webrogue_object_compiler::{AotSymbol, Target, compile_wrapp_to_object};
use webrogue_vfs::{ArchiveOptions, ArchiveWasmAction, VFS, archive};

use crate::{
    aot_artifacts::{
        AotArtifactType, GraphicsPresence, LinuxArchLibC, VulkanPresence, WebGPUPresence,
    },
    licenses_variant,
    link::{link_linux_glibc, link_linux_musl},
};

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
pub enum LibC {
    #[serde(rename = "glibc")]
    GLibC,
    #[serde(rename = "musl")]
    Musl,
}

impl LibC {
    pub fn artifact_str(&self) -> &'static str {
        match self {
            LibC::GLibC => "gnulibc",
            LibC::Musl => "musllibc",
        }
    }
}

impl clap::ValueEnum for LibC {
    fn value_variants<'a>() -> &'a [Self] {
        &[Self::GLibC, Self::Musl]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        match self {
            Self::GLibC => Some(clap::builder::PossibleValue::new("glibc")),
            Self::Musl => Some(clap::builder::PossibleValue::new("musl")),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
pub enum LinuxArch {
    #[serde(rename = "x86_64")]
    X86_64,
    #[serde(rename = "aarch64")]
    AArch64,
}

impl LinuxArch {
    pub fn artifact_str(&self) -> &'static str {
        match self {
            LinuxArch::X86_64 => "x86_64cpu",
            LinuxArch::AArch64 => "aarch64cpu",
        }
    }
}

impl clap::ValueEnum for LinuxArch {
    fn value_variants<'a>() -> &'a [Self] {
        &[Self::X86_64, Self::AArch64]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        match self {
            Self::X86_64 => Some(clap::builder::PossibleValue::new("x86_64").alias("x64")),
            Self::AArch64 => Some(clap::builder::PossibleValue::new("aarch64").alias("arm64")),
        }
    }
}

pub fn build_linux(
    wrapp_file_path: &Path,
    output_file_path: &Path,
    libc: LibC,
    arch: LinuxArch,
    cache: Option<&Path>,
    license_path: Option<&Path>,
) -> anyhow::Result<()> {
    let vfs = VFS::build_from_path(wrapp_file_path)?;

    let config = vfs.config();

    let graphics = if config.any_rendering_requirement() {
        Some(GraphicsPresence {
            vulkan: if config
                .vulkan_rendering_requirement()
                .to_bool_option()
                .unwrap_or(true)
            {
                VulkanPresence::Enabled
            } else {
                VulkanPresence::Disabled
            },
            webgpu: if config.webgpu_rendering_requirement().to_bool() {
                WebGPUPresence::Enabled
            } else {
                WebGPUPresence::Disabled
            },
        })
    } else {
        None
    };
    let licenses_variant = licenses_variant(graphics);
    let gfx_allowed = config.any_rendering_requirement();

    let wasm = step("Processing WASM code".to_owned(), || {
        crate::utils::process_wasm(wrapp_file_path)
    })?;
    let arch_libc = LinuxArchLibC { arch, libc };
    let common_artifacts_dir = AotArtifactType::LinuxCommon(arch_libc).dir_path()?;
    let artifacts_dir = AotArtifactType::Linux(arch_libc, graphics).dir_path()?;
    match libc {
        LibC::GLibC => {
            let object_file = step("Compiling AOT object".to_owned(), || {
                compile_wrapp_to_object(
                    &wasm,
                    match &arch {
                        LinuxArch::X86_64 => Target::X86_64LinuxGNU,
                        LinuxArch::AArch64 => Target::Aarch64LinuxGNU,
                    },
                    cache,
                    false,
                    AotSymbol::Guest,
                    gfx_allowed,
                )
            })?;
            step("Linking native binary".to_owned(), || {
                link_linux_glibc(
                    object_file,
                    output_file_path,
                    arch,
                    &artifacts_dir,
                    &common_artifacts_dir,
                )
            })?;
        }
        LibC::Musl => {
            let object_file = step("Compiling AOT object".to_owned(), || {
                compile_wrapp_to_object(
                    &wasm,
                    match &arch {
                        LinuxArch::X86_64 => Target::X86_64LinuxMUSL,
                        LinuxArch::AArch64 => Target::Aarch64LinuxMUSL,
                    },
                    cache,
                    false,
                    AotSymbol::Guest,
                    gfx_allowed,
                )
            })?;
            step("Linking native binary".to_owned(), || {
                link_linux_musl(
                    object_file,
                    output_file_path,
                    arch,
                    &artifacts_dir,
                    &common_artifacts_dir,
                )
            })?;
        }
    }

    step("Embedding stripped WRAPP file".to_owned(), || {
        let mut output_file: std::fs::File = std::fs::OpenOptions::new()
            .append(true)
            .create(false)
            .open(output_file_path)?;

        let original_size = output_file.seek(std::io::SeekFrom::End(0))?;

        archive(
            &vfs,
            &mut output_file,
            ArchiveOptions {
                wasm: ArchiveWasmAction::Omit,
            },
        )?;

        let new_size = output_file.seek(std::io::SeekFrom::End(0))?;

        let wrapp_size: u64 = new_size - original_size;
        output_file.write_all(&wrapp_size.to_le_bytes())?;

        anyhow::Ok(())
    })?;

    crate::write_third_party_licenses_for_variant(licenses_variant, license_path, false)?;

    anyhow::Ok(())
}
