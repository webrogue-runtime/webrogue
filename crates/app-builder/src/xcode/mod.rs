use clap::Subcommand;
use schemars::JsonSchema;
use serde::Deserialize;
use std::{fs::File, io::Write as _, path::PathBuf};
use webrogue_cli_goodies::step;
use webrogue_vfs::{
    ArchiveOptions, ArchiveWasmAction, VFS, archive_to_file, config::SoftRequirement,
};

use crate::{
    aot_artifacts::{AotArtifactType, GraphicsPresence, VulkanPresence, WebGPUPresence},
    licenses_variant,
    utils::copy_dir_recursive,
};

mod build;
mod icons;
mod object;
mod types;

#[derive(Subcommand, Debug, Clone, Deserialize, JsonSchema)]
pub enum XcodeCommands {
    /// Build macOS app
    Macos {
        #[arg(long)]
        config: Option<types::Configuration>,
    },
    /// Build iOS app
    Ios {
        #[arg(long)]
        #[serde(default)]
        simulator: bool,
        #[arg(long)]
        config: Option<types::Configuration>,
    },
    /// Make Xcode project, but don't build it
    Project {},
}

pub struct XcodeArgs {
    pub wrapp_path: PathBuf,
    pub build_dir: PathBuf,
    pub cache: Option<PathBuf>,
    pub license_path: Option<PathBuf>,
}

const NO_VULKAN_ON_SIM_ERROR: &str = "Vulkan is currently unsupported on iOS Simulator";

pub fn run(args: XcodeArgs, command: &XcodeCommands) -> anyhow::Result<()> {
    let vfs = VFS::build_from_path(&args.wrapp_path)?;
    let wrapp_config = vfs.config().clone();

    let artifacts_dir = AotArtifactType::Xcode.dir_path()?;
    let template_id = std::fs::read(artifacts_dir.join("template_id"))?;

    let mut old_stamp = read_stamp(&args.build_dir).ok();
    let old_config = old_stamp.as_ref().map(|stamp| &stamp.config);

    let is_simulator_supported =
        wrapp_config.vulkan_rendering_requirement() != SoftRequirement::Required;

    let gfx_allowed = wrapp_config.any_rendering_requirement();

    if old_stamp.as_ref().map(|stamp| &stamp.template_id) != Some(&template_id)
        || old_config != Some(&wrapp_config)
    {
        old_stamp = None;
        step("(Re)generating Xcode project".to_owned(), || {
            if args.build_dir.exists() {
                anyhow::ensure!(args.build_dir.is_dir(), "build_dir can't be a file");
                std::fs::remove_dir_all(&args.build_dir)?; // TODO we need to somehow ensure user doesn't removes something important
            }
            copy_dir_recursive(artifacts_dir.join("template"), &args.build_dir)?;

            for platform in ["macos", "iphoneos", "iphonesimulator"] {
                let is_vulkan_needed = wrapp_config
                    .vulkan_rendering_requirement()
                    .to_bool_option()
                    .unwrap_or(platform != "iphonesimulator");

                let bin_dir = args.build_dir.join("bin").join(platform);
                let impl_lib_name = "libVirGLImpl.a";
                let stub_lib_name = "libVirGLStub.a";
                let (used_lib_name, unused_lib_name) = if is_vulkan_needed {
                    (impl_lib_name, stub_lib_name)
                } else {
                    (stub_lib_name, impl_lib_name)
                };
                std::fs::rename(bin_dir.join(used_lib_name), bin_dir.join("libVirGL.a"))?;
                std::fs::remove_file(bin_dir.join(unused_lib_name))?;
            }

            if !is_simulator_supported {
                std::fs::remove_dir_all(args.build_dir.join("bin").join("iphonesimulator"))?;
                File::create(args.build_dir.join("bin").join("iphonesimulator"))?
                    .write_all(NO_VULKAN_ON_SIM_ERROR.as_bytes())?;
            }

            let mut id_parts = wrapp_config
                .id
                .split(".")
                .map(|s| s.to_owned())
                .collect::<Vec<_>>();

            let last_part = id_parts.last_mut().unwrap();
            let mut chars = (*last_part).chars().collect::<Vec<_>>();
            *chars.first_mut().unwrap() = chars.first().unwrap().to_ascii_uppercase();
            *last_part = chars.iter().copied().collect();
            let id = id_parts.join(".");

            std::fs::File::create(args.build_dir.join("aot.xcconfig"))?.write_fmt(format_args!(
                "WEBROGUE_APPLICATION_NAME = {}
WEBROGUE_APPLICATION_ID = {}
WEBROGUE_APPLICATION_VERSION = {}
",
                wrapp_config.name, id, wrapp_config.version
            ))?;

            anyhow::Ok(())
        })?;
    }

    let icons_stamp = icons::build(
        &args.build_dir,
        &vfs,
        old_stamp.as_ref().map(|stamp| &stamp.icons),
    )?;

    step("Generating stripped WRAPP file".to_owned(), || {
        let aot_dir = args.build_dir.join("aot");
        if !aot_dir.exists() {
            std::fs::create_dir(&aot_dir)?;
        }
        archive_to_file(
            &vfs,
            args.build_dir.join("aot.swrapp"),
            ArchiveOptions {
                wasm: ArchiveWasmAction::Omit,
            },
        )?;
        anyhow::Ok(())
    })?;

    let wasm = step("Processing WASM code".to_owned(), || {
        crate::utils::process_wasm(&args.wrapp_path)
    })?;

    let any_vulkan_needed = wrapp_config
        .vulkan_rendering_requirement()
        .to_bool_option()
        .unwrap_or(true);

    let webgpu_needed = wrapp_config.webgpu_rendering_requirement().to_bool();

    let graphics = GraphicsPresence {
        vulkan: if any_vulkan_needed {
            VulkanPresence::Enabled
        } else {
            VulkanPresence::Disabled
        },
        webgpu: if webgpu_needed {
            WebGPUPresence::Enabled
        } else {
            WebGPUPresence::Disabled
        },
    };

    std::fs::write(
        args.build_dir.join("THIRD_PARTY_LICENSES.txt"),
        webrogue_licenses::aot_third_party_licenses(licenses_variant(Some(graphics))),
    )?;

    match command {
        XcodeCommands::Macos { config } => {
            object::compile(
                types::Destination::MacOS,
                &wasm,
                &args.build_dir,
                args.cache.as_deref(),
                gfx_allowed,
            )?;
            build::build(
                &args.build_dir,
                config.unwrap_or(types::Configuration::Debug),
                types::Destination::MacOS,
            )?;
        }
        XcodeCommands::Ios { simulator, config } => {
            let destination = if *simulator {
                if !is_simulator_supported {
                    anyhow::bail!(NO_VULKAN_ON_SIM_ERROR);
                }
                types::Destination::IOSSim
            } else {
                types::Destination::Ios
            };
            object::compile(
                destination,
                &wasm,
                &args.build_dir,
                args.cache.as_deref(),
                gfx_allowed,
            )?;
            build::build(
                &args.build_dir,
                config.unwrap_or(types::Configuration::ReleaseLocal),
                destination,
            )?;
        }
        XcodeCommands::Project {} => {
            object::compile(
                types::Destination::MacOS,
                &wasm,
                &args.build_dir,
                args.cache.as_deref(),
                gfx_allowed,
            )?;
            object::compile(
                types::Destination::Ios,
                &wasm,
                &args.build_dir,
                args.cache.as_deref(),
                gfx_allowed,
            )?;
            if is_simulator_supported {
                object::compile(
                    types::Destination::IOSSim,
                    &wasm,
                    &args.build_dir,
                    args.cache.as_deref(),
                    gfx_allowed,
                )?;
            } else {
                webrogue_cli_goodies::warning(NO_VULKAN_ON_SIM_ERROR);
            }

            webrogue_cli_goodies::note(&format!(
                "Xcode project saved to '{}'",
                args.build_dir.join("webrogue.xcodeproj").display()
            ));
        }
    }

    crate::write_third_party_licenses_for_variant(
        licenses_variant(Some(graphics)),
        args.license_path.as_deref(),
        true,
    )?;

    let new_stamp: types::Stamp = types::Stamp {
        template_id,
        icons: icons_stamp,
        config: wrapp_config,
    };
    if old_stamp.as_ref() != Some(&new_stamp) {
        write_stamp(new_stamp, &args.build_dir)?;
    }

    Ok(())
}

fn read_stamp(build_dir: &std::path::Path) -> anyhow::Result<types::Stamp> {
    let mut buff = [0u8; 128];
    let file = std::fs::File::open(build_dir.join(".wrstamp"))?;
    let (result, _) = postcard::from_io((file, &mut buff))?;
    Ok(result)
}

fn write_stamp(stamp: types::Stamp, build_dir: &std::path::Path) -> anyhow::Result<()> {
    let file = std::fs::File::create(build_dir.join(".wrstamp"))?;
    postcard::to_io(&stamp, file)?;
    Ok(())
}
