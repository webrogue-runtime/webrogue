use std::{
    io::{Seek as _, Write as _},
    path::PathBuf,
};

use schemars::JsonSchema;
use serde::Deserialize;
use webrogue_cli_goodies::step;
use webrogue_object_compiler::{AotSymbol, Target, compile_wrapp_to_object};
use webrogue_vfs::{ArchiveOptions, ArchiveWasmAction, VFS, archive};

use crate::{
    aot_artifacts::{AotArtifactType, GraphicsPresence, VulkanPresence},
    utils::TemporaryFile,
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
    wrapp_file_path: &std::path::PathBuf,
    output_file_path: &std::path::PathBuf,
    arch: WindowsArch,
    is_console: bool,
    cache: Option<&std::path::PathBuf>,
    // vulkan_fallback: Option<crate::windows::VulkanFallback>,
) -> anyhow::Result<()> {
    let vfs = VFS::build_from_path(wrapp_file_path)?;

    let config = vfs.config();
    let icons_config = webrogue_icons::IconsData::from_vfs(&vfs)?;
    let object_file = crate::utils::TemporaryFile::new(
        output_file_path
            .parent()
            .ok_or(anyhow::anyhow!("Path error"))?,
    )?;

    let graphics = if config.any_rendering_requirement() {
        GraphicsPresence::Enabled(
            if config
                .vulkan_rendering_requirement()
                .to_bool_option()
                .unwrap_or(true)
            {
                VulkanPresence::Enabled
            } else {
                VulkanPresence::Disabled
            },
        )
    } else {
        GraphicsPresence::Disabled
    };

    let wasm = step("Processing WASM code".to_owned(), || {
        crate::utils::process_wasm(wrapp_file_path)
    })?;
    step("Compiling AOT object".to_owned(), || {
        compile_wrapp_to_object(
            &wasm,
            std::fs::File::create(object_file.path())?,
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

    let build_dir = output_file_path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Path error"))?
        .to_path_buf();

    let res_tmp = step("Generating icon".to_owned(), || {
        let res_tmp = TemporaryFile::new(&build_dir)?;
        webrogue_icons::windows::generate_res(icons_config.clone(), &mut res_tmp.create_file()?)?;
        anyhow::Ok(res_tmp)
    })?;

    let common_artifacts_dir = AotArtifactType::WindowsCommon(arch).dir_path()?;
    let artifacts_dir = AotArtifactType::Windows(arch, graphics).dir_path()?;
    step("Linking native binary".to_owned(), || {
        link_windows_msvc(
            &object_file,
            output_file_path,
            arch,
            res_tmp.path(),
            is_console,
            artifacts_dir,
            common_artifacts_dir,
        )
    })?;
    drop(object_file);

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
    anyhow::Ok(())
}

// The parameters mirror the inputs of a single lld-link invocation.
#[allow(clippy::too_many_arguments)]
fn link_windows_msvc(
    object_file_path: &crate::utils::TemporaryFile,
    output_file_path: &std::path::Path,
    arch: WindowsArch,
    res_tmp: &std::path::Path,
    is_console: bool,
    artifacts_dir: PathBuf,
    common_artifacts_dir: PathBuf,
) -> anyhow::Result<()> {
    let output = webrogue_lld::LLD::new("lld-link")
        .arg(format!("-out:{}", webrogue_lld::OUTPUT_FILE_ARG))
        .arg("-nologo")
        .arg("/Brepro")
        .arg(format!(
            "-machine:{}",
            match arch {
                WindowsArch::X86_64 => "x64",
                WindowsArch::AArch64 => "arm64",
            }
        ))
        .input_file(object_file_path.path())?
        .input_file(res_tmp)?
        .input_file(common_artifacts_dir.join(if is_console { "console.obj" } else { "gui.obj" }))?
        .input_file(artifacts_dir.join("webrogue_aot_lib.lib"))?
        .arg("/nodefaultlib")
        .arg("/lldignoreenv")
        .run()?;

    std::fs::write(output_file_path, &output)?;

    Ok(())
}
