use std::{
    io::{Seek as _, Write as _},
    path::Path,
};

use schemars::JsonSchema;
use serde::Deserialize;
use webrogue_cli_goodies::step;
use webrogue_object_compiler::{AotSymbol, Target, compile_wrapp_to_object};
use webrogue_vfs::{ArchiveOptions, ArchiveWasmAction, VFS, archive};

use crate::{
    aot_artifacts::{AotArtifactType, GraphicsPresence, VulkanPresence, WebGPUPresence},
    licenses_variant,
    link::link_windows_msvc,
};

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
pub enum WindowsArch {
    #[serde(rename = "x86_64")]
    X86_64,
    #[serde(rename = "aarch64")]
    AArch64,
}

impl WindowsArch {
    pub fn artifact_str(&self) -> &'static str {
        match self {
            WindowsArch::X86_64 => "x86_64cpu",
            WindowsArch::AArch64 => "aarch64cpu",
        }
    }
}

impl clap::ValueEnum for WindowsArch {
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

// #[derive(Clone, Debug)]
// pub enum VulkanFallback {
//     SwiftShaderSubzero,
//     Lavapipe,
// }

// impl clap::ValueEnum for VulkanFallback {
//     fn value_variants<'a>() -> &'a [Self] {
//         &[Self::SwiftShaderSubzero, Self::Lavapipe]
//     }

//     fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
//         match self {
//             Self::SwiftShaderSubzero => {
//                 Some(clap::builder::PossibleValue::new("swiftshader-subzero"))
//             }
//             Self::Lavapipe => Some(clap::builder::PossibleValue::new("lavapipe")),
//         }
//     }
// }

pub fn build(
    wrapp_file_path: &Path,
    output_file_path: &Path,
    arch: WindowsArch,
    is_console: bool,
    cache: Option<&Path>,
    license_path: Option<&Path>,
    // vulkan_fallback: Option<crate::windows::VulkanFallback>,
) -> anyhow::Result<()> {
    let vfs = VFS::build_from_path(wrapp_file_path)?;

    let config = vfs.config();
    let icons_config = webrogue_icons::IconsData::from_vfs(&vfs)?;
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

    let wasm = step("Processing WASM code".to_owned(), || {
        crate::utils::process_wasm(wrapp_file_path)
    })?;
    let object_file = step("Compiling AOT object".to_owned(), || {
        compile_wrapp_to_object(
            &wasm,
            match arch {
                WindowsArch::X86_64 => Target::x86_64WindowsMSVC,
                WindowsArch::AArch64 => Target::Aarch64WindowsMSVC,
            },
            cache,
            false,
            AotSymbol::Guest,
            config.any_rendering_requirement(),
        )
    })?;

    let res = step("Generating icon".to_owned(), || {
        let mut res = Vec::new();
        webrogue_icons::windows::generate_res(icons_config.clone(), &mut res)?;
        anyhow::Ok(res)
    })?;

    let common_artifacts_dir = AotArtifactType::WindowsCommon(arch).dir_path()?;
    let artifacts_dir = AotArtifactType::Windows(arch, graphics).dir_path()?;
    step("Linking native binary".to_owned(), || {
        link_windows_msvc(
            object_file,
            output_file_path,
            arch,
            res,
            is_console,
            &artifacts_dir,
            &common_artifacts_dir,
        )
    })?;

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

        let wrapp_size = new_size - original_size;
        output_file.write_all(&wrapp_size.to_le_bytes())?;
        // if let Some(fallback) = vulkan_fallback {
        //     match fallback {
        //         crate::windows::VulkanFallback::Lavapipe => {
        //             artifacts.extract(
        //                 std::path::absolute(output_file_path)?
        //                     .parent()
        //                     .ok_or_else(|| anyhow::anyhow!("Path error"))?
        //                     .join("vk_lavapipe.dll"),
        //                 &format!("{}-windows-msvc/vulkan_lvp.dll", arch_str),
        //             )?;
        //         }
        //         crate::windows::VulkanFallback::SwiftShaderSubzero => {
        //             anyhow::ensure!(
        //                 matches!(arch, crate::windows::WindowsArch::X86_64),
        //                 "SwiftShader is only available for x86_64 architecture"
        //             );
        //             artifacts.extract(
        //                 std::path::absolute(output_file_path)?
        //                     .parent()
        //                     .ok_or_else(|| anyhow::anyhow!("Path error"))?
        //                     .join("vk_swiftshader.dll"),
        //                 "x86_64-windows-msvc/vk_swiftshader.dll",
        //             )?;
        //         }
        //     }
        // }

        anyhow::Ok(())
    })?;

    crate::write_third_party_licenses_for_variant(licenses_variant, license_path, false)?;

    anyhow::Ok(())
}
