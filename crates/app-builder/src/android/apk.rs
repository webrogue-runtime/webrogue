use std::path::Path;

use anyhow::Context as _;
use webrogue_android_apk::{ApkConfig, ApkContents, Library, ResFile, SigningKey};
use webrogue_cli_goodies::step;
use webrogue_object_compiler::{AotSymbol, compile_wrapp_to_object};
use webrogue_vfs::{ArchiveOptions, ArchiveWasmAction, VFS};

use crate::{
    android::{AndroidArch, Signing},
    aot_artifacts::{AotArtifactType, GraphicsPresence, VulkanPresence, WebGPUPresence},
    licenses_variant,
    link::link_android,
};

pub fn build(
    wrapp_path: &Path,
    archs: &[AndroidArch],
    signing: &Signing,
    output: &Path,
    cache: Option<&Path>,
    license_path: Option<&Path>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        !archs.is_empty(),
        "At least one Android architecture is required"
    );

    let vfs = VFS::build_from_path(wrapp_path)?;
    let config = vfs.config().clone();

    let graphics = GraphicsPresence {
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
    };
    let gfx_allowed = config.any_rendering_requirement();

    let debug = matches!(signing, Signing::Debug);
    let mut package = config.android_app_id();
    if debug {
        package.push_str(".dev");
    }
    let version_code = config.android_version_code()?;

    let mut swrapp = tempfile::tempfile().context("failed to create a temporary WRAPP file")?;
    step("Generating stripped WRAPP file".to_owned(), || {
        webrogue_vfs::archive(
            &vfs,
            &mut swrapp,
            ArchiveOptions {
                wasm: ArchiveWasmAction::Omit,
            },
        )
    })?;

    let icons_data = webrogue_icons::IconsData::from_vfs(&vfs)?;
    let mut res_files = step("Generating Android icons".to_owned(), || {
        Ok::<_, anyhow::Error>(
            webrogue_icons::android::generate_icons_in_memory(&icons_data)?
                .into_iter()
                .map(|(directory, file_name, data)| ResFile {
                    path: format!("res/{directory}/{file_name}"),
                    data,
                    deflated: false,
                })
                .collect::<Vec<_>>(),
        )
    })?;
    res_files.push(ResFile {
        path: "res/mipmap-anydpi-v26/ic_launcher.xml".to_owned(),
        data: webrogue_android_apk::adaptive_icon_xml(),
        deflated: true,
    });

    let wasm = step("Processing WASM code".to_owned(), || {
        crate::utils::process_wasm(wrapp_path)
    })?;

    let mut libraries = Vec::new();
    for arch in archs {
        let artifacts_dir = AotArtifactType::Android(*arch, graphics).dir_path()?;

        let object_file = step(format!("Compiling AOT object for {}", arch.abi()), || {
            compile_wrapp_to_object(
                &wasm,
                arch.target(),
                cache.map(AsRef::as_ref),
                true,
                AotSymbol::Guest,
                gfx_allowed,
            )
        })?;

        let aot_file = step(format!("Linking native library for {}", arch.abi()), || {
            link_android(object_file, *arch)
        })?;

        libraries.push(Library {
            abi: arch.abi().to_owned(),
            runtime: std::fs::read(artifacts_dir.join("libwebrogue.so"))?,
            aot: aot_file,
        });
    }

    let key = match signing {
        Signing::Debug => {
            let path = webrogue_common::cli_dir(true)
                .join("android")
                .join("debug.p12");
            step("Loading Android debug signing key".to_owned(), || {
                SigningKey::load_or_generate_debug(&path)
            })?
        }
        Signing::Release {
            keystore_path,
            store_password,
            key_password,
            key_alias,
        } => {
            let bytes = std::fs::read(keystore_path)
                .with_context(|| format!("failed to read keystore {}", keystore_path.display()))?;
            SigningKey::from_keystore(
                &bytes,
                store_password,
                Some(key_password.as_str()),
                Some(key_alias.as_str()),
            )
            .with_context(|| format!("failed to load keystore {}", keystore_path.display()))?
        }
    };

    // Signing reads the unsigned APK back from the same file, so it must be
    // opened for both reading and writing.
    let mut output_file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(output)
        .with_context(|| format!("failed to create APK {}", output.display()))?;
    step("Packing and signing APK".to_owned(), || {
        webrogue_android_apk::build_signed_to(
            &ApkConfig {
                package,
                version_code,
                version_name: config.version.to_string(),
                app_name: config.name.clone(),
                debug,
                min_sdk: 24,
                target_sdk: 36,
            },
            ApkContents {
                swrapp: swrapp.into(),
                libraries,
                res_files,
                licenses: webrogue_licenses::aot_third_party_licenses(licenses_variant(Some(
                    graphics,
                )))
                .as_bytes()
                .to_vec(),
            },
            &key,
            &mut output_file,
        )
    })?;

    crate::write_third_party_licenses_for_variant(
        licenses_variant(Some(graphics)),
        license_path,
        true,
    )?;

    Ok(())
}
